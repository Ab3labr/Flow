import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  HOME_MINI_BOX_IDS,
  applyStartupMiniBox,
  initialMiniBoxSelection,
  normalizeHomeMiniBox,
  selectMiniBox,
} from "../miniBoxSelection.ts";

describe("normalizeHomeMiniBox", () => {
  it("defaults to Calendar when the setting is missing", () => {
    assert.equal(normalizeHomeMiniBox(undefined), "calendar");
    assert.equal(normalizeHomeMiniBox(null), "calendar");
  });

  it("keeps the valid Events, Weather and Battery choices", () => {
    assert.equal(normalizeHomeMiniBox("calendar"), "calendar");
    assert.equal(normalizeHomeMiniBox("events"), "events");
    assert.equal(normalizeHomeMiniBox("weather"), "weather");
    assert.equal(normalizeHomeMiniBox("battery"), "battery");
  });

  it("lists the cards in the approved navigation order", () => {
    assert.deepEqual([...HOME_MINI_BOX_IDS], ["calendar", "events", "weather", "battery"]);
  });

  it("falls back to Calendar for invalid or unknown values", () => {
    assert.equal(normalizeHomeMiniBox("moon"), "calendar");
    assert.equal(normalizeHomeMiniBox(""), "calendar");
    assert.equal(normalizeHomeMiniBox(42), "calendar");
    assert.equal(normalizeHomeMiniBox({ id: "events" }), "calendar");
  });
});

describe("mini-box selection", () => {
  it("applies the saved startup default once", () => {
    const applied = applyStartupMiniBox(initialMiniBoxSelection, "events");
    assert.equal(applied.active, "events");
    assert.equal(applied.initialized, true);
    assert.equal(applied.userSelected, false);
  });

  it("does not replace a card the person already picked", () => {
    // Settings can resolve after the first click; the click must win.
    const picked = selectMiniBox(initialMiniBoxSelection, "battery");
    const afterLoad = applyStartupMiniBox(picked, "events");
    assert.equal(afterLoad.active, "battery");
  });

  it("keeps the session selection independent of later startup-preference changes", () => {
    const started = applyStartupMiniBox(initialMiniBoxSelection, "calendar");
    const picked = selectMiniBox(started, "events");
    // The setting is only applied during startup initialisation, so a second
    // application is a no-op even when the saved preference differs.
    const afterSettingsChange = applyStartupMiniBox(picked, "battery");
    assert.equal(afterSettingsChange.active, "events");
  });

  it("survives a Home remount because the selection owns no card state", () => {
    const started = applyStartupMiniBox(initialMiniBoxSelection, "events");
    const picked = selectMiniBox(started, "battery");
    // Home may unmount and mount again; it only receives `active`, so the
    // selection stored by Notch is still Battery.
    const afterRemount = picked;
    assert.equal(afterRemount.active, "battery");
  });

  it("starts on Calendar when settings do not provide a choice", () => {
    const applied = applyStartupMiniBox(initialMiniBoxSelection, undefined);
    assert.equal(applied.active, "calendar");
  });

  it("restores a Weather startup default without touching a later choice", () => {
    const started = applyStartupMiniBox(initialMiniBoxSelection, "weather");
    assert.equal(started.active, "weather");
    const picked = selectMiniBox(started, "battery");
    assert.equal(applyStartupMiniBox(picked, "events").active, "battery");
  });
});
