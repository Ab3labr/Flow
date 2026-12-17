import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import type { WeatherLocation, WeatherSnapshot } from "../../../services/types.ts";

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

type WeatherBoxModule = typeof import("../MiniWeatherBox.tsx");
type ReactModule = typeof import("react");
type ClientModule = typeof import("react-dom/client");

let vite: ViteDevServer;
let MiniWeatherBox: WeatherBoxModule["MiniWeatherBox"];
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
  ({ MiniWeatherBox } = (await vite.ssrLoadModule(
    "/src/components/home/MiniWeatherBox.tsx",
  )) as WeatherBoxModule);
  React = await import("react");
  client = await import("react-dom/client");
});

after(async () => {
  await vite?.close();
});

const location: WeatherLocation = {
  name: "Berlin",
  latitude: 52.52,
  longitude: 13.41,
  timezone: "Europe/Berlin",
  country: "Germany",
  admin1: "Land Berlin",
};

const snapshot: WeatherSnapshot = {
  locationName: "Berlin",
  temperature: 4.4,
  apparentTemperature: 2.1,
  weatherCode: 61,
  summary: "Light rain",
  isDay: true,
  hourly: [
    { time: "2026-12-10T15:00", temperature: 4.1, weatherCode: 3, summary: "Overcast", isDay: true, precipitationProbability: 20 },
    { time: "2026-12-10T16:00", temperature: 3.9, weatherCode: 61, summary: "Light rain", isDay: true, precipitationProbability: 55 },
  ],
  fetchedAtMs: 1,
  attribution: "Weather data by Open-Meteo",
};

async function mount(props: Record<string, unknown>) {
  const container = dom.window.document.createElement("div");
  dom.window.document.body.appendChild(container);
  const root = client.createRoot(container);
  await React.act(async () => {
    root.render(React.createElement(MiniWeatherBox as React.ComponentType<any>, props));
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
  enabled: true,
  location,
  snapshot,
  loading: false,
  error: null,
  onRefresh: () => {},
  onSetup: () => {},
  onOpenAttribution: () => {},
};

test("renders location, temperature, summary, hours and attribution", async () => {
  let attribution = 0;
  const { container, unmount } = await mount({
    ...baseProps,
    onOpenAttribution: () => {
      attribution += 1;
    },
  });
  const text = container.textContent ?? "";
  assert.ok(text.includes("Berlin"));
  assert.ok(text.includes("4°"));
  assert.ok(text.includes("Light rain"));
  assert.ok(text.includes("15:00"));
  assert.ok(text.includes("16:00"));
  assert.ok(text.includes("Weather data by Open-Meteo"));
  const link = button(container, "Weather data by Open-Meteo");
  assert.ok(link);
  await click(link);
  assert.equal(attribution, 1);
  await unmount();
});

test("shows an em dash when the provider returned no temperature", async () => {
  const { container, unmount } = await mount({
    ...baseProps,
    snapshot: { ...snapshot, temperature: null, summary: "Weather" },
  });
  assert.ok((container.textContent ?? "").includes("--°"));
  await unmount();
});

test("off and unconfigured cards point at Settings", async () => {
  let setup = 0;
  const off = await mount({ ...baseProps, enabled: false, location: null, snapshot: null });
  assert.ok((off.container.textContent ?? "").includes("Weather is off"));
  const offButton = button(off.container, "Set up Weather in Settings");
  assert.ok(offButton);
  await click(offButton);
  await off.unmount();

  const unconfigured = await mount({
    ...baseProps,
    location: null,
    snapshot: null,
    onSetup: () => {
      setup += 1;
    },
  });
  assert.ok((unconfigured.container.textContent ?? "").includes("No city chosen"));
  const setupButton = button(unconfigured.container, "Set up Weather in Settings");
  assert.ok(setupButton);
  await click(setupButton);
  assert.equal(setup, 1);
  await unconfigured.unmount();
});

test("a failed load shows safe copy and a retry action", async () => {
  let refreshed = 0;
  const { container, unmount } = await mount({
    ...baseProps,
    snapshot: null,
    error: "Weather unavailable",
    onRefresh: () => {
      refreshed += 1;
    },
  });
  assert.ok((container.textContent ?? "").includes("Weather unavailable"));
  const retry = button(container, "Retry");
  assert.ok(retry);
  await click(retry);
  assert.equal(refreshed, 1);
  await unmount();
});

test("loading without a snapshot never shows fake numbers", async () => {
  const { container, unmount } = await mount({
    ...baseProps,
    snapshot: null,
    loading: true,
  });
  const text = container.textContent ?? "";
  assert.ok(text.includes("Loading…"));
  assert.ok(!text.includes("4°"));
  await unmount();
});

test("renders a recognizable glyph for multiple weather conditions", async () => {
  const cases = [
    { weatherCode: 0, isDay: true, expected: "clear-day" },
    { weatherCode: 2, isDay: true, expected: "partly-day" },
    { weatherCode: 3, isDay: true, expected: "cloudy" },
    { weatherCode: 61, isDay: true, expected: "rain" },
    { weatherCode: 71, isDay: false, expected: "snow" },
    { weatherCode: 95, isDay: true, expected: "thunderstorm" },
  ] as const;

  for (const entry of cases) {
    const { container, unmount } = await mount({
      ...baseProps,
      snapshot: { ...snapshot, weatherCode: entry.weatherCode, isDay: entry.isDay },
    });
    const icon = container.querySelector("[data-weather-glyph]");
    assert.ok(icon, `icon rendered for ${entry.expected}`);
    assert.equal(icon?.getAttribute("data-weather-glyph"), entry.expected);
    assert.equal(icon?.getAttribute("aria-label")?.length ? true : false, true);
    await unmount();
  }
});