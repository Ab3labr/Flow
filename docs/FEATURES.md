# FEATURES — Float notch panel

As-built behavior and approved design of the Float Windows notch panel.
Do not change visuals, copy, timings or spring values unless broken or a real
feature requires it. Implementation status labels are deliberate: **real**
means wired in the Tauri app, **mock only** means browser prototype data,
**backend only** means a registered Rust command the current UI does not call,
and **not implemented** means no working path exists.

## App shell

- **Real app:** `src/main.tsx` renders only `<Notch />` on a transparent body;
  the actual Windows desktop shows through the Tauri window. Settings, music,
  timer, calendar, weather, performance bar and privacy data come from the
  service layer / Rust backend.
- **Browser prototype (`VITE_USE_MOCK=1` or plain `pnpm dev`):** `src/App.tsx`
  adds a fake 1920x1080 desktop stage (scaled to fit), an external Unsplash
  wallpaper and a fake Windows taskbar. This chrome is prototype-only and must
  never be used as evidence of real-app rendering. CSP blocks remote images in
  the Tauri webview (see `docs/PRIVACY.md`).
- The real window is hidden at startup; it is shown as the compact bar when an
  activity is live, or expanded when opened.

## Panel open/close (`Notch.tsx` + Rust)

State: `expanded`, `pinned`, `tab`, hover timers (`hoverTimer`, `leaveTimer`,
`dissolveTimer`) and the shared live-activity store. Timer state is derived from
`useTimer()` (Rust snapshot).

### Open triggers

- **Hot zone (top edge):** pointer enters the 240x4 physical-px strip at the
  monitor top for **180 ms** continuous dwell (Rust 60 Hz cursor poll; mouse
  button held or fullscreen app suppresses it). Opens unpinned. The JS hover
  strip in `Notch.tsx` is browser-prototype only.
- **Double-Alt:** two Alt presses within **350 ms**, with no other key between,
  toggles open/closed. `settings.altAlt` and `settings.shortcut === "Alt Alt"`
  are required. Rust owns the real trigger; the JS keydown sequence covers the
  browser prototype only. Alt-menu suppression is still pending.
- **Custom shortcut:** `settings.shortcut` (for example `Ctrl + Alt + F`) via
  Rust global hotkeys. Opens the panel pinned and focused; closes when already
  open.
- **Global shortcuts:** `Alt+N` opens Notes (pinned, focused), `Alt+C` sends
  next-track and `Alt+Z` sends previous-track to the currently displayed media
  session. All three plus a master `Global shortcuts` switch are rebindable in
  Settings and apply live; `Alt+N/C/Z` never count toward double-Alt.
- **Tray:** "Open Float" opens pinned/focused; "Settings" opens pinned/focused
  on Settings; "Quit" exits.
- **Compact bar click:** expands the panel pinned on the activity's
  `expandTab`.
- **Compact bar hover:** entering an expandable compact activity
  (`hover: "expand"`: music, timer, upcoming calendar event) opens the shared
  notch unpinned on its `expandTab`, independent of the top-edge `topEdge`
  setting. Moving into the expanded panel keeps it open; leaving it returns to
  the compact bar after the hover-close grace when a live activity and
  `compactBar` remain. Recording keeps hover for its stop action; transient
  activities with `hover: "none"` do not expand.

### Close paths

- **Hover close:** pointer leaves the strip/panel while unpinned → **400 ms**
  then collapse.
- **Escape:** collapse and unpin.
- **Outside click:** Rust low-level mouse hook emits `close-request` for an
  outside button-down while the panel is open and pinned; the click is not
  swallowed. Blur is a backup. In the browser prototype a window pointerdown
  closes the panel.
- **Pin:** clicking panel background (not an interactive control) pins it.
- **Tray/close-request/trigger** paths read Rust's logical-open target surface.

## Home panel (real app)

- Panel **500 x 208** logical px; main content row **156 px**, shared panel
  chrome budget **52 px** (`PANEL_CHROME`: 10 top padding + 26 TopBar + 6 gap +
  10 bottom inset). The rendered wrapper has no bottom padding; the 156 px row
  leaves that 10 px as spacing (Timer's 148 px root fills its available area;
  see `docs/LAYOUT.md`).
- Left: music card when a session is active; otherwise `DotMatrixClock`
  (dot-matrix clock + date card, `rounded-[14px] border-[#1f1f1f]
  bg-[#121212]`). No mock tracks appear in real mode; the old idle-home state
  is not present as a separate view.
- Right: **mini-box**, fixed **176 px** wide, rounded 16, containing a single
  four-tab segmented row (`Calendar`, `Events`, `Weather`, `Battery`) in that
  order with `role="tab"`/`role="tabpanel"` semantics, roving focus, keyboard
  Left/Right/Home/End and no bottom dots. Inactive tabs are 24 px icon-only
  buttons with `title`/`aria-label`; the active tab shows icon + full label.
  Selection survives tab changes and collapsing. `homeMiniBox` defaults to
  `calendar`; unknown persisted values normalize to Calendar.
- **Calendar card:** real month heading, Sunday-first weekday row and fixed
  six-row grid (`buildMonthGrid` / `padMonthGrid` reserve 42 cells so the card
  never resizes). Today is a coral circle; February/other short months keep
  the same row rhythm.
- **Events card:** heading for the next event's day (`TODAY`, `TOMORROW`, or
  `WED, 11 DEC`), `n upcoming`, next event title/time, a second event as a
  muted line, and Join only for valid HTTPS meeting links. The `+` opens the
  shared `CalendarEventEditor` (title, all-day, start/end, description,
  location). Save/Delete await the Rust commands and only then close; failures
  keep the editor open with fixed copy; imported `.ics` events are read-only.
  A Home-initiated save returns Home with a short status.
- **Weather card:** opt-in Open-Meteo data; blue city heading, large
  temperature (`--°` when unknown), WMO condition copy, 48 px halftone dot
  glyph, four hourly cells, manual refresh and visible
  "Weather data by Open-Meteo" attribution link. Off/unconfigured shows
  "Weather is off" / "No city chosen" with setup guidance; failures show
  "Weather unavailable" with Retry.
- **Battery card:** real `GetSystemPowerStatus` readings via `power-service`;
  unchanged approved layout.

## Timer (real app)

- Panel height **190** in every timer state; single focus, centered, no card
  background. Smallest text is 11 px.
- Time: 44 px semibold tabular, `-.04em`, white; `M:SS`, or `H:MM:SS` from one
  hour. While running, the UI counts down locally every **250 ms** from the
  Rust `endsAtMs` snapshot (no per-second events).
- Idle hover: 28 px ghost −/+ circles fade in 120 ms either side of the time,
  20 px away. Tap = 1 min, Shift = 5 min; press-and-hold repeats with the
  existing acceleration (420 ms first delay → 60 ms floor). Wheel over the
  time = 1 min; ArrowUp/ArrowDown = 1 min while the time is focused.
- Digit editor (idle): click the time and type microwave-style; the last two
  digits are seconds. 2 px white caret follows the value; Enter sets it, Esc or
  a click away cancels. Clamped to 1 s–23:59:59.
- Idle chips: one row of up to four 28 px text-only chips, gap 6 — `5m`,
  `10m`, `25m` and the last custom duration when not a preset (whole minutes
  as `7m`, otherwise `1:30`). Selected: `#1c1c1c` background, white text; the
  rest white/45.
- Primary pill: 36 px high, **120** wide, 12 px semibold black on white.
- Running: −/+ adjust remaining time (1/Shift 5). Chips row cross-fades
  (160 ms) into a 2 px, 220 px progress line (track white/15, white fill,
  rounded, remaining/total) with `Ends 3:42 PM` below (11 px white/40).
  Buttons: 36 px `#1c1c1c` reset circle + white Pause pill.
- Paused: time at white/60, caption "Paused", primary Resume, reset visible.
- Done: `0:00` with soft opacity pulse, caption "Time's up", primary Restart,
  reset returns to idle.
- Motion: chips ↔ progress and primary label cross-fade (160 ms), hover
  buttons 120 ms; opacity/translate only, no blur. Presses use the shared
  `whileTap` 0.92 animation.
- Space starts/pauses/resumes while the Timer tab is open.
  Start/Restart dissolve the panel into the compact bar after **450 ms** only
  when `compactTimer` is on. The compact bar keeps a timer ring + `M:SS`
  (`H:MM:SS` past an hour) from the Rust snapshot; completion raises the
  transient `timer-done` activity (5 s).
- Rust owns the wall-clock engine, `timer-state` events, completion toast +
  MessageBeep alert. The running timer is not saved across restarts.

## Calendar (real app)

- Calendar tab panel height **230**; content lists **today's** events only.
  The Home Events mini-box and compact bar use upcoming events.
- **Real-mode connection UI (`realMode`):** `CalendarConnect` shows only the
  local-calendar explanation ("Events stay on this PC. No account is needed.")
  and "Import .ics file" (with importing/error states) + Done. There is **no
  OAuth, Google/Microsoft sync, remote ICS URL subscription, or iCloud flow in
  the current implementation**; those exist only in the browser mock.
- **Local events:** stored in `%APPDATA%\com.float.app.windows\local.json`
  (canonical fields only). Add/edit/delete from the Calendar tab and Home
  Events card through Rust `calendar_add_event` / `calendar_update_event` /
  `calendar_delete_event`; snapshots refresh via `calendar-changed`.
- **Imported `.ics`:** chosen through the native OS file picker, parsed by
  `icalendar 0.17.17`; events are read-only, canonical, and reference a local
  imported calendar (`ics-import-<n>`). Removal is available for imported
  calendars. The selected file path is never stored or logged. Recurrence
  expansion is bounded RRULE/RDATE/EXDATE support from the crate.
- **Storage/corruption:** `local.json` and `cache.json` load independently;
  corrupt files are preserved/quarantined (`.corrupt-<unix_nanos>`) and
  surfaced as storage errors; writes are atomic temp + rename.
- **Reminders:** Rust reminder evaluation raises a meeting reminder up to
  5 minutes before a linked event, sends a local toast and `meeting-reminder`,
  which the compact bar renders with Join. Reminders do not replay after
  toggling the bar.
- **Meeting links:** `meet.google.com` → Google Meet, `zoom.us` → Zoom,
  `teams.microsoft.com` → Teams, and valid HTTPS `webex.com` (and subdomains)
  → Webex, extracted from location/description; `Join` opens only valid HTTPS
  URLs through `calendar_open_url` (OS `explorer.exe`; no webview navigation).
- Header date uses the real date; empty day shows "No events today"; storage
  errors show a compact error state. Event editor is shared with Home.

## Notes (real app; session-only)

- **Actual data behavior:** the real-looking Notes UI uses the in-memory
  session store in `src/services/tauriServices.ts` (`sessionNotes`): notes are
  **session-only**, never read from or written to disk, and a fresh app launch
  starts with an empty store. The UI shows `"This session only"` (tooltip
  `"Session only"`); there is no notes-folder path shown in real mode.
- **Important:** `src-tauri/src/notes.rs` still contains a registered
  file-based markdown store (`notes_list/get/save/create/delete/open_folder/
  folder_path/reveal`, Recycle Bin deletes, atomic writes), but **no current
  `src/` code calls those commands**. That backend path is not active real-app
  behavior and must not be described as the current Notes feature. There is no
  watcher, no `flush-request`/`flush-done` handshake; tray Quit calls
  `app.exit(0)` directly.
- Card: `rounded-[14px] bg-[#121212]`, `min-h-[120px] max-h-[288px]`; the
  outer panel is 172–340 px (dynamic height, minimum 172). Content measures
  the textarea's natural scrollHeight + 68, clamped 120–288; the textarea
  scrolls internally at the cap.
- Title 14 px semibold (placeholder "Start typing…"); body 13 px
  leading-1.5 white/75, min-h-42px, auto-grow to the cap then scroll. Enter in
  the title moves focus to the multiline body; repeated Enter preserves blank
  lines.
- Footer `h-6 border-t white/5`: "Saved" check; "Saving…" after 400 ms;
  "Couldn't save" in red `#ff453a` on failure (text kept; retries on next
  change); "Too large" in red for a paste over 2 MB.
- Autosave debounce **600 ms** after the last keystroke; pending saves are
  flushed immediately on tab switch, panel close/collapse, window hide/blur,
  New note, or opening another note. Never creates content for empty drafts;
  saves are serialized (never two at once; a keystroke during save queues one
  more save with the latest text).
- A ~500 KB paste is accepted without a layout loop; over 2 MB is rejected
  with "Too large" and never saved.
- **Session/reopen behavior:** the session (id, title, body, dirty flag, caret,
  scroll, save queue) lives once in `Notch` via `useNoteSession`, so tab
  switches, panel closes and remounts preserve typed text. A fresh launch
  starts empty (no disk persistence in the active UI). "New note" on idle Home
  and the Notes footer `+` call `startNewNote`; opening the Notes tab through
  Alt+N/open logic routes to Notes and focuses typing. The recent-list
  popover reads/writes the in-memory session (top 5, title fallback "Untitled
  note", time ago, hover delete, click to open), and a deleted open note stays
  as a draft so text is not lost. The popover's "Open notes folder" row is
  rendered but a no-op in the session-only real service (`openFolder()` does
  nothing, no folder path exists); Settings does not show a folder path in
  real mode.

## Capture (mock only)

- Panel height **185**. `CaptureView` renders approved Snip and Record tiles.
- **Snip:** inert in the current app; no `ms-screenclip:` backend exists.
- **Record:** mock UI state in `Notch.tsx` — toggles a local recording flag and
  a 1 s counter; no screen capture, encoder, MP4, window-affinity or real
  `recording-state` backend is implemented. Record can show the compact
  recording activity after the existing 450 ms dissolve when `compactRecording`
  is on; real screen recording remains unimplemented.
- No `capture.rs`, `windows-capture`, or real capture commands exist.

## Settings (`SettingsView`, real app)

Scroll area `h-[288px]` (`notch-scroll`), panel height **340**. Rendered
sections/rows in real mode:

- **Weather** (top section): "Show weather", saved-city row ("No city chosen"
  initially), explicit search input + "Search"/"Clear" (disabled while off),
  up to five geocoding results, red empty/failure status, opt-in disclosure
  ("Searching and loading weather sends the city you type or the saved
  coordinates to Open-Meteo. Nothing else leaves your PC.") and the
  "Weather data by Open-Meteo" attribution link. Location is never inferred.
- **Notch settings card:** "Open on hover" (`topEdge`; description "Automatically
  expand Float when the pointer enters its activation area."), "Double-Alt
  shortcut" (`altAlt` with read-only shortcut capture), "Hide in fullscreen
  apps", "Launch at startup" (**persists the setting only; no autostart
  plugin is installed**), plus `"Demo: upcoming event"` and `"Demo: no
  calendars connected"` in **mock mode only**. Also "Default Home mini-box"
  segmented choices (Calendar / Events / Weather / Battery).
- **Shortcuts section:** master "Global shortcuts" plus "Open Notes", "Next
  track", "Previous track" shortcut-capture fields; hint "Click a shortcut,
  then press a modifier and key. Held keys fire once." Invalid/duplicate
  captures are rejected in place; registration failures show in red under the
  row; changes apply live.
- **Performance bar section:** master "Show over games & creative apps", plus
  independent "Games", "Creative apps", "FPS for games" toggles and "Position"
  select (Top left / Top right / Top center / Bottom left / Bottom right).
  Note: "Local detection only. Hardware readings stop while the bar is
  hidden." FPS status copy is static and not derived from provider
  permission/availability: when Performance bar + FPS are on, Settings shows
  "FPS is enabled and available." (even when Games detection is off, where it
  also shows "FPS for games requires foreground game detection to be
  enabled."); when Performance bar is on and FPS is off it shows the FPS-note.
  The actual per-run status/problem copy is rendered by `PerformanceBar`.
- **Compact bar section:** master "Show compact bar" plus "Music", "Timer
  countdown", "Recording", "Charging", "Mic & camera", "Show browser media in
  compact bar"; note "Turn a row off to keep it out of the bar." plus browser
  media explanation. All apply live; children dim when master is off.
- **Calendar accounts section:** list/add UI (`+ Add`); in real mode connect
  exposes local `.ics` import only (see Calendar).
- **Notes row:** shows the session-only behavior; no folder path or folder
  picker is shown in real mode (because the active service has no folder).
- Do not describe old prototype rows ("Open at top edge", separate
  "Open with Alt Alt", or "Notes folder") as current Settings copy.

## Compact bar (real app)

- One window/container with the full panel; when the panel collapses with live
  activity and `compactBar` on, the bar shows. Height **30**, content-fit width
  **120–260** (activity `maxWidth` may lower the bound), bottom radius 15,
  background black.
- Activities live in `src/live` (register/update/remove, transient TTL expiry,
  priority picker). Priorities: recording 100, privacy 97, charging 95, timer
  done 90, meeting 80, timer 60, music 10 (see `priorities.ts`).
- Music: track title/source, artwork or fallback, transport; browser-owned
  SMTC sessions can show when `compactBrowserMedia` is enabled (off by
  default), with native music apps prioritized; commands target only the
  displayed session.
- Timer: ring + remaining time; paused/done rules as above. Recording: red dot
  + elapsed via mock state, hover-only stop button. Charging: transient 4 s
  activity with percent. Timer-done/meeting reminders: transient activities.
- **Mic/camera indicator:** reads only HKCU CapabilityAccessManager usage
  timestamps once a second (never opens devices); shows a 4 s transient with
  orange mic / green camera / combined indicator and friendly app name; off
  switch is "Mic & camera" (`compactPrivacy`, default on) in Compact bar
  settings; hidden while the full panel is open. Combined starts within 1 s
  merge; 30 s per-app/kind cooldown; startup is a silent baseline.
- Hover expansion behavior is described under panel open/close.

## Performance Bar (real app; implemented)

- Overlay webview (`performance` label, `performance.html`) is transparent,
  frameless, always-on-top, non-focusable, skip-taskbar and click-through; it
  never activates the game/app. It is lazily created when a supported app
  first appears, kept loaded across brief switches, closed after 120 s hidden
  (`OVERLAY_IDLE_CLOSE`) to release the second WebView, and recreated on
  demand. Feature off/no detector closes it immediately. No metric collection
  while hidden.
- Settings master "Show over games & creative apps" plus independent "Games"
  and "Creative apps" detection; Position choices Top left / Top right / Top
  center / Bottom left / Bottom right. All apply live. Hidden by default
  (`performanceBar` defaults false); the note says local detection only.
- **Detection:** conservative foreground-only detection — a Game Bar
  registered executable or a D3D-fullscreen window covering its monitor, minus
  browsers, launchers, terminals, IDEs, Float and common non-games (fullscreen
  video players, document/image viewers, office/presentation, remote desktop,
  streaming, conferencing). Creative apps come from an executable allowlist
  (Photoshop, Premiere Pro, After Effects, Resolve, Blender, AutoCAD,
  SolidWorks, Fusion 360, 3ds Max, Maya, Unreal Editor, Unity, Affinity
  Photo). Window titles, document names and file contents are never read.
- **Metrics shown when available:** CPU % (`GetSystemTimes`), GPU % (PDH GPU
  Engine counters, busiest engine headline) with NVIDIA °C when NVML exposes
  it, RAM % and used/total, NET down/up on the active default-route interface,
  LAN gateway latency (local ICMP every 5 s), and optional FPS. Missing
  providers hide their group rather than showing 0.
- **Not implemented:** CPU temperature, AMD GPU temperature, screen capture,
  FPS hooks/injection, history/telemetry. No admin, kernel driver, service or
  external host is used for the Performance Bar.
- **Show/hide:** 650 ms show delay, 350 ms hide delay; one bar when both
  detectors match; 160 ms opacity + 4 px slide (+ 0.985 scale) animation,
  reduced-motion safe; position re-anchors live on the foreground app's
  monitor, 14 logical px from the chosen corner; overlay canvas is 680x34
  logical.
- **Optional FPS for games:** `performanceFps` is optional and independent;
  actually starts only when Performance bar + Games + FPS are on and a
  supported foreground game matches (`fps_target`), never for creative-only
  apps. Bundled **Intel PresentMon Console Application 2.6.1 x64** (MIT;
  unmodified; SHA-256
  `809C339627136CB618B1C702A330045614D90BED42A9A4C74F0D817D8142845A`;
  license/readme in `src-tauri/resources/presentmon`) reads real ETW
  frame-presentation `MsBetweenPresents` values filtered by executable
  *name* only; FPS = frames / total frame time per 1 s window, invalid or
  unavailable values stay `null` (never refresh-rate/fabricated). No
  injection/hooks/driver/service/elevation/network. Non-elevated use requires
  the Windows account in **Performance Log Users** (admin one-time setup; see
  `docs/FPS_SETUP.md`); denial/unavailable affects only FPS and shows a status
  (`permissionRequired`, `notInstalled`, etc.). Child/session/readers/watchdog
  cleanup follows provider lifecycle.
- **FPS default inconsistency (verified in source):** frontend
  `DEFAULT_NOTCH_SETTINGS.performanceFps` is `false`; Rust's serialized
  `DEFAULT_SETTINGS` seed has `"performanceFps": false`; however
  `NotchSettings::default()` in Rust initializes `performance_fps: true`, and
  `defaults_json_matches_frontend_defaults` does not compare `performanceFps`.
  No test asserts the default. Treat the effective fresh-install seed as
  **false** via `DEFAULT_SETTINGS`/TypeScript, while recording the Rust
  default inconsistency as a known risk; do not claim a fully consistent
  "off by default" contract.
- **Verification boundary:** FPS provider/unit tests and recorded CLI runs
  (including real Just Cause 3 and an installed NSIS run with a temporary
  D3D11 stand-in) exist; final interactive verification inside the running
  Float app, real-game test from the final installed bundle, permission
  revocation and multi-monitor/mixed-DPI tests are not completed. Recorded
  test counts at the last pass: 213 frontend, 345 Rust.

## Meeting links

`getMeetingProvider` scans `location + description` for
`meet.google.com` → Google Meet, `zoom.us` → Zoom, `teams.microsoft.com` →
Teams (marks G/Z/T), and HTTPS `webex.com`/subdomains → Webex. JoinButton is
the `#30d158` pill `h-6 px-2 text-[11px] font-semibold text-black`, optional
halo when live, with reduced-motion handling. Join opens only valid HTTPS
meeting URLs through `calendarReadService.join` → `calendar_open_url`.

## Animation constants (do not regress)

- Surface changes: spring 380/30/0.9 for width/height/radius in both
  directions; opacity fades in .22. Rust holds the source window on collapse
  and grows before expansion, then applies one final stable size.
- Content enter delay .13 dur .24 ease [.22,1,.36,1]; exit .12.
- Tab switch .22 same ease. Tab pill spring 420/32. Press .92 spring 600/30.
  Toggle knob 500/32.
- **Compact bar:** 380/30/0.9 spring for every direction, 6 px blur fade,
  260 ms title crossfade, 400 ms hover-leave grace; recording keeps its
  hover-only stop button.

### Reduced motion — precise scope

Normal-motion timing/keyframes above remain unchanged. Under
`prefers-reduced-motion: reduce`:

- **PressButton:** `whileTap` scaling (.92) removed; spring 600/30 replaced by
  120 ms transition. No press keyframes added.
- **MusicCard:** layout animation disabled; artwork `scale`, transport
  `scale`/`rotate`, and copy/artwork `y` movement removed. Copy, artwork,
  transport play/pause and glow **opacity/fades remain**, shortened
  `.26`/`.22`/`.5` → **120 ms**; other MusicCard transitions 120 ms;
  play/pause `scale`/`rotate` rest at 1/0.
- **Transport controls:** previous/next + play/pause press scaling disabled;
  play/pause opacity crossfade remains (shortened); no transport keyframes.
- **Artwork and copy:** `AnimatePresence` still transitions `opacity`; only
  positional `scale`/`y`, `initial` setup and `exit` movement are reduced.
  `initial={false}` for reduced-motion artwork/copy.
- **Equalizer:** infinite keyframes replaced with static height 3; `repeat`
  removed; short 120 ms transition remains.
- **JoinButton:** press scaling removed. A `live` halo becomes resting
  `opacity=.12`, `scale=1`; 3.8 s infinite animation removed; transition
  120 ms.
- **MiniBoxContainer:** normal in/out uses `opacity` + `y`, .16, enter/exit
  overlap; reduced `initial={false}`, `exit={undefined}`, `.12`, no `y`.
- **Active navigation pill:** shared `layoutId="active-tab"` spring 420/32;
  app relies on Motion reduced-positional handling rather than an explicit
  120 ms replacement.
- **Shared CSS:** `@media (prefers-reduced-motion: reduce)` sets CSS
  `animation-duration` + `transition-duration` to **150 ms**, runs CSS
  animations once, disables smooth scroll. This does not mean every Motion
  animation becomes 150/120 ms; explicit component values above win.

## Prototype-only / known gaps (as built)

- Browser `App.tsx` fake desktop/wallpaper/taskbar are prototype-only.
- Notes UI is session-only in real mode; Rust file-store commands are
  registered but not called by the current UI.
- Capture is mock-only; Snip inert; no real recording backend.
- Calendar has local events + local `.ics` import/remove only; no OAuth,
  Google/Microsoft sync or remote ICS subscription. The `.ics` import uses a
  native OS file picker (`tauri-plugin-dialog`); a Notes folder picker is not
  implemented.
- Launch at startup persists only; autostart plugin absent.
- Alt-menu suppression, CPU temperature, AMD GPU temperature, and tray
  single-instance assets beyond the Windows mutex are pending/not present as
  noted above.
- Historical prototype→real planning notes live in `docs/GAP_ANALYSIS.md` and
  `docs/TEST_CHECKLIST.md`; where they contradict this file, this file and the
  source/config are authoritative.
