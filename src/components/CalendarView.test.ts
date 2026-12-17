import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import { formatEventDate } from "../services/calendarFormat.ts";
import { DEFAULT_NOTCH_SETTINGS } from "../services/types.ts";
import type {
  CalendarEventView,
  CalendarSnapshot,
  LocalEventDraft,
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
globals.localStorage = dom.window.localStorage;
globals.getComputedStyle = dom.window.getComputedStyle.bind(dom.window);
globals.requestAnimationFrame = (callback: FrameRequestCallback) =>
  setTimeout(() => callback(Date.now()), 0) as unknown as number;
globals.cancelAnimationFrame = (handle: number) => clearTimeout(handle);
globals.IS_REACT_ACT_ENVIRONMENT = true;
dom.window.scrollTo = () => undefined;
dom.window.matchMedia =
  dom.window.matchMedia ||
  ((query: string) =>
    ({
      matches: false,
      media: query,
      onchange: null,
      addListener: () => undefined,
      removeListener: () => undefined,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
      dispatchEvent: () => false,
    }) as unknown as MediaQueryList);

type CalendarViewModule = typeof import("./CalendarView.tsx");
type SettingsViewModule = typeof import("./SettingsView.tsx");
type ReactModule = typeof import("react");
type ClientModule = typeof import("react-dom/client");

let vite: ViteDevServer;
let CalendarView: CalendarViewModule["CalendarView"];
let SettingsView: SettingsViewModule["SettingsView"];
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
  ({ CalendarView } = (await vite.ssrLoadModule(
    "/src/components/CalendarView.tsx",
  )) as CalendarViewModule);
  ({ SettingsView } = (await vite.ssrLoadModule(
    "/src/components/SettingsView.tsx",
  )) as SettingsViewModule);
  React = await import("react");
  client = await import("react-dom/client");
});

after(async () => {
  await vite?.close();
});

function event(id: string, overrides: Partial<CalendarEventView> = {}): CalendarEventView {
  return {
    id,
    accountId: "google-work",
    calendarId: "google-work-primary",
    title: id,
    detail: "Description",
    time: "09:00 - 10:00",
    startsAt: Date.now() + 60_000,
    endsAt: Date.now() + 3_600_000,
    allDay: false,
    timezone: "UTC",
    color: "#a970ff",
    location: null,
    meetingUrl: null,
    meetingProvider: null,
    status: "confirmed",
    live: false,
    isEditable: true,
    recurrence: { seriesId: null, recurrenceId: null, isException: false },
    ...overrides,
  };
}

function snapshot(overrides: Partial<CalendarSnapshot> = {}): CalendarSnapshot {
  return {
    accounts: [
      {
        id: "google-work",
        status: "synced",
        lastSyncedAt: null,
        error: null,
        calendars: [
          {
            id: "google-work-primary",
            name: "Google Calendar",
            color: "#a970ff",
            visible: true,
          },
        ],
      },
    ],
    events: [],
    nextEvent: null,
    storageErrors: [],
    ...overrides,
  };
}

type Mounted = {
  container: HTMLDivElement;
  unmount: () => Promise<void>;
};

async function mount(
  Component: React.ComponentType<any>,
  props: Record<string, unknown>,
): Promise<Mounted> {
  const container = dom.window.document.createElement("div");
  dom.window.document.body.appendChild(container);
  const root = client.createRoot(container);
  await React.act(async () => {
    root.render(React.createElement(Component, props));
  });
  return {
    container,
    unmount: async () => {
      await React.act(async () => root.unmount());
      container.remove();
    },
  };
}

function buttons(container: HTMLElement, label: string): HTMLButtonElement[] {
  return [...container.querySelectorAll("button")].filter((button) =>
    button.textContent?.includes(label),
  );
}

async function click(target: Element): Promise<void> {
  await React.act(async () => {
    target.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true }));
  });
}

async function flush(): Promise<void> {
  await React.act(async () => {
    await new Promise<void>((resolve) => setTimeout(resolve, 0));
  });
}

async function setValue(target: HTMLInputElement, value: string): Promise<void> {
  const setter = Object.getOwnPropertyDescriptor(
    dom.window.HTMLInputElement.prototype,
    "value",
  )?.set;
  await React.act(async () => {
    setter?.call(target, value);
    target.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
    target.dispatchEvent(new dom.window.Event("change", { bubbles: true }));
  });
}

function baseProps(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    snapshot: snapshot(),
    events: [],
    onAdd: () => {},
    onEdit: () => {},
    onSave: () => {},
    onDelete: () => {},
    onToggleCalendar: () => {},
    onRefresh: () => {},
    onJoin: () => {},
    onCloseSheet: () => {},
    realMode: false,
    ...overrides,
  };
}

test("renders no-accounts state and keeps Connect calendar copy", async () => {
  const view = await mount(CalendarView, baseProps({ snapshot: snapshot({ accounts: [] }) }));
  try {
    assert.ok(view.container.textContent?.includes("Connect your calendar"));
    assert.equal(buttons(view.container, "Connect calendar").length, 1);
  } finally {
    await view.unmount();
  }
});

test("renders empty day with today's real date label", async () => {
  const view = await mount(CalendarView, baseProps());
  try {
    assert.ok(view.container.textContent?.includes("No events today"));
    assert.ok(view.container.textContent?.includes(formatEventDate(Date.now())));
    assert.equal(view.container.textContent?.includes("WED, 4 NOV"), false);
  } finally {
    await view.unmount();
  }
});

test("renders one compact row per storage error without sensitive copy", async () => {
  const value = snapshot({
    storageErrors: [
      {
        code: "local-corrupt",
        message: "secret /private/path",
        fileName: "local.json",
        quarantineFileName: "local.corrupt.json",
      },
      {
        code: "cache-corrupt",
        message: "another secret",
        fileName: "cache.json",
        quarantineFileName: null,
      },
    ],
  });
  const view = await mount(CalendarView, baseProps({ snapshot: value }));
  try {
    const text = view.container.textContent ?? "";
    assert.ok(text.includes("Calendar error: local-corrupt (local.json)"));
    assert.ok(text.includes("Calendar error: cache-corrupt (cache.json)"));
    assert.equal(text.includes("secret"), false);
  } finally {
    await view.unmount();
  }
});

test("keeps both storage errors and the empty-day card inside the available height", async () => {
  const value = snapshot({
    storageErrors: [
      {
        code: "local-corrupt",
        message: "secret /private/path",
        fileName: "local.json",
        quarantineFileName: "local.corrupt.json",
      },
      {
        code: "cache-corrupt",
        message: "another secret",
        fileName: "cache.json",
        quarantineFileName: null,
      },
    ],
  });
  const view = await mount(CalendarView, baseProps({ snapshot: value }));
  try {
    const text = view.container.textContent ?? "";
    assert.ok(text.includes("Calendar error: local-corrupt (local.json)"));
    assert.ok(text.includes("Calendar error: cache-corrupt (cache.json)"));
    assert.ok(text.includes("No events today"));
    const body = view.container.querySelector<HTMLElement>("[data-calendar-body]");
    assert.ok(body);
    const empty = body!.firstElementChild as HTMLElement;
    assert.equal(empty.classList.contains("flex-1"), true);
    assert.equal(empty.classList.contains("h-[126px]"), false);
  } finally {
    await view.unmount();
  }
});

test("renders all-day and live events with Rust-derived labels in snapshot order", async () => {
  const value = [
    event("all-day", { title: "All-day event", allDay: true, time: "All day", detail: "Holiday" }),
    event("live", { title: "Live event", live: true, detail: "In progress" }),
  ];
  const view = await mount(CalendarView, baseProps({ events: value }));
  try {
    const text = view.container.textContent ?? "";
    assert.ok(text.includes("All day"));
    assert.ok(text.includes("Live event"));
    assert.ok(text.includes("Live · In progress"));
    assert.ok(text.indexOf("All-day event") < text.indexOf("Live event"));
  } finally {
    await view.unmount();
  }
});

test("shows Join only for HTTPS meeting URLs and calls the injected handler", async () => {
  const joined: string[] = [];
  const withJoin = event("meeting", {
    meetingUrl: "https://meet.google.com/abc",
    meetingProvider: "googleMeet",
  });
  const withoutJoin = event("unsafe", { meetingUrl: "http://example.com" });
  const view = await mount(
    CalendarView,
    baseProps({
      events: [withJoin, withoutJoin],
      onJoin: (value: CalendarEventView) => joined.push(value.id),
    }),
  );
  try {
    const joinButtons = buttons(view.container, "Join");
    assert.equal(joinButtons.length, 1);
    await click(joinButtons[0]);
    assert.deepEqual(joined, ["meeting"]);
  } finally {
    await view.unmount();
  }
});

test("Add opens the editor and saves a LocalEventDraft", async () => {
  const saved: { id: string | null; draft: LocalEventDraft }[] = [];
  const view = await mount(
    CalendarView,
    baseProps({
      onSave: (id: string | null, draft: LocalEventDraft) => saved.push({ id, draft }),
    }),
  );
  try {
    await click(buttons(view.container, "Add")[0]);
    const title = view.container.querySelector<HTMLInputElement>('input[aria-label="Title"]');
    assert.ok(title);
    await setValue(title!, "Standup");
    const inputs = view.container.querySelectorAll<HTMLInputElement>("input");
    const starts = [...inputs].find((input) => input.getAttribute("aria-label") === "Start");
    const ends = [...inputs].find((input) => input.getAttribute("aria-label") === "End");
    assert.ok(starts && ends);
    await setValue(starts!, "2026-12-01T09:00");
    await setValue(ends!, "2026-12-01T10:00");
    await click(buttons(view.container, "Save")[0]);
    assert.equal(saved.length, 1);
    assert.equal(saved[0].id, null);
    assert.equal(saved[0].draft.title, "Standup");
    assert.equal(saved[0].draft.startMs, Date.parse("2026-12-01T09:00:00"));
  } finally {
    await view.unmount();
  }
});

test("save shows a pending state until persistence resolves", async () => {
  let resolveSave!: () => void;
  let saves = 0;
  const pending = new Promise<void>((resolve) => {
    resolveSave = resolve;
  });
  const view = await mount(
    CalendarView,
    baseProps({
      onSave: () => {
        saves += 1;
        return pending;
      },
    }),
  );
  try {
    await click(buttons(view.container, "Add")[0]);
    await setValue(
      view.container.querySelector<HTMLInputElement>('input[aria-label="Title"]')!,
      "Standup",
    );
    await click(buttons(view.container, "Save")[0]);
    // The editor must not claim success while the write is still in flight.
    const saving = buttons(view.container, "Saving…");
    assert.equal(saving.length, 1);
    assert.equal(saving[0].disabled, true);
    assert.equal(saves, 1);
    assert.ok(view.container.querySelector('input[aria-label="Title"]'));

    resolveSave();
    await flush();
  } finally {
    await view.unmount();
  }
});

test("a rejected save keeps the editor open with safe copy and no false success", async () => {
  const view = await mount(
    CalendarView,
    baseProps({
      onSave: () => Promise.reject(new Error("C:\\Users\\owner\\calendar.json")),
    }),
  );
  try {
    await click(buttons(view.container, "Add")[0]);
    await setValue(
      view.container.querySelector<HTMLInputElement>('input[aria-label="Title"]')!,
      "Standup",
    );
    await click(buttons(view.container, "Save")[0]);
    await flush();
    const text = view.container.textContent ?? "";
    assert.ok(text.includes("Couldn't save event. Try again."));
    assert.ok(!text.includes("calendar.json"));
    assert.ok(view.container.querySelector('input[aria-label="Title"]'));
  } finally {
    await view.unmount();
  }
});

test("a rejected delete keeps the editor open with safe copy", async () => {
  const value = event("existing", { title: "Existing" });
  const view = await mount(
    CalendarView,
    baseProps({
      events: [value],
      onDelete: () => Promise.reject(new Error("disk offline")),
    }),
  );
  try {
    await click(view.container.querySelector('[aria-label="Edit Existing"]')!);
    await click(buttons(view.container, "Delete")[0]);
    await flush();
    const text = view.container.textContent ?? "";
    assert.ok(text.includes("Couldn't delete event. Try again."));
    assert.ok(view.container.querySelector('input[aria-label="Title"]'));
  } finally {
    await view.unmount();
  }
});

test("event row opens the editor and saves with the event id", async () => {
  const saved: { id: string | null; draft: LocalEventDraft }[] = [];
  const value = event("existing", { title: "Existing" });
  const view = await mount(
    CalendarView,
    baseProps({
      events: [value],
      onSave: (id: string | null, draft: LocalEventDraft) => saved.push({ id, draft }),
    }),
  );
  try {
    await click(view.container.querySelector('[aria-label="Edit Existing"]')!);
    const title = view.container.querySelector<HTMLInputElement>('input[aria-label="Title"]');
    assert.ok(title);
    await setValue(title!, "Renamed");
    await click(buttons(view.container, "Save")[0]);
    assert.equal(saved.length, 1);
    assert.equal(saved[0].id, "existing");
    assert.equal(saved[0].draft.title, "Renamed");
  } finally {
    await view.unmount();
  }
});

test("event editor deletes only through the injected handler", async () => {
  const deleted: string[] = [];
  const value = event("existing", { title: "Existing" });
  const view = await mount(
    CalendarView,
    baseProps({
      events: [value],
      onDelete: (item: CalendarEventView) => deleted.push(item.id),
    }),
  );
  try {
    await click(view.container.querySelector('[aria-label="Edit Existing"]')!);
    await click(buttons(view.container, "Delete")[0]);
    assert.deepEqual(deleted, ["existing"]);
  } finally {
    await view.unmount();
  }
});

test("real mode hides provider sign-in rows in the connect sheet", async () => {
  const view = await mount(
    CalendarView,
    baseProps({ snapshot: snapshot({ accounts: [] }), realMode: true }),
  );
  try {
    await click(buttons(view.container, "Connect calendar")[0]);
    const text = view.container.textContent ?? "";
    assert.equal(text.includes("Continue with Google"), false);
    assert.ok(text.includes("Local calendar"));
  } finally {
    await view.unmount();
  }
});

test("Settings calendar row toggles call setCalendarVisible", async () => {
  const toggles: [string, string, boolean][] = [];
  const view = await mount(SettingsView, {
    settings: DEFAULT_NOTCH_SETTINGS,
    snapshot: snapshot(),
    hotkeyFailures: { notes: null, next: null, prev: null },
    onChange: () => {},
    onConnect: () => {},
    onToggleAccount: () => {},
    onDisconnect: () => {},
    onReconnect: () => {},
    onToggleCalendar: (accountId: string, calendarId: string, visible: boolean) =>
      toggles.push([accountId, calendarId, visible]),
    onRefresh: () => {},
    realMode: true,
  });
  try {
    await click(view.container.querySelector('[aria-label="Hide calendar"]')!);
    assert.deepEqual(toggles, [["google-work", "google-work-primary", false]]);
    assert.equal(view.container.textContent?.includes("Disconnect"), false);
  } finally {
    await view.unmount();
  }
});

test("imported event does not open the editor", async () => {
  const edits: string[] = [];
  const imported = event("imported", {
    title: "Imported event",
    isEditable: false,
  });
  const view = await mount(
    CalendarView,
    baseProps({
      events: [imported],
      onEdit: (value: CalendarEventView) => edits.push(value.id),
    }),
  );
  try {
    assert.equal(view.container.querySelector('[aria-label="Edit Imported event"]'), null);
    const row = view.container.querySelector<HTMLElement>(
      "[data-calendar-body] .notch-scroll > div",
    );
    assert.ok(row);
    assert.ok(row!.textContent?.includes("Imported event"));
    await click(row!);
    assert.deepEqual(edits, []);
    assert.equal(view.container.querySelector('input[aria-label="Title"]'), null);
    assert.equal(view.container.textContent?.includes("Edit event"), false);
  } finally {
    await view.unmount();
  }
});

function localImportedSnapshot(): CalendarSnapshot {
  return snapshot({
    accounts: [
      {
        id: "local",
        status: "synced",
        lastSyncedAt: null,
        error: null,
        calendars: [
          { id: "local", name: "Local calendar", color: "#a970ff", visible: true },
          {
            id: "ics-import-7",
            name: "Imported calendar 7",
            color: "#a970ff",
            visible: true,
          },
        ],
      },
    ],
  });
}

function settingsProps(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    settings: DEFAULT_NOTCH_SETTINGS,
    snapshot: localImportedSnapshot(),
    hotkeyFailures: { notes: null, next: null, prev: null },
    onChange: () => {},
    onConnect: () => {},
    onToggleAccount: () => {},
    onDisconnect: () => {},
    onReconnect: () => {},
    onToggleCalendar: () => {},
    onRefresh: () => {},
    realMode: true,
    ...overrides,
  };
}

test("real settings shows Remove only for imported calendars", async () => {
  const removed: string[] = [];
  const view = await mount(
    SettingsView,
    settingsProps({
      onRemoveImport: (calendarId: string) => {
        removed.push(calendarId);
      },
    }),
  );
  try {
    const removeButtons = buttons(view.container, "Remove");
    assert.equal(removeButtons.length, 1);
    assert.ok(view.container.textContent?.includes("Local calendar"));
    await click(removeButtons[0]);
    await flush();
    assert.deepEqual(removed, ["ics-import-7"]);
  } finally {
    await view.unmount();
  }
});

test("removal failure shows a generic error without sensitive details", async () => {
  const view = await mount(
    SettingsView,
    settingsProps({
      onRemoveImport: async () => {
        throw new Error("C:\\Users\\test\\private.ics failed");
      },
    }),
  );
  try {
    await click(buttons(view.container, "Remove")[0]);
    await flush();
    const text = view.container.textContent ?? "";
    assert.ok(text.includes("That imported calendar could not be removed. Try again."));
    assert.equal(text.includes("C:\\Users"), false);
    assert.equal(text.includes("private.ics"), false);
  } finally {
    await view.unmount();
  }
});

test("Calendar picker forwards native picker lifecycle protection", async () => {
  const services = (await vite.ssrLoadModule("/src/services/index.ts")) as typeof import("../services");
  const originalImport = services.calendarReadService.importLocalIcs;
  services.calendarReadService.importLocalIcs = async () => undefined;
  let pickerStarts = 0;
  const view = await mount(CalendarView, {
    snapshot: null,
    events: [],
    onAdd: () => {},
    onConnect: () => {},
    onEdit: () => {},
    onSave: () => {},
    onDelete: () => {},
    onToggleCalendar: () => {},
    onRefresh: () => {},
    onJoin: () => {},
    onImportStart: () => {
      pickerStarts += 1;
    },
    realMode: true,
  });
  try {
    await click(buttons(view.container, "Connect calendar")[0]);
    await click(buttons(view.container, "Import .ics file")[0]);
    await flush();
    assert.equal(pickerStarts, 1);
  } finally {
    services.calendarReadService.importLocalIcs = originalImport;
    await view.unmount();
  }
});

test("all-day inclusive end uses local calendar-day subtraction across DST", async () => {
  const { CalendarEventEditor } = (await vite.ssrLoadModule(
    "/src/components/CalendarEventEditor.tsx",
  )) as typeof import("./CalendarEventEditor");
  const previousTz = process.env.TZ;
  process.env.TZ = "America/New_York";
  try {
    // America/New_York spring-forward: March 7 + one calendar day is March 8;
    // absolute 24-hour subtraction incorrectly lands on March 7.
    const startsAt = new Date(2026, 2, 7, 0, 0, 0, 0).getTime();
    const endsAt = new Date(2026, 2, 9, 0, 0, 0, 0).getTime();
    const imported = event("dst", {
      title: "Spring all-day",
      allDay: true,
      startsAt,
      endsAt,
      isEditable: true,
    });
    let saved: { id: string | null; draft: LocalEventDraft } | null = null;
    const view = await mount(CalendarEventEditor, {
      open: true,
      event: imported,
      onClose: () => {},
      onSave: (id: string | null, draft: LocalEventDraft) => {
        saved = { id, draft };
      },
      onDelete: () => {},
    });
    try {
      const startInput = view.container.querySelector<HTMLInputElement>('input[aria-label="Start"]');
      const endInput = view.container.querySelector<HTMLInputElement>('input[aria-label="End"]');
      assert.ok(startInput);
      assert.ok(endInput);
      assert.equal(startInput.value, "2026-03-07");
      assert.equal(endInput.value, "2026-03-08");
      await click(buttons(view.container, "Save")[0]);
      const savedValue = saved as { id: string | null; draft: LocalEventDraft } | null;
      assert.ok(savedValue);
      assert.equal(savedValue.draft.endMs, Date.UTC(2026, 2, 9, 0, 0, 0, 0));
      assert.equal(savedValue.draft.startMs, Date.UTC(2026, 2, 7, 0, 0, 0, 0));
    } finally {
      await view.unmount();
    }
  } finally {
    if (previousTz === undefined) delete process.env.TZ;
    else process.env.TZ = previousTz;
  }
});
