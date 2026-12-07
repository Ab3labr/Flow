import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import type {
  CalendarEventView,
  CalendarReminder,
  CalendarSnapshot,
  CalendarService,
} from "../services/types.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost/",
});
const globals = globalThis as Record<string, unknown>;
globals.window = dom.window;
globals.document = dom.window.document;
Object.defineProperty(globalThis, "navigator", {
  value: dom.window.navigator,
  configurable: true,
});
globals.HTMLElement = dom.window.HTMLElement;
globals.Element = dom.window.Element;
globals.Node = dom.window.Node;
globals.IS_REACT_ACT_ENVIRONMENT = true;

type HookModule = typeof import("./useCalendarEvents.ts");
type ReactModule = typeof import("react");
type ClientModule = typeof import("react-dom/client");

let vite: ViteDevServer;
let useCalendarEvents: HookModule["useCalendarEvents"];
let useCalendarReminder: HookModule["useCalendarReminder"];
let React: ReactModule;
let client: ClientModule;

before(async () => {
  vite = await createServer({
    configFile: false,
    appType: "custom",
    logLevel: "error",
    server: { middlewareMode: true, watch: null },
    optimizeDeps: { noDiscovery: true },
    // @ts-expect-error Vite's ESBuildOptions type omits `jsx`.
    esbuild: { jsx: "automatic" },
  });
  ({ useCalendarEvents, useCalendarReminder } = (await vite.ssrLoadModule(
    "/src/live/useCalendarEvents.ts",
  )) as HookModule);
  React = await import("react");
  client = await import("react-dom/client");
});

after(async () => {
  await vite?.close();
});

function event(id: string, startsAt: number): CalendarEventView {
  return {
    id,
    accountId: "local",
    calendarId: "local",
    title: id,
    detail: "",
    time: "12:00 - 12:30",
    startsAt,
    endsAt: startsAt + 1_800_000,
    allDay: false,
    timezone: "UTC",
    color: "#ffffff",
    location: null,
    meetingUrl: null,
    meetingProvider: null,
    status: "confirmed",
    live: false,
    isEditable: true,
    recurrence: { seriesId: null, recurrenceId: null, isException: false },
  };
}

test("useCalendarEvents subscribes before reading, filters today, and delegates refresh", async () => {
  const noon = new Date();
  noon.setHours(12, 0, 0, 0);
  const today = event("today", noon.getTime());
  const yesterdayDate = new Date(noon);
  yesterdayDate.setDate(yesterdayDate.getDate() - 1);
  const yesterday = event("yesterday", yesterdayDate.getTime());
  const snapshot: CalendarSnapshot = {
    accounts: [],
    events: [yesterday, today],
    nextEvent: today,
    storageErrors: [],
  };

  const calls: string[] = [];
  let emit: ((value: CalendarSnapshot) => void) | undefined;
  let unsubscribed = false;
  const service = {
    getState: async () => {
      calls.push("getState");
      return snapshot;
    },
    subscribe: (listener: (value: CalendarSnapshot) => void) => {
      calls.push("subscribe");
      emit = listener;
      return () => {
        unsubscribed = true;
      };
    },
    subscribeReminder: () => () => {},
    refresh: async () => {
      calls.push("refresh");
    },
    addEvent: async () => {},
    updateEvent: async () => {},
    deleteEvent: async () => {},
    setAccountVisible: async () => {},
    setCalendarVisible: async () => {},
    importLocalIcs: async () => {},
    removeLocalImport: async () => {},
    join: async () => {},
  } as CalendarService;

  const holder: { value: ReturnType<HookModule["useCalendarEvents"]> | null } = {
    value: null,
  };
  function Harness() {
    holder.value = useCalendarEvents(service);
    return React.createElement(
      "div",
      null,
      holder.value.events.map((item) => item.id).join(","),
    );
  }

  const container = dom.window.document.createElement("div");
  dom.window.document.body.appendChild(container);
  const root = client.createRoot(container);
  await React.act(async () => root.render(React.createElement(Harness)));

  assert.deepEqual(calls.slice(0, 2), ["subscribe", "getState"]);
  assert.ok(holder.value);
  assert.equal(holder.value!.snapshot, snapshot);
  assert.deepEqual(holder.value!.events.map((item) => item.id), ["today"]);
  assert.equal(holder.value!.nextEvent?.id, "today");

  await React.act(async () => {
    await holder.value!.refresh();
  });
  assert.equal(calls.includes("refresh"), true);

  await React.act(async () => {
    emit?.({ ...snapshot, nextEvent: null });
  });
  assert.equal(holder.value!.nextEvent, null);

  await React.act(async () => root.unmount());
  assert.equal(unsubscribed, true);
  container.remove();
});

test("useCalendarReminder never replays a reminder after the compact bar is disabled", async () => {
  let emit: ((value: CalendarReminder | null) => void) | undefined;
  let unsubscribed = false;
  const service = {
    subscribeReminder: (listener: (value: CalendarReminder | null) => void) => {
      emit = listener;
      return () => {
        unsubscribed = true;
      };
    },
  } as Pick<CalendarService, "subscribeReminder">;
  const reminder = (id: string): CalendarReminder => ({
    eventId: id,
    title: id,
    startsAt: Date.now(),
    activityId: "meeting",
  });
  const holder: { value: CalendarReminder | null } = { value: null };
  const props = { compactBar: true };

  function Harness() {
    holder.value = useCalendarReminder(props.compactBar, service);
    return React.createElement("div", null, holder.value?.eventId ?? "none");
  }

  const container = dom.window.document.createElement("div");
  dom.window.document.body.appendChild(container);
  const root = client.createRoot(container);
  await React.act(async () => root.render(React.createElement(Harness)));

  await React.act(async () => emit?.(reminder("first")));
  assert.equal(holder.value?.eventId, "first");

  props.compactBar = false;
  await React.act(async () => root.render(React.createElement(Harness)));
  assert.equal(holder.value, null);

  await React.act(async () => emit?.(reminder("while-off")));
  assert.equal(holder.value, null);

  props.compactBar = true;
  await React.act(async () => root.render(React.createElement(Harness)));
  assert.equal(holder.value, null);

  await React.act(async () => emit?.(reminder("second")));
  assert.equal((holder.value as CalendarReminder | null)?.eventId, "second");

  await React.act(async () => emit?.(null));
  assert.equal(holder.value, null);

  await React.act(async () => root.unmount());
  assert.equal(unsubscribed, true);
  container.remove();
});
