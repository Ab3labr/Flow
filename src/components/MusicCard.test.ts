import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { createServer, type ViteDevServer } from "vite";
import type { Track } from "../services/types.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", { url: "http://localhost/" });
const globals = globalThis as Record<string, unknown>;
globals.window = dom.window;
globals.document = dom.window.document;
Object.defineProperty(globalThis, "navigator", { value: dom.window.navigator, configurable: true });
globals.HTMLElement = dom.window.HTMLElement;
globals.Element = dom.window.Element;
globals.Node = dom.window.Node;
globals.Image = dom.window.Image;
globals.IS_REACT_ACT_ENVIRONMENT = true;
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

type MusicCardModule = typeof import("./MusicCard.tsx");
type ReactModule = typeof import("react");
type ClientModule = typeof import("react-dom/client");

let vite: ViteDevServer;
let MusicCard: MusicCardModule["MusicCard"];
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
  ({ MusicCard } = (await vite.ssrLoadModule("/src/components/MusicCard.tsx")) as MusicCardModule);
  React = await import("react");
  client = await import("react-dom/client");
});

after(async () => {
  await vite?.close();
});

const baseTrack: Track = {
  id: "browser-track",
  title: "Example video",
  artist: "Example artist",
  source: "WhatsApp",
  duration: 100,
  colors: ["#000000", "#333333", "#666666"],
  artDataUrl: null,
  isMusicApp: true,
  isBrowser: true,
  albumTitle: null,
};

async function mount(progress: number, overrides: Partial<Track> = {}) {
  const scrubs: number[] = [];
  const commits: number[] = [];
  const skips: number[] = [];
  let playingChanged = false;
  const container = dom.window.document.createElement("div");
  dom.window.document.body.appendChild(container);
  const root = client.createRoot(container);
  await React.act(async () => {
    root.render(
      React.createElement(MusicCard, {
        track: { ...baseTrack, ...overrides },
        playing: false,
        progress,
        volume: 50,
        onPlayingChange: (value: boolean) => {
          playingChanged = value;
        },
        onSkip: (direction: number) => skips.push(direction),
        onScrub: (value: number) => scrubs.push(value),
        onScrubCommit: (value: number) => commits.push(value),
        onVolumeChange: () => undefined,
      }),
    );
  });
  return {
    container,
    scrubs,
    commits,
    skips,
    wasPlayingChanged: () => playingChanged,
    unmount: async () => {
      await React.act(async () => root.unmount());
      container.remove();
    },
  };
}

test("missing artwork uses a polished non-fabricated fallback and preserves session metadata", async () => {
  const view = await mount(4.5);
  assert.equal(view.container.querySelector("img"), null);
  assert.ok(view.container.querySelector("[data-artwork-fallback]"));
  const bg = view.container.querySelector("[data-music-background]");
  assert.ok(bg);
  assert.equal(bg.getAttribute("data-palette-active"), "false");
  assert.ok((view.container.textContent ?? "").includes("Example video"));
  assert.ok((view.container.textContent ?? "").includes("Example artist"));
  assert.ok((view.container.textContent ?? "").includes("WhatsApp"));
  await view.unmount();
});

test("late artwork replaces the fallback for the same track without changing metadata", async () => {
  const artDataUrl =
    "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Y9ZQmcAAAAASUVORK5CYII=";
  const container = dom.window.document.createElement("div");
  dom.window.document.body.appendChild(container);
  const root = client.createRoot(container);
  const render = (track: Track) =>
    React.createElement(MusicCard, {
      track,
      playing: true,
      progress: 4.5,
      volume: 50,
      onPlayingChange: () => undefined,
      onSkip: () => undefined,
      onScrub: () => undefined,
      onScrubCommit: () => undefined,
      onVolumeChange: () => undefined,
    });

  await React.act(async () => {
    root.render(render({ ...baseTrack }));
  });
  const beforeCopy = container.textContent ?? "";
  assert.equal(container.querySelector("img"), null);
  assert.ok(container.querySelector("[data-artwork-fallback]"));

  await React.act(async () => {
    root.render(render({ ...baseTrack, artDataUrl }));
  });
  const image = container.querySelector("img");
  assert.ok(image, "artwork should render as soon as it arrives");
  assert.equal(image.getAttribute("src"), artDataUrl);
  assert.equal(container.querySelector("[data-artwork-fallback]"), null);
  assert.equal(container.textContent ?? "", beforeCopy, "track copy is unchanged");
  assert.ok((container.textContent ?? "").includes("Example video"));

  await React.act(async () => root.unmount());
  container.remove();
});

test("progress boundaries render safe normalized time, percentage and remaining output", async () => {
  const cases: {
    name: string;
    progress: number;
    rangeValue: string;
    elapsed: string;
    remaining: string;
    percent: string;
  }[] = [
    {
      name: "negative",
      progress: -5,
      rangeValue: "0",
      elapsed: "0:00",
      remaining: "-1:40",
      percent: "0%",
    },
    {
      name: "NaN",
      progress: Number.NaN,
      rangeValue: "0",
      elapsed: "0:00",
      remaining: "-1:40",
      percent: "0%",
    },
    {
      name: "positive Infinity",
      progress: Number.POSITIVE_INFINITY,
      rangeValue: "0",
      elapsed: "0:00",
      remaining: "-1:40",
      percent: "0%",
    },
    {
      name: "negative Infinity",
      progress: Number.NEGATIVE_INFINITY,
      rangeValue: "0",
      elapsed: "0:00",
      remaining: "-1:40",
      percent: "0%",
    },
    {
      name: "zero",
      progress: 0,
      rangeValue: "0",
      elapsed: "0:00",
      remaining: "-1:40",
      percent: "0%",
    },
    {
      name: "over-duration",
      progress: 200,
      rangeValue: "100",
      elapsed: "1:40",
      remaining: "0:00",
      percent: "100%",
    },
    {
      name: "fractional in-range",
      progress: 4.5,
      rangeValue: "4.5",
      elapsed: "0:04",
      remaining: "-1:36",
      percent: "4.5%",
    },
    {
      name: "normal in-range",
      progress: 25,
      rangeValue: "25",
      elapsed: "0:25",
      remaining: "-1:15",
      percent: "25%",
    },
    {
      name: "upper boundary",
      progress: 100,
      rangeValue: "100",
      elapsed: "1:40",
      remaining: "0:00",
      percent: "100%",
    },
  ];

  for (const testCase of cases) {
    const view = await mount(testCase.progress);
    const range = view.container.querySelector('[aria-label="Track progress"]') as HTMLInputElement;
    const progressRoot = range.parentElement?.parentElement;
    const elapsed = progressRoot?.querySelector(".w-7")?.textContent;
    const remaining = progressRoot?.querySelector(".w-8")?.textContent;
    const bar = range.parentElement?.querySelector(".h-1 > div") as HTMLElement | null;
    const output = view.container.textContent ?? "";

    assert.ok(Number.isFinite(Number(range.value)), `${testCase.name}: finite range`);
    assert.equal(range.value, testCase.rangeValue, testCase.name);
    assert.equal(range.min, "0", testCase.name);
    assert.equal(range.max, "100", testCase.name);
    assert.equal(range.step, "0.1", testCase.name);
    assert.equal(elapsed, testCase.elapsed, testCase.name);
    assert.equal(remaining, testCase.remaining, testCase.name);
    assert.equal(bar?.style.width, testCase.percent, `${testCase.name}: ${bar?.outerHTML}`);
    assert.ok(!output.includes("NaN"), `${testCase.name}: no NaN output`);
    assert.ok(!output.includes("Infinity"), `${testCase.name}: no Infinity output`);
    assert.ok(!output.includes("-0:00"), `${testCase.name}: no -0:00 output`);
    await view.unmount();
  }
});

test("playback, previous/next and displayed-session scrub callbacks remain connected", async () => {
  const view = await mount(10);
  const play = view.container.querySelector('[aria-label="Play"]') as HTMLButtonElement;
  const previous = view.container.querySelector(
    '[aria-label="Previous track"]',
  ) as HTMLButtonElement;
  const next = view.container.querySelector('[aria-label="Next track"]') as HTMLButtonElement;
  await React.act(async () => play.click());
  await React.act(async () => previous.click());
  await React.act(async () => next.click());
  assert.equal(view.wasPlayingChanged(), true);
  assert.deepEqual(view.skips, [-1, 1]);

  const range = view.container.querySelector('[aria-label="Track progress"]') as HTMLInputElement;
  const valueSetter = Object.getOwnPropertyDescriptor(
    dom.window.HTMLInputElement.prototype,
    "value",
  )?.set;
  valueSetter?.call(range, "12.5");
  await React.act(async () => {
    range.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
  });
  assert.ok(view.scrubs.includes(12.5));
  await React.act(async () => {
    range.dispatchEvent(new dom.window.Event("pointerup", { bubbles: true }));
  });
  assert.ok(view.commits.length >= 1);
  await view.unmount();
});
