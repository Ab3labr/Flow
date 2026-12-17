import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import type { CalendarEventView } from "../../../services/types.ts";
import { formatEventDate } from "../../../services/calendarFormat.ts";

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

type EventsBoxModule = typeof import("../MiniEventsBox.tsx");
type ReactModule = typeof import("react");
type ClientModule = typeof import("react-dom/client");

let vite: ViteDevServer;
let MiniEventsBox: EventsBoxModule["MiniEventsBox"];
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
  ({ MiniEventsBox } = (await vite.ssrLoadModule(
    "/src/components/home/MiniEventsBox.tsx",
  )) as EventsBoxModule);
  React = await import("react");
  client = await import("react-dom/client");
});

after(async () => {
  await vite?.close();
});

function event(id: string, overrides: Partial<CalendarEventView> = {}): CalendarEventView {
  return {
    id,
    accountId: "local",
    calendarId: "local",
    title: id,
    detail: "9:00 AM",
    time: "9:00 - 9:30",
    startsAt: Date.now() + 60_000,
    endsAt: Date.now() + 3_600_000,
    allDay: false,
    timezone: "UTC",
    color: "#bf5af2",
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

async function mount(props: Record<string, unknown>) {
  const container = dom.window.document.createElement("div");
  dom.window.document.body.appendChild(container);
  const root = client.createRoot(container);
  await React.act(async () => {
    root.render(React.createElement(MiniEventsBox as React.ComponentType<any>, props));
  });
  return {
    container,
    unmount: async () => {
      await React.act(async () => root.unmount());
      container.remove();
    },
  };
}

async function click(target: Element): Promise<void> {
  await React.act(async () => {
    target.dispatchEvent(new dom.window.MouseEvent("click", { bubbles: true }));
  });
}

function button(container: HTMLElement, label: string): HTMLButtonElement | undefined {
  return [...container.querySelectorAll("button")].find((candidate) =>
    candidate.textContent?.includes(label),
  );
}

const baseProps = {
  events: [],
  onAdd: () => {},
  onJoin: () => {},
  onEdit: () => {},
};

test("empty day says Nothing planned and keeps Add working", async () => {
  let added = 0;
  const { container, unmount } = await mount({
    ...baseProps,
    onAdd: () => {
      added += 1;
    },
  });
  assert.ok((container.textContent ?? "").includes("Nothing planned"));
  await click(container.querySelector('button[aria-label="Add event"]')!);
  assert.equal(added, 1);
  await unmount();
});

test("shows the count, next event and a second event when space allows", async () => {
  const { container, unmount } = await mount({
    ...baseProps,
    events: [event("Design review"), event("Lunch")],
  });
  const text = container.textContent ?? "";
  assert.ok(text.includes("2 upcoming"));
  assert.ok(text.includes("Design review"));
  assert.ok(text.includes("Lunch"));
  await unmount();
});

test("a future next event shows its date in the heading", async () => {
  const tomorrow = new Date();
  tomorrow.setDate(tomorrow.getDate() + 1);
  tomorrow.setHours(9, 0, 0, 0);
  const soon = await mount({
    ...baseProps,
    events: [event("Tomorrow plan", { startsAt: tomorrow.getTime() })],
  });
  assert.ok((soon.container.textContent ?? "").includes("TOMORROW"));
  assert.ok((soon.container.textContent ?? "").includes("Tomorrow plan"));
  await soon.unmount();

  const later = new Date();
  later.setDate(later.getDate() + 10);
  later.setHours(9, 0, 0, 0);
  const far = await mount({
    ...baseProps,
    events: [event("Later plan", { startsAt: later.getTime() })],
  });
  assert.ok(
    (far.container.textContent ?? "").includes(formatEventDate(later.getTime())),
    "a far-future event shows its calendar date",
  );
  await far.unmount();
});

test("only an editable event opens the editor", async () => {
  const edits: string[] = [];
  const editable = await mount({
    ...baseProps,
    events: [event("Local plan")],
    onEdit: (item: CalendarEventView) => edits.push(item.id),
  });
  await click(editable.container.querySelector('[aria-label="Edit Local plan"]')!);
  assert.deepEqual(edits, ["Local plan"]);
  await editable.unmount();

  const imported = await mount({
    ...baseProps,
    events: [event("Imported plan", { isEditable: false })],
    onEdit: (item: CalendarEventView) => edits.push(item.id),
  });
  assert.equal(imported.container.querySelector('[aria-label="Edit Imported plan"]'), null);
  await click(imported.container.querySelector('[aria-label="Add event"]')!);
  assert.deepEqual(edits, ["Local plan"]);
  await imported.unmount();
});

test("Join appears only for an https meeting and calls the handler", async () => {
  let joined = 0;
  const { container, unmount } = await mount({
    ...baseProps,
    events: [
      event("Standup", {
        meetingUrl: "https://meet.google.com/abc",
        meetingProvider: "googleMeet",
      }),
    ],
    onJoin: () => {
      joined += 1;
    },
  });
  const join = button(container, "Join");
  assert.ok(join);
  await click(join);
  assert.equal(joined, 1);
  await unmount();

  const unsafe = await mount({
    ...baseProps,
    events: [event("Unsafe", { meetingUrl: "http://example.com" })],
  });
  assert.equal(button(unsafe.container, "Join"), undefined);
  await unsafe.unmount();
});

test("notice copy replaces the event count for saved and failed writes", async () => {
  const saved = await mount({
    ...baseProps,
    notice: { kind: "success", text: "Event saved" },
  });
  assert.ok((saved.container.textContent ?? "").includes("Event saved"));
  await saved.unmount();

  const failed = await mount({
    ...baseProps,
    notice: { kind: "error", text: "Couldn't save event." },
  });
  assert.ok((failed.container.textContent ?? "").includes("Couldn't save event."));
  await failed.unmount();
});

test("a calendar error never renders event details", async () => {
  const { container, unmount } = await mount({
    ...baseProps,
    events: [event("Should not appear")],
    error: "Calendar unavailable",
  });
  const text = container.textContent ?? "";
  assert.ok(text.includes("Calendar unavailable"));
  assert.ok(!text.includes("Should not appear"));
  await unmount();
});
