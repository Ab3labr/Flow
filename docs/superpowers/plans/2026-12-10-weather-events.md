# Weather mini-box + Events completion — implementation plan

**Goal:** Add a fourth mini-box (Weather, before Battery) with an opt-in Open-Meteo
provider, and make the Events mini-box a real local-calendar entry point.

**Architecture:** Weather HTTP lives in Rust (`src-tauri/src/weather.rs`) behind a
small `HttpGet` trait; Settings stay in `NotchSettings` (weather enabled + selected
place). Elements are pure and unit-tested with mocked responses. Events reuse the
existing `CalendarEventEditor` and local calendar CRUD commands; the editor now
awaits persistence before closing and scrolls inside its fixed panel height.

**Constraints:** No Home geometry/visual redesign; no webview network; Weather off
by default; no location inference; no new storage mechanism; no commit.

## Global constraints

- Home stays 560 × 190, two columns, DotMatrixClock + MusicCard + 188 px mini-box.
- Mini-box order: Calendar, Events, Weather, Battery. Calendar remains the startup
  default for existing installs.
- Session selection and saved startup default stay independent.
- New dependency: `ureq` (native-tls on Windows) justified in `docs/DECISIONS.md`;
  no CSP change; requests only from Rust.
- Event saves must await `calendar_add_event` / `calendar_update_event` /
  `calendar_delete_event`; never report success before the command resolves.
- Imported ICS events are read-only (`isEditable === false`).

## Tasks

### Task 1 — Weather in the mini-box contract (tests first)
- Files: `src/components/home/miniBoxSelection.ts`, `miniBoxSelection.test.ts`,
  `MiniBoxContainer.tsx`, `SettingsView.tsx`, `src/services/types.ts`,
  `src-tauri/src/lib.rs`.
- Tests: normalize `weather`; `HOME_MINI_BOX_IDS` order; Rust `homeMiniBox:
  "weather"` round-trip; unknown still Calendar.
- Implement id, order, icon (`CloudSun`), Rust enum/deserializer.

### Task 2 — Weather settings (tests first)
- Files: `src-tauri/src/lib.rs` (NotchSettings + tests), `src/services/types.ts`,
  `DEFAULT_NOTCH_SETTINGS`, `docs/PRIVACY.md`, `docs/DECISIONS.md`.
- Tests: default off/no location; old file loads; weather disk round-trip; invalid
  location/type falls back to None but keeps other fields.
- Implement `weather_enabled: bool` + `weather_location: Option<WeatherLocation>`
  with lenient deserializers and `weather_enabled()/weather_location()` live
  getters.

### Task 3 — Rust weather provider (tests first)
- Files: create `src-tauri/src/weather.rs`, modify `Cargo.toml`, `lib.rs`, `docs`.
- Tests (mocked `HttpGet`): geocode parsing; forecast parsing incl. null/missing
  values; WMO mapping; query encoding; cache hit/force; disabled/not-configured
  never calls HTTP; attribution constant.
- Implement `HttpGet`/`UreqHttpGet` (8 s timeout, native-tls), URL builders,
  parsers, 60 min cache, one-shot commands `weather_search`, `weather_snapshot`,
  `weather_open_attribution`.

### Task 4 — Frontend weather service/state (tests first)
- Files: `types.ts`, `tauriServices.ts`, `mockServices.ts`, `index.ts`, create
  `src/components/home/weatherState.ts` + test, `weatherService` types.
- Tests: `weatherStatus`, `shouldLoadWeather`, location selection; mock service
  never called when disabled (state helper).
- Implement wrappers and demo service.

### Task 5 — Weather card + Settings section + Notch wiring (tests first)
- Files: create `MiniWeatherBox.tsx` + test, `MiniBoxContainer.tsx`,
  `HomeView.tsx`, `SettingsView.tsx`, `Notch.tsx`, `package.json`.
- Tests: full card render, unknown `--°`, setup state, attribution; Settings search
  submit only via injected search; selecting a result calls `onChange`.
- Implement halftone SVG glyphs, hourly strip, refresh/setup actions, search form,
  disclosure, Notch effect (only when enabled + location; hourly interval; manual
  refresh; safe failure copy).

### Task 6 — Events save/edit/delete completion (tests first)
- Files: `CalendarEventEditor.tsx`, `CalendarView.tsx`, `Notch.tsx`,
  `HomeView.tsx`, `MiniBoxContainer.tsx`, `MiniEventsBox.tsx`,
  `CalendarView.test.ts`, create `MiniEventsBox.test.ts`,
  `tauriCalendarService.test.ts`.
- Tests: add/edit/delete command + published snapshot; rejection propagates and no
  false success; editor keeps open + shows `Couldn't save event`; mini-box add/edit
  callbacks; imported event has no edit; Join only HTTPS; empty/notice states.
- Implement async editor with scrollable body, full-panel Home overlay, awaited
  persistence, success/error notice, richer Events card.

### Task 7 — Docs + verification
- Update `docs/PRIVACY.md`, `DECISIONS.md`, `ARCHITECTURE.md`, `FEATURES.md`.
- Run `pnpm test`, `pnpm exec tsc --noEmit`, `pnpm build`, `cargo test --locked`,
  `cargo check --locked`, `git diff --check`, `git status --short`,
  `git diff --stat`.

## Review focus
- Malformed/hostile saved settings and API JSON must not crash or reset other data.
- Weather disabled must never issue a request, including during search.
- A failed event save must not close the editor or show a success notice.
- Imported events must never open the editor or receive update/delete calls.
- The mini-box must remain usable at 188 × 96 without clipping.
