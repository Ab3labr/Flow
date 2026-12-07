import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";
import { debugLog } from "./debugLog.ts";
import { registerTauriListener as tauriRegisterListener } from "./listenerRegistry.ts";
import type { CalendarReminder, CalendarService, CalendarSnapshot, LocalEventDraft } from "./types";

export type CalendarInvoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
export type CalendarListen = <T>(
  event: string,
  handler: (event: { payload: T }) => void,
) => Promise<() => void>;
export type CalendarListenerRegistration = <T>(registration: Promise<T>) => Promise<T>;

type CalendarServiceDeps = {
  invoke: CalendarInvoke;
  listen: CalendarListen;
  tzId: () => string;
  registerListener: CalendarListenerRegistration;
};

const MAX_REMEMBERED_SNAPSHOTS = 64;

/** Pure selection boundary so mock mode can be tested without importing Vite env. */
export function selectCalendarReadService(
  mockMode: boolean,
  mock: CalendarService,
  real: CalendarService,
): CalendarService {
  return mockMode ? mock : real;
}

function browserTimeZone(): string {
  return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
}

/**
 * Snapshot keys are compared structurally, not by timestamps: Rust snapshots
 * carry neither a revision nor a generated-at value.
 */
function stableKey(value: unknown): string {
  if (value === null || typeof value !== "object") {
    return JSON.stringify(value) ?? "undefined";
  }
  if (Array.isArray(value)) {
    return `[${value.map(stableKey).join(",")}]`;
  }
  const entries = Object.entries(value as Record<string, unknown>)
    .filter(([, item]) => item !== undefined)
    .sort(([left], [right]) => (left < right ? -1 : left > right ? 1 : 0));
  return `{${entries.map(([key, item]) => `${JSON.stringify(key)}:${stableKey(item)}`).join(",")}}`;
}

function isHttpsUrl(value: string): boolean {
  try {
    return new URL(value).protocol === "https:";
  } catch {
    return false;
  }
}

export function createTauriCalendarService(
  deps: CalendarServiceDeps = {
    invoke: tauriInvoke as CalendarInvoke,
    listen: tauriListen as CalendarListen,
    tzId: browserTimeZone,
    registerListener: tauriRegisterListener,
  },
): CalendarService {
  const snapshotListeners = new Set<(snapshot: CalendarSnapshot) => void>();
  const reminderListeners = new Set<(reminder: CalendarReminder | null) => void>();
  const rememberedSnapshots = new Set<string>();

  let latest: CalendarSnapshot | null = null;
  let latestKey = "";
  let revision = 0;
  let started: Promise<void> | null = null;
  let resolvedTzId: string | null = null;
  let commandQueue: Promise<unknown> = Promise.resolve();

  function remember(key: string): void {
    if (rememberedSnapshots.has(key)) return;
    rememberedSnapshots.add(key);
    if (rememberedSnapshots.size > MAX_REMEMBERED_SNAPSHOTS) {
      const oldest = rememberedSnapshots.values().next().value;
      if (oldest !== undefined) rememberedSnapshots.delete(oldest);
    }
  }

  function publish(snapshot: CalendarSnapshot): void {
    const key = stableKey(snapshot);
    if (latest && key === latestKey) return;
    latest = snapshot;
    latestKey = key;
    revision += 1;
    debugLog(`[calendar] snapshot revision ${revision}`);
    for (const listener of snapshotListeners) listener(snapshot);
  }

  function ensureStarted(): Promise<void> {
    if (started) return started;
    started = (async () => {
      await deps.registerListener(
        deps.listen<CalendarSnapshot>("calendar-changed", (event) => {
          const key = stableKey(event.payload);
          // Duplicate or delayed event for state already accepted from a
          // command response; publishing it could regress to an older state.
          if (rememberedSnapshots.has(key)) return;
          publish(event.payload);
        }),
      );
      await deps.registerListener(
        deps.listen<CalendarReminder | null>("calendar-reminder", (event) => {
          for (const listener of reminderListeners) listener(event.payload);
        }),
      );
      debugLog("[ui] listener registered: calendar-changed, calendar-reminder");
    })();
    return started;
  }

  function enqueue<T>(work: () => Promise<T>): Promise<T> {
    const result = commandQueue.then(work, work);
    commandQueue = result.then(
      () => undefined,
      () => undefined,
    );
    return result;
  }

  async function runSnapshotCommand(
    command: string,
    args: Record<string, unknown> = {},
  ): Promise<void> {
    await ensureStarted();
    await enqueue(async () => {
      const snapshot = await deps.invoke<CalendarSnapshot>(command, args);
      const key = stableKey(snapshot);
      remember(key);
      publish(snapshot);
    });
  }

  function currentTzId(): string {
    resolvedTzId ??= deps.tzId() || "UTC";
    return resolvedTzId;
  }

  return {
    getState: async () => {
      await ensureStarted();
      if (latest) return latest;
      await runSnapshotCommand("calendar_get_state", { tzId: currentTzId() });
      return latest!;
    },
    subscribe: (listener) => {
      void ensureStarted();
      snapshotListeners.add(listener);
      if (latest) listener(latest);
      return () => {
        snapshotListeners.delete(listener);
      };
    },
    subscribeReminder: (listener) => {
      void ensureStarted();
      reminderListeners.add(listener);
      return () => {
        reminderListeners.delete(listener);
      };
    },
    refresh: () => runSnapshotCommand("calendar_refresh"),
    addEvent: (draft: LocalEventDraft) =>
      runSnapshotCommand("calendar_add_event", { input: draft }),
    updateEvent: (id: string, draft: LocalEventDraft) =>
      runSnapshotCommand("calendar_update_event", { id, input: draft }),
    deleteEvent: (id: string) => runSnapshotCommand("calendar_delete_event", { id }),
    setAccountVisible: (id: string, visible: boolean) =>
      runSnapshotCommand("calendar_set_account_visible", { id, visible }),
    setCalendarVisible: (accountId: string, calendarId: string, visible: boolean) =>
      runSnapshotCommand("calendar_set_calendar_visible", {
        accountId,
        calendarId,
        visible,
      }),
    importLocalIcs: () => runSnapshotCommand("calendar_import_local_ics"),
    removeLocalImport: (calendarId: string) =>
      runSnapshotCommand("calendar_remove_local_import", { calendarId }),
    join: async (url: string) => {
      if (!isHttpsUrl(url)) throw new Error("Only https:// URLs are allowed");
      await deps.invoke("calendar_open_url", { url });
    },
  };
}

export const calendarService = createTauriCalendarService();
