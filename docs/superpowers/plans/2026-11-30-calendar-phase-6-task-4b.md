# Calendar Phase 6 Task 4B Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Wire the existing Calendar UI and compact bar to the 4A calendar read model, using Rust as the only real data source while preserving mock mode and the approved visuals.

**Architecture:** React consumes `calendarReadService` through one `useCalendarEvents()` hook. Real mode delegates every read, mutation, visibility change, reminder subscription, and meeting action to the existing Tauri service. Mock mode uses a separate adapter that projects the existing demo fixtures into the same contract; no 4A service implementation changes. Existing components keep their classes, dimensions, copy, and animations; only data sources and required real actions change.

**Tech Stack:** React 19 + TypeScript + Tailwind CSS v4 + Motion; Node test runner with jsdom/Vite SSR for component tests; Tauri 2 service boundary from Task 4A.

**Spec:** `docs/superpowers/plans/2026-11-25-calendar-phase-6.md`, Task 4 (lines 598–684). 4A implementation is commit `41b9baf`.

## Global Constraints

- Task 4B only. Do not start Task 5 (`.ics` import), remote feeds, OAuth, provider APIs in React, or a month grid.
- Do not modify Rust, `src/services/tauriCalendarService.ts`, `src/services/types.ts`, or unrelated features unless a verified defect is reported first.
- Rust remains authoritative. No second frontend calendar store in real mode.
- Preserve existing visuals, proportions, colors, copy, and animations unless a real feature requires a change.
- Keep `VITE_USE_MOCK=1` and plain-browser development working with the current demo data.
- No new dependencies.
- No network access from React. Join uses `calendarReadService.join(url)` only; the service/Rust boundary rejects non-HTTPS URLs.
- Never log event titles, note bodies, URLs, file contents, or personal data.
- Update `docs/PROGRESS.md` only after all Phase 6B acceptance criteria are complete.
- One final commit for Task 4B.

## Approved Rulings

- **4A mock gap:** `mock.calendarService.getState()` is empty and its mutations are no-ops. Add `createMockCalendarReadService()` from existing fixtures; change only `index.ts` selection in real service wiring.
- **DTO gap:** `CalendarSnapshot.accounts` has no account-level `visible` field and no account name/email/provider. Settings/Calendar rows use `CalendarRuntimeInfo.visible` and `setCalendarVisible(accountId, calendarId, visible)`; derive display name/color from calendar info and account id. Do not change Rust, the 4A service, or `types.ts`.
- **Reminder payload:** Rust sends only `eventId`, `title`, `startsAt`, and `activityId: "meeting"`. Resolve the meeting URL/provider from the matching `CalendarEventView` in the current snapshot; omit Join when absent.
- **All-day drafts:** convert a date-only editor value to UTC midnight for `startMs` and the exclusive next-day UTC midnight for `endMs`; Rust `LocalEventDraft` derives all-day dates from UTC calendar dates.
- **Storage errors:** render one compact, non-sensitive row per `CalendarRuntimeError`; never render file contents, URLs, or event/note text.

## File Structure

- Create `src/services/mockCalendarReadService.ts`: mock `CalendarService` adapter over existing demo fixtures.
- Create `src/services/mockCalendarReadService.test.ts`: mock adapter contract tests.
- Create `src/services/calendarFormat.ts`: pure date/time/provider/storage-error helpers.
- Create `src/services/calendarFormat.test.ts`: formatter tests.
- Create `src/live/useCalendarEvents.ts`: snapshot subscription hook and today/next selection.
- Create `src/live/calendarActivity.ts`: persistent next-event activity and reminder/meeting activity builders.
- Create `src/live/calendarActivity.test.ts`: activity tests.
- Create `src/components/CalendarEventEditor.tsx`: overlay reusing existing pill/input styling for add/edit/delete.
- Create `src/components/CalendarView.test.ts`: jsdom/Vite SSR component tests for CalendarView and editor wiring.
- Modify `src/services/index.ts`: select the mock adapter in mock mode; keep `calendarService` legacy facade untouched.
- Modify `src/live/priorities.ts`: add `calendarUpcoming` between music and timer.
- Modify `src/components/Notch.tsx`, `CalendarView.tsx`, `EventCard.tsx`, `CalendarConnect.tsx`, `SettingsView.tsx`: data/action wiring only.
- Modify `package.json`: register the three new test files.
- Modify `docs/PROGRESS.md`: only in the final verification task, and only if Phase 6B acceptance is genuinely complete.

## Review Focus

- **No accounts / empty day / storage errors:** both storage errors must be visible independently and the empty day must not look like a crash — pinned by `CalendarView.test.ts` and `calendarFormat.test.ts`.
- **All-day, floating, live, and 12/24-hour time:** display must follow Rust-derived instants and `allDay`, never wall-clock guessing — pinned by `calendarFormat.test.ts`.
- **Rust reminders:** first candidate appears once, `null` clears it, and a stale event cannot re-add a deleted meeting — pinned by `calendarActivity.test.ts` plus Notch wiring review.
- **Meeting actions:** Join only appears with a resolved HTTPS meeting URL and routes through the 4A service — pinned by `CalendarView.test.ts` and service tests already in `tauriCalendarService.test.ts`.
- **Mock/real parity:** mock mode keeps current demo accounts/events; real mode has no calls to legacy mock-only methods — pinned by `mockCalendarReadService.test.ts`, `tsc`, and full diff review.

---

### Task 1: Mock read adapter and service selection

**Files:**
- Create: `src/services/mockCalendarReadService.ts`
- Test: `src/services/mockCalendarReadService.test.ts`
- Modify: `src/services/index.ts`

**Interfaces:**
- Consumes: `calendarService.getDefaultAccounts()`, `getToday()`, `getMeetingProvider()` from `src/services/mockServices.ts`; `CalendarService`, `CalendarSnapshot`, `CalendarEventView`, `CalendarAccountState` from `src/services/types.ts`.
- Produces: `createMockCalendarReadService(): CalendarService`.
- `index.ts`: `calendarReadService = isMockMode ? createMockCalendarReadService() : tauriCalendarService`; legacy `calendarService` export remains `mock.calendarService`.

**Steps:**
- [ ] **Step 1: Write failing tests** in `mockCalendarReadService.test.ts`:
  - `getState returns demo accounts and events in snapshot shape`
  - `mutations update the in-memory snapshot and notify subscribers`
  - `visibility setters update snapshot calendar visibility`
  - `subscribeReminder returns an unsubscribe function`
- [ ] **Step 2: Run `node --test src/services/mockCalendarReadService.test.ts` and confirm failure** (missing module).
- [ ] **Step 3: Implement `createMockCalendarReadService()`** by projecting legacy demo accounts/events into `CalendarEventView` objects, publishing after each mutation, and keeping no persistence.
- [ ] **Step 4: Update `index.ts` selection** as specified; do not edit 4A service files.
- [ ] **Step 5: Run the focused test and `pnpm exec tsc --noEmit`; expected PASS/clean.**

---

### Task 2: Calendar formatting helpers

**Files:**
- Create: `src/services/calendarFormat.ts`
- Test: `src/services/calendarFormat.test.ts`

**Interfaces:**
- Consumes: `CalendarEventView`, `CalendarRuntimeError`, `MeetingProvider` from `src/services/types.ts`.
- Produces:
  - `formatEventDate(now: Date | number, timeZone?: string): string`
  - `formatEventTime(event: Pick<CalendarEventView, "startsAt" | "endsAt" | "allDay" | "time">, options?: { hour12?: boolean; timeZone?: string }): string`
  - `formatMeetingProvider(provider: MeetingProvider | null): string | null`
  - `meetingMark(provider: MeetingProvider | null): string | null`
  - `storageErrorCopy(error: CalendarRuntimeError): string`
  - `eventsForToday(events: CalendarEventView[], now?: Date | number, timeZone?: string): CalendarEventView[]`

**Steps:**
- [ ] **Step 1: Write failing tests** for exact outputs: `WED, 4 NOV` for a fixed instant; `All day`; 12-hour `9:00 – 10:00 AM`; 24-hour `09:00 - 10:00`; `Google Meet`/`G`, `Zoom`/`Z`, `Teams`/`T`, `Webex`/`W`, `null`; one generic message containing only the error code/file name; and that `eventsForToday` keeps local-calendar-day events in existing order.
- [ ] **Step 2: Run `node --test src/services/calendarFormat.test.ts` and confirm failure.**
- [ ] **Step 3: Implement pure helpers** with `Intl.DateTimeFormat`; prefer Rust `event.time` for all-day and use `startsAt`/`endsAt` for timed labels.
- [ ] **Step 4: Run the focused test; expected PASS.**
- [ ] **Step 5: Register the test in `package.json`.**

---

### Task 3: Compact calendar activities

**Files:**
- Create: `src/live/calendarActivity.ts`
- Test: `src/live/calendarActivity.test.ts`
- Modify: `src/live/priorities.ts`

**Interfaces:**
- Consumes: `CalendarEventView`, `CalendarReminder` from `src/services/types.ts`; `LiveActivity` from `src/live/types.ts`.
- Produces:
  - `buildCalendarActivity(nextEvent: CalendarEventView | null): LiveActivity | null`
  - `buildReminderActivity(reminder: CalendarReminder | null, event: CalendarEventView | null, onJoin?: () => void): LiveActivity | null`
  - `LIVE_PRIORITIES.calendarUpcoming = 30`

**Steps:**
- [ ] **Step 1: Write failing tests:** no next event returns `null`; next event returns id `calendar-upcoming`, priority `30`, mode `persistent`, `hover: "expand"`, `expandTab: "calendar"`, and repeated calls produce the same `render` identity; reminder candidate returns id `meeting`, priority `80`, transient with 6 s TTL; `null` reminder returns `null`; no meeting URL omits Join action.
- [ ] **Step 2: Run `node --test src/live/calendarActivity.test.ts` and confirm failure.**
- [ ] **Step 3: Implement the builders** and add the priority. Use a module-level render function or memoized renderer so repeated builds do not churn `sameActivity`.
- [ ] **Step 4: Run the focused test; expected PASS.**
- [ ] **Step 5: Register the test in `package.json`.**

---

### Task 4: Read-model hook

**Files:**
- Create: `src/live/useCalendarEvents.ts`

**Interfaces:**
- Consumes: `calendarReadService`, `CalendarSnapshot`, `CalendarEventView` from `src/services/index.ts`.
- Produces: `useCalendarEvents(service: CalendarService = calendarReadService): { snapshot: CalendarSnapshot | null; events: CalendarEventView[]; nextEvent: CalendarEventView | null; refresh: () => Promise<void> }`.

**Steps:**
- [ ] **Step 1: Implement the hook** with `useState`/`useEffect`: subscribe first, then call `getState()`; unsubscribe on cleanup; keep the service snapshot as the only state; derive today's events with `eventsForToday`.
- [ ] **Step 2: Ensure `refresh()` delegates to the service** and does not locally mutate events.
- [ ] **Step 3: Run `pnpm exec tsc --noEmit`; expected clean.**

---

### Task 5: Event editor and CalendarView wiring

**Files:**
- Create: `src/components/CalendarEventEditor.tsx`
- Test: `src/components/CalendarView.test.ts`
- Modify: `src/components/CalendarView.tsx`, `src/components/EventCard.tsx`, `src/components/CalendarConnect.tsx`, `src/components/SettingsView.tsx`, `package.json`

**Interfaces:**
- Consumes: `CalendarSnapshot`, `CalendarEventView`, `CalendarRuntimeInfo`, `CalendarRuntimeError`, `useCalendarEvents()` results.
- Produces:
  - `CalendarEventEditor({ open, event, onClose, onSave, onDelete })`
  - `CalendarView({ snapshot, events, onAdd, onEdit, onDelete, onToggleCalendar, onRefresh, onJoin, onCloseSheet })`

**Steps:**
- [ ] **Step 1: Write failing component tests** using the existing `NotesView.test.ts` jsdom + Vite SSR pattern:
  - `renders no-accounts state and keeps Connect calendar copy`
  - `renders empty day with No events today`
  - `renders one row per storage error with generic copy`
  - `renders all-day and live events with Rust-derived labels`
  - `keeps deterministic snapshot order`
  - `shows Join only for an HTTPS meeting URL and calls the injected join handler`
  - `opens the editor from Add, saves a LocalEventDraft, edits, deletes, and closes`
  - `real mode hides provider sign-in rows in the connect sheet`
  - `Settings calendar row toggles call setCalendarVisible`
- [ ] **Step 2: Run `node --test src/components/CalendarView.test.ts` and confirm failure.**
- [ ] **Step 3: Implement `CalendarEventEditor.tsx`** reusing existing pill/input classes; title, start/end, all-day, description, location, Save, Delete, Cancel. Validate title and end-after-start locally; all Save/Delete calls go through injected handlers.
- [ ] **Step 4: Rewire `CalendarView.tsx`** to props above; replace hardcoded date with `formatEventDate`; use `formatEventTime`, `formatMeetingProvider`, and `meetingMark`; render each storage error; keep all existing class names and heights.
- [ ] **Step 5: Rewire `EventCard.tsx`** to `CalendarEventView`, real date, working Add, and Join via `onJoin`.
- [ ] **Step 6: Rewire `CalendarConnect.tsx`** so mock mode keeps the current flow and real mode shows only local-calendar information using the same overlay styling.
- [ ] **Step 7: Rewire `SettingsView.tsx`** rows to snapshot calendars, `setCalendarVisible`, and `refresh`; hide Disconnect for local accounts.
- [ ] **Step 8: Run the focused test, `pnpm exec tsc --noEmit`, and `pnpm build`; expected PASS/clean.**
- [ ] **Step 9: Register the component test in `package.json`.**

---

### Task 6: Notch, compact bar, and Rust reminders

**Files:**
- Modify: `src/components/Notch.tsx`

**Interfaces:**
- Consumes: `useCalendarEvents()`, `buildCalendarActivity()`, `buildReminderActivity()`, `calendarReadService.subscribeReminder()`, `calendarReadService.join()`.
- Produces: no new public interface; integrates Calendar tab, Home `EventCard`, compact bar, and meeting reminders.

**Steps:**
- [ ] **Step 1: Replace legacy calendar state** (`accounts`, `getToday`, demo connect handlers) with `useCalendarEvents()`; delete `calendarService` legacy imports/calls from `Notch.tsx`.
- [ ] **Step 2: Wire CalendarView and Home EventCard** with add/edit/delete/refresh/join handlers that call `calendarReadService` only.
- [ ] **Step 3: Register/unregister `buildCalendarActivity(nextEvent)`** using the existing activity effects; honor `settings.upcomingEvent` as today.
- [ ] **Step 4: Remove the local JS reminder timer/ref effect** and subscribe to `calendarReadService.subscribeReminder`.
- [ ] **Step 5: Register/unregister `buildReminderActivity(reminder, event, onJoin)`**; resolve event from the current snapshot; clear on `null`; keep priority 80 and 6 s TTL.
- [ ] **Step 6: Run `pnpm exec tsc --noEmit` and `pnpm build`; expected clean.**

---

### Task 7: Full verification, review, docs, and commit

**Files:**
- Modify: `docs/PROGRESS.md` only if Phase 6B acceptance is complete.

**Steps:**
- [ ] **Step 1: Run `pnpm test`, `pnpm exec tsc --noEmit`, `pnpm build`, and `git diff --check`; read all output.**
- [ ] **Step 2: Dispatch a fresh independent reviewer** with the 4A base commit `41b9baf`, the full working-tree diff, and the Phase 6B acceptance criteria.
- [ ] **Step 3: Resolve Critical/Important findings** with RED→GREEN tests where testable; re-run focused and full checks.
- [ ] **Step 4: Update `docs/PROGRESS.md`** to mark Phase 6B complete only if the UI uses real local events, design is preserved, compact bar shows the next event, reminders come from Rust, Join is HTTPS-only, no provider API appears in React, and mock mode works.
- [ ] **Step 5: Commit once with message `feat(calendar): wire local calendar UI`; report the exact hash.**
