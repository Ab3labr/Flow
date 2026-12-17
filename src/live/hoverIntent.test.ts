import assert from "node:assert/strict";
import { test } from "node:test";
import { HOVER_LEAVE_GRACE_MS, pointerInside } from "./hoverIntent.ts";

const panel = { left: 100, top: 0, right: 640, bottom: 232 };

test("the leave grace keeps the existing interaction speed", () => {
  assert.equal(HOVER_LEAVE_GRACE_MS, 400);
});

test("a pointer still over the panel cancels the pending close", () => {
  assert.equal(pointerInside(panel, { x: 370, y: 120 }), true);
  assert.equal(pointerInside(panel, { x: 102, y: 2 }), true);
});

test("a pointer on or past the boundary is outside", () => {
  assert.equal(pointerInside(panel, { x: 100, y: 120 }), false);
  assert.equal(pointerInside(panel, { x: 370, y: 0 }), false);
  assert.equal(pointerInside(panel, { x: 640, y: 120 }), false);
  assert.equal(pointerInside(panel, { x: 370, y: 232 }), false);
  assert.equal(pointerInside(panel, { x: 900, y: 120 }), false);
});

test("the 1 px boundary band counts as outside so a real leave still closes", () => {
  assert.equal(pointerInside(panel, { x: 100.5, y: 120 }), false);
  assert.equal(pointerInside(panel, { x: 102, y: 120 }), true);
});
