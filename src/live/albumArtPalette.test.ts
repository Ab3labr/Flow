import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import {
  clearPaletteCache,
  extractAlbumArtPalette,
  extractPaletteFromPixels,
  getCachedPalette,
  type AlbumArtPalette,
} from "./albumArtPalette.ts";

beforeEach(() => {
  clearPaletteCache();
});

test("extractPaletteFromPixels extracts restrained primary and secondary colours", () => {
  // 4 pixels: 2 vivid blue, 2 vivid orange
  const pixels = new Uint8ClampedArray([
    20, 90, 240, 255,
    25, 95, 245, 255,
    245, 110, 20, 255,
    240, 105, 25, 255,
  ]);

  const palette = extractPaletteFromPixels(pixels);
  assert.ok(palette !== null);
  assert.match(palette.primary, /^rgb\(\d+, \d+, \d+\)$/);
  assert.match(palette.secondary, /^rgb\(\d+, \d+, \d+\)$/);
  assert.notEqual(palette.primary, palette.secondary);
  assert.ok(palette.gradient.includes("radial-gradient("));
});

test("extractPaletteFromPixels returns null for transparent, pure black, pure white, or greyscale pixels", () => {
  const transparent = new Uint8ClampedArray([255, 0, 0, 0, 0, 255, 0, 10]);
  assert.equal(extractPaletteFromPixels(transparent), null);

  const black = new Uint8ClampedArray([5, 5, 5, 255, 8, 8, 8, 255]);
  assert.equal(extractPaletteFromPixels(black), null);

  const white = new Uint8ClampedArray([250, 250, 250, 255, 245, 245, 245, 255]);
  assert.equal(extractPaletteFromPixels(white), null);

  const grey = new Uint8ClampedArray([120, 120, 120, 255, 140, 140, 140, 255]);
  assert.equal(extractPaletteFromPixels(grey), null);
});

test("extractAlbumArtPalette caches results and cancels in-flight loads on rapid track changes", () => {
  let imageCreations = 0;
  const createdImages: Array<{
    onload: (() => void) | null;
    onerror: (() => void) | null;
    src: string;
  }> = [];

  const originalImage = globalThis.Image;
  const originalDocument = globalThis.document;

  globalThis.Image = class MockImage {
    onload: (() => void) | null = null;
    onerror: (() => void) | null = null;
    private _src = "";
    constructor() {
      imageCreations += 1;
      createdImages.push(this);
    }
    set src(value: string) {
      this._src = value;
    }
    get src() {
      return this._src;
    }
  } as unknown as typeof Image;

  globalThis.document = {
    createElement: () => ({
      width: 0,
      height: 0,
      getContext: () => ({
        drawImage: () => undefined,
        getImageData: () => ({
          data: new Uint8ClampedArray([40, 120, 220, 255, 40, 120, 220, 255]),
        }),
      }),
    }),
  } as unknown as Document;

  try {
    const resultsA: Array<AlbumArtPalette | null> = [];
    const cancelA = extractAlbumArtPalette("data:image/png;base64,AAA", (p) => resultsA.push(p));
    // Simulate rapid track switch before image A finishes loading
    cancelA();
    createdImages[0].onload?.();
    assert.equal(resultsA.length, 0, "cancelled extraction must not invoke callback");

    // Track B loads and caches
    const resultsB: Array<AlbumArtPalette | null> = [];
    extractAlbumArtPalette("data:image/png;base64,BBB", (p) => resultsB.push(p));
    createdImages[1].onload?.();
    assert.equal(resultsB.length, 1);
    assert.ok(resultsB[0] !== null);
    assert.ok(getCachedPalette("data:image/png;base64,BBB") !== undefined);

    // Second request for Track B hits cache without creating a new Image
    const countBefore = imageCreations;
    const resultsB2: Array<AlbumArtPalette | null> = [];
    extractAlbumArtPalette("data:image/png;base64,BBB", (p) => resultsB2.push(p));
    assert.equal(imageCreations, countBefore);
    assert.equal(resultsB2.length, 1);
    assert.deepEqual(resultsB2[0], resultsB[0]);

    // Failed image load returns null and caches null
    const resultsC: Array<AlbumArtPalette | null> = [];
    extractAlbumArtPalette("data:image/png;base64,BAD", (p) => resultsC.push(p));
    createdImages[2].onerror?.();
    assert.deepEqual(resultsC, [null]);
    assert.equal(getCachedPalette("data:image/png;base64,BAD"), null);
  } finally {
    globalThis.Image = originalImage;
    globalThis.document = originalDocument;
  }
});
