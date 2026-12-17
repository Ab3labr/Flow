import assert from "node:assert/strict";
import { test } from "node:test";
import {
  CONTENT_EASE,
  SURFACE_TWEEN,
  contentTransition,
  miniBoxTransition,
  surfaceTransition,
} from "./motion.ts";

test("reduced motion replaces animation physics with a short duration", () => {
  assert.deepEqual(contentTransition(true), { duration: 0.15 });
  assert.deepEqual(surfaceTransition(true), { duration: 0.15 });
  assert.deepEqual(miniBoxTransition(true), { duration: 0.12 });
  assert.deepEqual(contentTransition(null), { duration: 0.18, ease: CONTENT_EASE });
});

test("normal motion keeps one shell tween and one content curve", () => {
  assert.deepEqual(surfaceTransition(false), SURFACE_TWEEN);
  assert.deepEqual(contentTransition(false), { duration: 0.18, ease: CONTENT_EASE });
  assert.deepEqual(miniBoxTransition(false), { duration: 0.16, ease: CONTENT_EASE });
  assert.deepEqual([...CONTENT_EASE], [0.22, 1, 0.36, 1]);
});

test("transition objects are stable across clock/media re-renders", () => {
  // Notch re-renders every 100 ms while media plays and every second for the
  // clock. Motion must receive the same object, not a new animation config.
  assert.equal(contentTransition(false), contentTransition(false));
  assert.equal(contentTransition(true), contentTransition(true));
  assert.equal(surfaceTransition(false), surfaceTransition(false));
  assert.equal(miniBoxTransition(false), miniBoxTransition(false));
  assert.equal(miniBoxTransition(true), miniBoxTransition(true));
});

test("the content curve finishes before the native settle window", () => {
  // useWindowTransition settles at 280 ms; content must finish before that.
  assert.ok(contentTransition(false).duration * 1000 < 280);
  assert.ok(contentTransition(true).duration * 1000 < 280);
  assert.ok(miniBoxTransition(false).duration * 1000 < 280);
  assert.equal(SURFACE_TWEEN.duration, 0.22);
});