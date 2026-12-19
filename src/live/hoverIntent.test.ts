import assert from "node:assert/strict";
import { test } from "node:test";
import {
  HOVER_LEAVE_GRACE_MS,
  compactHoverActivity,
  pointerInside,
} from "./hoverIntent.ts";
import type { LiveActivity } from "./types.ts";

const panel = { left: 100, top: 0, right: 640, bottom: 232 };

function activity(
  kind: string,
  hover: LiveActivity["hover"],
  expandTab: LiveActivity["expandTab"] = "home",
): LiveActivity {
  return {
    id: kind,
    kind,
    mode: "persistent",
    priority: 10,
    leading: { type: "initial", text: "A", colors: ["#111", "#222"] },
    label: kind,
    hover,
    expandTab,
  };
}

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

test("compact hover expands every expandable activity type regardless of top-edge hover", () => {
  const music = activity("music", "expand", "home");
  const timer = activity("timer", "expand", "timer");
  const calendar = activity("calendar", "expand", "calendar");
  assert.equal(compactHoverActivity(music, true, false), music);
  assert.equal(compactHoverActivity(timer, true, false), timer);
  assert.equal(compactHoverActivity(calendar, true, false), calendar);
});

test("compact hover preserves activities that reserve hover or have none", () => {
  assert.equal(compactHoverActivity(activity("recording", "actions", "capture"), true, false), null);
  assert.equal(compactHoverActivity(activity("charging", "none"), true, false), null);
  assert.equal(compactHoverActivity(null, true, false), null);
});

test("compact hover does not reopen an expanded notch or act without compact mode", () => {
  const music = activity("music", "expand", "home");
  assert.equal(compactHoverActivity(music, true, true), null);
  assert.equal(compactHoverActivity(music, false, false), null);
  assert.equal(compactHoverActivity(music, false, true), null);
});
