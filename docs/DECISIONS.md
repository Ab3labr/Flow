# Owner Decisions

Window behavior
- Window height follows panel height + 40 px bleed (grow before expand, shrink after close). Never leave a large transparent window capturing clicks.
- Outside-click close: global low-level mouse hook while pinned; window blur is a backup.
- Tray "Open Float" and "Settings" open the panel pinned and focused.
- Alt-menu suppression: inject an unassigned virtual key, not F24. Test Alt+Tab, Alt+F4, Alt+Space.

UI/UX
- Bundle Inter locally; no remote font imports.
- Hide inert controls (lyrics, Output device) in the real app until implemented.
- iCloud provider row hidden. ICS covers it.
- Calendar "+ Add" opens the shared event editor sheet (title, all-day,
  start/end, description, location); connecting calendars lives in Settings
  and the empty state. Real-mode connection currently offers local `.ics`
  import only.
- "Demo:" toggles exist in mock mode only.
- Recording's compact-bar slot gets a small hover-only stop button; clicking
  the rest of the bar still opens Capture.
- Notes folder picker is not implemented; the active Notes UI is session-only
  in memory (Rust file-store commands remain registered but unused). Webex
  matches webex.com. Recurrence: server-side for Google/Outlook, RRULE crate
  for ICS.
- Charging/unplugging shows a 4 s transient compact-bar activity (priority 95,
  no hover); percent-only updates refresh it without restarting its lifetime.
  A percent-only drain never opens the bar: with nothing visible it is ignored.
  The label comes from the AC state and percent, never the BatteryFlag charging
  bit; an unknown percent shows the label alone.
- The notch and compact bar are one window/container. During a morph the window
  is click-through and keeps the source geometry (collapse) or grows first
  (expand); Rust gets one start plan and one final stable plan, not per-frame
  resizes.
- `set_ui_mode` carries an explicit `logical_open` flag (JS camelCase
  `logicalOpen`, built by `uiModeArgs`): triggers act on the target surface, so
  a collapsing panel is already logically closed while its geometry is held.
- Startup handshake: all frontend Tauri listeners register through
  `listenerRegistry`, then `ui_ready` lets Rust reset to idle/stable/
  logical_open=false and flush triggers queued before readiness (at most one
  per kind). The first plan after `ui_ready` bypasses the planKey dedupe.
- Open-request watchdog: no `set_ui_mode` within 400 ms means log a warning,
  apply the visible open geometry (payload `pinned` preserved), re-emit once;
  any received plan clears the pending watchdog.

Calendar (Phase 6A)
- Persisted account metadata and runtime sync state are separate shapes.
  `CalendarAccountMeta` (id, provider, name, email, color, visible,
  calendarVisibility, calendarNames, sourceRef) is the only account shape in
  `settings.json`; `status`, `lastSyncedAt`, `error` and the per-account
  calendar list live in `CalendarAccountState` inside the runtime
  `CalendarSnapshot` and are never written to disk. Legacy settings that still
  carry a `status` field load with that unknown field ignored.
- `local.json` (local events) and `cache.json` (provider/ICS cache: canonical
  events, tombstones, sync cursors, validators, local-ID counter) at
  `app_config_dir()` load independently. A corrupt file is renamed to
  `<name>.corrupt-<unix_nanos>` when possible, otherwise left untouched; its
  original bytes are never overwritten with an empty file and the other file
  stays usable. Each failure surfaces its own `CalendarRuntimeError`
  (`local_storage_corrupt` / `provider_cache_corrupt`) in
  `CalendarSnapshot.storage_errors` and blocks writes only for the affected
  file. Recovery is manual and never deletes the preserved bytes.
- Imported local `.ics` files get unique `calendar_id`/`source_id` values from
  the cache's local-ID counter so imports never overwrite one another; their
  stable display labels persist in `CalendarAccountMeta.calendar_names`.
- Canonical stored events contain no derived display fields (`time`, `detail`,
  `live`, `isEditable`); those exist only in `CalendarEventView`.
- icalendar 0.17.17 (`parser`, `recurrence`, `chrono-tz` features): maintained RFC 5545 parser whose recurrence support covers bounded RRULE/RDATE/EXDATE expansion without hand-rolled recurrence code.
- chrono-tz directly pinned to =0.10.4: directly pinned IANA timezone database used to validate ICS TZIDs without relying on a transitive dependency.
- tauri-plugin-dialog 2 on the Rust side: native OS file picker for user-selected local .ics files without giving the webview filesystem access.

Global shortcuts
- Defaults are `Alt+N` (open Notes), `Alt+C` (next track) and `Alt+Z`
  (previous track). All three plus a master `hotkeysEnabled` switch are
  rebindable in Settings and apply live; the master defaults to on.
- Win32 `RegisterHotKey` with `MOD_NOREPEAT` on the existing keyboard-hook
  message thread, not `tauri-plugin-global-shortcut`. Justification: `windows`
  0.62 is already a dependency with `Win32_UI_Input_KeyboardAndMouse` and
  `Win32_UI_WindowsAndMessaging` enabled, and the thread already runs a
  `GetMessageW` loop. The plugin would add a crate plus Tauri capability for
  the same OS API. No new dependency or permission is needed.
- Media shortcuts call `MediaState::send_command(Next/Prev)` on the one
  displayed session, the same object the music-card buttons use. No simulated
  media keys, no app-ID relookup and no second session is skipped.
- A failed `RegisterHotKey` is logged at error level, stored in memory and
  emitted as `hotkeys-status` for the Settings tab; the app keeps running.
  Startup state is also available through the `hotkeys_status` command for
  listeners that mounted after the initial emit.

Mic/camera indicator
- Read only the HKCU CapabilityAccessManager `microphone` / `webcam` usage
  timestamps. Float never opens an audio/video device, never captures media,
  and never asks for admin rights. The snapshot lives only in process memory
  and the only payload is the local `privacy-state` Tauri event.
- Use the existing `windows` crate with its `Win32_System_Registry` feature for
  read-only `RegOpenKeyExW` / `RegEnumKeyExW` / `RegQueryValueExW`. Adding
  `winreg` would duplicate an already-present dependency for the same Win32
  API. Justification recorded below under Dependency justifications.
- Startup is a silent baseline; later polls fire on a new or newer
  `LastUsedTimeStart` regardless of `LastUsedTimeStop`, so a use that starts
  and ends between two 1 s polls is still reported. A zero start and a
  stop-only change stay silent. Keep a 30 s per-app/per-kind cooldown and join
  mic+camera starts within 1 s into one event.
- `compactPrivacy` defaults on, follows the `compactBar` master toggle, and is
  suppressed while the full panel is open.

## Performance Bar decisions

- The bar is a separate runtime-created webview labelled `performance`, not part
  of the notch: it is transparent, frameless, skip-taskbar, always-on-top,
  non-focusable and click-through, and is shown with
  `ShowWindow(SW_SHOWNOACTIVATE)` / `SetWindowPos(HWND_TOPMOST, SWP_NOACTIVATE)`
  so a game keeps focus. It is hidden with `SW_HIDE`; true exclusive fullscreen
  is not promised.
- Detection is conservative and local: an Xbox Game Bar registered executable
  OR a D3D-fullscreen window that covers its monitor, minus browsers, launchers,
  terminals, IDEs, Float and common non-games. Creative apps come from a small
  data-driven executable allowlist. Only the foreground app is probed, window
  titles are never read, and names/paths stay in memory.
- Visibility uses a pure debounced state machine (650 ms show, 350 ms hide).
  Metric collection, the PDH query and NVML are created only while visible and
  dropped when hidden; detection polls at 4 Hz. The hidden webview itself is
  released after `OVERLAY_IDLE_CLOSE` (120 s) without activity; overlay
  creation is lazy on first need, avoiding churn across brief app switches.
  Phase C measurements (dev build, float.exe + WebView2 tree, 16 logical
  cores): with the overlay loaded but hidden ~559 MB, hidden after idle close
  ~488 MB, visible ~560 MB, feature off ~497 MB; overlay retained cost
  ≈ +62 MB while loaded, released after 2 minutes. Production release:
  feature off ~381–388 MB, visible ~477 MB, hidden loaded ~478 MB, hidden
  idle-closed ~403 MB; +≈77–90 MB while loaded, released after 2 minutes;
  baseline drift ±8 MB; CPU scattered. Webview creation pays a
  short reload on return; smooth hide/show transitions are unaffected.
- CPU uses `GetSystemTimes` deltas (the first sample only primes the baseline),
  GPU uses PDH GPU Engine counters with the busiest engine as the headline,
  RAM uses `GlobalMemoryStatusEx`, network uses interface octet deltas on the
  active default-route interface (counter resets become unavailable), gateway
  latency uses local ICMP every 5 s, and NVIDIA temperature uses a dynamically
  loaded `nvml.dll`. Missing providers return `null` and the frontend hides the
  group.
- CPU temperature is represented as `null`. FPS was separately implemented in
  Phase D (`performanceFps`); its frontend default and Rust `DEFAULT_SETTINGS`
  JSON seed are `false`, while Rust `NotchSettings::default()` currently
  returns `true` (no test asserts the default; discrepancy recorded in
  `docs/FEATURES.md`). FPS does not weaken this baseline. No CPU-temperature
  elevation, kernel driver, service, or external host is used.
- The four settings live on the existing `NotchSettings`, so the normal atomic
  save/migration path is reused and every change applies live. The overlay is a
  fixed 680x34 logical transparent canvas (the bar itself is `w-max` and
  anchored to the chosen corner) so adding/removing metric groups never resizes
  the native window or steals focus.
- Phase C detection hardening: fullscreen video players (VLC, mpv, PotPlayer,
  MPC-HC/BE, KMPlayer, Media Player, Plex, Jellyfin, Emby, Kodi, Stremio,
  QuickTime, iTunes, Photos…), fullscreen document/image viewers (Acrobat,
  Foxit, SumatraPDF, LibreOffice, Photos…), presentation/office, remote
  desktop (RDP, TeamViewer, AnyDesk, RustDesk, Parsec, Moonlight…), streaming
  and conferencing apps are on the non-game exclusion list, even when a Game
  Bar registration or D3D fullscreen would otherwise match. Creative detection
  is unaffected.
- CPU temperature investigation (non-elevated, no driver installation):
  Windows `MSAcpi_ThermalZoneTemperature` needs admin; PDH `Thermal Zone
  Information` exposes only an ambient/system ACPI zone that does not track
  CPU package temperature; vendor WMI on ASUS (`AsusAtkWmi_WMNB`) exposes
  vendor methods (FANL / DSTS / DEVS …) but no documented CPU-temperature
  API; no ASUS sensor tooling; no LibreHardwareMonitor / OpenHardwareMonitor /
  HWiNFO / Afterburner namespaces; no other trustworthy user-mode provider
  on this machine. `cpuTempC` stays `null`. The ACPI thermal-zone temperature
  is deliberately NOT shown as CPU temperature.
- AMD GPU temperature investigation: `amdadlx64.dll` (ADLX) and `atiadlxx.dll`
  (ADL) ship with the driver; no AMD software installed. ADLX SDK licensing
  and redistribution terms and ADL-on-RDNA compatibility are not clear; ADLX
  requires bundling AMD SDK headers/loader. Nothing implemented; no AMD
  adapter on this machine anyway. NVIDIA NVML path unchanged.
- Phase C overlay polish (no redesign): 600x34 → 620x34 canvas; groups px-2.5
  → px-2 with 1.5 gap; labels 8 px → 8.5 px at 0.14em in `white/40`; GPU
  temperature 9 px `white/40` → 9.5 px `white/45` with wider separation;
  RAM used/total slightly wider; NET down/up arrow/rate spacing; values,
  hierarchy, 12 px readings, accent dots, transitions (160 ms, restrained
  slide/scale), slim 34 px height, proportions and positioning unchanged.
- Phase D FPS provider: optional independent `performanceFps` (TS default and
  Rust JSON seed false; Rust struct default currently true — see caveat);
  FPS only for supported foreground games when Games + Performance bar are on;
  not creative. **Official Intel PresentMon Console Application 2.6.1 x64**
  (`PresentMon-2.6.1-x64.exe`), **MIT License**, source
  `https://github.com/GameTechDev/PresentMon`, release v2.6.1; shipped
  unmodified in `src-tauri/resources/presentmon`, license + attribution +
  SHA-256 + version. Chosen because it uses Windows ETW frame-presentation
  events on DirectX/OpenGL/Vulkan, Windows 10/11, real per-frame data, no
  rendering-API injection/hooks, no kernel driver, no admin service, no
  elevation, no external host, no new code library, no telemetry. Simplest
  maintainable approach is a short-lived per-session console child reading
  `MsBetweenPresents`, filtering `Application` by exe name (no titles), with
  `MsBetweenPresents` frame-time aggregation FPS = frames / total time per
  sampling window (1 s); invalid/unavailable values are `null`, never refresh
  rate/fabrication. PresentMon FPS tracks presents, not rendered-vs-displayed
  refresh; output disabled tracking not required. Lifecycle: lazy start; stop
  on inactive/hidden/feature off/creative-only; kill+reap; readers closed;
  `terminate_existing_session`; unique `FloatPerformanceFPS`; `Drop`; shutdown;
  restart on app switch; no create/destroy churn beyond provider lifecycle;
  Windows-only Float self-watchdog kills only Float-owned PresentMon PID +
  FloatPerformanceFPS when Float/PresentMon exits; `--stop_existing_session`
  on startup recovery only targets `FloatPerformanceFPS`. No orphaned process/
  session in normal + hard-shutdown checks. `fps`, `fpsStatus`, permission/
  unavailable/starting/no-frames/not-installed states; compact FPS group;
  canvas 620→680 only as necessary; no change to existing metrics/notch.
- FPS permissions: PresentMon needs **Performance Log Users** membership (or
  admin, which Float does not use); admin adds user account; sign out/in; no
  automatic elevation/service; `access denied` / `failed to start trace
  session (access denied)` maps to `permissionRequired`; `docs/FPS_SETUP.md`;
  decline FPS; all other metrics remain. No admin requirement for Float base.
- Phase D does not add CPU temperature drivers, AMD temperature, screen
  capture, FPS hooks, FPS for creative apps, history, telemetry, network, or
  dependencies; no unrelated changes.

## Privacy decisions (permanent owner decision)

- Free, easy to use and private forever. No Float-owned server or database,
  no account, no analytics, no telemetry, no remote/automatic crash reporting
  or upload (local error-level diagnostic logs only, below), no automatic
  update check. User data (notes, settings, timer, calendar) stays on the PC.
- Network access only for features the user explicitly turns on, directly to
  the chosen service (Google / Microsoft / ICS in the owner principle; in
  current source only the opt-in Weather feature calls Open-Meteo). No Float
  proxy in between, nothing uploaded without a user action. No third-party calls that carry
  song titles, event titles, note text or other personal content; in
  particular online album-art lookups are forbidden. SMTC thumbnail art is
  read from the local Windows session only. The mic/camera indicator reads only
  local HKCU usage timestamps (which app started using a device and when);
  no app content, audio, video or device list is read, and no outbound request
  is added. Nothing leaves the PC.
- Webview CSP is allow-list only: Tauri IPC plus the local Vite dev server
  in `devCsp`; no remote fonts, images, scripts, frames or fetches in the
  production `csp`. Inter is bundled locally (`@fontsource-variable/inter`).
- Logs are diagnostic only: debug/info off unless `FLOAT_DEBUG=1`, error-level
  crash logs always recorded, written solely to `%APPDATA%\Float\logs`, capped
  at 1 MB with one-file rotation, never contain note bodies or file contents,
  never uploaded. The log directory is pinned with
  `app > appDirectoriesOverride.log`. Error level is always on so a view crash
  can be diagnosed without requiring the user to set an environment variable.
- The remote Unsplash wallpaper in the prototype `App.tsx` and the dormant
  Figma-build Google Analytics injection in `vite.config.ts` conflict with
  these rules. They are listed in `docs/PRIVACY.md` for removal in a later
  session; this session records the rules and blocks them at the CSP layer
  without changing feature behavior.

## Dependency justifications

Backend
- image 0.25 (default-features = false, features ["png", "jpeg", "gif", "bmp",
  "webp"]): decode album art over 400 KB and re-encode it as a 256 px JPEG
  before base64, so the `media-state` event stays small; the extra decoders let
  GIF/BMP/WebP art be sniffed by magic bytes and normalised to JPEG (unknown
  bytes fall back to PNG).
- windows `Win32_System_Registry` feature (no new crate): read-only
  `RegOpenKeyExW` / `RegEnumKeyExW` / `RegQueryValueExW` over the HKCU
  CapabilityAccessManager usage records for the mic/camera indicator. `windows`
  0.62 is already required for the shell, SMTC, power and hotkeys; `winreg`
  would add a second registry wrapper for the same OS calls. No admin rights,
  no device access, no network.
- chrono 0.4 (default-features = false, features ["serde"]): canonical all-day
  event dates need `chrono::NaiveDate` with stable `YYYY-MM-DD` serde support;
  the crate was already present in `Cargo.lock` transitively, so this enables
  the `serde` feature rather than adding a new date library.
- chrono-tz 0.10.4: floating/named-timezone instants require the IANA timezone
  database; the caller supplies the timezone id and no OS timezone dependency
  is added.

Frontend
- @fontsource-variable/inter: bundle Inter locally (no remote font import,
  CSP-safe, works offline)
- Front-end unit tests use Node's built-in `node:test` + type stripping
  (`pnpm test`); no extra test-runner dependency.
- `jsdom` ^31 + `@types/jsdom` ^30 (dev only): mount React components in the
  existing `node:test` runner. TSX and `import.meta.env` are supplied by Vite's
  own SSR loader (already a dependency), so no vitest/testing-library/tsx is
  needed. Required by the NotesView crash regression tests.

Phase 1
- @tauri-apps/api ^2.12.5: Tauri 2 frontend bindings
- @tauri-apps/cli ^2.12.5: Tauri 2 CLI for dev/build
- windows ^0.62 (Win32_Foundation, Win32_System_Threading): single-instance enforcement via mutex (spec requirement)
- tauri `tray-icon` feature (pulls the tray-icon crate): system tray icon and
  menu, per owner decision (Open Float / Settings / Quit)

Phase 3D-4
- windows `Win32_System_Power` feature (no new crate): `GetSystemPowerStatus`
  is the Win32 API for AC/battery state; 500 ms poll, immediate emit on change,
  800 ms flicker guard, and all decision logic stays pure and cross-platform
  testable.

Phase 4A
- tauri-plugin-notification ^2: a native Windows toast is the only surface that
  reaches the user while the notch is hidden; it is Tauri's official
  notification wrapper (one capability entry, no hand-written WinRT). The
  alert sound uses the already-required `windows` crate: `MessageBeep` lives in
  the `Win32_System_Diagnostics_Debug` feature (plus the existing
  `Win32_UI_WindowsAndMessaging` for `MB_ICONASTERISK`), so there is no extra
  runtime dependency.

Phase 5
- trash ^5.4.0: cross-platform Recycle Bin support for `notes_delete`. The
  `trash` crate abstracts over platform-specific APIs (Windows: SHFileOperationW with
  FOF_ALLOWUNDO, macOS: trash-put, freedesktop: xdg-desktop-portal). It also
  provides a coinit_apartmentthreaded feature for Windows OLE initialization. Using
  this crate avoids implementing platform-specific recycle bin logic ourselves and
  ensures notes are sent to the Recycle Bin rather than permanently deleted.
- settingsFolder configurable per-phase decision: Documents\Float Notes default,
  configurable via Settings; do NOT build from `%USERPROFILE%`.
- `windows` `Win32_System_SystemInformation` feature (no new crate): `GetLocalTime`
  is the Win32 API used to stamp note file names with the user's local time;
  a pure UTC fallback keeps non-Windows builds compiling and testable.

Phase 8 (records intent only; autostart is not implemented)
- tauri-plugin-autostart: launch at startup (the Settings toggle currently
  persists `launchAtStartup` only; no autostart plugin is installed).
- `ureq` ^3.6 with `native-tls` (Windows-target-only dependency): the Weather
  mini-box is the first feature that must reach an HTTPS API, and Tauri has no
  HTTP bridge that keeps the request out of the webview. `ureq` is a small
  blocking client; `native-tls` validates certificates through the OS store, so
  the existing CSP can keep blocking every `connect` source. Used only by
  `src-tauri/src/weather.rs`, behind an `HttpGet` trait and gated by the live
  `weatherEnabled` + saved-location settings; no other module gains network
  access.
