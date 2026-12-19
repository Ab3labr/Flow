export interface AlbumArtPalette {
  /** Primary atmospheric colour as `rgb(r, g, b)` */
  primary: string;
  /** Secondary supporting colour as `rgb(r, g, b)` */
  secondary: string;
  /** Pre-formatted subtle CSS gradient for MusicCard background */
  gradient: string;
}

const SAMPLE_SIZE = 16;
const MAX_CACHE_ENTRIES = 50;

const paletteCache = new Map<string, AlbumArtPalette | null>();

export function clearPaletteCache(): void {
  paletteCache.clear();
}

export function getCachedPalette(artKey: string): AlbumArtPalette | null | undefined {
  if (!paletteCache.has(artKey)) return undefined;
  const value = paletteCache.get(artKey);
  // Refresh LRU order
  paletteCache.delete(artKey);
  paletteCache.set(artKey, value ?? null);
  return value;
}

function setCachedPalette(artKey: string, palette: AlbumArtPalette | null): void {
  if (paletteCache.has(artKey)) {
    paletteCache.delete(artKey);
  } else if (paletteCache.size >= MAX_CACHE_ENTRIES) {
    const oldestKey = paletteCache.keys().next().value;
    if (oldestKey !== undefined) {
      paletteCache.delete(oldestKey);
    }
  }
  paletteCache.set(artKey, palette);
}

interface Rgb {
  r: number;
  g: number;
  b: number;
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const l = (max + min) / 2;

  if (max === min) return [0, 0, l];

  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h = 0;
  if (max === rn) {
    h = (gn - bn) / d + (gn < bn ? 6 : 0);
  } else if (max === gn) {
    h = (bn - rn) / d + 2;
  } else {
    h = (rn - gn) / d + 4;
  }
  return [h / 6, s, l];
}

function hslToRgb(h: number, s: number, l: number): Rgb {
  if (s === 0) {
    const v = Math.round(l * 255);
    return { r: v, g: v, b: v };
  }
  const hue2rgb = (p: number, q: number, t: number) => {
    let tn = t;
    if (tn < 0) tn += 1;
    if (tn > 1) tn -= 1;
    if (tn < 1 / 6) return p + (q - p) * 6 * tn;
    if (tn < 1 / 2) return q;
    if (tn < 2 / 3) return p + (q - p) * (2 / 3 - tn) * 6;
    return p;
  };
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  return {
    r: Math.round(hue2rgb(p, q, h + 1 / 3) * 255),
    g: Math.round(hue2rgb(p, q, h) * 255),
    b: Math.round(hue2rgb(p, q, h - 1 / 3) * 255),
  };
}

function restrainColor(rgb: Rgb): Rgb {
  const [h, s, l] = rgbToHsl(rgb.r, rgb.g, rgb.b);
  const clampedS = Math.min(0.62, Math.max(0.22, s));
  const clampedL = Math.min(0.46, Math.max(0.22, l));
  return hslToRgb(h, clampedS, clampedL);
}

function formatRgb(rgb: Rgb): string {
  return `rgb(${rgb.r}, ${rgb.g}, ${rgb.b})`;
}

/**
 * Extract a restrained, atmospheric palette from raw RGBA pixel data.
 * Returns `null` if the image has no suitable colourful pixels (e.g. blank,
 * pure black/white, or completely desaturated), so callers can fall back to
 * the default dark card background.
 */
export function extractPaletteFromPixels(data: Uint8ClampedArray | number[]): AlbumArtPalette | null {
  const HUE_BUCKETS = 12;
  const buckets = Array.from({ length: HUE_BUCKETS }, () => ({
    r: 0,
    g: 0,
    b: 0,
    count: 0,
    satSum: 0,
  }));

  for (let i = 0; i < data.length; i += 4) {
    const a = data[i + 3];
    if (a < 128) continue;

    const r = data[i];
    const g = data[i + 1];
    const b = data[i + 2];
    const [h, s, l] = rgbToHsl(r, g, b);

    // Filter out near-black, near-white, and muddy/desaturated pixels.
    if (l < 0.08 || l > 0.88 || s < 0.12) continue;

    const bucketIndex = Math.min(HUE_BUCKETS - 1, Math.floor(h * HUE_BUCKETS));
    const bucket = buckets[bucketIndex];
    bucket.r += r;
    bucket.g += g;
    bucket.b += b;
    bucket.count += 1;
    bucket.satSum += s;
  }

  const ranked = buckets
    .map((bucket, index) => {
      if (bucket.count === 0) return null;
      const avgSat = bucket.satSum / bucket.count;
      return {
        index,
        score: bucket.count * (0.5 + avgSat),
        rgb: {
          r: Math.round(bucket.r / bucket.count),
          g: Math.round(bucket.g / bucket.count),
          b: Math.round(bucket.b / bucket.count),
        },
      };
    })
    .filter((entry): entry is NonNullable<typeof entry> => entry !== null)
    .sort((a, b) => b.score - a.score);

  if (ranked.length === 0) {
    return null;
  }

  const primary = restrainColor(ranked[0].rgb);
  // Pick a secondary colour from a distinct hue bucket if available.
  const secondaryEntry =
    ranked.find((entry) => {
      const dist = Math.abs(entry.index - ranked[0].index);
      const circularDist = Math.min(dist, HUE_BUCKETS - dist);
      return circularDist >= 2;
    }) ?? ranked[0];
  const secondary = restrainColor(secondaryEntry.rgb);

  const gradient = `radial-gradient(125% 110% at 16% 14%, rgba(${primary.r}, ${primary.g}, ${primary.b}, 0.34) 0%, rgba(${secondary.r}, ${secondary.g}, ${secondary.b}, 0.16) 50%, rgba(18, 18, 18, 0) 100%)`;

  return {
    primary: formatRgb(primary),
    secondary: formatRgb(secondary),
    gradient,
  };
}

/**
 * Load an album-art data URL locally in an offscreen Image + 16x16 canvas,
 * extract its palette, and cache the result by `artDataUrl`.
 */
export function extractAlbumArtPalette(
  artDataUrl: string,
  onResult: (palette: AlbumArtPalette | null) => void,
): () => void {
  const cached = getCachedPalette(artDataUrl);
  if (cached !== undefined) {
    onResult(cached);
    return () => undefined;
  }

  let cancelled = false;
  const image = new Image();
  image.onload = () => {
    if (cancelled) return;
    const canvas = document.createElement("canvas");
    canvas.width = SAMPLE_SIZE;
    canvas.height = SAMPLE_SIZE;
    const context = canvas.getContext("2d", { willReadFrequently: true });
    if (!context) {
      setCachedPalette(artDataUrl, null);
      onResult(null);
      return;
    }
    context.drawImage(image, 0, 0, SAMPLE_SIZE, SAMPLE_SIZE);
    const { data } = context.getImageData(0, 0, SAMPLE_SIZE, SAMPLE_SIZE);
    const palette = extractPaletteFromPixels(data);
    setCachedPalette(artDataUrl, palette);
    onResult(palette);
  };
  image.onerror = () => {
    if (cancelled) return;
    setCachedPalette(artDataUrl, null);
    onResult(null);
  };
  image.src = artDataUrl;

  return () => {
    cancelled = true;
  };
}
