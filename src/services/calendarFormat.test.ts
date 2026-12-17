import assert from "node:assert/strict";
import { test } from "node:test";
import {
  calendarSnapshotError,
  eventDateHeading,
  eventsForToday,
  formatEventDate,
  formatEventTime,
  formatMeetingProvider,
  hasJoinableMeeting,
  meetingMark,
  sameLocalDay,
  storageErrorCopy,
  upcomingEvents,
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

test("snapshot storage errors surface as a safe mini-box message", () => {
  assert.equal(calendarSnapshotError(null), null);
  assert.equal(calendarSnapshotError({ storageErrors: [] }), null);
  assert.equal(
    calendarSnapshotError({
      storageErrors: [
        {
          code: "local_storage_corrupt",
          message: "never rendered",
          fileName: "local.json",
          quarantineFileName: null,
        },
      ],
    }),
    "Calendar error: local_storage_corrupt (local.json)",
  );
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

test("upcomingEvents keeps today's later events and every future event in order", () => {
  const now = utc("2026-11-04T12:00:00Z");
  const events = [
    event("next-week", utc("2026-11-11T09:00:00Z")),
    event("tomorrow", utc("2026-11-05T09:00:00Z")),
    event("later-today", utc("2026-11-04T18:00:00Z")),
    event("already-ended", utc("2026-11-04T08:00:00Z")),
    event("ongoing", utc("2026-11-04T11:30:00Z"), utc("2026-11-04T12:30:00Z")),
  ];

  assert.deepEqual(
    upcomingEvents(events, now).map((item) => item.id),
    ["ongoing", "later-today", "tomorrow", "next-week"],
  );
});

test("upcomingEvents sorts all-day events before timed events on the same day", () => {
  const now = utc("2026-11-04T00:00:00Z");
  const allDay = event("all-day", utc("2026-11-04T00:00:00Z"), utc("2026-11-05T00:00:00Z"));
  allDay.allDay = true;
  const timed = event("timed", utc("2026-11-04T09:00:00Z"));
  assert.deepEqual(
    upcomingEvents([timed, allDay], now).map((item) => item.id),
    ["all-day", "timed"],
  );
});

test("the Events heading names a future event's date instead of today", () => {
  const now = utc("2026-11-04T12:00:00Z");
  assert.equal(eventDateHeading(null, now, "UTC"), "TODAY");
  assert.equal(eventDateHeading({ startsAt: utc("2026-11-04T18:00:00Z") }, now, "UTC"), "TODAY");
  assert.equal(eventDateHeading({ startsAt: utc("2026-11-05T09:00:00Z") }, now, "UTC"), "TOMORROW");
  assert.equal(
    eventDateHeading({ startsAt: utc("2026-11-11T09:00:00Z") }, now, "UTC"),
    "WED, 11 NOV",
  );
  assert.equal(
    eventDateHeading({ startsAt: utc("2026-11-11T09:00:00Z") }, now, "UTC"),
    formatEventDate(utc("2026-11-11T09:00:00Z"), "UTC"),
  );
});

test("day boundaries follow the supplied timezone", () => {
  const now = utc("2026-11-04T23:30:00Z");
  const laterTonight = { startsAt: utc("2026-11-05T10:00:00Z") };
  // 23:30 UTC is already 00:30 on 5 Nov in Berlin.
  assert.equal(sameLocalDay(now, laterTonight.startsAt, "Europe/Berlin"), true);
  assert.equal(eventDateHeading(laterTonight, now, "Europe/Berlin"), "TODAY");
  assert.equal(eventDateHeading(laterTonight, now, "UTC"), "TOMORROW");
  // 02:00 UTC on 5 Nov is still 4 Nov in Los Angeles.
  const west = { startsAt: utc("2026-11-05T02:00:00Z") };
  assert.equal(sameLocalDay(now, west.startsAt, "America/Los_Angeles"), true);
  assert.equal(eventDateHeading(west, now, "America/Los_Angeles"), "TODAY");
  assert.equal(eventDateHeading(west, now, "UTC"), "TOMORROW");
});
