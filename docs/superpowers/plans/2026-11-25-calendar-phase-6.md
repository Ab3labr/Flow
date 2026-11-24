# Calendar Phase 6 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development with the owner-approved workflow in "Review workflow": one primary implementation agent for all tasks, plus a fresh independent reviewer after each task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build Float's provider-independent calendar engine with local events and ICS support first, while keeping Google/Microsoft OAuth adapters deferred and the React UI provider-agnostic.

**Architecture:** Rust owns persistence, normalization, recurrence expansion, sync, reminders, and all outbound network access. Settings store only persistent account/calendar preferences; runtime sync state lives in memory and is emitted to React. React consumes a read-only `CalendarSnapshot` and preserves the existing Apple-inspired notch and compact-bar UI.

**Tech Stack:** Rust/Tauri 2, serde/serde_json, existing atomic JSON storage pattern, Windows Credential Manager behind `cfg(windows)`, React 19, TypeScript, Tailwind v4, Motion, Vitest. Phase 6C uses `icalendar = "=0.17.17"` with features `parser`, `recurrence`, and `chrono-tz`, an HTTPS client with validated-IP connection pinning, and Tauri's official native file picker for local `.ics` import. Dependency changes remain part of the gated implementation tasks, not this planning step.

**Spec:** This plan's "Revised architecture" section and the owner-approved direction recorded in the session: local events and ICS first; Google/Microsoft OAuth deferred.

## Global Constraints

- Do NOT change visuals, proportions, colors, copy or animations unless broken or a real feature requires it. The design is approved.
- All data access stays behind the service layer (`src/services/*Service`): mock impl (`VITE_USE_MOCK=1`) + real impl calling Tauri commands/events.
- Windows-specific Rust must be behind `#[cfg(windows)]` with trait abstractions and mock fallbacks; it must compile/test on non-Windows.
- Commit after every phase with a clear message.
- No new dependencies without a one-line justification in `docs/DECISIONS.md`.
- No features beyond `docs/PROGRESS.md` phases, except the explicitly approved Phase 6 work.
- When blocked: record it in `docs/PROGRESS.md`, use the documented fallback, keep going.
- No server or database of its own, no account, no analytics, no telemetry, no crash reporting and no automatic update check.
- Everything the user creates stays only on their PC.
- Network access exists only for features the user turns on themselves and goes straight to the service they chose. No Float-owned server in between.
- Sending song titles, event titles, note text or any other personal content to a third party is NOT allowed except as part of an explicit user-enabled provider sync to that provider. No online lookups, no uploads, no third-party enrichment.
- The webview CSP must block all external `connect`/`font`/`img`/`script`/`frame` sources; provider HTTP must happen in Rust.
- Debug/info logging is off unless `FLOAT_DEBUG=1`; error-level logging is always recorded. Never log tokens, feed URLs, event bodies, note bodies or file contents.
- Update `docs/PRIVACY.md` inventories before every new file/store or outbound request lands.
- Keep `docs/PROGRESS.md` current as each phase completes.
- Corrupted calendar data is a recoverable error. `local.json` and `cache.json` are loaded independently; the original bytes must remain in the original file or a quarantine file, never be silently replaced with an empty file, and each failure must surface its own clear runtime error.
- Local `.ics` import uses only a user-selected file; it must not perform network requests or use Credential Manager. Each import gets a unique calendar/source ID, and imports must be removable independently without overwriting earlier imports.

## Review workflow

- Use **one primary implementation agent** for all seven tasks, resumed by session id so it retains continuity over shared models, storage, and command registration.
- After each task, dispatch a **fresh independent reviewer** with the task brief, implementer report, and diff package. The reviewer must not be a subagent of the implementation agent.
- Resolve all Critical/Important review findings before starting the next task. Record the resolution in the ledger.
- Do **not** parallelize implementation work across tasks or subagents. Shared models, persistence, and command registration are single-writer boundaries.
- A reviewer may be re-used only for a scoped re-review of fixes from the same task; every new task gets a fresh reviewer.

## Review Focus

- **Persistent metadata vs runtime state:** a sync error, status, or transient calendar error must never be written to `settings.json`. Covered by Task 1 settings serialization tests and Task 3 command tests.
- **Time fidelity across restart:** all-day dates, original RFC 5545 date/time values, offsets, timezone IDs, and recurrence identity must survive cache reload. Covered by Task 1 serde round-trip tests and Task 6 fixture tests.
- **Corrupt storage recovery:** damaged `local.json` and `cache.json` must be handled independently: original bytes preserved/quarantined, no empty replacement, separate runtime errors, and writes blocked only for the affected file. Covered by Task 2 store tests and Task 3 command tests.
- **Hostile ICS input:** `http://`, private/loopback hosts, hostile redirects, oversized bodies, timeouts, URL secrets in logs, DNS rebinding, and unsupported VTIMEZONE definitions must fail safely. Covered by Task 5 policy tests, Task 6 parser tests, and Task 7 fetch tests.
- **Reminder correctness around time changes:** startup, sleep/wake, clock jumps, timezone changes, cancellation, rescheduling, overlap, floating-time normalization, and restart behavior must not produce stale or duplicate compact-bar reminders. Covered by Task 2 reminder-state tests.
- **Next-event correctness:** cancelled, transparent/free, hidden, past, all-day, and equal-start events must produce deterministic next-event selection. Covered by Task 2 engine tests.
- **Local ICS import:** native file picker, 5 MiB cap, no network, no secret store, unique calendar/source ID per imported file, no overwrite of earlier imports, and independent removal. Covered by Task 7 import tests.

---

# Revised architecture

## A. Settings metadata vs runtime state

`settings.json` stores only stable user preferences:

```rust
pub struct CalendarAccountMeta {
    pub id: String,
    pub provider: ProviderKind,       // "local" | "ics" | "google" | "outlook"
    pub name: String,
    pub email: Option<String>,
    pub color: String,
    pub visible: bool,
    pub calendar_visibility: BTreeMap<String, bool>,
    pub calendar_names: BTreeMap<String, String>, // keyed by calendar_id; stable display labels
    pub source_ref: Option<String>,   // opaque secret-store key; never a URL or token
}
```

Runtime state is built in memory and emitted to React:

```rust
pub struct CalendarAccountState {
    pub id: String,
    pub status: SyncStatus,           // Connecting | Syncing | Synced | Error | NeedsAuth
    pub last_synced_at: Option<i64>,
    pub error: Option<String>,
    pub calendars: Vec<CalendarRuntimeInfo>,
}
```

`AppSettings` must no longer treat sync status/errors as persisted account data. Existing settings remain loadable because all fields use serde defaults and unknown legacy fields are ignored.

`calendar/cache.json` stores only durable engine data: canonical events, tombstones, sync cursors, validators, and the local-ID counter. It does not store transient status/errors.

**Corruption recovery is file-scoped and explicit.** `CalendarStore::load` loads `local.json` (local events) and `cache.json` (provider/ICS cache) independently:

- A missing file loads as an empty collection; this is not corruption.
- A corrupt/invalid `local.json` is renamed to `local.json.corrupt-<unix_nanos>` if possible, otherwise left untouched. The original bytes must remain in one of those two places; no empty `local.json` is created. The engine omits local events, keeps any valid `cache.json` events, and returns `CalendarRuntimeError { code: "local_storage_corrupt", file_name: "local.json", quarantine_file_name, message }`.
- A corrupt/invalid `cache.json` is renamed to `cache.json.corrupt-<unix_nanos>` if possible, otherwise left untouched. The original bytes must remain in one of those two places; no empty `cache.json` is created. The engine omits cached provider events, keeps any valid `local.json` events, and returns `CalendarRuntimeError { code: "provider_cache_corrupt", file_name: "cache.json", quarantine_file_name, message }`.
- If both files are corrupt, both errors are returned in `CalendarSnapshot.storage_errors`.
- Writes are blocked only for the affected file: local-event mutations fail with `StorageUnavailable` while `local.json` is corrupt; provider/ICS cache refreshes and imports fail with `StorageUnavailable` while `cache.json` is corrupt. A valid file may still be read and used.
- The app shows a controlled, non-sensitive recovery message naming the affected/quarantine file. It never deletes a quarantine file or silently retries over it. Recovery is manual: the user may inspect/restore the preserved file, then restart Float.

## B. Canonical event model vs view model

The canonical cache stores no derived display fields.

```rust
pub struct StoredCalendarEvent {
    pub id: String,                   // account:calendar:source[:recurrence]
    pub account_id: String,
    pub calendar_id: String,
    pub provider: ProviderKind,
    pub source_id: String,
    pub title: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub url: Option<String>,
    pub status: EventStatus,          // Confirmed | Tentative | Cancelled
    pub transparency: Transparency,   // Opaque | Transparent
    pub visibility: Visibility,
    pub timing: EventTiming,
    pub recurrence: RecurrenceIdentity,
    pub meeting: Option<MeetingInfo>,
    pub source_updated_at: Option<i64>,
}

pub enum EventTiming {
    Timed {
        start: EventMoment,
        end: EventMoment,
    },
    AllDay {
        start_date: NaiveDate,
        end_date_exclusive: NaiveDate,
        calendar_timezone: Option<String>,
    },
}

pub struct EventMoment {
    pub instant_ms: i64,              // normalized instant for sorting/reminders
    pub original: OriginalDateTime,   // source-preserved value
}

pub struct OriginalDateTime {
    pub raw: String,                  // exact source value, e.g. 20261125T090000, Z suffix, TZID param
    pub kind: OriginalDateTimeKind,   // Utc | NamedTz | Floating | DateOnly
    pub timezone: Option<String>,
    pub offset_minutes: Option<i32>,
}

pub struct RecurrenceIdentity {
    pub series_id: Option<String>,    // ICS UID / provider series id
    pub recurrence_id: Option<OriginalDateTime>,
    pub is_exception: bool,
    pub sequence: Option<i64>,
    pub rrule: Option<String>,
    pub rdates: Vec<String>,
    pub exdates: Vec<String>,
}
```

Derived fields are created only when emitting the snapshot:

```rust
pub struct CalendarEventView {
    pub id: String,
    pub account_id: String,
    pub calendar_id: String,
    pub title: String,
    pub detail: String,
    pub time: String,
    pub starts_at: i64,
    pub ends_at: i64,
    pub all_day: bool,
    pub timezone: Option<String>,
    pub color: String,
    pub location: Option<String>,
    pub meeting_url: Option<String>,
    pub meeting_provider: Option<MeetingProvider>,
    pub status: EventStatus,
    pub live: bool,
    pub is_editable: bool,
    pub recurrence: RecurrenceView,
}
```

`time`, `detail`, `live`, and `isEditable` are never written to `calendar.json` or `cache.json`.

`CalendarSnapshot` adds one non-persisted field for recoverable load failures:

```rust
pub struct CalendarSnapshot {
    pub accounts: Vec<CalendarAccountState>,
    pub events: Vec<CalendarEventView>,
    pub next_event: Option<CalendarEventView>,
    pub storage_errors: Vec<CalendarRuntimeError>,
}
```

`CalendarRuntimeError { code, message, file_name, quarantine_file_name }` contains a stable error code, a user-facing message, the affected file name, and the quarantine file name when renaming succeeded. It never contains file contents, feed URLs, tokens, or event bodies.

## C. ICS security requirements

- Subscribed feeds are **HTTPS-only**. Reject `http://`, `ftp://`, `file://`, `data:`, custom schemes, and URLs with `user:pass@host`.
- Defer authenticated ICS feeds: no HTTP Basic/Digest, no client certificates, no `Authorization` header. Opaque query tokens in a URL are treated as secrets and stored in Credential Manager, never logged.
- Resolve each hostname exactly once through an injectable resolver, validate **every** returned IP, and fail closed if any address is loopback, private, link-local, unspecified, IPv4-mapped IPv6, or a metadata address.
- The HTTP client must connect only to the validated IP set. Use a `reqwest::dns::Resolve` implementation that returns those validated `SocketAddr`s directly; the client must not independently resolve the hostname again. This prevents DNS rebinding between validation and connect.
- Preserve TLS hostname/certificate verification: the URL hostname remains the SNI/certificate identity. Never disable certificate validation, never set a `Host` override to bypass naming, and never connect by raw IP outside the validated resolver.
- Allow at most 3 redirects. For each redirect target, re-run scheme/userinfo/host checks, resolve and validate its IP set, and build/select a resolver pinned to that new set. Drop cross-origin headers/state. Do not log redirect URLs.
- Timeouts: 5 s connect, 20 s total request.
- Response body cap: 5 MiB of read bytes. Disable automatic decompression, reject non-`identity` `Content-Encoding`, and stop before parsing if the cap is exceeded.
- Use `If-None-Match` and `If-Modified-Since` from cache; treat `304` as success.
- Feed URLs are stored via the secret-store abstraction; settings/cache contain only an opaque `source_ref`, validator cursor, and non-sensitive display name.
- Logging uses only `account_id`, provider, status code class, and error kind. The ICS URL must never appear in info/debug/error logs.
- Local `.ics` import is a separate path: a native file picker chooses a file; the command validates extension and 5 MiB size, parses locally, and creates a new calendar under the built-in `local` account with a unique `calendar_id` (`ics-import-<counter>`) and `source_id` (`file-import-<counter>`) taken from the cache's local-ID counter. Imports never overwrite one another. It performs no network request, never touches Credential Manager, and does not persist the source file path.

## D. Parser and recurrence library

Use maintained libraries; do not implement RFC 5545 parsing, RRULE expansion, or recurrence-set reconciliation manually.

**Verified `icalendar` 0.17.17 configuration.** The published feature list is:

```toml
default = ["parser"]
parser = ["dep:nom", "dep:nom-language"]
recurrence = ["dep:rrule", "chrono-tz", "dep:thiserror"]
chrono-tz = ["dep:chrono-tz"]
strict-dates = []
```

Therefore `recurrence` is a valid feature for the pinned version. The exact dependency line to use in Task 6 is:

```toml
icalendar = { version = "=0.17.17", default-features = false, features = ["parser", "recurrence", "chrono-tz"] }
```

The `recurrence` feature pulls `rrule` 0.14; do **not** add `rrule2`. `rrule2` was considered but rejected because the `icalendar`/`rrule` path already exposes the needed recurrence-set semantics.

**Verified API coverage and Float responsibilities:**

- `Calendar` parsing is available with the `parser` feature. Use `Calendar::calendar_events()` (not plain `events()`) so all-day `DATE` recurrence is anchored to the calendar timezone.
- `CalendarEvent::get_recurrence()` returns `icalendar::RRuleSet`, built from `DTSTART`, `RRULE`, `RDATE`, and `EXDATE`. This covers bounded RRULE expansion plus RDATE/EXDATE set semantics; RRULE parsing alone is not treated as sufficient.
- Expand with `RRuleSet::all(limit)` using a computed `SyncHorizon` bound. Never use `all_unchecked()`.
- `RECURRENCE-ID` is exposed as an event property but is **not** automatically applied to generated occurrences. Float must group `VEVENT`s by `UID`, expand the master event, then replace matching occurrences with exception events and preserve the raw `RECURRENCE-ID` in `RecurrenceIdentity`.
- `EventStatus::Cancelled` is available via `get_status()`. Float must map a cancelled master to series removal, a cancelled exception to a single-occurrence tombstone, and a cancelled standalone event to a tombstone. Cancellation is not automatic.
- Time zones use IANA IDs through `chrono-tz`; preserve the raw `DTSTART`/`DTEND` values, `TZID`, and offsets. Embedded custom `VTIMEZONE` definitions are not supported; see the rule below.

**VTIMEZONE rule:** if a `TZID` is a valid IANA name, accept it and ignore any embedded definition. If an event uses a `TZID` that is not resolvable by `chrono-tz` (including custom VTIMEZONE names), return `ParseError::UnsupportedTimezone` with a visible, controlled error. Never guess an offset from a custom definition, and never silently fall back to local time.

Required recurrence/timezone tests: weekly/monthly expansion, `RDATE`, `EXDATE`, `RECURRENCE-ID` exception override, cancelled master/exception/standalone, named timezone with DST transition, UTC/floating raw preservation, all-day `DATE` events with exclusive end date, valid IANA VTIMEZONE accepted, and unsupported custom VTIMEZONE producing a controlled error.

Any dependency addition must first land as a one-line justification in `docs/DECISIONS.md`.

## E. Reminder behavior

Reminders are computed in Rust from cached canonical events.

- Only timed, future, non-cancelled, opaque events trigger 5-minute compact-bar reminders. All-day events do not trigger 5-minute reminders.
- Floating times use the computer's **current local timezone** at evaluation time. Their raw value is authoritative; `instant_ms` is recomputed on engine load and whenever the timezone changes, never treated as stable across processes.
- Deduplication key: `(event_id, normalized_start_ms, reminder_minutes)`. Dedup state is **in-memory only** and does not survive application restart. A new process may fire once for a still-eligible event even if it fired before the restart; within one process, a key fires at most once.
- Startup: fire only if `0 < startsAt - now <= 5 min`; never fire for events already started.
- Sleep/wake: recompute on resume. If the meeting started while asleep, do not fire late. If wake occurs inside the window, fire once.
- Clock changes: detect a jump greater than 5 minutes between ticks, recompute all reminder keys, and suppress stale keys. A backward jump does not re-fire an already fired key within the same process.
- Timezone changes: recompute floating, all-day, and named-timezone events. If normalized `startsAt` changes, the old key is invalid and a still-future event may fire once under the new key.
- Rescheduled events: old key invalid; new key may fire if the new start is still in the future window.
- Cancelled events: remove pending eligibility and clear the compact-bar reminder if active.
- Overlapping events: engine may emit one reminder per event, but the compact bar shows one transient reminder for the soonest starting event. No stacked calendar reminders.
- Reminder emission uses a single compact-bar activity id (`meeting`) so existing priority/TTL behavior remains unchanged.

## F. UI direction

Preserve the Apple-inspired direction already approved.

- Keep the existing day-agenda layout, compact rows, dark translucent cards, typography, spacing, and Motion transitions.
- No month grid. No dense controls. No provider-specific UI outside connect/settings.
- Reuse `CalendarView`, `EventCard`, `JoinButton`, `CalendarConnect`, `CalendarAccountRow`, `SettingsView`, `CompactBar`, and `useLiveActivities`.
- Allow necessary real-data refinements only: real date instead of `WED, 4 NOV`, live join links, real account status, local add-event sheet, per-calendar visibility, and a compact upcoming-event activity.
- If panel height changes, update `Notch.tsx` `baseHeights.calendar`, `CalendarView` height, and `docs/LAYOUT.md` together.
- Hide iCloud in real mode. Show Google/Outlook connect entries only after their adapters exist.

## G. Phase 6A gate

No UI wiring begins until these pass at the Rust/command layer:

- Local event create, edit, delete.
- Persistence to `local.json`.
- Restart recovery by dropping in-memory state and reloading from disk.
- Deterministic sorting.
- Correct next-event selection.
- Canonical cache contains no derived display fields.
- Reminder behavior tests pass.

---

# File structure

## Rust

- Create `src-tauri/src/calendar/mod.rs` — module wiring, state, commands, scheduler.
- Create `src-tauri/src/calendar/model.rs` — canonical and view DTOs.
- Create `src-tauri/src/calendar/store.rs` — `local.json` and `cache.json`, atomic writes, load/save.
- Create `src-tauri/src/calendar/engine.rs` — aggregation, sorting, next-event selection, snapshot construction.
- Create `src-tauri/src/calendar/reminders.rs` — reminder key state and evaluation.
- Create `src-tauri/src/calendar/meetings.rs` — meeting URL extraction/provider detection.
- Create `src-tauri/src/calendar/adapters/mod.rs` — adapter interface and enum dispatch.
- Create `src-tauri/src/calendar/adapters/local.rs` — local event adapter.
- Create `src-tauri/src/calendar/adapters/ics.rs` — ICS adapter orchestration.
- Create `src-tauri/src/calendar/ics/policy.rs` — URL/IP/redirect validation.
- Create `src-tauri/src/calendar/ics/fetch.rs` — HTTPS fetch with validated-IP pinning, timeout/body cap.
- Create `src-tauri/src/calendar/ics/import.rs` — pure local `.ics` file import (validation + parse + create uniquely identified imported calendar; removal by calendar ID).
- Create `src-tauri/src/calendar/ics/parse.rs` — parser/recurrence mapping and controlled timezone errors.
- Create `src-tauri/src/calendar/ics/fixtures/*.ics` — recurrence/timezone/all-day/VTIMEZONE fixtures.
- Create `src-tauri/src/calendar/secret_store.rs` — secret-store trait, in-memory mock, Windows Credential Manager impl.
- Modify `src-tauri/src/lib.rs` — settings shape, command registration, calendar state setup, thread startup.
- Modify `src-tauri/Cargo.toml` only in dependency-gated tasks.
- Modify `src-tauri/capabilities/default.json` only if a frontend-side dialog API is chosen instead of the Rust-side picker.
- Modify `docs/DECISIONS.md`, `docs/PRIVACY.md`, `docs/PROGRESS.md` per task.
- Create `src-tauri/tests/calendar_*.rs` as needed for command-level acceptance.

## Frontend

- Modify `src/services/types.ts` — runtime view model and settings additions.
- Create `src/services/tauriCalendarService.ts` — real Tauri-backed calendar service.
- Modify `src/services/index.ts` — select mock vs real calendar service.
- Create `src/services/calendarFormat.ts` — pure formatting/meeting helpers.
- Create `src/live/useCalendarEvents.ts` — service subscription and snapshot state.
- Create `src/live/calendarActivity.ts` — stable compact-bar activity builder.
- Create `src/components/CalendarEventEditor.tsx` — local Add/Edit sheet.
- Modify `src/components/CalendarView.tsx`, `EventCard.tsx`, `CalendarConnect.tsx`, `SettingsView.tsx`, `Notch.tsx`, `src/live/priorities.ts`.
- Create/modify frontend tests under `src/**/*.test.ts(x)`.
- Modify `docs/LAYOUT.md` only if dimensions change.

---

# Tasks

## Task 1: Canonical model and settings/state split

**Files:**
- Create: `src-tauri/src/calendar/mod.rs`
- Create: `src-tauri/src/calendar/model.rs`
- Modify: `src-tauri/src/lib.rs:315-336`, `src-tauri/src/lib.rs:406-448`
- Modify: `src/services/types.ts:53-76`
- Test: `src-tauri/src/calendar/model.rs` inline `#[cfg(test)]` module
- Modify: `docs/DECISIONS.md`, `docs/PRIVACY.md`, `docs/PROGRESS.md`

**Interfaces:**
- Consumes: existing `AppSettings` partial-settings pattern in `src-tauri/src/lib.rs`.
- Produces: `CalendarAccountMeta` (including `calendar_names`), `CalendarAccountState`, `StoredCalendarEvent`, `CalendarEventView`, `EventTiming`, `OriginalDateTime`, `RecurrenceIdentity`, `CalendarRuntimeError`, `CalendarSnapshot` (including `storage_errors: Vec<CalendarRuntimeError>`).

- [ ] **Step 1: Write failing settings test**

In `src-tauri/src/calendar/model.rs`, add `settings_deserializes_without_runtime_status` asserting that JSON with `calendarAccounts: [{ id, provider, name, color, visible, calendarVisibility, calendarNames, sourceRef }]` deserializes into `Vec<CalendarAccountMeta>` and has no `status` or `error` field.

- [ ] **Step 2: Run test to verify it fails**

Run: `cd src-tauri && cargo test calendar::model::tests::settings_deserializes_without_runtime_status`
Expected: FAIL because `calendar::model` does not exist.

- [ ] **Step 3: Implement model types**

Implement the canonical types from "Revised architecture B" in `calendar/model.rs`. Use serde `rename_all = "camelCase"` for frontend DTOs. Add `CalendarRuntimeError` and the non-persisted `CalendarSnapshot.storage_errors: Vec<CalendarRuntimeError>` field from "Revised architecture A". Include `CalendarAccountMeta.calendar_names` so imported calendars can have stable display labels. In `lib.rs`, replace the persisted calendar account shape with `CalendarAccountMeta`; keep serde defaults and update `DEFAULT_SETTINGS`.

- [ ] **Step 4: Write failing canonical serialization test**

Add `stored_event_cache_omits_derived_fields` asserting serialized `StoredCalendarEvent` JSON does not contain `time`, `detail`, `live`, or `isEditable`, and that an all-day event preserves `startDate`, `endDateExclusive`, raw date strings, and recurrence identity.

- [ ] **Step 5: Run model tests**

Run: `cd src-tauri && cargo test calendar::model`
Expected: PASS.

- [ ] **Step 6: Write failing TypeScript type assertions**

In `src/services/types.ts`, add test-only fixture assertions (or matching test file) that `CalendarEventView` includes `startsAt`, `endsAt`, `allDay`, `timezone`, `recurrence`, and that `CalendarAccountMeta` excludes `status` and `error`.

- [ ] **Step 7: Run TypeScript check**

Run: `pnpm exec tsc --noEmit`
Expected: PASS.

- [ ] **Step 8: Update docs**

Record the metadata/runtime split and file-scoped corruption recovery in `docs/DECISIONS.md`, the `local.json`/`cache.json` inventory in `docs/PRIVACY.md`, and Phase 6A progress in `docs/PROGRESS.md`.

- [ ] **Step 9: Commit**

```bash
git add src-tauri/src/calendar src-tauri/src/lib.rs src/services/types.ts docs/DECISIONS.md docs/PRIVACY.md docs/PROGRESS.md
git commit -m "feat(calendar): split persisted metadata from runtime state"
```

---

## Task 2: Local store, engine, and reminders — Phase 6A core

**Files:**
- Create: `src-tauri/src/calendar/store.rs`
- Create: `src-tauri/src/calendar/engine.rs`
- Create: `src-tauri/src/calendar/reminders.rs`
- Create: `src-tauri/src/calendar/meetings.rs`
- Create: `src-tauri/src/calendar/adapters/mod.rs`
- Create: `src-tauri/src/calendar/adapters/local.rs`
- Test: inline Rust tests in each module
- Modify: `docs/PRIVACY.md`, `docs/PROGRESS.md`

**Interfaces:**
- Consumes: `StoredCalendarEvent`, `CalendarEventView`, `CalendarAccountMeta`, `CalendarSnapshot` from Task 1.
- Produces:
  - `CalendarStore::load(config_dir: &Path) -> Result<CalendarCache, StoreError>`
  - `CalendarStore::save(config_dir: &Path, cache: &CalendarCache) -> Result<(), StoreError>`
  - `CalendarEngine::snapshot(&self, now_ms: i64) -> CalendarSnapshot`
  - `CalendarEngine::next_event(&self, now_ms: i64) -> Option<CalendarEventView>`
  - `LocalAdapter::create(draft: LocalEventDraft) -> Result<StoredCalendarEvent, CalendarError>`
  - `LocalAdapter::update(id: &str, draft: LocalEventDraft) -> Result<StoredCalendarEvent, CalendarError>`
  - `LocalAdapter::delete(id: &str) -> Result<(), CalendarError>`
  - `ReminderState::evaluate(now_ms: i64, tz_id: &str, events: &[CalendarEventView]) -> Vec<ReminderCandidate>`

- [ ] **Step 1: Write failing local persistence tests**

Add tests in `store.rs`: `create_edit_delete_persists`, `restart_reload_restores_events_and_id_counter`, `missing_files_start_empty`, `corrupt_local_storage_is_quarantined_and_exposed`, `corrupt_provider_cache_is_quarantined_and_exposed`, `corrupt_local_bytes_are_preserved`, `corrupt_provider_bytes_are_preserved`, `corrupt_local_does_not_hide_valid_provider_cache`, `corrupt_provider_cache_does_not_hide_valid_local_events`, `both_corrupt_files_return_two_errors`, and `atomic_temp_files_are_cleaned_up`. Each corruption test must write JSON containing at least one valid-looking event, then assert the original bytes remain in the original file or the quarantine file, no replacement file is created, and the returned error carries the correct code, file name, quarantine name, and user-facing message.

- [ ] **Step 2: Run local persistence tests**

Run: `cd src-tauri && cargo test calendar::store`
Expected: FAIL because `CalendarStore` does not exist.

- [ ] **Step 3: Implement `CalendarStore`**

Use `%APPDATA%/com.float.app.windows/calendar/local.json` and `cache.json` via `app_config_dir`; reuse the unique hidden temp + rename atomic-write pattern from `notes.rs`; cap read size at 5 MiB. Load each file independently. A missing file loads as empty. A corrupt/invalid file is renamed to `<name>.corrupt-<unix_nanos>` (or left untouched if rename fails), never overwritten, and returns a file-specific `CalendarRuntimeError`. `save_local` refuses to write while `local.json` is corrupt; `save_cache` refuses to write while `cache.json` is corrupt; a valid file remains readable and writable.

- [ ] **Step 4: Write failing engine tests**

Add tests in `engine.rs`: `sorts_all_day_before_timed_events`, `sorts_equal_starts_by_id`, `next_event_excludes_past_cancelled_transparent_and_hidden_calendars`, `next_event_selects_all_day_event`, `floating_event_recomputed_with_timezone`, and `snapshot_derives_view_fields_without_mutating_cache`.

- [ ] **Step 5: Run engine tests**

Run: `cd src-tauri && cargo test calendar::engine`
Expected: FAIL because `CalendarEngine` does not exist.

- [ ] **Step 6: Implement `CalendarEngine`**

Implement snapshot construction, filtering, deterministic sorting, next-event selection, and view derivation. Use `calendarFormat`-equivalent Rust helpers later shared by commands. Derive `live` from `startsAt/endsAt` only in views.

- [ ] **Step 7: Write failing meeting helper tests**

Add tests in `meetings.rs` for Google Meet, Zoom, Teams, Webex, and a non-meeting URL. Assert the first safe `https://` URL is extracted from provider fields/location/description and unsafe/relative URLs are ignored.

- [ ] **Step 8: Run meeting helper tests**

Run: `cd src-tauri && cargo test calendar::meetings`
Expected: FAIL because `meetings.rs` is empty.

- [ ] **Step 9: Implement meeting helpers**

Implement pure extraction/detection. Never fetch or render the URL.

- [ ] **Step 10: Write failing reminder tests**

Add tests in `reminders.rs`: `startup_fires_within_five_minutes`, `startup_skips_started_event`, `sleep_wake_skips_missed_event`, `clock_jump_backward_does_not_duplicate`, `timezone_change_invalidates_old_key`, `floating_time_uses_current_local_timezone`, `floating_time_key_changes_after_timezone_change`, `reminder_dedup_does_not_survive_restart`, `rescheduled_event_invalidates_old_key`, `cancelled_event_clears_reminder`, `overlap_selects_earliest_start`, and `all_day_events_do_not_remind`.

- [ ] **Step 11: Run reminder tests**

Run: `cd src-tauri && cargo test calendar::reminders`
Expected: FAIL because `ReminderState` does not exist.

- [ ] **Step 12: Implement `ReminderState`**

Use the exact behavior from "Revised architecture E". Recompute floating-time instants from raw values with the supplied current timezone. Keep dedup keys in memory only, so a fresh `ReminderState` after restart can fire once for a still-eligible event. Keep one compact-bar id (`meeting`) in emitted payloads.

- [ ] **Step 13: Run all Phase 6A core tests**

Run: `cd src-tauri && cargo test calendar`
Expected: PASS.

- [ ] **Step 14: Update docs and commit**

Update `docs/PRIVACY.md` with `calendar/local.json` and `calendar/cache.json`; check Phase 6A core boxes in `docs/PROGRESS.md`.

```bash
git add src-tauri/src/calendar docs/PRIVACY.md docs/PROGRESS.md
git commit -m "feat(calendar): add local store, engine, and reminders"
```

---

## Task 3: Tauri commands and Phase 6A acceptance gate

**Files:**
- Modify: `src-tauri/src/calendar/mod.rs`
- Modify: `src-tauri/src/lib.rs:17-45`, `src-tauri/src/lib.rs:152-176`
- Create: `src-tauri/tests/calendar_commands.rs`
- Modify: `docs/PROGRESS.md`

**Interfaces:**
- Consumes: Task 2 store/engine/reminder interfaces.
- Produces:
  - `calendar_get_state() -> Result<CalendarSnapshot, String>`
  - `calendar_add_event(input: LocalEventDraft) -> Result<CalendarSnapshot, String>`
  - `calendar_update_event(id: String, input: LocalEventDraft) -> Result<CalendarSnapshot, String>`
  - `calendar_delete_event(id: String) -> Result<CalendarSnapshot, String>`
  - `calendar_set_account_visible(id: String, visible: bool) -> Result<CalendarSnapshot, String>`
  - `calendar_set_calendar_visible(account_id: String, calendar_id: String, visible: bool) -> Result<CalendarSnapshot, String>`
  - `calendar_refresh(account_id: Option<String>) -> Result<CalendarSnapshot, String>` — local-only no-op in 6A
  - `calendar_changes() -> Result<Vec<String>, String>` — test-only diagnostic hook if needed
  - Event: `calendar-changed`
  - Event: `calendar-reminder`

- [ ] **Step 1: Write failing command acceptance tests**

In `src-tauri/tests/calendar_commands.rs`, add `phase6a_create_edit_delete_persists`, `phase6a_restart_recovery`, `phase6a_sorting_is_deterministic`, `phase6a_next_event_selection_is_correct`, `phase6a_snapshot_contains_only_view_fields`, `phase6a_corrupt_local_storage_is_exposed_and_not_overwritten`, `phase6a_corrupt_provider_cache_is_exposed_and_not_overwritten`, `phase6a_local_mutations_blocked_while_local_storage_corrupt`, and `phase6a_cache_mutations_blocked_while_provider_cache_corrupt`.

- [ ] **Step 2: Run acceptance tests**

Run: `cd src-tauri && cargo test --test calendar_commands`
Expected: FAIL because commands are not registered.

- [ ] **Step 3: Implement command handlers and shared state**

Use `app.manage(Arc<Mutex<CalendarState>>)` and a named `float-calendar` scheduler thread. Commands mutate metadata via dedicated load-modify-save Rust functions; do not save whole settings from TypeScript. If `CalendarState` contains a storage error for the file a command would write, that command returns `StorageUnavailable` before touching disk.

- [ ] **Step 4: Implement event emission**

Emit `calendar-changed` after every successful mutation and `calendar-reminder` from the reminder scheduler. Include the current `storage_errors` list in every `CalendarSnapshot` payload so React can show controlled recovery messages for each affected file. Never include canonical extra fields, file contents, or secrets in reminder payloads.

- [ ] **Step 5: Run command tests**

Run: `cd src-tauri && cargo test --test calendar_commands`
Expected: PASS.

- [ ] **Step 6: Run full Rust checks**

Run: `cd src-tauri && cargo test && cargo check`
Expected: PASS.

- [ ] **Step 7: Verify Phase 6A gate manually**

Run: `pnpm tauri dev` only if needed to confirm the app starts. No calendar UI wiring is required. Confirm logs contain no calendar content at error level.

- [ ] **Step 8: Mark Phase 6A complete and commit**

```bash
git add src-tauri docs/PROGRESS.md
git commit -m "feat(calendar): complete phase 6a local engine gate"
```

**Phase 6A acceptance criteria:** create/edit/delete works, data survives restart, sorting is deterministic, next-event selection is correct, reminder tests pass, corrupt local/provider storage is preserved/quarantined and surfaced independently, writes are blocked only for the affected file, and no UI wiring has started.

---

## Task 4: React read model and UI wiring — Phase 6B

**Files:**
- Modify: `src/services/index.ts:19`
- Create: `src/services/tauriCalendarService.ts`
- Create: `src/services/calendarFormat.ts`
- Create: `src/live/useCalendarEvents.ts`
- Create: `src/live/calendarActivity.ts`
- Create: `src/components/CalendarEventEditor.tsx`
- Modify: `src/services/types.ts`
- Modify: `src/components/Notch.tsx:170-222`, `src/components/Notch.tsx:792-834`, `src/components/Notch.tsx:1007-1090`
- Modify: `src/components/CalendarView.tsx`, `src/components/EventCard.tsx`, `src/components/CalendarConnect.tsx`, `src/components/SettingsView.tsx`
- Modify: `src/live/priorities.ts`
- Test: `src/services/calendarFormat.test.ts`, `src/live/calendarActivity.test.ts`, `src/components/CalendarView.test.tsx`
- Modify: `docs/LAYOUT.md` only if dimensions change, `docs/PROGRESS.md`

**Interfaces:**
- Consumes: all Task 3 commands/events.
- Produces:
  - `calendarService.getState(): Promise<CalendarSnapshot>`
  - `calendarService.subscribe(listener: (snapshot: CalendarSnapshot) => void): () => void`
  - `calendarService.refresh(accountId?: string): Promise<void>`
  - `calendarService.addEvent(draft: LocalEventDraft): Promise<void>`
  - `calendarService.updateEvent(id: string, draft: LocalEventDraft): Promise<void>`
  - `calendarService.deleteEvent(id: string): Promise<void>`
  - `calendarService.join(url: string): Promise<void>`
  - `useCalendarEvents(): { snapshot, events, nextEvent, refresh }`
  - `buildCalendarActivity(nextEvent): LiveActivity | null`

- [ ] **Step 1: Write failing formatter tests**

Add tests in `calendarFormat.test.ts` for real date label, all-day label, live state, 12/24-hour time formatting, and Webex detection.

- [ ] **Step 2: Run formatter tests**

Run: `pnpm test calendarFormat`
Expected: FAIL because `calendarFormat.ts` does not exist.

- [ ] **Step 3: Implement `calendarFormat.ts`**

Implement pure helpers only. Do not put provider logic here.

- [ ] **Step 4: Write failing service selection test**

Add a test asserting `src/services/index.ts` exports mock `calendarService` under mock mode and Tauri `calendarService` otherwise, following existing service-selection pattern.

- [ ] **Step 5: Run service test**

Run: `pnpm test calendarService`
Expected: FAIL because `tauriCalendarService.ts` does not exist.

- [ ] **Step 6: Implement `tauriCalendarService.ts`**

Use `invoke`, `registerTauriListener`, snapshot-then-listen, and stale-payload guards. Cache the last snapshot; never store tokens or raw provider data.

- [ ] **Step 7: Write failing compact activity test**

Add `calendarActivity.test.ts` asserting:
  - next event produces one persistent activity with stable id `calendar-next`,
  - `priority` equals the new `calendarUpcoming` value,
  - no activity for cancelled/no next event,
  - `hover: "expand"` opens the Calendar tab,
  - repeated calls with the same event preserve renderer identity.

- [ ] **Step 8: Run compact activity test**

Run: `pnpm test calendarActivity`
Expected: FAIL because `calendarActivity.ts` does not exist.

- [ ] **Step 9: Implement compact activity**

Add `calendarUpcoming` priority between music and timer. Keep the existing `meetingReminder = 80` unchanged.

- [ ] **Step 10: Write failing UI state tests**

Add `CalendarView.test.tsx` cases for no accounts, empty day, sync error, local storage error, provider cache error, both storage errors, all-day event, floating-time event, live event, and Join button presence. Use provider-neutral fixtures only.

- [ ] **Step 11: Run UI tests**

Run: `pnpm test CalendarView`
Expected: FAIL because UI still reads mock-only state.

- [ ] **Step 12: Wire UI to `useCalendarEvents`**

Replace mock accounts/events in `Notch.tsx`. Remove hardcoded date. Wire Add/Edit/Delete, visibility toggles, reconnect/remove, Join, and non-sensitive recovery messages for each storage error. Hide iCloud in real mode.

- [ ] **Step 13: Replace JS meeting reminder effect**

Consume Rust `calendar-reminder` events and register the existing transient meeting compact activity with the stable renderer. Remove `Notch.tsx` local reminder timer/ref logic.

- [ ] **Step 14: Decide and document URL opening**

Use a Rust-side OS-open command after explicit user action. If a new opener dependency/capability is required, add its one-line justification to `docs/DECISIONS.md` in this task. No automatic URL opening.

- [ ] **Step 15: Run frontend verification**

Run: `pnpm test && pnpm exec tsc --noEmit && pnpm build`
Expected: PASS.

- [ ] **Step 16: Verify UI manually**

Run: `pnpm tauri dev`; confirm cached events appear, Add/Edit/Delete work, restart preserves events, compact bar shows next event, and 5-minute reminders still appear once.

- [ ] **Step 17: Mark Phase 6B complete and commit**

```bash
git add src docs/DECISIONS.md docs/LAYOUT.md docs/PROGRESS.md
git commit -m "feat(calendar): wire phase 6b calendar UI"
```

**Phase 6B acceptance criteria:** UI uses real local events only, design language is preserved, compact bar shows next event, reminders come from Rust, and no provider-specific API appears in React.

---

## Task 5: Secret store and ICS URL security — Phase 6C part 1

**Files:**
- Create: `src-tauri/src/calendar/secret_store.rs`
- Create: `src-tauri/src/calendar/ics/mod.rs`
- Create: `src-tauri/src/calendar/ics/policy.rs`
- Test: inline Rust tests in `secret_store.rs` and `ics/policy.rs`
- Modify: `src-tauri/Cargo.toml` only if `url` is not already available, `docs/DECISIONS.md`, `docs/PRIVACY.md`, `docs/PROGRESS.md`

**Interfaces:**
- Consumes: `CalendarAccountMeta.source_ref`.
- Produces:
  - `trait SecretStore { fn write(&self, target: &str, value: &str) -> Result<(), SecretError>; fn read(&self, target: &str) -> Result<Option<String>, SecretError>; fn delete(&self, target: &str) -> Result<(), SecretError>; }`
  - `fn ics_target_name(account_id: &str) -> String`
  - `trait ResolveHosts { fn resolve(&self, host: &str) -> Result<Vec<IpAddr>, DnsError>; }`
  - `fn validate_ics_url(input: &str, resolver: &impl ResolveHosts) -> Result<ValidatedIcsUrl, IcsPolicyError>`
  - `fn validate_ics_redirect(current: &ValidatedIcsUrl, location: &str, resolver: &impl ResolveHosts) -> Result<ValidatedIcsUrl, IcsPolicyError>`
  - `fn redact_ics_log(input: &str) -> &'static str`

`ValidatedIcsUrl` contains the host, port, and the validated IP set. It is consumed by the `reqwest::dns::Resolve` implementation in Task 7; the hostname is never handed back to the system resolver.

**Dependency gate:**
- Enable `windows` leaf feature `Win32_Security_Credentials` behind `#[cfg(windows)]`. Add a one-line justification in `docs/DECISIONS.md`. Non-Windows uses an in-memory mock.

- [ ] **Step 1: Write failing URL policy tests**

Add tests: `rejects_http`, `rejects_non_https_scheme`, `rejects_userinfo`, `rejects_loopback_host`, `rejects_private_ipv4`, `rejects_private_ipv6`, `rejects_ipv4_mapped_ipv6`, `allows_public_https_url`, `resolves_hostname_exactly_once`, `pins_all_validated_addresses`, `rejects_if_any_resolved_address_is_private`, `redirect_revalidates_scheme_host_and_dns`, and `redact_never_returns_url_parts`.

- [ ] **Step 2: Run policy tests**

Run: `cd src-tauri && cargo test calendar::ics::policy`
Expected: FAIL because `validate_ics_url` does not exist.

- [ ] **Step 3: Implement URL policy**

Implement exact rules from "Revised architecture C". Use `url` parsing only if already available; otherwise add it with a decision note. DNS is injectable through `ResolveHosts`; production uses one OS/async resolver call per host and returns only validated IPs, while tests use a fake resolver that records call counts. Fail closed if any returned address is disallowed. Redirect validation must call the same function with the current validated URL so no hostname escapes revalidation.

- [ ] **Step 4: Write failing secret-store tests**

Add `mock_store_round_trip_and_delete` and `target_name_contains_no_secret`.

- [ ] **Step 5: Run secret-store tests**

Run: `cd src-tauri && cargo test calendar::secret_store`
Expected: FAIL because `SecretStore` does not exist.

- [ ] **Step 6: Implement secret-store abstraction**

Implement in-memory mock for all platforms and `#[cfg(windows)]` Credential Manager implementation using `CRED_TYPE_GENERIC`, target `Float/calendar/ics/{account_id}`. Never log the secret value.

- [ ] **Step 7: Update docs and commit**

Update `docs/PRIVACY.md` with the Credential Manager target inventory and `docs/DECISIONS.md` with the feature justification.

```bash
git add src-tauri docs/DECISIONS.md docs/PRIVACY.md docs/PROGRESS.md
git commit -m "feat(calendar): add secret store and ICS URL policy"
```

---

## Task 6: RFC 5545 parser and recurrence fixtures — Phase 6C part 2

**Files:**
- Create: `src-tauri/src/calendar/ics/parse.rs`
- Create: `src-tauri/src/calendar/ics/fixtures/weekly.ics`
- Create: `src-tauri/src/calendar/ics/fixtures/exdate_exception_cancel.ics`
- Create: `src-tauri/src/calendar/ics/fixtures/dst_europe_berlin.ics`
- Create: `src-tauri/src/calendar/ics/fixtures/all_day.ics`
- Create: `src-tauri/src/calendar/ics/fixtures/floating_time.ics`
- Create: `src-tauri/src/calendar/ics/fixtures/vtimezone_iana.ics`
- Create: `src-tauri/src/calendar/ics/fixtures/vtimezone_custom_unsupported.ics`
- Test: inline tests in `parse.rs`
- Modify: `src-tauri/Cargo.toml`, `docs/DECISIONS.md`, `docs/PRIVACY.md`

**Dependency gate:**
- Add exactly `icalendar = { version = "=0.17.17", default-features = false, features = ["parser", "recurrence", "chrono-tz"] }`. Verified feature list from the published 0.17.17 manifest: `default = ["parser"]`, `parser`, `recurrence = ["dep:rrule", "chrono-tz", "dep:thiserror"]`, `chrono-tz`, `strict-dates`.
- One-line justification for `docs/DECISIONS.md`: maintained RFC 5545 parser whose `RRuleSet` covers bounded RRULE/RDATE/EXDATE expansion; no manual recurrence implementation.
- Do not add `rrule2`. Add direct `chrono`/`chrono-tz` only if needed for public model types; justify in `docs/DECISIONS.md`.

**Interfaces:**
- Consumes: raw ICS bytes and `SyncHorizon`.
- Produces:
  - `fn parse_ics(bytes: &[u8], horizon: SyncHorizon) -> Result<ParsedIcs, ParseError>`
  - `ParsedIcs { events: Vec<StoredCalendarEvent>, tombstones: Vec<String>, calendar_name: Option<String> }`
  - `ParseError::UnsupportedTimezone { tzid_hint: Option<String> }` for non-IANA `TZID`s, surfaced as a controlled runtime error

- [ ] **Step 1: Write failing recurring-event tests**

Add tests: `weekly_rule_expands_within_horizon`, `monthly_rule_expands_within_horizon`, `weekly_rule_preserves_series_id`, `rdate_adds_instance`, and `occurrence_has_recurrence_id`.

- [ ] **Step 2: Run recurring tests**

Run: `cd src-tauri && cargo test calendar::ics::parse::tests::weekly`
Expected: FAIL because `parse_ics` does not exist.

- [ ] **Step 3: Implement base parser mapping**

Parse into `Calendar` and iterate `calendar.calendar_events()` so DATE-only recurrences use the calendar timezone. Map ICS `VEVENT` fields to `StoredCalendarEvent`; preserve raw `DTSTART`, `DTEND`, `TZID`, `UID`, `SEQUENCE`, `RECURRENCE-ID`, `RRULE`, `RDATE`, `EXDATE`, `STATUS`, and `TRANSP`. Use `CalendarEvent::get_recurrence()`/`RRuleSet`; do not hand-roll RRULE parsing.

- [ ] **Step 4: Write failing exception/cancellation tests**

Add tests: `exdate_removes_instance`, `recurrence_id_exception_overrides_instance`, `recurrence_id_exception_preserves_raw_identity`, `status_cancelled_standalone_produces_tombstone`, `status_cancelled_exception_suppresses_one_occurrence`, and `status_cancelled_master_removes_series`.

- [ ] **Step 5: Run exception tests**

Run: `cd src-tauri && cargo test calendar::ics::parse::tests::exception`
Expected: FAIL.

- [ ] **Step 6: Implement recurrence-set handling**

Use `icalendar`'s recurrence support only. Build `RRuleSet` with `CalendarEvent::get_recurrence()` and expand via `all(limit)` under a `SyncHorizon`-derived bound; never use `all_unchecked()`. Group by `UID`, expand the master, then apply `RECURRENCE-ID` overrides and EXDATE/RDATE results. Apply cancellation explicitly per "Revised architecture D".

- [ ] **Step 7: Write failing timezone/all-day tests**

Add tests: `europe_berlin_dst_keeps_wall_time`, `utc_event_preserves_z_raw_value`, `floating_time_preserves_raw_value`, `floating_time_recomputed_by_engine`, `all_day_uses_exclusive_end_date`, `next_view_labels_all_day`, `iana_vtimezone_definition_is_accepted`, and `unsupported_custom_vtimezone_is_controlled_error`.

- [ ] **Step 8: Run timezone/all-day tests**

Run: `cd src-tauri && cargo test calendar::ics::parse::tests::time`
Expected: FAIL.

- [ ] **Step 9: Implement timezone/all-day mapping**

Validate `TZID` with `chrono-tz` and preserve original raw values. If a custom `VTIMEZONE` supplies a non-IANA `TZID`, return `ParseError::UnsupportedTimezone`; do not parse or approximate its rules. Floating times store `OriginalDateTimeKind::Floating` with no timezone ID; engine/reminder code recomputes their normalized instant from the current local timezone.

- [ ] **Step 10: Run full parser suite**

Run: `cd src-tauri && cargo test calendar::ics::parse`
Expected: PASS.

- [ ] **Step 11: Update docs and commit**

Record parser dependency and fixture coverage in `docs/DECISIONS.md` and `docs/PRIVACY.md`.

```bash
git add src-tauri/Cargo.toml src-tauri/src/calendar/ics docs/DECISIONS.md docs/PRIVACY.md
git commit -m "feat(calendar): add RFC 5545 ICS parser"
```

---

## Task 7: ICS fetch, sync, and Phase 6C acceptance

**Files:**
- Create: `src-tauri/src/calendar/ics/fetch.rs`
- Create: `src-tauri/src/calendar/ics/import.rs`
- Modify: `src-tauri/src/calendar/adapters/ics.rs`
- Modify: `src-tauri/src/calendar/mod.rs`
- Modify: `src-tauri/src/lib.rs`
- Create: `src-tauri/tests/calendar_ics.rs`
- Create: `src-tauri/tests/calendar_local_import.rs`
- Modify: `src/services/tauriCalendarService.ts`, `src/components/CalendarConnect.tsx`, `src/components/SettingsView.tsx` (import button/wiring only)
- Test: `src/services/tauriCalendarService.test.ts`, `src/components/CalendarConnect.test.tsx`
- Modify: `src-tauri/Cargo.toml`, `docs/DECISIONS.md`, `docs/PRIVACY.md`, `docs/PROGRESS.md`

**Dependency gate:**
- Add `reqwest` with a rustls TLS backend and `default-features = false`, with one-line justification: direct HTTPS feed fetching from Rust while the webview CSP stays closed. Enable only timeout/redirect/body-streaming features; do not enable automatic decompression. Provide a `reqwest::dns::Resolve` adapter over the validated IP set from Task 5.
- Add `tauri-plugin-dialog` (Rust side) with one-line justification: native OS file picker for local `.ics` import without giving the webview filesystem access. No frontend dialog plugin or capability change is needed if the picker is opened inside the Rust command.

**Interfaces:**
- Consumes: `validate_ics_url`, `SecretStore`, `parse_ics`, `CalendarStore`, `CalendarEngine`.
- Produces:
  - `calendar_add_ics_source(input: IcsSourceInput) -> Result<CalendarSnapshot, String>`
  - `calendar_remove_account(id: String) -> Result<CalendarSnapshot, String>`
  - `calendar_refresh(account_id: Option<String>) -> Result<CalendarSnapshot, String>` — ICS-aware
  - `calendar_import_local_ics() -> Result<CalendarSnapshot, String>` — opens native picker, then calls the pure importer
  - `calendar_remove_local_import(calendar_id: String) -> Result<CalendarSnapshot, String>` — removes one imported calendar under the `local` account only
  - `IcsFetcher::fetch(url: &ValidatedIcsUrl, validator: Option<&Validator>, resolver: impl Resolve) -> Result<FetchedIcs, FetchError>`
  - `import_local_ics_file(path: &Path, bytes: &[u8], config_dir: &Path) -> Result<CalendarSnapshot, ImportError>` — pure, no network/secret store; allocates a new `ics-import-<counter>` calendar and `file-import-<counter>` source ID
  - Frontend: `calendarService.importLocalIcs(): Promise<void>` and `calendarService.removeLocalImport(calendarId: string): Promise<void>`

- [ ] **Step 1: Write failing fetch security tests**

Add tests with a fake resolver/HTTP server: `rejects_redirect_to_private_host`, `stops_after_three_redirects`, `rejects_body_over_five_mib`, `applies_total_timeout`, `sends_conditional_headers_from_validator`, `accepts_304_as_unchanged`, `client_uses_pinned_addresses_without_second_resolution`, `tls_verification_remains_enabled`, `rejects_compressed_body`, and `error_log_contains_no_url`.

- [ ] **Step 2: Run fetch tests**

Run: `cd src-tauri && cargo test calendar::ics::fetch`
Expected: FAIL because `IcsFetcher` does not exist.

- [ ] **Step 3: Implement `IcsFetcher`**

Build a `reqwest::dns::Resolve` adapter from `ValidatedIcsUrl.addresses`; it must return only those addresses and never call the system resolver. Bind redirects to a policy that revalidates every target with `validate_ics_redirect` and switches to a resolver pinned to the new address set. Keep TLS hostname verification enabled. Read body chunks, reject non-identity encodings, and stop above 5 MiB. Treat timeout/size/policy failures as per-account runtime errors; never persist transient errors.

- [ ] **Step 4: Write failing ICS sync tests**

Add tests: `first_sync_populates_events_and_validator`, `second_sync_with_etag_304_is_noop`, `replaced_feed_removes_missing_events`, `cancelled_event_becomes_tombstone`, and `one_failed_feed_does_not_clear_other_accounts`.

- [ ] **Step 5: Run ICS sync tests**

Run: `cd src-tauri && cargo test calendar::ics::sync`
Expected: FAIL.

- [ ] **Step 6: Implement ICS adapter sync**

Store the URL secret via `SecretStore`; persist only `source_ref`, validator, parsed events, and tombstones. Merge by canonical ID. Per-account/calendar errors live in `CalendarAccountState`, not settings.

- [ ] **Step 7: Write local ICS import tests**

In `src-tauri/tests/calendar_local_import.rs`, add `rejects_non_ics_extension`, `rejects_missing_ics_extension`, `rejects_oversized_file`, `import_creates_unique_ics_import_calendar`, `multiple_imports_do_not_overwrite_each_other`, `remove_one_import_preserves_other_imports`, `parse_error_preserves_previous_import`, `import_survives_restart`, `import_does_not_use_network_or_secret_store`, and `cancelled_imported_event_is_not_shown`. Assert each import has a distinct `calendar_id`/`source_id`, the source path is not persisted in settings or cache, and removal deletes only the selected calendar's events and metadata.

- [ ] **Step 8: Run local import tests**

Run: `cd src-tauri && cargo test --test calendar_local_import`
Expected: FAIL because `import_local_ics_file` does not exist.

- [ ] **Step 9: Implement local ICS importer and command**

Implement `import_local_ics_file` in `calendar/ics/import.rs`: validate extension, check metadata size, read with a 5 MiB cap, call `parse_ics`, allocate a new `ics-import-<counter>` calendar and `file-import-<counter>` source ID from the cache counter, and add that calendar under the built-in `local` account. Never overwrite an earlier import. No URL policy, no network client, no Credential Manager, and no source path persistence. On parse failure, preserve all previous imported calendars and expose `CalendarRuntimeError`. Implement `calendar_import_local_ics()` as a thin Rust-side native file picker that returns the unchanged snapshot on cancel, and `calendar_remove_local_import(calendar_id)` to remove exactly one imported calendar.

- [ ] **Step 10: Write failing frontend import tests**

Add `calendarService.importLocalIcs` and `calendarService.removeLocalImport` coverage in `src/services/tauriCalendarService.test.ts` and a button/state test in `src/components/CalendarConnect.test.tsx` asserting the import action calls the service, lists each imported calendar with its own Remove action, shows import errors, and does not expose a URL field.

- [ ] **Step 11: Implement frontend import wiring**

Add `calendarService.importLocalIcs()` using `invoke("calendar_import_local_ics")` and `calendarService.removeLocalImport(calendarId)` using `invoke("calendar_remove_local_import")`, both with the existing snapshot/stale-payload pattern. Add a compact "Import .ics file" action and one Remove control per imported calendar using existing CalendarConnect/Settings styling. No provider-specific wording, no network URL input.

- [ ] **Step 12: Write command acceptance tests**

In `src-tauri/tests/calendar_ics.rs`, add `phase6c_add_ics_source_persists_restart_safe_state`, `phase6c_refresh_updates_snapshot`, `phase6c_remove_account_deletes_secret_and_cache`, `phase6c_settings_never_contains_status_or_error`, `phase6c_local_import_command_uses_pure_importer`, and `phase6c_remove_one_local_import_preserves_others`.

- [ ] **Step 13: Run command acceptance tests**

Run: `cd src-tauri && cargo test --test calendar_ics`
Expected: FAIL until commands are wired.

- [ ] **Step 14: Wire commands and scheduler**

Register all new commands in `lib.rs`, including `calendar_import_local_ics` and `calendar_remove_local_import`. Schedule ICS feed refresh on startup, manual refresh, and a conservative interval with backoff. Local imports are never scheduled or refreshed. Emit `calendar-changed` after successful sync/import/removal.

- [ ] **Step 15: Run full Rust verification**

Run: `cd src-tauri && cargo test && cargo check`
Expected: PASS.

- [ ] **Step 16: Run frontend verification**

Run: `pnpm test && pnpm exec tsc --noEmit && pnpm build`
Expected: PASS.

- [ ] **Step 17: Manual acceptance**

Run: `pnpm tauri dev`; add a test HTTPS ICS feed, confirm events appear, refresh conditionally, survive restart, and that logs never contain the feed URL. Separately import two local `.ics` files, confirm both appear with distinct IDs, no network/credential prompt occurs, removing one leaves the other intact, and both survive restart.

- [ ] **Step 18: Mark Phase 6C complete and commit**

```bash
git add src-tauri src docs/DECISIONS.md docs/PRIVACY.md docs/PROGRESS.md
git commit -m "feat(calendar): add secure ICS sources and sync"
```

**Phase 6C acceptance criteria:** HTTPS-only ICS feeds with validated-IP connection pinning, native local `.ics` import with no network or Credential Manager, unique calendar/source IDs per import with independent removal, secure redirects/body caps/timeouts/private-host protection, recurrence/timezone/all-day/VTIMEZONE fixtures pass, unsupported custom timezones fail visibly, secrets not logged, per-account failures isolated.

---

# Deferred work — not part of this implementation run

Google and Microsoft OAuth adapters remain deferred until the OAuth client decision is made. Their design is fixed by the revised architecture:

- Adapter interface does not change.
- React UI does not change.
- Credential Manager abstraction is already present from Task 5.
- Google uses sync tokens; Microsoft Graph uses `calendarView/delta`.
- Initial scopes must be read-only unless the owner explicitly approves provider writes.
- No adapter may be added before its outbound requests and secret targets are inventoried in `docs/PRIVACY.md`.

# Self-review checklist result

- Spec coverage: all seven requested corrections are reflected in the architecture, tasks, tests, and review workflow.
- Verified dependency detail: `icalendar` 0.17.17 feature list and API coverage are documented; recurrence-set reconciliation and cancellation are explicit Float responsibilities.
- Security coverage: DNS rebinding is prevented by validated-IP pinning; TLS verification and redirect revalidation are preserved.
- Recovery coverage: `local.json` and `cache.json` corruption is handled independently; original bytes are preserved/quarantined, both errors surface when both files are corrupt, and writes are blocked only for the affected file.
- Time coverage: floating times use current local timezone; reminder dedup is explicitly in-memory only; unsupported VTIMEZONE definitions fail visibly.
- Local import coverage: native picker, 5 MiB cap, no network, no secret store, unique IDs per import, no overwrite, and independent removal are implemented and tested.
- Review workflow: one primary implementer, fresh reviewer per task, findings resolved before proceeding, no parallel shared-state edits.
- Type consistency: `CalendarAccountMeta`, `CalendarAccountState`, `CalendarRuntimeError`, `StoredCalendarEvent`, `CalendarEventView`, and command names are used consistently.
- Dependency discipline: dependencies are introduced only in explicit gated tasks with `docs/DECISIONS.md` updates.
- UI scope: no month grid, no provider-specific UI outside connect/settings, no unrelated refactor.
