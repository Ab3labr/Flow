import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";

/**
 * Mount tests for the real-mode import control. jsdom provides the DOM; Vite's
 * SSR loader handles TSX and `import.meta.env`. The canonical service is
 * patched in place, mirroring the NotesView tests.
 */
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

type CalendarConnectModule = typeof import("./CalendarConnect");
type ServicesModule = typeof import("../services/index");
type ReactModule = typeof import("react");
type ClientModule = typeof import("react-dom/client");

let vite: ViteDevServer;
let CalendarConnectSheet: CalendarConnectModule["CalendarConnectSheet"];
let services: ServicesModule;
let React: ReactModule;
let client: ClientModule;
let originalImport: ServicesModule["calendarReadService"]["importLocalIcs"];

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
  ({ CalendarConnectSheet } = (await vite.ssrLoadModule(
    "/src/components/CalendarConnect.tsx",
  )) as CalendarConnectModule);
  services = (await vite.ssrLoadModule("/src/services/index.ts")) as ServicesModule;
  React = await import("react");
  client = await import("react-dom/client");
  originalImport = services.calendarReadService.importLocalIcs;
});

after(async () => {
  services.calendarReadService.importLocalIcs = originalImport;
  await vite?.close();
});

async function mount() {
  const container = dom.window.document.createElement("div");
  dom.window.document.body.appendChild(container);
  const root = client.createRoot(container);
  await React.act(async () => {
    root.render(
      React.createElement(CalendarConnectSheet, {
        open: true,
        accountCount: 0,
        onClose: () => undefined,
        onConnected: () => undefined,
        realMode: true,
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

function importButton(container: HTMLElement): HTMLButtonElement {
  const button = [...container.querySelectorAll("button")].find((item) =>
    item.textContent?.includes("Import .ics file"),
  );
  assert.ok(button, "import button");
  return button;
}

test("real mode offers import without a url field or provider copy", async () => {
  const view = await mount();
  try {
    const text = view.container.textContent ?? "";
    assert.ok(text.includes("Local calendar"));
    assert.ok(text.includes("Import .ics file"));
    assert.equal(text.includes("URL"), false);
    assert.equal(text.includes("Paste"), false);
    assert.equal(text.includes("Continue with Google"), false);
    assert.equal(text.includes("Connect with"), false);
    assert.equal(view.container.querySelector("input") !== null, false);
  } finally {
    await view.unmount();
  }
});

test("import button calls calendarReadService.importLocalIcs", async () => {
  let calls = 0;
  services.calendarReadService.importLocalIcs = async () => {
    calls += 1;
  };
  const view = await mount();
  try {
    await click(importButton(view.container));
    await flush();
    assert.equal(calls, 1);
  } finally {
    await view.unmount();
    services.calendarReadService.importLocalIcs = originalImport;
  }
});

test("import failure is visible and does not show a file path", async () => {
  services.calendarReadService.importLocalIcs = async () => {
    throw new Error("C:\\Users\\test\\private.ics failed");
  };
  const view = await mount();
  try {
    await click(importButton(view.container));
    await flush();
    const text = view.container.textContent ?? "";
    assert.ok(
      text.includes("That .ics file could not be imported. Check the file and try again."),
    );
    assert.equal(text.includes("C:\\Users"), false);
    assert.equal(text.includes("private.ics"), false);
  } finally {
    await view.unmount();
    services.calendarReadService.importLocalIcs = originalImport;
  }
});
