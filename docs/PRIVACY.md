# PRIVACY — Float

Permanent owner decision. This document is the audit record: update it when
adding any file/store or outbound request. See `AGENTS.md` (PRIVACY) and
`docs/DECISIONS.md` (Privacy decisions).

## (a) Principles

- The app is free, easy to use and private forever.
- It never stores user data on a server or database of its own and never
  needs an account.
- It has no analytics, telemetry, remote/automatic crash reporting or
  automatic update check (local error-level diagnostic logs only, below).
- Everything the user creates — notes, settings, timer and calendar data —
  lives only on their PC.
- Network access exists only for features the user turns on themselves and
  goes straight to the service the user chose. No Float-owned server in
  between. Nothing is uploaded without a user action. **As built today**, the
  only outbound request implemented is the opt-in Weather feature to
  Open-Meteo; user-clicked Join/attribution links open explicit HTTPS URLs
  through the OS. Calendar OAuth/Google/Microsoft sync and remote ICS feeds
  are not implemented; there is no keyring/OAuth stack.
- Anything that would send song titles, event titles, note text or other
  personal content to a third party (for example online album-art lookups)
  is NOT allowed.
- Debug logs may contain song/event titles, are off unless `FLOAT_DEBUG=1`.
  Error-level crash logs (view name, error message, React component stack) are
  always recorded. All logs live only in `%APPDATA%\Float\logs`, rotate/truncate
  at 1 MB, never include note bodies, note text or file contents, and are never
  uploaded.

## (aa) Mic/camera usage records (read-only)

- Float reads only Windows' own usage records under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone`
  and `...\webcam`: each app subkey's `LastUsedTimeStart` / `LastUsedTimeStop`
  QWORD FILETIME values. It polls once a second and keeps the snapshot only in
  process memory.
- It never opens, listens to, records or enumerates audio/video devices. It
  never reads microphone audio, camera frames, app content, song/event/note
  text, or anything from a network source for this feature.
- The only payload is a local Tauri IPC `privacy-state` event carrying the
  device kind(s) and a friendly app name to the compact bar. There is no file,
  database, analytics call, upload or third-party request for this feature:
  nothing leaves the PC.
- The privacy indicator does not log raw registry subkey names, executable/
  account paths or the emitted app name, even with `FLOAT_DEBUG=1` (hardened
  in Phase E; the `_debug` parameter in `privacy_indicator.rs` is unused).
- With `FLOAT_DEBUG=1`, other existing local diagnostics (startup/trigger/
  window geometry, media session/title/artist and art diagnostics) still go
  to the same local `%APPDATA%\Float\logs\float.log` (1 MB cap, never
  uploaded).

## (ab) Performance Bar local readings

- Detection is foreground-only and stays in process memory: the executable path
  and name, whether the window covers its monitor, Windows'
  `SHQueryUserNotificationState` D3D-fullscreen flag, and the read-only
  `HKCU\System\GameConfigStore\Children\*\MatchedExeFullPath` values that Xbox
  Game Bar registers. Window titles and document names are never read, and
  executable names/paths are never logged, persisted or emitted to the
  frontend.
- Optional FPS (fresh-install seed and frontend default are `false`, though
  Rust `NotchSettings::default()` alone currently returns `true` — see
  `docs/FEATURES.md`; requires Performance bar + Games + FPS for games;
  supported foreground *games* only, never creative apps). Float uses a
  bundled local **Intel PresentMon** console provider (MIT; version 2.6.1;
  source + license + checksum shipped in `src-tauri/resources/presentmon`).
  No rendering injection, rendering-API hooks, driver/service installation,
  elevation, external server, telemetry, game titles, document names, frame
  contents, or screenshots. PresentMon receives only the game's executable
  *name*; Float reads per-frame `MsBetweenPresents` numeric data from its
  stdout for that executable, in memory. The only matching/filtered field for
  FPS is `Application == executable name`; `MsBetweenPresents` supplies frame
  time; process IDs, swap-chain addresses, PresentMode, timestamps or other
  PresentMon columns, if present, are not read into Float metrics and are never
  logged/persisted/uploaded. FPS aggregation is per one-second window
  (FPS = frames / total frame time); invalid/unavailable values are not
  fabricated. FPS payload added to the local `performance-metrics` IPC event is
  a number or `null`, plus `fpsStatus`, never a name/path/content. The child
  uses unique local ETW session `FloatPerformanceFPS`; no session named
  otherwise is touched. Child + session + readers + Float-owned Windows
  watchdog are cleaned up when FPS stops or Float shuts down; no capture or
  metric polling while inactive. Real-time ETW permission may require adding
  the user (not Float) to **Performance Log Users** by an administrator;
  sign out/in; no elevation requested; FPS can stay off. See
  `docs/FPS_SETUP.md`. Permission-denied/unavailable FPS does not affect
  other metrics.
- The bar reads OS performance counters only while it is visible:
  `GetSystemTimes` (CPU), `GlobalMemoryStatusEx` (RAM), PDH
  `\GPU Engine(*)\Utilization Percentage`, IP Helper interface octet counters
  for the active default-route interface, local default-gateway ICMP echo, and
  the NVIDIA NVML API loaded from the installed driver (`nvml.dll`) for GPU
  temperature. No process names, window titles, document names or file content
  are collected. Missing counters/sensors are shown as unavailable. Optional
  FPS adds only frame-time numeric readings for the current supported game
  while active.
- The gateway probe sends ICMP echo requests only to the local default gateway
  read from the routing table, at most once every 5 seconds with a 600 ms
  timeout. It is labelled "LAN" in the bar and is never an internet speed test,
  game-server ping or external host.
- Nothing here leaves the PC. The only payload is the local Tauri IPC
  `performance-metrics` event (numeric readings) plus
  `performance-visibility`. There is no telemetry, server, account, history or
  stored reading.

## (ac) Weather (opt-in Open-Meteo)

- Off by default. Nothing is requested — not even a geocoding lookup — until the
  user enables Weather in Settings, types a city and picks a result.
- Location is never inferred: no IP lookup, no Windows location service, no
  Wi-Fi/geolocation and no silent hostname guess. The only inputs are the
  explicitly typed search and the explicitly picked result.
- Two outbound requests exist, both made by the Rust process (never the
  webview) with an 8 s timeout, no retry loop and no background polling:
  - `https://geocoding-api.open-meteo.com/v1/search` — only when the user
    presses Search; sends the typed city text and `count=5&language=en`.
  - `https://api.open-meteo.com/v1/forecast` — only while Weather is enabled
    with a saved city; sends that city's coordinates, not the display name.
- Persisted values are the display name, coordinates, timezone, country and
  region of the picked city. The in-memory forecast cache holds one snapshot
  for up to 60 min (manual refresh bypasses it) and is never written to disk.
- Nothing else is sent: no account, device id, note/event text, song title or
  usage data. There is no Float server in between and no telemetry.
- Attribution "Weather data by Open-Meteo" is visible in the card and Settings;
  the link opens `https://open-meteo.com/` through the OS. Open-Meteo data is
  CC BY 4.0; no commercial plan is claimed or required by this integration.

## (b) Data inventory — every file or store the app writes

| Store | Path (Windows) | What it holds | Status |
| --- | --- | --- | --- |
| `settings.json` | `%APPDATA%\com.float.app.windows\settings.json` (Tauri `app_config_dir()` = config dir + bundle identifier `com.float.app.windows`) | `settingsVersion`, notch toggles / shortcut, `hotkeysEnabled`, `hotkeyNotes`, `hotkeyNext`, `hotkeyPrev`, `notesFolder` override, `notesNewAfterMinutes`, `notesLastId`, `notesLastEditedMs`, `performanceBar`, `performanceGameDetection`, `performanceCreativeDetection`, `performanceFps`, `performancePosition`, `homeMiniBox`, `weatherEnabled`, `weatherLocation` (display name, latitude, longitude, timezone, country, region; only after the user picks a search result), `calendarAccounts` metadata only (id, provider, name, email, color, visible, per-calendar visibility/names, `sourceRef`; never sync status, error, feed URL or token), `timerCustomTimes`, `timerDurationMs`, `timerLastCustomMs`, `timerSound`, `compactPrivacy`. Imported local calendars appear only as generated `ics-import-<n>` IDs with generic labels such as `Imported calendar 1`; the selected `.ics` path is never stored. The legacy `notesLastId` / `notesLastEditedMs` fields exist in the settings schema, but the active session-only Notes UI does not persist them (persist is a no-op). No detected executable names, window titles or performance readings are stored. No credentials or tokens. | Implemented (`src-tauri/src/lib.rs`, `settings` module); `performanceFps` struct default vs JSON seed discrepancy recorded in FEATURES.md. |
| `settings.json.tmp` | Same directory as `settings.json` | Transient atomic-write temp file during `settings_set` / version migration. | Implemented. |
| Active Notes session | None — process memory only | Note id, title, body, save queue, caret and scroll for the current launch. Real mode uses the in-memory `sessionNotes` store in `src/services/tauriServices.ts`; a fresh launch starts empty. No note text is written to disk, settings, logs or events. | Implemented, active UI (`src/services/tauriServices.ts`, `src/notes/noteSession.ts`): session-only. |
| Notes folder (backend-only) | `settings.notesFolder` if set, otherwise `Documents\Float Notes` | Markdown note files named `YYYY-MM-DD HH-mm-ss {slug}.md`; `# title` followed by a blank line and the body, or a `#` marker for an empty title. Personal note text. Deleted notes move to the Windows Recycle Bin. | Backend-only (`src-tauri/src/notes.rs`): atomic save, list/get/delete commands are registered, but **no current `src/` code calls them** and the active UI does not read/write these files. |
| Notes temp file (backend-only) | Same notes folder, hidden `.{note-file}.{pid}.{counter}.tmp` | Transient copy of a note during an atomic save; renamed over the real file immediately. | Backend-only; stays on this PC, no note text logged, and not created by the active session-only UI. |
| Logs | `%APPDATA%\Float\logs\float.log` (pinned by `app > appDirectoriesOverride.log`; rotation keeps one file) | Error-level view-crash lines always (tab name, error message, React component stack). When `FLOAT_DEBUG=1` also startup/trigger/window geometry, media session/title/artist and art diagnostics. No executable names, window titles, document names, raw mic/camera registry subkey names, note bodies, note text or file contents are logged. | Implemented; debug/info off unless `FLOAT_DEBUG=1`, error level always on. |
| Webview storage | Tauri webview data dir under `%LOCALAPPDATA%\com.float.app.windows\` (localStorage / HTTP cache / IndexedDB) | Only what the webview itself caches; the real app uses Tauri commands, not localStorage. | Runtime-managed by WebView2. |
| Browser-prototype localStorage | `notch-notes`, `float-mock-notch-settings`, `notch-timer-duration`, `notch-timer-last-custom` | Mock notes (titles/bodies), mock settings, mock timer values. **Browser prototype only** (`VITE_USE_MOCK=1`); the real app does not use these keys. | Implemented (`src/services/mockServices.ts`). |
| `local.json` | `%APPDATA%\com.float.app.windows\local.json` (Tauri `app_config_dir()`, the same directory as `settings.json`; no `calendar\` subfolder) | Local calendar events created in Float: canonical fields only (title, description, location, URL, start/end timing, recurrence identity, status, transparency, visibility, meeting URL). Derived display fields (`time`, `detail`, `live`, `isEditable`) are never stored. A corrupt file is preserved in place or quarantined as `local.json.corrupt-<unix_nanos>`; it is never replaced with an empty file. | Implemented (`src-tauri/src/calendar/store.rs`, `adapters/local.rs`): atomic save/load with file-scoped corruption recovery. Calendar UI + local `.ics` import are wired. |
| `cache.json` | `%APPDATA%\com.float.app.windows\cache.json` (Tauri `app_config_dir()`, the same directory as `settings.json`; no `calendar\` subfolder) | Provider/ICS cache: canonical events, tombstones, sync cursors, validators and the local-ID counter (monotonic, never reuses deleted IDs), plus an opaque `sourceRef` only — never a feed URL or token. Imported local `.ics` events are stored here as canonical events with generated `ics-import-<n>` calendar IDs and `file-import-<n>` source IDs, under the built-in `local` account; the selected file path is never stored. Derived display fields are never stored. A corrupt file is preserved in place or quarantined as `cache.json.corrupt-<unix_nanos>`; it is never replaced with an empty file. | Implemented (`src-tauri/src/calendar/store.rs`): atomic save/load with file-scoped corruption recovery. Calendar UI + local `.ics` import/remove are wired. |
| `.calendar-txn.json` | `%APPDATA%\com.float.app.windows\.calendar-txn.json` (same `app_config_dir()` as `cache.json` and `settings.json`) | Transient cache/settings transaction journal: version, generated transaction id, stage (`Prepared` / `CacheWritten` / `Committed`), and before/after copies of `cache.json` and `settings.json` bytes. It can therefore contain calendar event data and settings already present in those files; it never contains the selected `.ics` path, feed URL, token, log line or anything not already in those two files. Deleted only after a verified rollback or a committed roll-forward; a damaged journal is quarantined as `.calendar-txn.json.corrupt-<unix_nanos>` and surfaced as the generic `calendar_transaction_corrupt` storage error. Never uploaded or logged. | Implemented (`src-tauri/src/calendar/transaction.rs`); all stay on this PC. |
| Calendar temp/quarantine files | Same app config directory as `settings.json` (`%APPDATA%\com.float.app.windows\`); hidden `.local.json.<pid>.<counter>.tmp` / `.cache.json.<pid>.<counter>.tmp` / `.settings.json.<pid>.<counter>.tmp` / `.calendar-txn.json.<pid>.<counter>.tmp` during writes, and `local.json.corrupt-<unix_nanos>` / `cache.json.corrupt-<unix_nanos>` / `.calendar-txn.json.corrupt-<unix_nanos>` for damaged files | Transient atomic-write copies (removed after rename) and preserved original bytes of corrupt files; no event text is logged. | Implemented (`src-tauri/src/calendar/store.rs`, `src-tauri/src/calendar/transaction.rs`); all stay on this PC. |
| Credential Manager entries | Windows Credential Manager (not implemented) | OAuth tokens for a user's own Google/Microsoft account would live here if provider connections are ever implemented. | Not implemented; no `keyring`/OAuth dependency, no provider connection flow and no credential writes exist today. |
| `dist/` | Project build output | Bundled JS/CSS/fonts (build artifact, not user data). | Build-time only. |

## (c) Network inventory — every outbound call found in the code

Search performed for `reqwest`, `fetch(`, `XMLHttpRequest`, `WebSocket`,
`http://`, `https://`, `ws://`, `wss://`, `url(`, `@import`, `src=`, `href=`,
Tauri updater/notification/opener plugins, and remote fonts/images across
`src/`, `src-tauri/src/`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`,
`src-tauri/capabilities/`, `index.html`, `vite.config.ts`,
`.figma/make/site.json`, `package.json` and `dist/index.html`.

| # | Finding | Sends | To whom | Enabling setting / condition | Verdict |
| --- | --- | --- | --- | --- | --- |
| 1 | `src/App.tsx:78` — CSS `url('https://images.unsplash.com/photo-...')` for the fake desktop wallpaper | HTTP GET for the JPEG, with query params (`crop`, `cs`, `fit`, `fm`, `q`, `w`) and the machine's IP/user agent | images.unsplash.com (Unsplash CDN) | Nothing: always rendered by the prototype `App.tsx`. Previously permitted in Tauri by `img-src ... https:`. | **Violation** (automatic external request / remote image). Proposed removal: replace with a bundled local wallpaper or a CSS gradient. Not removed this session. Now blocked by CSP in the Tauri webview. |
| 2 | `vite.config.ts:184-205` — `figmaSiteConfiguration()` injects `<script src="https://www.googletagmanager.com/gtag/js?id=...">` plus a `dataLayer`/`gtag('config', ...)` snippet | Page views/events, page URL, IP and user agent | Google Tag Manager / Google Analytics | Only when `analytics.googleAnalyticsId` is set in `.figma/make/site.json`. Currently unset (`site.json` has no analytics key), and `dist/index.html` contains no GA script. | **Dormant violation** (analytics mechanism). Proposed removal: delete the analytics branch entirely. Not removed this session; CSP blocks the external script even if configured. |
| 3 | Tauri dev HMR (Vite dev server) — `ws://localhost:8443` plus `http://localhost:8443` | Source/HMR messages, no user content | Local Vite dev server on the same PC | `pnpm tauri dev` / `devUrl: http://localhost:8443`. Allowed in `devCsp` only, never in the production `csp`. | Local-only, permitted. |
| 4 | Tauri IPC — `ipc://localhost` / `http://ipc.localhost` (`invoke`, events, `plugin:log|log`) | Settings, note text, timer state, track metadata, log lines, `hotkeys-status` (registration failures only), `power-state`, `power_snapshot` (one local AC/battery read), `privacy-state` (device kind(s) + friendly app name only) | The app's own Rust process on the same PC | Core Tauri capability (`core:default`), always on. | Local-only, permitted. |
| 5 | `src/services/mockServices.ts:75,85` — `https://meet.google.com/notch-review`, `https://teams.microsoft.com/l/meetup-join/notch` stored as calendar `location` strings | Nothing; these are strings, not fetched. A user click would open them via the OS | Google Meet / Teams, only on explicit user action | Mock data only. No `opener` plugin is installed and no `calendar_join` command exists yet. | Not a network call. If wired later, opening must remain an explicit user action. |
| 6 | `src/components/MusicCard.tsx:206` (`track.artDataUrl`) and `src/live/CompactBar.tsx:50` (`leading.url`) — `<img src=...>` | Nothing external; values are `data:` URLs or locally generated strings | Nobody | Always rendered, but no network fetch. | Permitted. |
| 7 | Album art in Rust (`src-tauri/src/music.rs`, `Thumbnail()` / `DataReader`) | Reads the local Windows SMTC thumbnail stream into memory, re-encodes to a `data:` URL | Nobody online — no online album-art lookup exists | Active when a media session exposes art. | Permitted; any future online lookup would violate the rules. |
| 8 | Fonts — `src/main.tsx:4` imports `@fontsource-variable/inter`; `index.html` / `dist/index.html` have no remote `<link>` or `@import url(...)`; `src/index.css` only has `@import "tailwindcss"` | Nothing external; fonts are bundled into `dist/assets/*.woff2` | Nobody | Always. | Permitted. |
| 9 | Rust dependencies - no `reqwest` and no `updater` plugin; a Windows-only `ureq` (native-tls) client is compiled solely for the opt-in Weather feature; no `opener` plugin in `Cargo.toml`; `tauri.conf.json` has no `plugins.updater` section | Nothing on its own. `ureq` is used only by `src-tauri/src/weather.rs` for the two Open-Meteo hosts below | Nobody unless Weather is enabled with a city | N/A | Permitted with the gating above. `tauri-plugin-notification` only raises a local Windows toast; it sends nothing. |

| 10 | Rust native file picker - `tauri-plugin-dialog` `blocking_pick_file()` registered in `src-tauri/src/lib.rs`, called from `src-tauri/src/calendar/state.rs` | Nothing outbound. The OS dialog returns a local path; Float reads that one file through the bounded `.ics` reader | Nobody | Only when a frontend import command is invoked and the user picks a file | Permitted: no network request, no new webview capability/permission, and the selected path is never stored or logged. |
| 11 | `calendar_open_url` / `CalendarState::open_url` (`src-tauri/src/calendar/state.rs`) | The explicitly chosen HTTPS meeting URL only; no event title, description, location content, `.ics` source or other personal content is added by Float | The chosen HTTPS meeting host, opened by the OS on explicit user Join action | User clicks Calendar / event Join; Windows `explorer.exe`; Windows only; no Float server | Permitted: explicit user action; no Float-owned outbound request, telemetry or content upload; non-HTTPS rejected. Local `.ics` import itself is local-only. |
| 12 | Performance Bar gateway latency - Win32 `IcmpCreateFile` / `IcmpSendEcho` to the local default gateway (`src-tauri/src/performance/metrics.rs`) | ICMP echo request/reply, numeric round-trip time only; no titles, names or content | The gateway on the user's own LAN, read from the OS routing table | Performance Bar visible; at most one probe every 5 s with a 600 ms timeout | Permitted: local network diagnostics, no external host, no internet test, nothing uploaded. |
| 13 | Weather city search - `ureq` GET `https://geocoding-api.open-meteo.com/v1/search?name=<typed city>&count=5&language=en&format=json` (`src-tauri/src/weather.rs`, `weather_search`) | The city text the user typed; no account, device id or other content | Open-Meteo geocoding API, over HTTPS, straight from the Rust process | Weather enabled **and** the user pressed Search; rejected in Rust when Weather is off | Permitted: explicit opt-in + explicit search, no Float server, no implicit location. |
| 14 | Weather forecast - `ureq` GET `https://api.open-meteo.com/v1/forecast?latitude=..&longitude=..&current=..&hourly=..&timezone=auto` (`src-tauri/src/weather.rs`, `weather_snapshot`) | The saved city's coordinates only; no city name, account, device id or content | Open-Meteo forecast API, over HTTPS, straight from the Rust process | Weather enabled with a saved city; at most once per hour automatically, plus a user refresh; rejected in Rust otherwise | Permitted: explicit opt-in, in-memory cache, no background polling while off, no Float server. |
| 15 | Weather attribution - `weather_open_attribution` calls `CalendarState::open_url("https://open-meteo.com/")` | Nothing; opens the fixed provider page in the OS browser | open-meteo.com via `explorer.exe` | Only on an explicit click of the visible attribution | Permitted: fixed URL, no webview request, no personal content. |

## Enforcement

- `src-tauri/tauri.conf.json`: production `csp` allows only local assets,
  `data:` images, inline styles and Tauri IPC; `devCsp` adds only the
  localhost Vite dev server (HTTP + HMR WebSocket). No remote fonts, images,
  scripts, frames, objects or workers.
- `src-tauri/src/lib.rs`: `tauri_plugin_log` is built with
  `LevelFilter::Off` unless `FLOAT_DEBUG=1`, has only the file target under
  `%APPDATA%\Float\logs`, and rotates at 1 MB with `KeepOne`.
- Never add note bodies to any log or event payload sent outside the process.
- Active Notes run only in process memory (`tauriServices.ts` session store);
  they never invoke the registered backend-only `notes_*` commands. If those
  commands are wired in a future change, their markdown files live only under
  the notes folder and this inventory must be updated with that change.
- The README and public docs do not claim a project license; the only bundled
  third-party license is PresentMon's MIT `LICENSE.txt` inside
  `src-tauri/resources/presentmon`.
- Weather does not loosen the CSP: the webview still has no external
  `connect`/`img`/`font`/`script`/`frame` source. The only outbound requests go
  through `src-tauri/src/weather.rs`, which refuses to run unless the live
  settings have Weather enabled and a user-selected city.
