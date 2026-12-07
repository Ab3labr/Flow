import assert from "node:assert/strict";
import { test } from "node:test";
import { createMockCalendarReadService } from "./mockCalendarReadService.ts";
import type { CalendarSnapshot } from "./types.ts";

test("getState returns demo accounts and events in snapshot shape", async () => {
  const snapshot = await createMockCalendarReadService().getState();

  assert.equal(snapshot.accounts.length, 2);
  assert.deepEqual(
    snapshot.accounts.map((account) => account.id),
    ["google-work", "outlook-work"],
  );
  assert.deepEqual(
    snapshot.accounts[0].calendars.map((calendar) => calendar.id),
    ["google-work-primary"],
  );
  assert.equal(snapshot.accounts[0].calendars[0].visible, true);

  assert.deepEqual(
    snapshot.events.map((event) => event.id),
    ["design-review", "product-sync", "focus-time"],
  );
  assert.equal(snapshot.events[0].meetingProvider, "googleMeet");
  assert.equal(snapshot.events[0].meetingUrl, "https://meet.google.com/notch-review");
  assert.equal(snapshot.events[1].meetingProvider, "teams");
  assert.equal(snapshot.events[2].meetingProvider, null);
  for (const event of snapshot.events) {
    assert.equal(typeof event.detail, "string");
    assert.equal(typeof event.time, "string");
    assert.ok(event.endsAt > event.startsAt);
    assert.equal(event.isEditable, true);
  }
  assert.equal(snapshot.nextEvent?.id, "design-review");
  assert.deepEqual(snapshot.storageErrors, []);
});

test("mutations update the in-memory snapshot and notify subscribers", async () => {
  const service = createMockCalendarReadService();
  const seen: CalendarSnapshot[] = [];
  service.subscribe((snapshot) => seen.push(snapshot));

  const now = Date.now();
  await service.addEvent({
    title: "New event",
    startMs: now + 60 * 60_000,
    endMs: now + 2 * 60 * 60_000,
    description: "Created in the mock adapter",
    location: null,
  });
  let snapshot = await service.getState();
  const added = snapshot.events.find((event) => event.title === "New event");
  assert.ok(added);
  assert.equal(snapshot.events.length, 4);

  await service.updateEvent(added!.id, {
    title: "Renamed event",
    startMs: added!.startsAt,
    endMs: added!.endsAt,
  });
  snapshot = await service.getState();
  assert.equal(snapshot.events.find((event) => event.id === added!.id)?.title, "Renamed event");

  await service.deleteEvent(added!.id);
  snapshot = await service.getState();
  assert.equal(snapshot.events.length, 3);
  assert.equal(snapshot.events.some((event) => event.id === added!.id), false);
  assert.equal(seen.length, 3);
});

test("visibility setters update snapshot calendar visibility", async () => {
  const service = createMockCalendarReadService();

  await service.setAccountVisible("google-work", false);
  let snapshot = await service.getState();
  assert.equal(snapshot.accounts[0].calendars[0].visible, false);
  assert.equal(snapshot.events.some((event) => event.accountId === "google-work"), false);

  await service.setAccountVisible("google-work", true);
  await service.setCalendarVisible("google-work", "google-work-primary", false);
  snapshot = await service.getState();
  assert.equal(snapshot.accounts[0].calendars[0].visible, false);
  assert.equal(snapshot.events.some((event) => event.accountId === "google-work"), false);
});

test("subscribeReminder returns an unsubscribe function", async () => {
  const service = createMockCalendarReadService();
  const received: unknown[] = [];
  const unsubscribe = service.subscribeReminder((reminder) => received.push(reminder));

  assert.equal(typeof unsubscribe, "function");
  unsubscribe();
  assert.deepEqual(received, []);
});
