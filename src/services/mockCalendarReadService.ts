import { calendarService as legacyCalendarService } from "./mockServices.ts";
import type {
  CalendarEventView,
  CalendarReminder,
  CalendarService,
  CalendarSnapshot,
  LocalEventDraft,
  MeetingProvider,
} from "./types.ts";

type MockAccount = {
  id: string;
  name: string;
  color: string;
  calendarId: string;
};

type MockCalendar = {
  id: string;
  name: string;
  color: string;
  visible: boolean;
};

const meetingProviders: Record<string, MeetingProvider> = {
  "Google Meet": "googleMeet",
  Zoom: "zoom",
  Teams: "teams",
  Webex: "webex",
};

function toMeetingProvider(label: string | null): MeetingProvider | null {
  return label ? meetingProviders[label] ?? null : null;
}

function durationMs(label: string): number {
  const value = label.split("·").pop()?.trim() ?? "";
  const amount = Number.parseInt(value, 10);
  if (!Number.isFinite(amount)) return 30 * 60_000;
  return /hour/i.test(value) ? amount * 60 * 60_000 : amount * 60_000;
}

function durationLabel(ms: number): string {
  const minutes = Math.max(1, Math.round(ms / 60_000));
  if (minutes % 60 === 0) {
    const hours = minutes / 60;
    return `${hours} ${hours === 1 ? "hour" : "hours"}`;
  }
  return `${minutes} min`;
}

function timeLabel(ms: number): string {
  return new Intl.DateTimeFormat(undefined, {
    hour: "numeric",
    minute: "2-digit",
  }).format(new Date(ms));
}

function meetingUrl(location: string | null): string | null {
  if (!location || !/^https:\/\//i.test(location)) return null;
  return location;
}

/**
 * Mock-only adapter: projects the existing demo fixtures onto the canonical
 * calendar snapshot contract. It keeps in-memory events for one browser
 * session; real mode uses the Tauri service and never touches this store.
 */
export function createMockCalendarReadService(): CalendarService {
  const legacyAccounts = legacyCalendarService.getDefaultAccounts();
  const accounts: MockAccount[] = legacyAccounts.map((account) => ({
    id: account.id,
    name: account.name,
    color: account.color,
    calendarId: `${account.id}-primary`,
  }));
  const accountVisible = new Map<string, boolean>(
    accounts.map((account) => [account.id, true]),
  );
  const calendarVisible = new Map<string, boolean>(
    accounts.map((account) => [account.calendarId, true]),
  );
  const legacyEvents = legacyCalendarService.getToday(legacyAccounts);
  const allEvents: CalendarEventView[] = legacyEvents.map((event) => {
    const label = event.location ?? null;
    const provider = legacyCalendarService.getMeetingProvider(event);
    return {
      id: event.id,
      accountId: event.accountId,
      calendarId: `${event.accountId}-primary`,
      title: event.title,
      detail: event.detail,
      time: event.time,
      startsAt: event.startsAt,
      endsAt: event.startsAt + durationMs(event.detail),
      allDay: false,
      timezone: Intl.DateTimeFormat().resolvedOptions().timeZone ?? null,
      color: event.color,
      location: label,
      meetingUrl: meetingUrl(label),
      meetingProvider: toMeetingProvider(provider),
      status: "confirmed",
      live: Boolean(event.live),
      isEditable: true,
      recurrence: { seriesId: null, recurrenceId: null, isException: false },
    };
  });

  const snapshotListeners = new Set<(snapshot: CalendarSnapshot) => void>();
  const reminderListeners = new Set<(reminder: CalendarReminder | null) => void>();
  let nextId = 1;

  function visible(accountId: string, calendarId: string): boolean {
    return accountVisible.get(accountId) !== false && calendarVisible.get(calendarId) !== false;
  }

  function accountCalendars(account: MockAccount): MockCalendar[] {
    return [
      {
        id: account.calendarId,
        name: account.name,
        color: account.color,
        visible: visible(account.id, account.calendarId),
      },
    ];
  }

  function snapshot(): CalendarSnapshot {
    const now = Date.now();
    const events = allEvents
      .filter((event) => visible(event.accountId, event.calendarId))
      .slice()
      .sort((a, b) => a.startsAt - b.startsAt || a.id.localeCompare(b.id));
    const nextEvent =
      events
        .filter((event) => event.endsAt > now)
        .sort((a, b) => a.startsAt - b.startsAt || a.id.localeCompare(b.id))[0] ?? null;
    return {
      accounts: accounts.map((account) => ({
        id: account.id,
        status: "synced",
        lastSyncedAt: null,
        error: null,
        calendars: accountCalendars(account),
      })),
      events,
      nextEvent,
      storageErrors: [],
    };
  }

  function publish(): void {
    const value = snapshot();
    for (const listener of snapshotListeners) listener(value);
  }

  function viewFromDraft(id: string, draft: LocalEventDraft): CalendarEventView {
    const allDay = draft.allDay === true;
    const startsAt = draft.startMs;
    const endsAt = draft.endMs;
    const label = draft.location ?? null;
    return {
      id,
      accountId: accounts[0]?.id ?? "local",
      calendarId: accounts[0]?.calendarId ?? "local",
      title: draft.title,
      detail: allDay ? "All day" : `${timeLabel(startsAt)} · ${durationLabel(endsAt - startsAt)}`,
      time: allDay ? "All day" : timeLabel(startsAt),
      startsAt,
      endsAt,
      allDay,
      timezone: Intl.DateTimeFormat().resolvedOptions().timeZone ?? null,
      color: accounts[0]?.color ?? "#a970ff",
      location: label,
      meetingUrl: meetingUrl(label),
      meetingProvider: null,
      status: "confirmed",
      live: false,
      isEditable: true,
      recurrence: { seriesId: null, recurrenceId: null, isException: false },
    };
  }

  return {
    async getState() {
      return snapshot();
    },
    subscribe(listener) {
      snapshotListeners.add(listener);
      return () => snapshotListeners.delete(listener);
    },
    subscribeReminder(listener) {
      reminderListeners.add(listener);
      return () => reminderListeners.delete(listener);
    },
    async refresh() {
      publish();
    },
    async addEvent(draft) {
      allEvents.push(viewFromDraft(`mock-local-${nextId++}`, draft));
      publish();
    },
    async updateEvent(id, draft) {
      const index = allEvents.findIndex((event) => event.id === id);
      if (index < 0) return;
      allEvents[index] = viewFromDraft(id, draft);
      publish();
    },
    async deleteEvent(id) {
      const index = allEvents.findIndex((event) => event.id === id);
      if (index >= 0) allEvents.splice(index, 1);
      publish();
    },
    async setAccountVisible(id, value) {
      if (accountVisible.has(id)) accountVisible.set(id, value);
      publish();
    },
    async setCalendarVisible(accountId, calendarId, value) {
      if (
        calendarVisible.has(calendarId) &&
        accounts.some((account) => account.id === accountId && account.calendarId === calendarId)
      ) {
        calendarVisible.set(calendarId, value);
      }
      publish();
    },
    async importLocalIcs() {
      // Mock mode has no native picker; importing is a real-mode-only action.
    },
    async removeLocalImport(_calendarId) {
      // Mock snapshots have no imported calendars to remove.
    },
    async join(url) {
      if (!/^https:\/\//i.test(url)) {
        throw new Error("Only HTTPS meeting links can be opened");
      }
      if (typeof window !== "undefined") {
        window.open(url, "_blank", "noopener,noreferrer");
      }
    },
  };
}
