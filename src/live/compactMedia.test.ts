import assert from "node:assert/strict";
import { test } from "node:test";
import { compactMediaEligible } from "./compactMedia.ts";

const native = { isMusicApp: true, isBrowser: false };
const browserWithAlbum = { isMusicApp: true, isBrowser: true };
const browserWithoutAlbum = { isMusicApp: false, isBrowser: true };
const other = { isMusicApp: false, isBrowser: false };

test("browser-owned sessions are excluded by default", () => {
  assert.equal(compactMediaEligible(browserWithAlbum, false), false);
  assert.equal(compactMediaEligible(browserWithoutAlbum, false), false);
});

test("browser-owned sessions become eligible when the setting is on", () => {
  assert.equal(compactMediaEligible(browserWithAlbum, true), true);
  assert.equal(compactMediaEligible(browserWithoutAlbum, true), true);
});

test("native music apps keep their existing eligibility", () => {
  assert.equal(compactMediaEligible(native, false), true);
  assert.equal(compactMediaEligible(native, true), true);
});

test("non-music applications and no session stay out", () => {
  assert.equal(compactMediaEligible(other, true), false);
  assert.equal(compactMediaEligible(null, true), false);
  assert.equal(compactMediaEligible(undefined, false), false);
});

test("turning the setting off immediately removes browser eligibility", () => {
  const enabled = compactMediaEligible(browserWithoutAlbum, true);
  const disabled = compactMediaEligible(browserWithoutAlbum, false);
  assert.equal(enabled, true);
  assert.equal(disabled, false);
});
