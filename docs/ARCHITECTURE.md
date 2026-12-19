# ARCHITECTURE (as built)

Float is a Windows-only Tauri 2 desktop utility: React 19 + TypeScript +
Tailwind v4 + Motion frontend, Rust backend, bundled into `Float` with an NSIS
installer target. It has one visual notch/compact-bar container, an optional
separate Performance Bar overlay webview, and a tray icon. Values and
behavior below are taken from current source/config; status matters because
some older planning docs describe phases that are not wired in the UI.

## Toolchain and configuration

- `package.json`: `name: "float"`, `version: "0.1.0"`, `private: true`, no
  project license field. Scripts: `dev` (Vite), `build` (Vite), `test`
  (explicit `node --test` suite, currently 31 files), `preview`, `format`
  (`oxfmt`), `tauri` (Tauri CLI).
- `.mise.toml`: Node 22, pnpm 10.34.3.
- `src-tauri/Cargo.toml`: package `float` 0.1.0, edition **2024**,
  `rust-version = "1.90"`, description "Float - a hidden-by-default Windows
  notch utility", `license = ""`, `repository = ""`, authors `["you"]`. No
  root Cargo workspace, CI workflows, or repo license file exist.
- Frontend deps: React 19, Motion 14, lucide-react, `@tauri-apps/api` 2.12.5,
  bundled Inter (`@fontsource-variable/inter`). Dev: Vite 8, TypeScript 5.7,
  Tailwind 4, jsdom 31 for component tests, oxfmt.
- Rust deps: `tauri 2.12.6` (`tray-icon` feature), `tauri-build 2.7.5`,
  `serde`/`serde_json`, `chrono`, `chrono-tz =0.10.4`,
  `icalendar =0.17.17`, `image` (png/jpeg/gif/bmp/webp), `log`,
  `tauri-plugin-log`, `tauri-plugin-notification`, `tauri-plugin-dialog`,
  `windows 0.62` (Win32/SMTC/power/registry/hotkeys/PDH/IP Helper/ICMP/NVML/
  D3D-fullscreen/notes-time features), `trash 5.4.0`, plus Windows-only
  `ureq 3.6` (`gzip`, `native-tls`) used solely by Weather. No `reqwest`,
  updater, autostart, single-instance plugin, global-shortcut plugin,
  keyring, `notify`, `windows-capture`, or opener plugin.

## Tauri config and security boundary

- `productName` "Float"; identifier `com.float.app.windows`; main window
  label `main`, title `Float`, **560x400**, transparent, frameless,
  always-on-top, skip-taskbar, hidden by default; bundle targets `all`, icons
  listed; `withGlobalTauri: true`.
- Production CSP is local-only: `default-src 'self'`; `script-src 'self'`;
  `style-src 'self' 'unsafe-inline'`; `font-src 'self'`; `img-src 'self'
  data:`; `connect-src ipc: http://ipc.localhost`; frames/objects/base/form/
  worker `'none'`. `devCsp` adds only the local Vite dev server
  `ws://localhost:8443 http://localhost:8443` and local `connect-src`.
- `appDirectoriesOverride.log` pins logs to `$CONFIG/Float/logs`.
- PresentMon resources are mapped to `presentmon/` (`PresentMon-2.6.1-x64.exe`,
  `LICENSE.txt`, `README.txt`), bundled in installers.
- Capability `default.json` (windows `main` and `performance`) grants
  `core:default`, `log:default`, `notification:default`, `core:path:default`,
  window focus/ignore-cursor-events/always-on-top/skip-taskbar/show/hide/
  close/center/size/position/start-dragging permissions and
  `core:app:allow-exit`. No shell/fs/http/process permission exists.

## Frontend structure (as built)

```
src/main.tsx                 ReactDOM.createRoot → <App/>; imports bundled Inter
src/App.tsx                  Tauri: renders only <Notch/>; browser: fake desktop + Notch
src/index.css                Tailwind v4, Inter variable font-family, base layer,
                             .volume-range, .notch-scroll, reduced-motion
src/components/
  Notch.tsx                  panel state, open/close triggers (JS prototype/fallback),
                             tabs, activity registration, note session owner
  TopBar.tsx                 tab bar + PressButton (Home/Timer/Calendar/Notes/Capture/Settings)
  MusicCard.tsx              now-playing card, palette ambient background, transport
  EventCard.tsx              legacy/mock home event card + JoinButton
  TimerView.tsx              single-focus timer UI + wheel/digit editor
  CalendarView.tsx           today list + empty/error state
  CalendarConnect.tsx        real: local .ics import; mock: provider sheet
  CalendarEventEditor.tsx    shared add/edit/delete event editor
  NotesView.tsx              note editor + recent popover (session service)
  CaptureView.tsx            mock Snip/Record tiles
  SettingsView.tsx           weather, toggles, shortcuts, performance, compact bar,
                             calendars, notes status
  ErrorBoundary.tsx          per-tab crash fallback
  panelGeometry.ts           shared vertical chrome budget constant (52)
  home/
    HomeView.tsx             Home content row (156 px) + MusicCard + MiniBox
    homeLayout.ts            500x208 panel, 156 content, 176 mini-box
    MiniBoxContainer.tsx     four-tab segmented mini-box (Calendar/Events/Weather/Battery)
    MiniCalendarBox.tsx      real month grid (6 rows fixed)
    MiniEventsBox.tsx        next events + Home editor entry
    MiniWeatherBox.tsx       Open-Meteo card + attribution
    MiniBatteryBox.tsx       power/battery card
    weatherState.ts / weatherGlyph.ts / miniBoxSelection.ts
src/live/
  types.ts, priorities.ts, pickActivity.ts, useLiveActivities.ts
  CompactBar.tsx, Equalizer.tsx, geometry.ts
  windowTransition.ts, useWindowTransition.ts
  hoverIntent.ts             pure hover-expand/leave intent (tested)
  compactMedia.ts, powerActivity.ts, privacyActivity.ts, calendarActivity.ts
  albumArtPalette.ts         local album-art palette extraction/cache (uncommitted)
  useTimer.ts, useCalendarEvents.ts, useDominantColor.ts, motion.ts
src/performance/
  PerformanceBar.tsx, format.ts; root performance.html + src/performance/main.tsx entry
src/notes/
  noteSession.ts, chooseNoteOnOpen.ts (React-free session/save queue + open rule)
  noteData.ts
src/services/
  env.ts                     isTauriApp / isMockMode
  index.ts                   chooses mock vs Tauri service per feature
  types.ts                   DTOs (Track, CalendarEvent, Note, NotchSettings, ...)
  mockServices.ts            browser/demo fixtures (tracks/accounts/events/timer/notes)
  tauriServices.ts           invoke/listen wrappers for real mode
  tauriCalendarService.ts    canonical Calendar read model over Rust commands
  mockCalendarReadService.ts demo projection of mock fixtures into same contract
  performanceService.ts      performance snapshot/visibility wrapper
  shortcuts.ts, uiService.ts, listenerRegistry.ts, debugLog.ts, calendarFormat.ts
```

### Frontend state and service selection

- `src/services/index.ts` selects implementations via `isMockMode`:
  - mock mode when `VITE_USE_MOCK=1` or not running under Tauri;
  - real: `mediaService`, `powerService`, `privacyService`, `settingsService`,
    `timerService`, `noteService`, `weatherService`, `calendarReadService`,
    `performanceService`.
  - `calendarService` (legacy mock facade) and `captureService` are always
    mock. `tauriCalendarService` has no mock fallback in real mode.
- `Notch.tsx` owns tab/open/pinned/hover state, the single `useNoteSession`
  session, tab heights, the shared live-activity store integration, and
  window plan reporting (`set_ui_mode`). Tab views are wrapped in an
  `ErrorBoundary`.
- Tab heights in `Notch.tsx`: `home: HOME_PANEL_HEIGHT (208)`, `timer: 190`,
  `calendar: 230`, `capture: 185`, `settings: 340`, Notes dynamic 172–340
  (`useState(172)` + clamped height updates). Width: 500 Home, 480 otherwise.
- Window transition planner (`windowTransition.ts`) computes source/target
  geometry; `useWindowTransition` sends start and final `set_ui_mode` plans
  (one start + one final stable resize per morph), deduping commands. Rust
  owns mode/phase/logical-open and click-through policy
  (`docs/ARCHITECTURE.md#window-model` below).
- Live activities: `useLiveActivities` external store with stable
  register/update/remove, transient TTL expiry, and pure priority picker.
  Priorities in `priorities.ts`: recording 100, privacy 97, charging 95,
  timer-done 90, meeting 80, timer 60, music 10. Compact activity definitions
  cover music (including browser media opt-in), timer, recording (mock state),
  charging, mic/camera privacy, timer-done, meeting reminders and upcoming
  calendar event. Hover intent: `hover: "expand"` activities open the notch
  unpinned on `expandTab`; recording keeps hover for stop only; `"none"`
  transients do not expand. See `docs/FEATURES.md`.

## Service layer / data access

All data access goes through `src/services/*Service`; mock and real
implementations share DTO shapes. No daemon/network call exists in frontend
components.

- **Settings:** `settings_get` / `settings_set` ↔
  `%APPDATA%\com.float.app.windows\settings.json` (Tauri
  `app_config_dir()`). Rust `AppSettings` owns `NotchSettings`, notes folder
  override, calendar account metadata, timer settings, weather settings and
  `performanceFps`; atomic temp+rename writes and version migration;
  unrelated fields preserved on save. Frontend defaults live in
  `DEFAULT_NOTCH_SETTINGS` (includes `homeMiniBox: "calendar"`,
  `performanceFps: false`, `weatherEnabled: false`, timer/compact flags).
  **Known default discrepancy:** Rust `NotchSettings::default()` sets
  `performance_fps: true`, while the Rust `DEFAULT_SETTINGS` JSON seed and
  TS defaults use `false`; no test asserts the default and
  `defaults_json_matches_frontend_defaults` omits `performanceFps`.
- **Media:** Rust SMTC poll thread (`music.rs`) → `media_snapshot`,
  `media-state`; commands `media_toggle`, `media_next`, `media_prev`,
  `media_seek`. Frontend `tauriServices` + `useTimer`-style media state
  interpolates from `positionMs/capturedAtMs/rate`. Album art is read from
  the local Windows session, re-encoded to a data URL (max 256 px JPEG for
  art >400 KB; magic-byte sniffing). No online art lookup.
- **Timer:** Rust authoritative wall-clock state machine (`timer.rs`,
  `timer-state` events, 250 ms thread, completion toast + MessageBeep,
  `timer-done`); commands `timer_get`, `timer_set`, `timer_start`,
  `timer_pause`, `timer_resume`, `timer_reset`, `timer_adjust`,
  `timer_restart`. `useTimer` counts remaining time locally from `endsAtMs`.
  Mock service mirrors shape via localStorage. Running timer not persisted
  across restarts; idle duration/last-custom/sound persist.
- **Power:** Rust `power.rs` polls `GetSystemPowerStatus` every 500 ms with
  800 ms AC flicker guard and silent startup baseline; emits `power-state`;
  `power_snapshot` provides initial reading. Drives Home battery card and
  transient charging compact activity.
- **Privacy (mic/camera):** Rust `privacy_indicator.rs` reads only HKCU
  `CapabilityAccessManager\ConsentStore\microphone` and `webcam`
  `LastUsedTimeStart`/`LastUsedTimeStop` once per second (never opens
  devices); silent baseline, 30 s per-app/kind cooldown, 1 s mic+camera
  merge; emits local `privacy-state` with device kind(s) + friendly app name;
  compact transient 4 s unless full panel open.
- **Notes (active UI):** `tauriServices.notesService` is an in-memory
  session-only implementation (`sessionNotes`, `noteSeq`, listeners,
  `list/get/save/delete/remove`; `openFolder()` no-op; `folderPath()` returns
  `""`). Notes never read/write disk in the active UI. **Backend-only:**
  `src-tauri/src/notes.rs` registers a markdown file store
  (`notes_list`, `notes_get`, `notes_save`, `notes_create`, `notes_delete`,
  `notes_open_folder`, `notes_folder_path`, `notes_reveal`) with atomic
  writes, Recycle Bin deletes, 2 MB limits and slug file names; no current
  `src/` code invokes these commands. There is no frontend watcher or
  flush-request/flush-done handshake. See `docs/PRIVACY.md`.
- **Calendar:** Canonical Rust model (`src-tauri/src/calendar/`) with
  `local.json` (user local events) and `cache.json` (provider/ICS cache,
  imported `.ics` events, local-ID counter) under `app_config_dir()`;
  independent loading, atomic writes, explicit corrupt quarantine; local
  events CRUD via `calendar_get_state`, `calendar_add_event`,
  `calendar_update_event`, `calendar_delete_event`,
  `calendar_set_account_visible`, `calendar_set_calendar_visible`,
  `calendar_refresh`, `calendar_changes`, plus `calendar_import_local_ics`
  (native dialog picker + `icalendar` parser + `chrono-tz`) and
  `calendar_remove_local_import`. `calendar_open_url` opens validated HTTPS
  URLs via OS `explorer.exe` (no webview navigation). `calendar-changed` and
  `meeting-reminder` events go to the frontend; in-memory 5-minute reminder
  state prevents replay. **Not implemented:** OAuth providers, Google/
  Microsoft sync, remote ICS subscription, account connect flows. Real-mode
  `CalendarConnect` only explains local storage and offers `.ics` import.
- **Weather (opt-in):** `src-tauri/src/weather.rs` owns Open-Meteo geocoding
  and forecast via a mockable `HttpGet` trait; Windows `ureq` with 8 s
  timeout and native TLS. Rust gates `weather_search` and
  `weather_snapshot(force)` on live `weatherEnabled` + saved location;
  explicit search only for geocoding; forecast sends saved coordinates and
  `timezone=auto`; WMO code mapping; one in-memory snapshot cached 60 min;
  manual refresh bypasses cache; `weather_open_attribution` opens
  `https://open-meteo.com/` (fixed URL) through OS. No location inference.
  Frontend `MiniWeatherBox` shows Card states and attribution; Settings has
  city search/disclosure.
- **Performance:** `src-tauri/src/performance/` implements game/creative
  detection (foreground-only, Game Bar registration or D3D-fullscreen minus
  exclusions, executable allowlist for creative), local metrics (CPU, GPU
  PDH, RAM, NET, LAN ICMP, NVIDIA NVML), optional PresentMon FPS,
  debounced visibility and overlay placement. Dedicated `performance` webview
  (transparent/frameless/click-through/non-focusable) is created lazily,
  kept warm across brief switches and closed after 120 s hidden; emits
  `performance-metrics` / `performance-visibility`; commands
  `performance_snapshot`, `performance_ready`. **PresentMon 2.6.1 x64**
  bundled MIT (SHA-256
  `809C339627136CB618B1C702A330045614D90BED42A9A4C74F0D817D8142845A`);
  FPS is game-only, independent, `null` when unavailable, requires
  `Performance Log Users` (non-admin setup in `docs/FPS_SETUP.md`). No CPU
  temperature/AMD temperature/capture/injection. See `docs/FEATURES.md` and
  `docs/FPS_SETUP.md` for default/status caveats and verification boundary.
- **Capture:** `captureService` is mock only; Snip inert; Record toggles
  local `Notch` state + 1 s counter. No Rust capture module/commands exist.

## Rust backend (`src-tauri/src/`)

```
main.rs                    entry → float_lib::run()
lib.rs                     Tauri Builder, plugins, command registration, setup,
                           single-instance mutex, logging, tray, background threads
window_mode.rs             AppState (open/pinned/rect), set_ui_mode, ui_ready,
                           geometry/DPI/input policy, triggers/close routing
triggers.rs                hot-zone cursor poll, dwell/suppression, keyboard hook
                           wiring, pure trackers; mouse hook outside-click
hotkeys.rs                 RegisterHotKey global shortcuts (Alt+N/C/Z, custom),
                           live re-registration, hotkeys_status
music.rs                   SMTC poll thread, media commands, art processing
power.rs                   battery/power poll + snapshot
privacy_indicator.rs       read-only mic/camera usage timestamps
timer.rs                   authoritative timer state machine + tick/notification
notes.rs                   markdown file store (registered but not called by UI)
weather.rs                 opt-in Open-Meteo client + cache + commands
calendar/                  model, store, transaction, engine, reminders, meetings,
                           state (commands), adapters/local, ics parse/import
performance/               detection, metrics, fps (PresentMon), overlay, mod
```

- **Plugins registered:** `tauri-plugin-notification`, `tauri-plugin-dialog`,
  `tauri-plugin-log` (built in `setup` with level Error unless
  `FLOAT_DEBUG=1` → Info; file target only; 1 MB cap, KeepOne rotation).
- **Single instance:** Windows named mutex `com.float.app.windows` in setup;
  second launch exits.
- **Tray:** `TrayIconBuilder` menu "Open Float" (`open-request`, opens pinned
  and focused), "Settings" (`open-request {tab:"settings"}`), "Quit"
  (`app.exit(0)` directly). Tray icon uses the app default icon.
- **Setup startup:** applies idle mode and starts background threads (music,
  power, timer, privacy, triggers, performance, calendar reminders,
  hotkeys). Frontend must call `ui_ready` after registering Tauri listeners
  through `services/listenerRegistry.ts`; Rust then resets to
  idle/stable/logical_open=false, resets Alt tracker and flushes at most one
  queued trigger per kind. First post-ready plan bypasses dedupe; open
  requests arm a 400 ms watchdog that forces visible geometry and re-emits
  once if no plan arrives.
- **Events/commands:** commands listed in `lib.rs` `generate_handler!` plus
  emitted events (`open-request`, `close-request`, `panel-state`,
  `settings-changed`, `timer-state`, `timer-done`, `media-state`,
  `power-state`, `privacy-state`, `notes-changed` (backend-only path),
  `calendar-changed`, `meeting-reminder`, `hotkeys-status`,
  `performance-metrics`, `performance-visibility`). Frontend→Rust:
  `set_ui_mode`, `ui_ready`, settings/service commands.

## Window model (as built in `window_mode.rs` / `windowTransition.ts`)

- One transparent, frameless, always-on-top, skip-taskbar window is the
  notch shell; the separate `performance` webview is an overlay created on
  demand.
- Modes: **idle** (hidden, ignore cursor events; 120x4 bookkeeping size),
  **pill** (compact bar window `(barWidth + 32) x (barHeight + 18)` logical,
  top-center) and **open** (panel width + 80 horizontal bleed by panel
  height + 40, top-center on the monitor under the cursor). `DEFAULT_PANEL_WIDTH`
  = 480, Home = 500.
- `set_ui_mode(mode, phase, panelWidth?, panelHeight, barWidth, barHeight,
  pinned, logicalOpen)` is sent by the frontend; Rust converts logical px to
  physical px using the monitor's scale factor, centers horizontally, and
  dedupes duplicate applies. Phases: `stable` applies target; `expanding`
  grows before Motion runs; `collapsing` holds source geometry until settled.
  Open-to-open morphs keep the union of endpoints so React never outgrows the
  native window; transitions to/from compact/idle keep click-through;
  open-to-open stays interactive so a tab click is not an outside click.
- `logicalOpen` tracks the target panel state separately from physical mode
  held during collapse; triggers read it so a quick re-open gesture opens
  rather than toggles closed. `panel-state` is not the activity source; the
  frontend owns transient TTLs.
- `AppState` holds panel open/pinned/rect; updated via `set_ui_mode`.

## Triggers (as built)

- **Hot zone:** Rust 60 Hz cursor poll (`GetCursorPos` physical px,
  `GetAsyncKeyState` mouse buttons, monitor under cursor + scale factor);
  pure `in_hot_zone` (240x4 physical-scaled strip at monitor top),
  `DwellTracker` (180 ms dwell, resets on leave/suppression), fullscreen
  suppression when `hideInFullscreen` (foreground window matches full monitor
  rect excluding Progman/WorkerW/Shell_TrayWnd). Emits `open-request
  {source:"hover", pinned:false}` only while idle. Settings changes apply
  live through shared state. JS top-edge/hover handlers are browser-prototype
  fallbacks.
- **Double-Alt:** `WH_KEYBOARD_LL` hook thread with pure `AltTapTracker`
  (350 ms window, resets on other keys), enabled only with `altAlt` and
  `shortcut == "Alt Alt"`; toggles via `open-request {source:"alt",
  pinned:true}` / `close-request {source:"alt"}` based on logical open state;
  Alt tracker resets on open/close to avoid stuck state. Alt-menu suppression
  remains pending.
- **Escape:** close request on Esc; clicks never swallowed.
- **Outside click:** low-level mouse hook reads Rust-owned panel rect
  (`AppState`); outside L/R/M down while open and pinned emits
  `close-request {source:"outside"}`. Rust updates open/pinned/rect from
  frontend `set_ui_mode`; blur is backup.
- **Global shortcuts (`hotkeys.rs`):** Win32 `RegisterHotKey` with
  `MOD_NOREPEAT` on the existing keyboard hook message thread (no plugin).
  Defaults Alt+N (Notes), Alt+C (next), Alt+Z (previous); all three +
  master `hotkeysEnabled` rebindable live; invalid/duplicate binding rejected
  in frontend; failed registration is logged at error level, kept in memory
  and emitted in `hotkeys-status`. Media shortcuts call the same displayed
  session as the music card; no key simulation.

## Persistence and local stores (current)

- `%APPDATA%\com.float.app.windows\settings.json` — settings fields and
  account metadata (never tokens, feed URLs, calendar status/runtime errors).
  Atomic temp+rename.
- `local.json`, `cache.json`, `.calendar-txn.json` and quarantined/
  temp variants in the same `app_config_dir()` — calendar data; see
  `docs/PRIVACY.md` inventory.
- `%APPDATA%\Float\logs\float.log` — pinned by log directory override;
  1 MB cap, one-file rotation.
- Notes are session-only in the active UI (no note files written).
  Backend-only `notes.rs` can write to `Documents\Float Notes` if its
  registered commands are ever called; today they are not called.
- Browser mock mode may use localStorage (`notch-notes`,
  `float-mock-notch-settings`, `notch-timer-*`); real app does not.
- No Float-owned server/database, account, analytics, telemetry,
  remote/automatic crash reporting or update check (local error-level logs
  only). Weather sends the typed city or saved
  coordinates only to Open-Meteo when the user opts in/searches; calendar
  Join/attribution opens only explicit HTTPS URLs via the OS. See
  `docs/PRIVACY.md`.

## Testing and verification (recorded last pass)

- `pnpm test` runs 31 explicit `node --test` files (Node test runner + Vite
  SSR/jsdom for TSX); last recorded count **213 frontend tests passing**
  (includes hover intent, palette extraction, MusicCard, home layout,
  calendar, timer mock, settings-defaults type tests).
- `cargo test --locked` last recorded **345 Rust tests passing**;
  `cargo check --locked` clean apart from pre-existing `notes.rs` dead-code
  warnings. `pnpm exec tsc --noEmit` and `pnpm build` passed.
- These verification runs were recorded in `docs/PROGRESS.md` before this
  audit; this documentation pass did not re-run tests. The full test suite
  currently includes 31 test files as listed in `package.json`.
- **Not completed / not claimed:** interactive verification inside the
  running Float app for this audit, final installed-bundle real-game FPS
  test, FPS permission revocation, multi-monitor/mixed-DPI testing, and any
  claim that older plan-only features (OAuth/remote calendar sync, autostart,
  capture, disk Notes, Alt-menu suppression) exist.

## Compatibility notes

- Windows-specific Rust is under `#[cfg(windows)]`/Windows feature gates
  with pure functions and mock/fallback paths so unit tests and
  `cargo check` can work on non-Windows where supported; `ureq` is
  Windows-target-only. The app is only a Windows desktop product in practice.
- Old `docs/GAP_ANALYSIS.md` and `docs/TEST_CHECKLIST.md` are historical
  prototype planning records; where they disagree with this file or source,
  this file/source are authoritative.
