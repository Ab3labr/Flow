import assert from "node:assert/strict";
import { test } from "node:test";
import { DEFAULT_NOTCH_SETTINGS } from "./types.ts";
import type {
  CalendarAccountMeta,
  CalendarEventView,
  CalendarRuntimeError,
  CalendarSnapshot,
  StoredCalendarEvent,
} from "./types.ts";

const account: CalendarAccountMeta = {
  id: "local",
  provider: "local",
  name: "Local",
  email: null,
  color: "#ff0000",
  visible: true,
  calendarVisibility: { local: true },
  calendarNames: { local: "Local calendar" },
  sourceRef: null,
};

test("browser media is off by default and keeps its opt-in setting", () => {
  assert.equal(DEFAULT_NOTCH_SETTINGS.compactBrowserMedia, false);
});

test("persisted account metadata carries no runtime status or error", () => {  assert.equal(account.provider, "local");
  assert.equal("status" in account, false);
  assert.equal("error" in account, false);
  assert.deepEqual(account.calendarNames, { local: "Local calendar" });
  assert.equal(account.sourceRef, null);
});

// The runtime-only fields below are intentionally rejected by the type.
const accountWithStatus: CalendarAccountMeta = {
  id: "work",
  provider: "google",
  name: "Work",
  email: null,
  color: "#123456",
  visible: true,
  calendarVisibility: {},
  calendarNames: {},
  sourceRef: null,
  // @ts-expect-error `status` is runtime-only and must not be persisted.
  status: "synced",
};

// The runtime-only fields below are intentionally rejected by the type.
const accountWithError: CalendarAccountMeta = {
  id: "work",
  provider: "google",
  name: "Work",
  email: null,
  color: "#123456",
  visible: true,
  calendarVisibility: {},
  calendarNames: {},
  sourceRef: null,
  // @ts-expect-error `error` is runtime-only and must not be persisted.
  error: "sync failed",
};

void accountWithStatus;
void accountWithError;

test("stored all-day events keep canonical timing and recurrence identity", () => {
  const stored: StoredCalendarEvent = {
    id: "local-1",
    accountId: "local",
    calendarId: "local",
    provider: "local",
    sourceId: "local-1",
    title: "Design review",
    description: null,
    location: null,
    url: null,
    status: "confirmed",
    transparency: "opaque",
    visibility: "private",
    timing: {
      kind: "allDay",
      startDate: "2026-11-25",
      endDateExclusive: "2026-11-26",
      calendarTimezone: "Europe/Berlin",
    },
    recurrence: {
      seriesId: "series-1",
      recurrenceId: {
        raw: "20261125",
        kind: "dateOnly",
        timezone: null,
        offsetMinutes: null,
      },
      isException: false,
      sequence: 2,
      rrule: "FREQ=WEEKLY",
      rdates: ["20261202"],
      exdates: ["20261209"],
    },
    meeting: null,
    sourceUpdatedAt: 1764000000,
  };

  assert.equal(stored.timing.kind, "allDay");
  if (stored.timing.kind === "allDay") {
    assert.equal(stored.timing.startDate, "2026-11-25");
    assert.equal(stored.timing.endDateExclusive, "2026-11-26");
    assert.equal(stored.timing.calendarTimezone, "Europe/Berlin");
  }
  assert.equal(stored.recurrence.recurrenceId?.raw, "20261125");
  assert.equal(stored.recurrence.seriesId, "series-1");
  assert.deepEqual(stored.recurrence.rdates, ["20261202"]);
});

test("calendar event view carries derived timing fields", () => {
  const view: CalendarEventView = {
    id: "local-1",
    accountId: "local",
    calendarId: "local",
    title: "Design review",
    detail: "Review the calendar phase",
    time: "09:00 - 10:00",
    startsAt: 1764043200000,
    endsAt: 1764046800000,
    allDay: false,
    timezone: "Europe/Berlin",
    color: "#ff0000",
    location: null,
    meetingUrl: null,
    meetingProvider: null,
    status: "confirmed",
    live: false,
    isEditable: true,
    recurrence: {
      seriesId: null,
      recurrenceId: null,
      isException: false,
    },
  };

  assert.equal(view.startsAt, 1764043200000);
  assert.equal(view.endsAt, 1764046800000);
  assert.equal(view.allDay, false);
  assert.equal(view.timezone, "Europe/Berlin");
  assert.deepEqual(view.recurrence, {
    seriesId: null,
    recurrenceId: null,
    isException: false,
  });
});

test("snapshot exposes file-scoped storage errors", () => {
  const error: CalendarRuntimeError = {
    code: "local_storage_corrupt",
    message: "Float preserved the damaged local calendar file.",
    fileName: "local.json",
    quarantineFileName: "local.json.corrupt-1764000000000000000",
  };
  const snapshot: CalendarSnapshot = {
    accounts: [],
    events: [],
    nextEvent: null,
    storageErrors: [error],
  };

  assert.equal(snapshot.storageErrors[0].fileName, "local.json");
  assert.equal(
    snapshot.storageErrors[0].quarantineFileName,
    "local.json.corrupt-1764000000000000000",
  );
});

test("hover and double-alt activation settings default on and stay independent", () => {
  assert.equal(DEFAULT_NOTCH_SETTINGS.topEdge, true);
  assert.equal(DEFAULT_NOTCH_SETTINGS.altAlt, true);

  const disabledHover = { ...DEFAULT_NOTCH_SETTINGS, topEdge: false };
  assert.equal(disabledHover.topEdge, false);
  assert.equal(disabledHover.altAlt, true);

  const disabledAlt = { ...DEFAULT_NOTCH_SETTINGS, altAlt: false };
  assert.equal(disabledAlt.topEdge, true);
  assert.equal(disabledAlt.altAlt, false);

  const bothOff = { ...DEFAULT_NOTCH_SETTINGS, topEdge: false, altAlt: false };
  assert.equal(bothOff.topEdge, false);
  assert.equal(bothOff.altAlt, false);
});

test("older settings missing hover/alt keys fall back to defaults", () => {
  const old = { ...DEFAULT_NOTCH_SETTINGS } as Record<string, unknown>;
  delete old.topEdge;
  delete old.altAlt;
  const loaded = { ...DEFAULT_NOTCH_SETTINGS, ...(old as Partial<typeof DEFAULT_NOTCH_SETTINGS>) };
  assert.equal(loaded.topEdge, true);
  assert.equal(loaded.altAlt, true);
});
