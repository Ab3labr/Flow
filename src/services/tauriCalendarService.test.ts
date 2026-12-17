import assert from "node:assert/strict";
import { test } from "node:test";
import type {
  CalendarReminder,
  CalendarService,
  CalendarSnapshot,
  LocalEventDraft,
} from "./types.ts";
import { createTauriCalendarService, selectCalendarReadService } from "./tauriCalendarService.ts";

type InvokeCall = { command: string; args?: Record<string, unknown> };
type InvokeFn = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
type AnyHandler = (event: { payload: unknown }) => void;
type ListenFn = <T>(event: string, handler: (event: { payload: T }) => void) => Promise<() => void>;

function snapshot(title: string): CalendarSnapshot {
  return {
    accounts: [
      {
        id: "local",
        status: "synced",
        lastSyncedAt: null,
        error: null,
        calendars: [{ id: "local", name: "Local calendar", color: "#ff0000", visible: true }],
      },
    ],
    events: [
      {
        id: `event-${title}`,
        accountId: "local",
        calendarId: "local",
        title,
        detail: "9:00 AM",
        time: "9:00 AM",
        startsAt: 1_800_000_000_000,
        endsAt: 1_800_000_300_000,
        allDay: false,
        timezone: "America/New_York",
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
      },
    ],
    nextEvent: null,
    storageErrors: [],
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function makeHarness(responses: Record<string, unknown> = {}) {
  const calls: InvokeCall[] = [];
  const listeners = new Map<string, AnyHandler>();
  const registrations: Promise<unknown>[] = [];

  const invoke: InvokeFn = async <T>(command: string, args?: Record<string, unknown>) => {
    calls.push({ command, args });
    if (!(command in responses)) {
      throw new Error(`Unexpected command: ${command}`);
    }
    const value = responses[command];
    if (value instanceof Promise) return (await value) as T;
    return value as T;
  };

  const listen: ListenFn = async <T>(event: string, handler: (event: { payload: T }) => void) => {
    listeners.set(event, handler as AnyHandler);
    return () => {
      listeners.delete(event);
    };
  };

  const service = createTauriCalendarService({
    invoke,
    listen,
    tzId: () => "America/New_York",
    registerListener: (registration) => {
      registrations.push(registration);
      return registration;
    },
  });

  return {
    service,
    calls,
    listeners,
    registrations,
    emit(event: string, payload: unknown) {
      const handler = listeners.get(event);
      if (!handler) throw new Error(`No listener for ${event}`);
      handler({ payload });
    },
  };
}

test("getState registers listeners, forwards the browser timezone once, and caches the snapshot", async () => {
  const first = snapshot("first");
  const h = makeHarness({ calendar_get_state: first });

  assert.deepEqual(await h.service.getState(), first);
  assert.deepEqual(await h.service.getState(), first);

  assert.deepEqual(h.calls, [
    { command: "calendar_get_state", args: { tzId: "America/New_York" } },
  ]);
  assert.equal(h.listeners.has("calendar-changed"), true);
  assert.equal(h.listeners.has("calendar-reminder"), true);
  assert.equal(h.registrations.length, 2);
});

test("subscribing alone registers listeners and receives change events", async () => {
  const h = makeHarness();
  const seen: CalendarSnapshot[] = [];
  const next = snapshot("subscriber");

  h.service.subscribe((value) => seen.push(value));
  h.service.subscribeReminder(() => {});
  await Promise.all(h.registrations);

  assert.equal(h.listeners.has("calendar-changed"), true);
  assert.equal(h.listeners.has("calendar-reminder"), true);
  h.emit("calendar-changed", next);
  assert.deepEqual(seen, [next]);
});

test("calendar read service selection chooses mock in mock mode and Tauri otherwise", () => {
  const mock = { marker: "mock" } as unknown as CalendarService;
  const real = { marker: "real" } as unknown as CalendarService;

  assert.equal(selectCalendarReadService(true, mock, real), mock);
  assert.equal(selectCalendarReadService(false, mock, real), real);
});

test("calendar mutations invoke the expected command and publish the returned snapshot", async () => {
  const draft: LocalEventDraft = {
    title: "Standup",
    startMs: 1_800_000_000_000,
    endMs: 1_800_000_300_000,
    allDay: false,
    description: null,
    location: null,
  };
  const cases: {
    name: string;
    run: (service: ReturnType<typeof createTauriCalendarService>) => Promise<void>;
    command: string;
    args: Record<string, unknown>;
  }[] = [
    {
      name: "addEvent",
      run: (service) => service.addEvent(draft),
      command: "calendar_add_event",
      args: { input: draft },
    },
    {
      name: "updateEvent",
      run: (service) => service.updateEvent("event-1", draft),
      command: "calendar_update_event",
      args: { id: "event-1", input: draft },
    },
    {
      name: "deleteEvent",
      run: (service) => service.deleteEvent("event-1"),
      command: "calendar_delete_event",
      args: { id: "event-1" },
    },
    {
      name: "setAccountVisible",
      run: (service) => service.setAccountVisible("local", false),
      command: "calendar_set_account_visible",
      args: { id: "local", visible: false },
    },
    {
      name: "setCalendarVisible",
      run: (service) => service.setCalendarVisible("local", "work", true),
      command: "calendar_set_calendar_visible",
      args: { accountId: "local", calendarId: "work", visible: true },
    },
    {
      name: "refresh",
      run: (service) => service.refresh(),
      command: "calendar_refresh",
      args: {},
    },
  ];

  for (const item of cases) {
    const next = snapshot(item.name);
    const h = makeHarness({ [item.command]: next });
    const seen: CalendarSnapshot[] = [];
    h.service.subscribe((value) => seen.push(value));

    await item.run(h.service);

    assert.deepEqual(h.calls, [{ command: item.command, args: item.args }], item.name);
    assert.deepEqual(seen, [next], item.name);
  }
});

test("a change event arriving before its command response notifies only once", async () => {
  const next = snapshot("from-event");
  const pending = deferred<CalendarSnapshot>();
  const h = makeHarness({ calendar_add_event: pending.promise });
  const seen: CalendarSnapshot[] = [];
  h.service.subscribe((value) => seen.push(value));

  const mutation = h.service.addEvent({
    title: "Standup",
    startMs: 1,
    endMs: 2,
  });
  h.emit("calendar-changed", next);
  pending.resolve(next);
  await mutation;

  assert.deepEqual(seen, [next]);
});

test("duplicate and delayed change events never notify twice or regress to an older snapshot", async () => {
  const first = snapshot("first");
  const second = snapshot("second");
  const h = makeHarness({
    calendar_add_event: first,
    calendar_delete_event: second,
  });
  const seen: CalendarSnapshot[] = [];
  h.service.subscribe((value) => seen.push(value));

  await h.service.addEvent({ title: "first", startMs: 1, endMs: 2 });
  h.emit("calendar-changed", first);
  await h.service.deleteEvent("event-first");
  h.emit("calendar-changed", second);
  h.emit("calendar-changed", first);

  assert.deepEqual(seen, [first, second]);
});

test("snapshot-producing commands are serialized in issue order", async () => {
  const first = deferred<CalendarSnapshot>();
  const second = deferred<CalendarSnapshot>();
  const firstSnapshot = snapshot("first");
  const secondSnapshot = snapshot("second");
  const h = makeHarness({
    calendar_add_event: first.promise,
    calendar_delete_event: second.promise,
  });
  const seen: CalendarSnapshot[] = [];
  h.service.subscribe((value) => seen.push(value));

  const add = h.service.addEvent({ title: "first", startMs: 1, endMs: 2 });
  const remove = h.service.deleteEvent("event-first");

  // Listener registration is async; both commands are queued before it settles.
  await Promise.all(h.registrations);
  await new Promise<void>((resolve) => setImmediate(resolve));
  assert.deepEqual(
    h.calls.map((call) => call.command),
    ["calendar_add_event"],
  );

  first.resolve(firstSnapshot);
  await add;
  assert.deepEqual(
    h.calls.map((call) => call.command),
    ["calendar_add_event", "calendar_delete_event"],
  );

  second.resolve(secondSnapshot);
  await remove;
  assert.deepEqual(seen, [firstSnapshot, secondSnapshot]);
});

test("calendar-reminder delivers the first candidate and the clear payload", async () => {
  const h = makeHarness({
    calendar_get_state: snapshot("reminder-setup"),
  });
  const reminders: (CalendarReminder | null)[] = [];
  h.service.subscribeReminder((value) => reminders.push(value));

  await h.service.getState();
  const candidate: CalendarReminder = {
    eventId: "event-1",
    title: "Standup",
    startsAt: 1_800_000_000_000,
    activityId: "meeting",
  };
  h.emit("calendar-reminder", candidate);
  h.emit("calendar-reminder", null);

  assert.deepEqual(reminders, [candidate, null]);
});

test("join rejects non-https URLs before invoking Rust", async () => {
  const h = makeHarness();

  await assert.rejects(h.service.join("http://example.com"), /https/);
  await assert.rejects(h.service.join("javascript:alert(1)"), /https/);
  assert.deepEqual(h.calls, []);
});

test("join forwards a valid https URL to calendar_open_url", async () => {
  const h = makeHarness({ calendar_open_url: null });

  await h.service.join("https://meet.google.com/abc");

  assert.deepEqual(h.calls, [
    {
      command: "calendar_open_url",
      args: { url: "https://meet.google.com/abc" },
    },
  ]);
});

test("importLocalIcs invokes the import command and publishes its snapshot", async () => {
  const next = snapshot("imported");
  const h = makeHarness({ calendar_import_local_ics: next });
  const seen: CalendarSnapshot[] = [];
  h.service.subscribe((value) => seen.push(value));

  await h.service.importLocalIcs();

  assert.deepEqual(h.calls, [{ command: "calendar_import_local_ics", args: {} }]);
  assert.deepEqual(seen, [next]);
});

test("removeLocalImport invokes the remove command with the calendar id", async () => {
  const next = snapshot("removed");
  const h = makeHarness({ calendar_remove_local_import: next });
  const seen: CalendarSnapshot[] = [];
  h.service.subscribe((value) => seen.push(value));

  await h.service.removeLocalImport("ics-import-2");

  assert.deepEqual(h.calls, [
    {
      command: "calendar_remove_local_import",
      args: { calendarId: "ics-import-2" },
    },
  ]);
  assert.deepEqual(seen, [next]);
});

test("import and remove failures reject without publishing a snapshot", async () => {
  const cases = [
    {
      name: "importLocalIcs",
      run: (service: CalendarService) => service.importLocalIcs(),
      command: "calendar_import_local_ics",
      message: "Import failed",
    },
    {
      name: "removeLocalImport",
      run: (service: CalendarService) => service.removeLocalImport("ics-import-1"),
      command: "calendar_remove_local_import",
      message: "Remove failed",
    },
  ] as const;

  for (const item of cases) {
    const h = makeHarness({
      [item.command]: Promise.reject(new Error(item.message)),
    });
    const seen: CalendarSnapshot[] = [];
    h.service.subscribe((value) => seen.push(value));

    await assert.rejects(item.run(h.service));
    assert.deepEqual(seen, [], item.name);
  }
});

test("mock calendar service exposes the new contract without dropping legacy methods", async () => {
  const { calendarService } = await import("./mockServices.ts");

  for (const name of [
    "getState",
    "subscribe",
    "subscribeReminder",
    "refresh",
    "addEvent",
    "updateEvent",
    "deleteEvent",
    "setAccountVisible",
    "setCalendarVisible",
    "join",
    "getDefaultAccounts",
    "getProviders",
    "createAccount",
    "getToday",
    "getMeetingProvider",
  ] as const) {
    assert.equal(typeof calendarService[name], "function", name);
  }

  assert.deepEqual(await calendarService.getState(), {
    accounts: [],
    events: [],
    nextEvent: null,
    storageErrors: [],
  });
  assert.equal(typeof calendarService.subscribe(() => {}), "function");
  assert.equal(typeof calendarService.subscribeReminder(() => {}), "function");
});

/** A tiny in-memory stand-in for Rust's local calendar store. */
function makeStorageHarness() {
  const stored: CalendarSnapshot["events"] = [];
  let nextId = 1;
  let failAdd = false;

  const snap = (): CalendarSnapshot => ({
    accounts: [],
    events: stored.map((event) => ({ ...event })),
    nextEvent: stored.find((event) => event.endsAt > Date.now()) ?? null,
    storageErrors: [],
  });

  const draftEvent = (id: string, draft: LocalEventDraft): CalendarSnapshot["events"][number] => ({
    id,
    accountId: "local",
    calendarId: "local",
    title: draft.title,
    detail: draft.description ?? "",
    time: "09:00 - 09:30",
    startsAt: draft.startMs,
    endsAt: draft.endMs,
    allDay: draft.allDay ?? false,
    timezone: "America/New_York",
    color: "#ff0000",
    location: draft.location ?? null,
    meetingUrl: null,
    meetingProvider: null,
    status: "confirmed",
    live: false,
    isEditable: true,
    recurrence: { seriesId: null, recurrenceId: null, isException: false },
  });

  const invoke: InvokeFn = async <T>(command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "calendar_get_state":
      case "calendar_refresh":
        return snap() as T;
      case "calendar_add_event": {
        if (failAdd) throw new Error("disk full");
        const draft = args?.input as LocalEventDraft;
        stored.push(draftEvent(`event-${nextId++}`, draft));
        return snap() as T;
      }
      case "calendar_update_event": {
        const id = args?.id as string;
        const draft = args?.input as LocalEventDraft;
        const index = stored.findIndex((event) => event.id === id);
        if (index < 0) throw new Error("missing");
        stored[index] = draftEvent(id, draft);
        return snap() as T;
      }
      case "calendar_delete_event": {
        const id = args?.id as string;
        const index = stored.findIndex((event) => event.id === id);
        if (index < 0) throw new Error("missing");
        stored.splice(index, 1);
        return snap() as T;
      }
      default:
        throw new Error(`Unexpected command: ${command}`);
    }
  };

  const makeService = () =>
    createTauriCalendarService({
      invoke,
      listen: async () => () => {},
      tzId: () => "America/New_York",
      registerListener: (registration) => registration,
    });

  return {
    makeService,
    setFailAdd(value: boolean) {
      failAdd = value;
    },
  };
}

test("a created event displays immediately and survives a restart, edit and delete", async () => {
  const storage = makeStorageHarness();
  const service = storage.makeService();
  const seen: CalendarSnapshot[] = [];
  service.subscribe((value) => seen.push(value));

  const startMs = Date.now() + 7 * 86_400_000;
  await service.addEvent({
    title: "Future planning",
    startMs,
    endMs: startMs + 30 * 60_000,
    allDay: false,
    description: null,
    location: null,
  });

  assert.equal(seen.at(-1)?.events[0]?.title, "Future planning");
  assert.equal(seen.at(-1)?.events[0]?.startsAt, startMs);
  // A future date is kept exactly; it is not collapsed into today.
  assert.equal(new Date(seen.at(-1)!.events[0].startsAt).getTime(), startMs);

  // A fresh service over the same storage is the app-reload path.
  const reloaded = storage.makeService();
  const afterReload = await reloaded.getState();
  assert.equal(afterReload.events.length, 1);
  assert.equal(afterReload.events[0].title, "Future planning");

  await reloaded.updateEvent(afterReload.events[0].id, {
    title: "Future planning (edited)",
    startMs,
    endMs: startMs + 45 * 60_000,
    allDay: false,
    description: null,
    location: null,
  });
  const afterEdit = await storage.makeService().getState();
  assert.equal(afterEdit.events[0].title, "Future planning (edited)");
  assert.equal(afterEdit.events[0].endsAt, startMs + 45 * 60_000);

  await reloaded.deleteEvent(afterEdit.events[0].id);
  const afterDelete = await storage.makeService().getState();
  assert.deepEqual(afterDelete.events, []);
});

test("a rejected save publishes nothing and never looks successful", async () => {
  const storage = makeStorageHarness();
  const service = storage.makeService();
  const seen: CalendarSnapshot[] = [];
  service.subscribe((value) => seen.push(value));
  storage.setFailAdd(true);

  await assert.rejects(
    service.addEvent({
      title: "Will fail",
      startMs: Date.now(),
      endMs: Date.now() + 60_000,
    }),
    /disk full/,
  );

  assert.deepEqual(seen, []);
  assert.deepEqual((await storage.makeService().getState()).events, []);
});
