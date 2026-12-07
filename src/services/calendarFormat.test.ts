import assert from "node:assert/strict";
import { test } from "node:test";
import {
  eventsForToday,
  formatEventDate,
  formatEventTime,
  formatMeetingProvider,
  hasJoinableMeeting,
  meetingMark,
  storageErrorCopy,
} from "./calendarFormat.ts";
import type { CalendarEventView } from "./types.ts";

const utc = (value: string) => Date.parse(value);

function event(id: string, startsAt: number, endsAt = startsAt + 60_000): CalendarEventView {
  return {
    id,
    accountId: "local",
    calendarId: "local",
    title: id,
    detail: "",
    time: "09:00 - 09:01",
    startsAt,
    endsAt,
    allDay: false,
    timezone: "UTC",
    color: "#ffffff",
    location: null,
    meetingUrl: null,
    meetingProvider: null,
    status: "confirmed",
    live: false,
    isEditable: true,
    recurrence: { seriesId: null, recurrenceId: null, isException: false },
  };
}

test("formatEventDate uses the supplied timezone and design casing", () => {
  assert.equal(formatEventDate(utc("2026-11-04T12:00:00Z"), "UTC"), "WED, 4 NOV");
});

test("formatEventTime uses canonical all-day and 12/24-hour labels", () => {
  const timed = {
    startsAt: utc("2026-11-04T09:00:00Z"),
    endsAt: utc("2026-11-04T10:00:00Z"),
    allDay: false,
    time: "09:00 - 10:00",
  };
  assert.equal(formatEventTime(timed, { hour12: true, timeZone: "UTC" }), "9:00 – 10:00 AM");
  assert.equal(formatEventTime(timed, { hour12: false, timeZone: "UTC" }), "09:00 - 10:00");
  assert.equal(
    formatEventTime({ ...timed, allDay: true, time: "All day" }, { timeZone: "UTC" }),
    "All day",
  );
});

test("meeting providers use the existing labels and marks", () => {
  assert.equal(formatMeetingProvider("googleMeet"), "Google Meet");
  assert.equal(formatMeetingProvider("zoom"), "Zoom");
  assert.equal(formatMeetingProvider("teams"), "Teams");
  assert.equal(formatMeetingProvider("webex"), "Webex");
  assert.equal(formatMeetingProvider(null), null);
  assert.equal(meetingMark("googleMeet"), "G");
  assert.equal(meetingMark("zoom"), "Z");
  assert.equal(meetingMark("teams"), "T");
  assert.equal(meetingMark("webex"), "W");
  assert.equal(meetingMark(null), null);
});

test("join controls are limited to valid HTTPS meeting links", () => {
  assert.equal(hasJoinableMeeting({ meetingUrl: "https://meet.google.com/abc" }), true);
  assert.equal(hasJoinableMeeting({ meetingUrl: "http://example.com" }), false);
  assert.equal(hasJoinableMeeting({ meetingUrl: "not a url" }), false);
  assert.equal(hasJoinableMeeting({ meetingUrl: null }), false);
});

test("storage errors show only the code and file name", () => {
  const copy = storageErrorCopy({
    code: "local-corrupt",
    message: "Do not show /Users/private/secret.txt",
    fileName: "local.json",
    quarantineFileName: "local.corrupt.json",
  });
  assert.equal(copy, "Calendar error: local-corrupt (local.json)");
  assert.equal(copy.includes("secret.txt"), false);
});

test("eventsForToday keeps local-day events in snapshot order", () => {
  const now = utc("2026-11-04T12:00:00Z");
  const events = [
    event("tomorrow", utc("2026-11-05T09:00:00Z")),
    event("morning", utc("2026-11-04T09:00:00Z")),
    event("evening", utc("2026-11-04T18:00:00Z")),
    event("yesterday", utc("2026-11-03T18:00:00Z")),
  ];

  assert.deepEqual(
    eventsForToday(events, now, "UTC").map((item) => item.id),
    ["morning", "evening"],
  );
});
