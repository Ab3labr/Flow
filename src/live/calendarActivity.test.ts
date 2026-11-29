import assert from "node:assert/strict";
import { test } from "node:test";
import { buildCalendarActivity, buildReminderActivity } from "./calendarActivity.ts";
import { LIVE_PRIORITIES } from "./priorities.ts";
import type { CalendarEventView, CalendarReminder } from "../services/types.ts";

function event(overrides: Partial<CalendarEventView> = {}): CalendarEventView {
  return {
    id: "event-1",
    accountId: "local",
    calendarId: "local",
    title: "Design review",
    detail: "Review the prototype",
    time: "09:00 - 09:30",
    startsAt: 1_800_000_000_000,
    endsAt: 1_800_000_300_000,
    allDay: false,
    timezone: "UTC",
    color: "#a970ff",
    location: null,
    meetingUrl: "https://meet.google.com/abc",
    meetingProvider: "googleMeet",
    status: "confirmed",
    live: false,
    isEditable: true,
    recurrence: { seriesId: null, recurrenceId: null, isException: false },
    ...overrides,
  };
}

const reminder: CalendarReminder = {
  eventId: "event-1",
  title: "Design review",
  startsAt: 1_800_000_000_000,
  activityId: "meeting",
};

test("no next event produces no calendar activity", () => {
  assert.equal(buildCalendarActivity(null), null);
});

test("next event is a persistent expandable calendar activity with a stable renderer", () => {
  const first = buildCalendarActivity(event());
  const second = buildCalendarActivity(event({ title: "Different title" }));

  assert.ok(first);
  assert.equal(first.id, "calendar-upcoming");
  assert.equal(first.kind, "calendar");
  assert.equal(first.mode, "persistent");
  assert.equal(first.priority, 30);
  assert.equal(first.priority, LIVE_PRIORITIES.calendarUpcoming);
  assert.equal(first.hover, "expand");
  assert.equal(first.expandTab, "calendar");
  assert.equal(typeof first.render, "function");
  assert.equal(first.render, second?.render);
});

test("reminder activity is the existing transient meeting slot", () => {
  let joined = 0;
  const activity = buildReminderActivity(reminder, event(), () => {
    joined += 1;
  });

  assert.ok(activity);
  assert.equal(activity.id, "meeting");
  assert.equal(activity.kind, "meeting");
  assert.equal(activity.mode, "transient");
  assert.equal(activity.ttlMs, 6_000);
  assert.equal(activity.priority, LIVE_PRIORITIES.meetingReminder);
  assert.equal(activity.priority, 80);
  assert.equal(activity.label, "Design review in 5 min");
  assert.equal(activity.actions?.length, 1);
  activity.actions?.[0].onClick();
  assert.equal(joined, 1);
});

test("null reminder clears the meeting activity", () => {
  assert.equal(buildReminderActivity(null, event()), null);
});

test("reminder without a meeting URL omits the Join action", () => {
  const activity = buildReminderActivity(reminder, event({ meetingUrl: null }), () => {});
  assert.ok(activity);
  assert.equal(activity.actions, undefined);
});

test("reminder with a non-HTTPS URL omits the Join action", () => {
  const activity = buildReminderActivity(reminder, event({ meetingUrl: "http://example.com" }), () => {});
  assert.ok(activity);
  assert.equal(activity.actions, undefined);
});

test("reminder with an unknown event omits the Join action", () => {
  const activity = buildReminderActivity(reminder, null, () => {});
  assert.ok(activity);
  assert.equal(activity.actions, undefined);
});
