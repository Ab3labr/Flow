# Float

Float is a Windows desktop notch utility: a hidden-by-default panel that drops
down from the top-center of the screen when you move the pointer to the top
edge, double-tap Alt, press a global shortcut, or click its compact live bar.
It keeps music controls, a focus timer, calendar/events, optional weather, a
performance overlay and quick settings one gesture away.

Built with React 19, TypeScript, Tailwind CSS v4, Motion, Tauri 2 and Rust.

## Features

### Working today

- **Notch panel & compact bar** — top-edge hot zone, double-Alt, custom
  shortcuts and tray access; hover/click compact bar for live activities;
  hover an expandable compact activity to open the panel. One animated
  container handles the panel ↔ bar transition.
- **Home** — music card with dynamic ambient artwork colors (derived locally
  from the album art; no network lookup), plus a four-tab mini-box: Calendar,
  Events, Weather and Battery.
- **Music** — Windows System Media Transport Controls (SMTC): now-playing
  metadata, local artwork, play/pause, previous/next, seeking, progress
  interpolation and a compact-bar activity. Browser-owned SMTC sessions can be
  opted into for the compact bar.
- **Focus timer** — Rust-authoritative wall-clock timer with preset/custom
  times, pause/resume/reset, a compact-bar countdown and an optional native
  toast/sound when time is up.
- **Calendar & events** — local events stored on your PC, a shared add/edit/
  delete editor, local `.ics` import (read-only imported events), meeting-link
  detection and Join for valid HTTPS links, and 5-minute meeting reminders with
  a compact-bar Join action.
- **Weather (opt-in, off initially)** — explicit city search and forecast from
  Open-Meteo only after you enable Weather and choose a city, with visible
  attribution and no location inference.
- **Settings** — persisted notch, shortcut, compact-bar, performance-bar,
  calendar and weather settings; global shortcuts (defaults: `Alt+N` opens
  Notes, `Alt+C` next track, `Alt+Z` previous track); default Home mini-box.
- **Compact indicators** — charging, mic/camera usage (from read-only Windows
  registry usage timestamps; no audio/video capture), meeting reminders and
  timer-done activities.
- **Performance Bar** — optional click-through overlay for supported foreground
  games and creative apps showing available CPU, GPU, RAM, network, LAN gateway
  latency and NVIDIA GPU temperature readings. CPU temperature and AMD GPU
  temperature are not implemented.
- **FPS for games (optional)** — real frame-presentation FPS for supported
  foreground games using the bundled, unmodified Intel PresentMon Console
  Application 2.6.1 (MIT). No injection, hooks, driver, service, elevation or
  network access. Non-elevated use requires the Windows account to be in
  **Performance Log Users**; see [`docs/FPS_SETUP.md`](docs/FPS_SETUP.md).
- **Tray icon** — Open Float, Settings and Quit.
- **Single instance** — a second launch exits.

### Current limitations

- **Notes are session-only in the current UI.** Typed notes stay in memory
  until Float exits and are never read from or written to disk; a fresh launch
  starts empty. The Rust backend still contains a registered markdown file
  store, but the current Notes UI does not call it.
- **Capture is a UI prototype only.** Snip is inert and Record toggles local
  mock state; there is no real screen capture or video recording backend yet.
- **Calendar is local-only.** Local events and local `.ics` import/removal are
  supported. Google/Microsoft OAuth sync, remote ICS subscriptions and provider
  connection flows are not implemented; real mode offers local `.ics` import.
- **Launch at startup currently persists the setting only**; no autostart
  integration is registered yet.
- **Alt-menu suppression** for the double-Alt shortcut is not implemented.
- **Performance Bar/FPS verification is partial.** Provider logic and
  lifecycle have automated tests and recorded CLI capture runs, and a
  production NSIS package builds. End-to-end FPS verification inside the
  running app, real-game testing from the final installed bundle and
  multi-monitor/mixed-DPI testing are still pending. Do not treat FPS as fully
  verified inside Float yet.
- **No project license is included in this repository.** The bundled PresentMon
  executable is covered by its own MIT license under
  `src-tauri/resources/presentmon/`.
- The full current feature list and copy are in
  [`docs/FEATURES.md`](docs/FEATURES.md).

## Requirements

- Windows 10/11 x64 for building and running the desktop app (the browser
  prototype runs in any modern browser).
- Node.js 22 and pnpm 10.34.3 (pinned by `.mise.toml` if you use mise).
- Rust 1.90+ (edition 2024) and Cargo.
- Tauri 2 Windows prerequisites: WebView2 runtime and MSVC build tools. The
  repository does not pin specific WebView2 or MSVC versions.
- Git.

## Development

Install dependencies:

```sh
pnpm install
```

### Browser prototype

```sh
pnpm dev
```

A plain browser has no Tauri APIs, so it runs with mock data and the fake
desktop stage. You can force mock mode explicitly with `VITE_USE_MOCK=1`
(for example `VITE_USE_MOCK=1 pnpm dev` in bash).

### Desktop app

```sh
pnpm tauri dev
```

Build:

```sh
pnpm tauri build              # release build/bundle
pnpm tauri build --no-bundle  # release executable only
pnpm tauri build --bundles nsis  # Windows NSIS installer
```

### Checks and tests

```sh
pnpm test                     # frontend unit/component tests (Node test runner)
pnpm exec tsc --noEmit        # TypeScript type-check
pnpm build                    # production frontend build
pnpm format                   # format with oxfmt

cd src-tauri
cargo check --locked
cargo test --locked
```

Frontend tests use Node's built-in test runner plus Vite SSR/jsdom for TSX
tests; backend tests use Cargo's test runner.

## Privacy

Float is designed to be local and private:

- No Float-owned server, database or account.
- No analytics, telemetry, remote crash reporting or automatic update checks.
- Notes, settings, timer state and calendar data stay on your PC.
- Network access exists only for what you explicitly enable: the opt-in
  Weather feature sends your typed city search or saved coordinates to
  Open-Meteo; clicking Join or the weather attribution opens the chosen HTTPS
  page through your operating system. Nothing else is sent, and no song
  titles, event titles, note text or file contents are uploaded.
- Album-art colors are derived locally from SMTC artwork; there is no online
  album-art lookup.
- Debug/info logging is off unless `FLOAT_DEBUG=1`; error-level crash logs are
  kept locally under `%APPDATA%\Float\logs`, capped and rotated at 1 MB and
  never uploaded.

The full data-store, network-request and CSP audit is in
[`docs/PRIVACY.md`](docs/PRIVACY.md).

## Documentation

- [`docs/FEATURES.md`](docs/FEATURES.md) — feature behavior, UI details and
  implementation status.
- [`docs/LAYOUT.md`](docs/LAYOUT.md) — dimensions, colors, typography and
  component metrics.
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — frontend/backend structure,
  services, commands, persistence and window model.
- [`docs/PRIVACY.md`](docs/PRIVACY.md) — privacy principles, data and network
  inventories, and enforcement.
- [`docs/FPS_SETUP.md`](docs/FPS_SETUP.md) — optional FPS permissions
  (Performance Log Users) and PresentMon details.

## License

No project license file or license field is currently provided for Float.
The bundled Intel PresentMon Console Application 2.6.1 is distributed under
its own MIT license; its license and README are included in
`src-tauri/resources/presentmon/`.
