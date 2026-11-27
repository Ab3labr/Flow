# Calendar Phase 6 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development with the owner-approved workflow in "Review workflow": one primary implementation agent for all tasks, plus a fresh independent reviewer after each task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship a reliable, provider-independent calendar v1 for a single-user Windows desktop app: local events, local `.ics` imports, reminders, meeting links, and compact-bar integration, with Google/Microsoft and remote feed sync deferred.

**Architecture:** Rust owns persistence, normalization, reminders, and file-only `.ics` import. Settings store only persistent account/calendar preferences; runtime state lives in memory and is emitted to React. React consumes a read-only `CalendarSnapshot` and preserves the existing Apple-inspired notch and compact-bar UI. The structures in "Revised architecture" remain extensible for future providers without implementing OAuth or network sync now.

**Tech Stack:** Rust/Tauri 2, serde/serde_json, the accepted atomic JSON storage pattern, `chrono`/`chrono-tz`, React 19, TypeScript, Tailwind v4, Motion, node:test. Local import uses `icalendar = "=0.17.17"` with features `parser`, `recurrence`, and `chrono-tz`, plus Tauri's official native dialog plugin on the Rust side. No HTTPS client, DNS pinning, Credential Manager, or OAuth dependency in this run.

**Spec:** This plan's "Revised architecture" section plus the owner-approved 2026-11-26 scope revision below: local-first Calendar v1, remote ICS networking deferred, Task 1 preserved.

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

## Scope revision (owner-approved 2026-11-26)

- Tasks 1 and 2 are accepted and unchanged. Task 1 remains commit `78da69a`; Task 2 remains commits `eb79ee5` and `498f0a4`.
- The remaining work is three tasks: commands/state/reminders, React wiring, and file-only `.ics` import. Sections C and the remote portions of D/G in "Revised architecture" are design reference for later work, not implementation scope in this run.
- Essential safeguards stay: no silent data loss, reliable local persistence, stable event IDs, correct event selection, basic reminder lifecycle, safe imported files, and caller-supplied timezone recomputation.
- Deferred: remote ICS fetching, DNS pinning, redirect revalidation, Credential Manager/secret store, `reqwest`, ETag/validator sync, Google/Microsoft OAuth, and advanced optimization or resource-management systems.

## Scope clarifications (owner-approved 2026-11-27)

- **Reminder scheduler:** keep one simple 30-second thread, but preserve startup firing within five minutes, sleep/wake recomputation, rescheduled/cancelled event invalidation, timezone-identity invalidation, overlap selection by soonest start, and in-memory-only deduplication that does not survive restart.
- **Timezone:** React supplies `Intl.DateTimeFormat().resolvedOptions().timeZone` as `tzId` through `calendar_get_state`; Rust stores it in `CalendarState`, rebuilds the engine when it changes, and falls back to UTC for recomputation if the value is missing or invalid. Stored raw values are never mutated.
- **Meeting links:** `calendar_open_url` accepts only `https://` URLs, validates them in Rust, and opens them only after an explicit user action. Non-Windows builds return an unsupported error rather than attempting OS-specific launch code.
- **ICS import:** the native picker runs inside the Rust command so the Float panel remains open. A failed import returns an error without mutating the previous cache, so existing imported calendars cannot be overwritten or removed.
- **Parser support:** implement only the agreed fixture cases and common calendar use cases. Unsupported formats, recurrence constructs, or timezone definitions must return a controlled error rather than producing incorrect events.

## Verified baseline for the first four safeguards

Verified directly on 2026-11-26 at clean HEAD `498f0a4`; no implementation report was trusted without code and test evidence.

- File-scoped corruption recovery is present in `src-tauri/src/calendar/store.rs:113-132,171-249` and committed in `eb79ee5` plus `498f0a4`; tests `corrupt_local_storage_is_quarantined_and_exposed`, `corrupt_provider_cache_is_quarantined_and_exposed`, `corrupt_local_bytes_are_preserved`, `corrupt_provider_bytes_are_preserved`, `corrupt_local_does_not_hide_valid_provider_cache`, `corrupt_provider_cache_does_not_hide_valid_local_events`, and `both_corrupt_files_return_two_errors` passed in the fresh `cargo test` run.
- Atomic hidden temp + rename writes and cleanup on both write and rename failure are present in `src-tauri/src/calendar/store.rs:138-165`; tests `atomic_temp_files_are_cleaned_up` and `temp_is_cleaned_up_when_write_fails` passed.
- Persisted monotonic local IDs and restart-safe CRUD are present in `src-tauri/src/calendar/adapters/local.rs:141-196`; tests `create_update_delete_uses_monotonic_ids_and_persists`, `create_edit_delete_persists`, and `restart_reload_restores_events_and_id_counter` passed.
- Soonest eligible `next_event` with stable tie-break is present in `src-tauri/src/calendar/engine.rs:129-135,230-249`; display order stays all-day-first. Tests `next_event_prefers_soonest_start_over_later_all_day`, `next_event_excludes_past_cancelled_transparent_and_hidden_calendars`, `next_event_selects_all_day_event`, `sorts_all_day_before_timed_events`, and `sorts_equal_starts_by_id` passed.
- Fresh result: `cd src-tauri && cargo test` → `191 passed; 0 failed`, plus `0 passed; 0 failed` for binary and doc-test targets. Only the two pre-existing `src/notes.rs` dead-code warnings remain.

## Review workflow

- Use **one primary implementation agent** for the three remaining tasks, resumed by session id so it retains continuity over shared models, storage, and command registration.
- After each task, dispatch a **fresh independent reviewer** with the task brief, implementer report, and diff package. The reviewer must not be a subagent of the implementation agent.
- Resolve all Critical/Important review findings before starting the next task. Record the resolution in the ledger.
- Do **not** parallelize implementation work across tasks or subagents. Shared models, persistence, and command registration are single-writer boundaries.
- A reviewer may be re-used only for a scoped re-review of fixes from the same task; every new task gets a fresh reviewer.

## Review Focus

- **Persistent metadata vs runtime state:** sync status, errors, and transient import state must never be written to `settings.json`. Covered by Task 1 settings serialization tests and Task 3 command tests.
- **Time fidelity across restart:** all-day dates, original RFC 5545 date/time values, offsets, timezone IDs, and recurrence identity must survive cache reload. Covered by Task 1 serde tests, Task 2 engine tests, and Task 5 parser/import tests.
- **Corrupt storage recovery:** damaged `local.json` and `cache.json` must be handled independently: original bytes preserved/quarantined, no empty replacement, separate runtime errors, and writes blocked only for the affected file. Already covered by Task 2 store tests; Task 3 command tests verify the commands surface them.
- **Hostile local ICS input:** oversized files, wrong extensions, unsupported custom `VTIMEZONE`, cancelled events, and recurrence exceptions must fail visibly without losing previous imports. Covered by Task 5 parser and import tests. Remote-host/redirect/DNS threats are explicitly deferred.
- **Reminder correctness around time changes:** startup, sleep/wake, clock jumps, timezone changes, cancellation, rescheduling, overlap, floating-time normalization, and restart behavior must not produce stale or duplicate compact-bar reminders. Covered by Task 2 reminder tests; Task 3 verifies command-driven emission.
- **Next-event correctness:** cancelled, transparent/free, hidden, past, all-day, and equal-start events must produce deterministic next-event selection. Covered by Task 2 engine tests and Task 3 command tests.
- **Local ICS import identity:** native file picker, 5 MiB cap, no network, no secret store, unique calendar/source ID per imported file, no overwrite of earlier imports, and independent removal. Covered by Task 5 import tests.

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

**Current v1 files (Tasks 1-5):**

- `src-tauri/src/calendar/mod.rs` — module wiring only; accepted in Task 2.
- `src-tauri/src/calendar/model.rs` — canonical and view DTOs; accepted in Task 1.
- `src-tauri/src/calendar/store.rs` — `local.json` and `cache.json`, atomic writes, load/save; accepted in Task 2.
- `src-tauri/src/calendar/engine.rs` — aggregation, sorting, next-event selection, snapshot construction; accepted in Task 2.
- `src-tauri/src/calendar/reminders.rs` — reminder key state and evaluation; accepted in Task 2.
- `src-tauri/src/calendar/meetings.rs` — meeting URL extraction/provider detection; accepted in Task 2.
- `src-tauri/src/calendar/adapters/mod.rs` and `adapters/local.rs` — adapter wiring and local event CRUD; accepted in Task 2.
- Create `src-tauri/src/calendar/state.rs` — shared state, command handlers, and the single reminder thread (Task 3).
- Create `src-tauri/src/calendar/ics/mod.rs`, `ics/parse.rs`, `ics/import.rs` — module wiring, bounded RFC 5545 parsing, and pure local import (Task 5).
- Create `src-tauri/src/calendar/ics/fixtures/*.ics` — minimal recurrence/timezone/all-day/cancellation fixtures (Task 5).
- Modify `src-tauri/src/lib.rs` — command registration and calendar state setup (Tasks 3 and 5).
- Modify `src-tauri/Cargo.toml` and `Cargo.lock` only in the dependency-gated import task.
- Create `src-tauri/tests/calendar_commands.rs` and `src-tauri/tests/calendar_local_import.rs` for command/import acceptance.
- Modify `docs/DECISIONS.md`, `docs/PRIVACY.md`, `docs/PROGRESS.md` per task.

**Deferred files (do not create in this run):**

- `src-tauri/src/calendar/ics/policy.rs` — URL/IP/redirect validation.
- `src-tauri/src/calendar/ics/fetch.rs` — HTTPS fetch with validated-IP pinning, timeout/body cap.
- `src-tauri/src/calendar/adapters/ics.rs` — remote feed sync orchestration.
- `src-tauri/src/calendar/secret_store.rs` — secret-store trait and Windows Credential Manager implementation.
- `src-tauri/capabilities/default.json` — only if a frontend-side dialog API is chosen instead of the Rust-side picker.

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

## Task 3: Local commands, state, events, and reminders — Phase 6A gate

**Files:**
- Create: `src-tauri/src/calendar/state.rs`
- Modify: `src-tauri/src/calendar/mod.rs`
- Modify: `src-tauri/src/lib.rs:17-45`, `src-tauri/src/lib.rs:152-176`
- Create: `src-tauri/tests/calendar_commands.rs`
- Modify: `docs/PROGRESS.md`

**Interfaces:**
- Consumes: `CalendarStore`, `CalendarCache`, `LocalAdapter`, `LocalEventDraft`, `CalendarEngine`, `ReminderState`, `CalendarSnapshot` from Task 2.
- Produces:
  - `CalendarState::new(config_dir: PathBuf) -> Result<CalendarState, String>`
  - `calendar_get_state(tz_id: String) -> Result<CalendarSnapshot, String>`
  - `calendar_add_event(input: LocalEventDraft) -> Result<CalendarSnapshot, String>`
  - `calendar_update_event(id: String, input: LocalEventDraft) -> Result<CalendarSnapshot, String>`
  - `calendar_delete_event(id: String) -> Result<CalendarSnapshot, String>`
  - `calendar_set_account_visible(id: String, visible: bool) -> Result<CalendarSnapshot, String>`
  - `calendar_set_calendar_visible(account_id: String, calendar_id: String, visible: bool) -> Result<CalendarSnapshot, String>`
  - `calendar_refresh() -> Result<CalendarSnapshot, String>` — local-only no-op
  - `calendar_open_url(url: String) -> Result<(), String>` — validates `https://` then opens with the existing explorer.exe pattern behind `#[cfg(windows)]`
  - `calendar_changes() -> Result<Vec<String>, String>` — test-only diagnostic hook for emitted event payloads
  - Events: `calendar-changed`, `calendar-reminder`
  - Internal: one `Arc<Mutex<CalendarState>>` holding `cache`, `accounts`, `engine`, `reminder_state`, `config_dir`, and `tz_id`.

**Architecture decisions:**
- `calendar_get_state(tz_id)` is the timezone entry point. The React service supplies `Intl.DateTimeFormat().resolvedOptions().timeZone`; the state stores it and rebuilds the engine when it changes. No `iana-time-zone` dependency. Missing or invalid `tz_id` uses UTC for recomputation and leaves stored raw values unchanged.
- All mutations use dedicated Rust load-modify-save helpers. TypeScript never writes `settings.json` or the calendar cache directly.
- One 30-second reminder thread evaluates the current engine snapshot. It preserves Task 2 behaviour: startup firing within five minutes, sleep/wake recomputation, no late firing after an event has started, clock-jump invalidation, timezone-identity invalidation, reschedule and cancellation invalidation, in-memory-only deduplication, and overlap selection by soonest start.
- Emit `calendar-changed` after every successful mutation and `calendar-reminder` with the first candidate only. An empty evaluation clears the compact-bar reminder state on the frontend.
- Storage errors are copied into every `CalendarSnapshot`; writes remain blocked only for the corresponding corrupt file.
- `calendar_open_url` is the only meeting-link launch path. It accepts only `https://` URLs, validates them in Rust, and launches only after an explicit user action. Non-Windows builds return an unsupported error.

- [ ] **Step 1: Write failing command acceptance tests**

In `src-tauri/tests/calendar_commands.rs`, add:
  - `phase6a_create_edit_delete_persists`
  - `phase6a_restart_recovery`
  - `phase6a_sorting_is_deterministic`
  - `phase6a_next_event_selection_is_correct`
  - `phase6a_reminder_fires_once_and_clears_after_start`
  - `phase6a_snapshot_contains_only_view_fields`
  - `phase6a_corrupt_local_storage_is_exposed_and_blocks_only_local_writes`
  - `phase6a_corrupt_provider_cache_is_exposed_and_blocks_only_cache_writes`
  - `phase6a_timezone_change_recomputes_floating_event`
  - `phase6a_open_url_rejects_non_https`

Use real temp config directories. Assertions must include reload after restart, exact deterministic IDs/order, one reminder payload within the five-minute window, no late reminder after start, and no canonical extra fields in snapshots.

- [ ] **Step 2: Run command tests**

Run: `cd src-tauri && cargo test --test calendar_commands`
Expected: FAIL because commands are not registered.

- [ ] **Step 3: Implement `CalendarState` and command handlers**

Create `src-tauri/src/calendar/state.rs` with the interfaces above. Keep command bodies thin: load cache/settings, apply the Task 2 adapter or engine operation, call `CalendarStore::save`, rebuild the engine, emit `calendar-changed`, and return the snapshot. Do not add a generic repository layer or extra scheduler abstraction.

- [ ] **Step 4: Implement reminder emission**

Start one named `float-calendar-reminders` thread in state setup. Every 30 seconds it takes the mutex, rebuilds the engine snapshot with the stored `tz_id`, calls `ReminderState::evaluate`, and emits only the first candidate as `calendar-reminder`; an empty result emits a clearing payload. Never include event bodies, file contents, or secrets in reminder payloads.

- [ ] **Step 5: Run command tests**

Run: `cd src-tauri && cargo test --test calendar_commands`
Expected: PASS.

- [ ] **Step 6: Run full Rust checks**

Run: `cd src-tauri && cargo test && cargo check`
Expected: PASS, with only the two pre-existing `src/notes.rs` warnings.

- [ ] **Step 7: Manual smoke**

Run `pnpm tauri dev` only if command wiring needs confirmation. No calendar UI is required yet. Confirm logs contain no calendar content at error level.

- [ ] **Step 8: Mark Phase 6A complete and commit**

```bash
git add src-tauri docs/PROGRESS.md
git commit -m "feat(calendar): complete phase 6a local engine gate"
```

**Phase 6A acceptance criteria:** create/edit/delete works through commands, data survives restart, sorting and next-event selection are deterministic, reminders appear once and do not fire late, snapshots expose storage errors independently, writes are blocked only for the affected corrupt file, caller timezone changes recompute floating events, non-HTTPS meeting URLs are rejected, and no calendar UI wiring has started.

---

## Task 4: React read model and UI wiring — Phase 6B

**Files:**
- Modify: `src/services/index.ts`
- Modify: `src/services/types.ts`
- Create: `src/services/tauriCalendarService.ts`
- Create: `src/services/calendarFormat.ts`
- Create: `src/live/useCalendarEvents.ts`
- Create: `src/live/calendarActivity.ts`
- Create: `src/components/CalendarEventEditor.tsx`
- Modify: `src/components/Notch.tsx`, `src/components/CalendarView.tsx`, `src/components/EventCard.tsx`, `src/components/CalendarConnect.tsx`, `src/components/SettingsView.tsx`
- Modify: `src/live/priorities.ts`
- Test: `src/services/calendarFormat.test.ts`, `src/services/tauriCalendarService.test.ts`, `src/live/calendarActivity.test.ts`, `src/components/CalendarView.test.tsx`
- Modify: `docs/PROGRESS.md`; modify `docs/LAYOUT.md` only if a dimension actually changes.

**Interfaces:**
- Consumes: all Task 3 commands/events and `CalendarSnapshot` DTOs.
- Produces:
  - `calendarService.getState(): Promise<CalendarSnapshot>`
  - `calendarService.subscribe(listener: (snapshot: CalendarSnapshot) => void): () => void`
  - `calendarService.refresh(): Promise<void>`
  - `calendarService.addEvent(draft: LocalEventDraft): Promise<void>`
  - `calendarService.updateEvent(id: string, draft: LocalEventDraft): Promise<void>`
  - `calendarService.deleteEvent(id: string): Promise<void>`
  - `calendarService.setAccountVisible(id: string, visible: boolean): Promise<void>`
  - `calendarService.setCalendarVisible(accountId: string, calendarId: string, visible: boolean): Promise<void>`
  - `calendarService.join(url: string): Promise<void>`
  - `useCalendarEvents(): { snapshot, events, nextEvent, refresh }`
  - `buildCalendarActivity(nextEvent: CalendarEventView): LiveActivity | null`

**Architecture decisions:**
- Wire the existing calendar components to real data; do not rebuild their visuals, copy, spacing, or animations.
- `CalendarEventEditor` reuses existing pill/input styling and supports title, start/end, all-day, description, location, and delete. It writes only through `calendarService`.
- `calendarService.getState()` computes the browser timezone once and passes it as `tzId`; subsequent invocations reuse the last snapshot cache.
- `calendar-reminder` replaces the existing JavaScript reminder timer/ref logic in `Notch.tsx`. Use only the first candidate; clear the activity on an empty payload.
- `calendarUpcoming` is a persistent compact-bar priority between music and timer. Keep `meetingReminder = 80` unchanged.
- `CalendarConnect.tsx` hides provider-specific sign-in UI in real mode for v1 and shows only the local calendar plus file-import affordance added in Task 5.

- [ ] **Step 1: Write failing formatter tests**

Add `calendarFormat.test.ts` cases for real date label, all-day label, live state, 12/24-hour time, and Webex detection. Run `pnpm test calendarFormat`; expected FAIL.

- [ ] **Step 2: Implement `calendarFormat.ts`**

Use pure helpers only. No provider logic and no network access.

- [ ] **Step 3: Write failing service tests**

Add `tauriCalendarService.test.ts` cases for service selection under mock mode, snapshot-then-listen, stale-payload guards, `tzId` forwarding, and `join` invoking `calendar_open_url` only for an https URL. Run `pnpm test calendarService`; expected FAIL.

- [ ] **Step 4: Implement `tauriCalendarService.ts` and service selection**

Use `invoke`, `registerTauriListener`, and the existing mock/tauri service pattern. Cache the last snapshot; never store tokens, secrets, or raw provider data.

- [ ] **Step 5: Write failing compact activity tests**

Add `calendarActivity.test.ts` asserting one stable `calendar-next` activity, `calendarUpcoming` priority, `hover: "expand"`, no activity for no next event, and stable renderer identity for repeated calls. Run `pnpm test calendarActivity`; expected FAIL.

- [ ] **Step 6: Implement compact activity and priority**

Create `src/live/calendarActivity.ts` and add `calendarUpcoming` to `src/live/priorities.ts`. Do not change other priorities or music behavior.

- [ ] **Step 7: Write failing CalendarView tests**

Add `CalendarView.test.tsx` cases for no accounts, empty day, local storage error, both storage errors, all-day event, floating-time event, live event, deterministic order, and Join button presence. Use provider-neutral fixtures. Run `pnpm test CalendarView`; expected FAIL.

- [ ] **Step 8: Wire UI and reminders**

Replace mock accounts/events in `Notch.tsx` with `useCalendarEvents()`. Wire Add/Edit/Delete, visibility toggles, Join, non-sensitive recovery messages, and Rust reminder events. Remove the local JS reminder timer/ref logic. Keep hardcoded design values intact except the real date label.

- [ ] **Step 9: Run frontend verification**

Run: `pnpm test && pnpm exec tsc --noEmit && pnpm build`
Expected: PASS.

- [ ] **Step 10: Manual acceptance**

Run `pnpm tauri dev`; confirm cached events appear, Add/Edit/Delete work, restart preserves events, compact bar shows the next event, and a five-minute reminder appears once.

- [ ] **Step 11: Mark Phase 6B complete and commit**

```bash
git add src docs/PROGRESS.md
git commit -m "feat(calendar): wire local calendar UI"
```

**Phase 6B acceptance criteria:** UI uses real local events through the service layer, existing design language is preserved, compact bar shows the correct next event, reminders come from Rust, Join opens only safe https URLs, no provider-specific API appears in React, and mock mode still works for development.

---

## Task 5: File-only local `.ics` import — Phase 6C-lite

**Files:**
- Create: `src-tauri/src/calendar/ics/mod.rs`
- Create: `src-tauri/src/calendar/ics/parse.rs`
- Create: `src-tauri/src/calendar/ics/import.rs`
- Create fixtures: `src-tauri/src/calendar/ics/fixtures/timed.ics`, `all_day.ics`, `floating.ics`, `weekly.ics`, `monthly.ics`, `cancelled.ics`, `dst_europe_berlin.ics`, `unsupported_vtimezone.ics`
- Modify: `src-tauri/src/calendar/mod.rs`, `src-tauri/src/calendar/state.rs`, `src-tauri/src/lib.rs`
- Modify: `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`
- Modify: `src/components/CalendarConnect.tsx`, `src/components/SettingsView.tsx`, `src/services/tauriCalendarService.ts`
- Test: `src-tauri/tests/calendar_local_import.rs`, `src/services/tauriCalendarService.test.ts`, `src/components/CalendarConnect.test.tsx`
- Modify: `docs/DECISIONS.md`, `docs/PRIVACY.md`, `docs/PROGRESS.md`

**Dependency gate:**
- Add exactly `icalendar = { version = "=0.17.17", default-features = false, features = ["parser", "recurrence", "chrono-tz"] }` with the one-line justification: maintained RFC 5545 parser whose recurrence support covers bounded RRULE/RDATE/EXDATE expansion without hand-rolled recurrence code.
- Add `tauri-plugin-dialog` on the Rust side with the one-line justification: native OS file picker for user-selected local `.ics` files without giving the webview filesystem access. No frontend dialog capability change.
- Do not add `reqwest`, `url`, Credential Manager crates, or `rrule2`.

**Interfaces:**
- Consumes: `CalendarStore`, `CalendarCache`, `CalendarEngine`, `CalendarSnapshot`, `StoredCalendarEvent` from Tasks 1-3.
- Produces:
  - `const IMPORT_HORIZON_DAYS: i64 = 365`
  - `parse_ics(bytes: &[u8], now_ms: i64, horizon_days: i64) -> Result<ParsedIcs, ParseError>`
  - `ParsedIcs { events: Vec<StoredCalendarEvent>, tombstones: Vec<String>, calendar_name: Option<String> }`
  - `ParseError::UnsupportedTimezone { tzid_hint: Option<String> }`
  - `import_local_ics_file(path: &Path, bytes: &[u8], cache: &CalendarCache) -> Result<CalendarCache, ImportError>`
  - `remove_local_import(cache: &CalendarCache, calendar_id: &str) -> Result<CalendarCache, ImportError>`
  - `calendar_import_local_ics() -> Result<CalendarSnapshot, String>` — opens native picker; returns unchanged snapshot on cancel
  - `calendar_remove_local_import(calendar_id: String) -> Result<CalendarSnapshot, String>`
  - Frontend: `calendarService.importLocalIcs(): Promise<void>`, `calendarService.removeLocalImport(calendarId: string): Promise<void>`

**Architecture decisions:**
- Imported calendars live under the built-in `local` account in existing `cache.json`; only generated calendar/source IDs and generic labels are persisted. The selected file path is never stored.
- Use the existing `cache.next_local_id` counter for `ics-import-<n>` calendar IDs and `file-import-<n>` source IDs, incrementing it on every import. This preserves Task 1/Task 2 storage shapes and never reuses an ID after removal.
- Parse IANA `TZID`s with `chrono-tz`; preserve raw values. Floating times remain floating and are recomputed by the engine with the caller's `tz_id`. Custom/non-IANA `VTIMEZONE` definitions return `ParseError::UnsupportedTimezone` instead of being approximated.
- Expansion is bounded by `IMPORT_HORIZON_DAYS` from `now_ms`. Use `icalendar` recurrence support only; never `all_unchecked()`.
- Import is file-only: no URL input, no network call, no Credential Manager, and no source path in settings/cache/logs.
- The native file picker runs inside the Rust command, so the Float panel remains open while the user chooses a file.
- Import is atomic from the cache perspective: on validation or parse failure, return `ImportError` without mutating the previous cache, so failed imports cannot overwrite or remove existing imported calendars.
- Unsupported formats, recurrence constructs, or timezone definitions must return a controlled error rather than producing incorrect events.

- [ ] **Step 1: Write failing parser tests**

Add inline tests in `parse.rs`: `weekly_rule_expands_within_horizon`, `monthly_rule_expands_within_horizon`, `weekly_rule_preserves_series_id`, `rdate_adds_instance`, `exdate_removes_instance`, `recurrence_id_exception_overrides_instance`, `status_cancelled_standalone_produces_tombstone`, `status_cancelled_exception_suppresses_one_occurrence`, `europe_berlin_dst_keeps_wall_time`, `utc_event_preserves_z_raw_value`, `floating_time_preserves_raw_value`, `floating_time_recomputed_by_engine`, `all_day_uses_exclusive_end_date`, `iana_vtimezone_definition_is_accepted`, and `unsupported_custom_vtimezone_is_controlled_error`. Run `cd src-tauri && cargo test calendar::ics::parse`; expected FAIL.

- [ ] **Step 2: Implement `parse_ics`**

Map `VEVENT` fields to the Task 1 canonical model. Keep master/exception grouping by UID, apply RDATE/EXDATE and cancellation explicitly, and preserve raw date/time identity for engine recomputation.

- [ ] **Step 3: Write failing local import tests**

In `src-tauri/tests/calendar_local_import.rs`, add: `rejects_non_ics_extension`, `rejects_missing_ics_extension`, `rejects_oversized_file`, `import_creates_unique_ics_import_calendar`, `multiple_imports_do_not_overwrite_each_other`, `remove_one_import_preserves_other_imports`, `parse_error_preserves_previous_import`, `import_survives_restart`, `import_does_not_use_network_or_secret_store`, and `cancelled_imported_event_is_not_shown`. Run `cd src-tauri && cargo test --test calendar_local_import`; expected FAIL.

- [ ] **Step 4: Implement pure importer and commands**

Create `import.rs` with the interfaces above. Validate extension and 5 MiB cap before reading; call `parse_ics`; allocate unique IDs from `next_local_id`; add the calendar to local account metadata; save cache and settings through Rust helpers. Wire the two commands as thin wrappers around the native picker and importer.

- [ ] **Step 5: Write failing frontend import tests**

Add `tauriCalendarService.test.ts` cases for import/remove invocation and `CalendarConnect.test.tsx` cases for import action, one Remove control per imported calendar, visible import errors, no URL field, and no provider-specific wording. Run `pnpm test CalendarConnect`; expected FAIL.

- [ ] **Step 6: Wire frontend import UI**

Add the service methods and compact import/remove controls using existing CalendarConnect/Settings styling. Re-render from `calendar-changed` snapshots. Do not add a URL input or provider setup flow.

- [ ] **Step 7: Run full verification**

Run: `cd src-tauri && cargo test && cargo check`, then `pnpm test && pnpm exec tsc --noEmit && pnpm build`. Expected: PASS, with only the two pre-existing `src/notes.rs` warnings.

- [ ] **Step 8: Manual acceptance**

Run `pnpm tauri dev`; import two local `.ics` files, confirm both appear with distinct IDs, no network or credential prompt occurs, removing one leaves the other intact, both survive restart, and cancelled/imported exceptions display correctly.

- [ ] **Step 9: Mark Phase 6 local v1 complete and commit**

```bash
git add src-tauri src docs/DECISIONS.md docs/PRIVACY.md docs/PROGRESS.md
git commit -m "feat(calendar): add local ics import and finish calendar v1"
```

**Phase 6C-lite acceptance criteria:** local `.ics` import uses only a user-selected file, enforces extension and 5 MiB limits, parses bounded recurrence/all-day/floating/timezone fixtures, rejects unsupported custom timezones visibly, assigns unique calendar/source IDs without overwriting earlier imports, removes only the selected import, preserves prior imports on parse failure, survives restart, performs no network or secret-store access, and does not persist the source path.

---

# Deferred work — not part of this implementation run

- **Remote ICS URL feeds:** HTTPS URL input, `validate_ics_url`, `ResolveHosts`, DNS pinning, redirect revalidation, `reqwest`, ETag/validator conditional requests, body/timeout policies, and per-account remote sync state.
- **Credential storage:** `SecretStore`, Windows Credential Manager, `source_ref` secrets, and all secret-target inventory work.
- **OAuth providers:** Google and Microsoft adapters, OAuth clients, scopes, sync tokens, and Graph delta. Adapter and UI boundaries must remain ready for them, but nothing is registered or imported now.
- **Advanced calendar coverage:** large fixture matrices, custom `VTIMEZONE` rule parsing/approximation, month grid UI, provider-specific setup screens, automatic update checks, and optimization/resource-management systems without a demonstrated need.
- **No Task 1 redo:** commit `78da69a` stays as accepted. Any future change to the canonical model must identify a concrete defect and be reviewed separately.
