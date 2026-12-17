import assert from "node:assert/strict";
import { test } from "node:test";
import { PANEL_CHROME } from "../../panelGeometry.ts";
import {
  HOME_CONTENT_HEIGHT,
  HOME_PANEL_HEIGHT,
  HOME_PANEL_WIDTH,
  MINI_BOX_WIDTH,
} from "../homeLayout.ts";

test("Home panel height is the content row plus the shared chrome", () => {
  assert.equal(PANEL_CHROME, 52);
  assert.equal(HOME_PANEL_HEIGHT, HOME_CONTENT_HEIGHT + PANEL_CHROME);
  assert.equal(HOME_PANEL_HEIGHT, 208);
});

test("the Home row leaves the same bottom inset as every other tab", () => {
  // Panel padding (10) + TopBar (26) + margin (6) + bottom inset (10).
  const verticalChrome = HOME_PANEL_HEIGHT - HOME_CONTENT_HEIGHT;
  assert.equal(verticalChrome, PANEL_CHROME);
  assert.equal(verticalChrome - 42, 10);
});

test("compact Home footprint keeps a readable main/mini-box split", () => {
  const ratio = MINI_BOX_WIDTH / HOME_PANEL_WIDTH;
  assert.ok(ratio > 0.34 && ratio < 0.37, `mini-box ratio ${ratio}`);
  // The cards sit inside the panel's 10 px side padding.
  assert.equal(HOME_PANEL_WIDTH - 20 - MINI_BOX_WIDTH - 8, 296);
});

test("the calendar's six rows fit inside the compact mini-box content box", () => {
  // Mini-box: content row tall, 8 px vertical padding, 30 px tab row, 4 px margin.
  const contentHeight = HOME_CONTENT_HEIGHT - 8 - 30 - 4;
  const header = 12 + 2 + 12 + 2; // month heading + weekday row with compact gaps
  const rowHeight = (contentHeight - header) / 6;
  assert.ok(rowHeight >= 13.5, `calendar rows are ${rowHeight}px tall`);
  assert.ok(rowHeight <= 16, `calendar rows are unexpectedly loose: ${rowHeight}px`);
});
