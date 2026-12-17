import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import type { HomeMiniBoxId } from "../../../services/types.ts";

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

type ContainerModule = typeof import("../MiniBoxContainer.tsx");
type ReactModule = typeof import("react");
type ClientModule = typeof import("react-dom/client");

let vite: ViteDevServer;
let MiniBoxContainer: ContainerModule["MiniBoxContainer"];
let MINI_BOX_OPTIONS: ContainerModule["MINI_BOX_OPTIONS"];
let MiniCalendarBox: typeof import("../MiniCalendarBox.tsx").MiniCalendarBox;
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
  ({ MiniBoxContainer, MINI_BOX_OPTIONS } = (await vite.ssrLoadModule(
    "/src/components/home/MiniBoxContainer.tsx",
  )) as ContainerModule);
  ({ MiniCalendarBox } = (await vite.ssrLoadModule(
    "/src/components/home/MiniCalendarBox.tsx",
  )) as typeof import("../MiniCalendarBox.tsx"));
  React = await import("react");
  client = await import("react-dom/client");
});

after(async () => {
  await vite?.close();
});

const baseProps = {
  events: [],
  calendarLoading: false,
  calendarError: null,
  eventNotice: null,
  power: null,
  weather: {
    enabled: false,
    location: null,
    snapshot: null,
    loading: false,
    error: null,
  },
  onAddEvent: () => {},
  onJoinEvent: () => {},
  onEditEvent: () => {},
  onRefreshWeather: () => {},
  onSetupWeather: () => {},
  onWeatherAttribution: () => {},
};

async function mount(active: HomeMiniBoxId, onSelect: (id: HomeMiniBoxId) => void) {
  const container = dom.window.document.createElement("div");
  dom.window.document.body.appendChild(container);
  const root = client.createRoot(container);
  await React.act(async () => {
    root.render(
      React.createElement(MiniBoxContainer as React.ComponentType<any>, {
        ...baseProps,
        active,
        onSelect,
      }),
    );
  });
  return {
    container,
    unmount: async () => {
      await React.act(async () => root.unmount());
      container.remove();
    },
  };
}

function tabs(container: HTMLElement): HTMLElement[] {
  return [...container.querySelectorAll('[role="tab"]')] as HTMLElement[];
}

test("the single segmented row labels only the active destination in full", async () => {
  const { container, unmount } = await mount("calendar", () => {});
  const all = tabs(container);
  assert.deepEqual(
    all.map((tab) => tab.getAttribute("aria-label")),
    ["Calendar", "Events", "Weather", "Battery"],
  );
  assert.deepEqual(
    all.map((tab) => tab.getAttribute("title")),
    ["Calendar", "Events", "Weather", "Battery"],
  );

  const active = all.find((tab) => tab.getAttribute("aria-selected") === "true")!;
  assert.equal(active.textContent, "Calendar");
  assert.equal(active.querySelector("span")?.className.includes("whitespace-nowrap"), true);
  assert.equal(active.className.includes("truncate"), false);
  assert.deepEqual(
    all.filter((tab) => tab !== active).map((tab) => tab.textContent),
    ["", "", ""],
    "inactive destinations are icon-only",
  );
  assert.equal(container.querySelectorAll('[role="tablist"]').length, 1);
  await unmount();
});

test("all four active destinations keep complete untruncated labels", async () => {
  for (const option of MINI_BOX_OPTIONS) {
    const { container, unmount } = await mount(option.id, () => {});
    const all = tabs(container);
    const active = all.find((tab) => tab.getAttribute("aria-selected") === "true")!;
    const label = active.querySelector("span");
    assert.equal(active.getAttribute("aria-label"), option.label);
    assert.equal(active.getAttribute("title"), option.label);
    assert.equal(label?.textContent, option.label);
    assert.equal(label?.className.includes("whitespace-nowrap"), true);
    assert.equal(label?.className.includes("truncate"), false);
    assert.deepEqual(
      all.filter((tab) => tab !== active).map((tab) => tab.textContent),
      ["", "", ""],
    );
    await unmount();
  }
});

test("the active destination gets the leftover header width without truncation", async () => {
  const { container, unmount } = await mount("calendar", () => {});
  const list = container.querySelector('[role="tablist"]') as HTMLElement;
  const active = container.querySelector('[role="tab"][aria-selected="true"]') as HTMLElement;
  assert.equal(list.className.includes("gap-[2px]"), true);
  assert.equal(active.className.includes("px-1"), true);
  assert.equal(active.className.includes("flex-1"), true);
  assert.equal(active.querySelector("span")?.className.includes("whitespace-nowrap"), true);
  assert.equal(active.querySelector("span")?.className.includes("truncate"), false);

  // Header budget: shell 176 - shell padding 20 - switcher padding 4 - 3 icon tabs - 3 gaps.
  const inactiveWidth = 24;
  const gaps = 2 * 3;
  const activeWidth = 176 - 20 - 4 - inactiveWidth * 3 - gaps;
  assert.ok(activeWidth >= 68, `active tab gets ${activeWidth}px`);
  await unmount();
});

test("header targets are 30 px tall with compact icon tabs and consistent hit areas", async () => {
  const { container, unmount } = await mount("calendar", () => {});
  const all = tabs(container);
  const list = container.querySelector('[role="tablist"]') as HTMLElement;
  assert.equal(list.className.includes("h-[30px]"), true);
  assert.equal(list.className.includes("p-[2px]"), true);
  for (const tab of all) {
    assert.equal(tab.className.includes("h-full"), true);
    if (tab.getAttribute("aria-selected") === "true") {
      assert.equal(tab.className.includes("flex-1"), true);
    } else {
      assert.equal(tab.className.includes("w-[24px]"), true);
    }
  }
  await unmount();
});

test("all four destinations share one outer geometry", async () => {
  let reference: { className: string; width: string } | null = null;
  for (const option of MINI_BOX_OPTIONS) {
    const { container, unmount } = await mount(option.id, () => {});
    const shell = container.querySelector('[data-mini-box="shell"]') as HTMLElement;
    assert.ok(shell, `${option.id} shell`);
    assert.equal(shell.style.width, "176px");
    assert.equal(shell.className.includes("h-full"), true);
    assert.equal(shell.className.includes("rounded-[16px]"), true);
    assert.equal(shell.className.includes("border-white/[0.08]"), true);
    const current = { className: shell.className, width: shell.style.width };
    if (reference === null) reference = current;
    else assert.deepEqual(current, reference, `${option.id} must not change the card box`);
    await unmount();
  }
});

test("roving focus, arrow keys and Home/End keep the tab contract", async () => {
  const selected: HomeMiniBoxId[] = [];
  const { container, unmount } = await mount("calendar", (id) => selected.push(id));
  const all = tabs(container);

  assert.deepEqual(
    all.map((tab) => tab.tabIndex),
    [0, -1, -1, -1],
  );

  all[0].dispatchEvent(
    new dom.window.KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }),
  );
  all[0].dispatchEvent(
    new dom.window.KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }),
  );
  all[0].dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "End", bubbles: true }));
  all[0].dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Home", bubbles: true }));
  assert.deepEqual(selected, ["events", "battery", "battery", "calendar"]);
  await unmount();
});

async function renderCalendar(now: Date) {
  const container = dom.window.document.createElement("div");
  dom.window.document.body.appendChild(container);
  const root = client.createRoot(container);
  await React.act(async () => {
    root.render(React.createElement(MiniCalendarBox, { now }));
  });
  return {
    container,
    unmount: async () => {
      await React.act(async () => root.unmount());
      container.remove();
    },
  };
}

test("calendar has one heading, one weekday row and a fixed six-row grid", async () => {
  const cases = [
    { now: new Date(2025, 2, 1), month: "MARCH", days: 31 }, // six weeks
    { now: new Date(2025, 1, 1), month: "FEBRUARY", days: 28 }, // five weeks
  ] as const;

  for (const { now, month, days } of cases) {
    const { container, unmount } = await renderCalendar(now);

    const headings = container.querySelectorAll("time");
    assert.equal(headings.length, 1, "no duplicated month header");
    assert.equal(headings[0].textContent, month);
    assert.equal(headings[0].className.includes("text-[#ff453a]"), true);
    assert.equal(headings[0].className.includes("font-bold"), true);

    const grids = container.querySelectorAll("div.grid-cols-7");
    assert.equal(grids.length, 2, "weekday row + date grid");
    assert.deepEqual(
      [...grids[0].querySelectorAll("span")].map((span) => span.textContent),
      ["S", "M", "T", "W", "T", "F", "S"],
    );

    const dateGrid = grids[1] as HTMLElement;
    assert.equal(dateGrid.children.length, 42, "six rows are always reserved");
    assert.equal(dateGrid.className.includes("grid-rows-6"), true);
    assert.equal(dateGrid.className.includes("flex-1"), true);
    assert.equal(dateGrid.className.includes("content-between"), false);
    assert.equal(dateGrid.querySelectorAll("[aria-label]").length, days);

    const selected = dateGrid.querySelector('[aria-current="date"]') as HTMLElement;
    assert.equal(selected.textContent, "1");
    assert.equal(selected.className.includes("bg-[#ff453a]"), true);
    assert.equal(selected.className.includes("rounded-full"), true);

    assert.equal(container.querySelector(".overflow-y-auto"), null);
    await unmount();
  }
});
