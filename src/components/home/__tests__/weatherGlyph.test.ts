import assert from "node:assert/strict";
import { test } from "node:test";
import {
  WEATHER_GLYPH_KINDS,
  WEATHER_GLYPH_LABELS,
  weatherGlyphKind,
  type WeatherGlyphKind,
} from "../weatherGlyph.ts";

test("WMO codes map to a condition icon for day and night", () => {
  assert.equal(weatherGlyphKind(0, true), "clear-day");
  assert.equal(weatherGlyphKind(0, false), "clear-night");
  assert.equal(weatherGlyphKind(1, true), "clear-day");
  assert.equal(weatherGlyphKind(1, false), "clear-night");
  assert.equal(weatherGlyphKind(2, true), "partly-day");
  assert.equal(weatherGlyphKind(2, false), "partly-night");
  assert.equal(weatherGlyphKind(3, true), "cloudy");
  assert.equal(weatherGlyphKind(45, true), "fog");
  assert.equal(weatherGlyphKind(48, false), "fog");
  assert.equal(weatherGlyphKind(51, true), "drizzle");
  assert.equal(weatherGlyphKind(55, true), "drizzle");
  assert.equal(weatherGlyphKind(56, true), "drizzle");
  assert.equal(weatherGlyphKind(61, true), "rain");
  assert.equal(weatherGlyphKind(65, true), "rain");
  assert.equal(weatherGlyphKind(66, true), "rain");
  assert.equal(weatherGlyphKind(71, true), "snow");
  assert.equal(weatherGlyphKind(77, true), "snow");
  assert.equal(weatherGlyphKind(80, true), "rain");
  assert.equal(weatherGlyphKind(82, true), "rain");
  assert.equal(weatherGlyphKind(85, true), "snow");
  assert.equal(weatherGlyphKind(86, true), "snow");
  assert.equal(weatherGlyphKind(95, true), "thunderstorm");
  assert.equal(weatherGlyphKind(96, true), "thunderstorm");
  assert.equal(weatherGlyphKind(99, true), "thunderstorm");
});

test("missing, non-finite and unmapped codes fall back deliberately", () => {
  assert.equal(weatherGlyphKind(null, true), "unknown");
  assert.equal(weatherGlyphKind(Number.NaN, true), "unknown");
  assert.equal(weatherGlyphKind(Number.POSITIVE_INFINITY, true), "unknown");
  assert.equal(weatherGlyphKind(4, true), "unknown");
  assert.equal(weatherGlyphKind(1000, true), "unknown");
});

test("every condition kind has a human label and is listed once", () => {
  const seen = new Set<WeatherGlyphKind>();
  for (const kind of WEATHER_GLYPH_KINDS) {
    assert.ok(WEATHER_GLYPH_LABELS[kind].length > 0, `${kind} has a label`);
    assert.equal(seen.has(kind), false, `${kind} duplicated`);
    seen.add(kind);
  }
  assert.deepEqual([...seen].sort(), [...WEATHER_GLYPH_KINDS].sort());
});