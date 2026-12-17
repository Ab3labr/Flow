import assert from "node:assert/strict";
import { test } from "node:test";
import { createNoteSession } from "./noteSession.ts";

function makeService() {
  const notes = new Map<string, { id: string; title: string; body: string; modifiedMs: number }>();
  let seq = 0;
  return {
    notes,
    async get(id: string) {
      const note = notes.get(id);
      if (!note) throw new Error("missing");
      return { ...note };
    },
    async save(id: string | null, title: string, body: string) {
      const existing = id ? notes.get(id) : null;
      const next = {
        id: existing?.id ?? id ?? `note-${++seq}`,
        title,
        body,
        modifiedMs: 1000 + seq,
      };
      notes.set(next.id, next);
      return { id: next.id, modifiedMs: next.modifiedMs };
    },
  };
}

test("fresh session starts empty and does not restore a previous note", async () => {
  const service = makeService();
  service.notes.set("old", { id: "old", title: "Old", body: "stale", modifiedMs: 1 });

  const session = createNoteSession({
    getSettings: () => ({ notesLastId: "old", notesLastEditedMs: Date.now(), notesNewAfterMinutes: 720 }),
    persist: () => {
      throw new Error("should not persist note pointers");
    },
    service,
    now: () => Date.now(),
  });

  await session.openForTab();
  const snap = session.getSnapshot();
  assert.equal(snap.id, null);
  assert.equal(snap.title, "");
  assert.equal(snap.body, "");
});

test("note content survives tab switches and repeated opens in the same session", async () => {
  const service = makeService();
  const session = createNoteSession({
    getSettings: () => ({ notesLastId: null, notesLastEditedMs: 0, notesNewAfterMinutes: 720 }),
    persist: () => undefined,
    service,
    now: () => 100,
    autosaveMs: 10_000,
  });

  await session.openForTab();
  session.update({ title: "Draft", body: "hello" });
  await session.flush();

  // Simulate Notes -> Home -> Notes (component remount calls openForTab again).
  await session.openForTab();
  const snap = session.getSnapshot();
  assert.equal(snap.title, "Draft");
  assert.equal(snap.body, "hello");
  assert.equal(snap.id, "note-1");
});

test("new session object starts empty even when service still has in-memory data", async () => {
  const service = makeService();
  const first = createNoteSession({
    getSettings: () => ({ notesLastId: null, notesLastEditedMs: 0, notesNewAfterMinutes: 720 }),
    persist: () => undefined,
    service,
    now: () => 100,
    autosaveMs: 10_000,
  });
  await first.openForTab();
  first.update({ title: "Old session", body: "text" });
  await first.flush();
  assert.equal(service.notes.size, 1);

  // A fresh launch creates a fresh session object; it must not restore.
  const second = createNoteSession({
    getSettings: () => ({ notesLastId: "note-1", notesLastEditedMs: 100, notesNewAfterMinutes: 720 }),
    persist: () => undefined,
    service,
    now: () => 200,
    autosaveMs: 10_000,
  });
  await second.openForTab();
  const snap = second.getSnapshot();
  assert.equal(snap.id, null);
  assert.equal(snap.title, "");
  assert.equal(snap.body, "");
});

test("noteDeleted does not resurrect old text and keeps unsaved draft safe", async () => {
  const service = makeService();
  const session = createNoteSession({
    getSettings: () => ({ notesLastId: null, notesLastEditedMs: 0, notesNewAfterMinutes: 720 }),
    persist: () => undefined,
    service,
    now: () => 100,
    autosaveMs: 10_000,
  });
  await session.openForTab();
  session.update({ title: "A", body: "B" });
  await session.flush();
  session.noteDeleted("note-1");
  const snap = session.getSnapshot();
  // Text remains as a draft in this session (no data loss) but it is no longer
  // tied to a deleted persisted id.
  assert.equal(snap.id, null);
  assert.equal(snap.body, "B");
});