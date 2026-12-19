# LAYOUT — dimensions, colors, type (as built)

Reference stage: 1920x1080 (browser prototype only). All values are CSS
pixels; in Tauri use logical px (same numbers at 100% scaling). Values are
verified against source; historical design notes that mention older 540-wide
Home panels or 194 px mini-boxes are superseded.

## Panel

- Expanded width: **500 px** for Home; **480 px** for Timer, Calendar, Notes,
  Capture and Settings (`DEFAULT_PANEL_WIDTH = 480`, `HOME_PANEL_WIDTH = 500`).
- Heights per tab: **Home 208**, **Timer 190**, **Calendar 230**,
  **Capture 185**, **Settings 340**, **Notes 172–340** (dynamic; initial 172,
  clamped to min 172 / max 340).
- Shared vertical chrome budget `PANEL_CHROME = 52` = top padding 10 + TopBar
  26 + content gap 6 + nominal bottom inset 10. The rendered panel wrapper is
  `px-2.5 pt-2.5` with **no bottom padding**, so `panelHeight - 42` is actually
  available for tab content. Views set fixed heights: Home row 156 (of 166
  available), Calendar 178 (of 188), Capture 133 (of 143), Settings scroll area
  288 (of 298), and Notes card 120–288 (of 130–298), each leaving the nominal
  10 px bottom inset. `TimerView`'s root is `h-[148px]` (of 148 available for
  its 190 px panel) and fills to the bottom with no bottom inset.
  `NotesView` still uses `PANEL_CHROME` as its panel-height budget
  (`MAX_CARD_HEIGHT = 340 − 52 = 288`).
- Collapsed: invisible sliver **120x4** (opacity 0, bottom radius 2), or the
  compact live bar: height **30**, content-fit width **120–260** (activity
  `maxWidth` can lower the upper bound), bottom radius **15**.
- Position: top-center of the active monitor, top edge y=0.
- Background `#000` (`bg-black`), `overflow-hidden`; panel wrapper
  `overflow-visible` with the open panel clipped internally.
- Shadow on open panel/compact bar: `0 12px 34px rgba(0,0,0,.36)`.
- Border radius: bottom corners only — expanded **22 px**, bar **15 px**,
  sliver 2 px. Top corners are square (hangs from the screen top).
- Panel content padding: `px-2.5 pt-2.5` (10 px sides/top); TopBar `h-[26px]`;
  tab content `mt-1.5` (6 px).

## Window sizing (Tauri, as built)

- Tauri config initial main window: **560x400**, title `Float`, label `main`,
  transparent, frameless, always-on-top, skip-taskbar, hidden by default.
- Runtime geometry from Rust `window_mode.rs` (logical px):
  - **open:** panel width + **80 px** horizontal shadow bleed (40 each side)
    by panel height + **40 px**; e.g. Home **580x248**, Settings **560x380**;
    centered horizontally on the monitor, y=0.
  - **pill/compact:** `(barWidth + 32) x (barHeight + 18)` → typically
    **152–292 x 48**; centered horizontally, y=0.
  - **idle:** hidden (120x4 sliver geometry for transition bookkeeping).
- Multi-monitor: positioning and trigger math use the monitor under the cursor
  in physical px, converted using that monitor's scale factor. Home 500-wide
  → window 580 wide; other tabs 480 → 560.

## Colors

- Page/stage bg: `#02080d` outer, `#06131b` stage (prototype only); app body
  `#06131b` on browser, transparent in Tauri/performance windows.
- Cards: `bg-[#121212]`, borders `border-[#1f1f1f]` (also `border-white/10`
  on popovers).
- Sub-surfaces / hover chips: `bg-[#1c1c1c]`; popovers `bg-[#202020]`.
- Text: white; secondary `white/60`, `white/65`, `white/70`, `white/75`,
  `white/80`; faint `white/35`, `white/40`, `white/45`, `white/50`;
  hairlines `white/5`, `white/6`, `white/10`, `white/15`.
- Accents: red `#ff453a` (rec dot, date label, sync/storage errors), green
  `#30d158` (Join / live), pink `#f09ab7` (equalizer), timer ring track
  `#232323`, ring progress white, mic orange `#ff9f0a`, camera green `#30d158`.
- Weather accent blue `#64b5ff` for weather city heading/labels (as-built
  MiniWeatherBox).
- Track gradient colors come from data (`Track.colors` triple, 135°); the
  MusicCard ambient palette overlay is derived locally from artwork (see
  below).
- System-ish blues only in the fake prototype taskbar (`#57a8ef`).

## Type

- Font: **Inter**, bundled locally via `@fontsource-variable/inter` (imported
  in `src/main.tsx`; `index.css` sets `font-family: "Inter Variable", Inter,
  ui-sans-serif, system-ui, -apple-system, "Segoe UI", sans-serif`). No remote
  font import.
- `color-scheme: dark`; body `overflow:hidden`, `user-select:none`.
- Scale used: 30 px semibold (idle clock, prototype), 44 px semibold tabular
  (timer), 14 px semibold (note title), 13 px semibold/medium (titles,
  buttons, note body), 12 px (idle date, prototype), 11 px (most UI labels,
  pills, rows, times), 10 px (compact labels/fake taskbar), 8.5–9.5 px
  (performance bar labels/aux values).
- Labels: `font-bold uppercase tracking-[.08em]` or `.04em` white/40.
- Numerals: `tabular-nums` everywhere times/countdowns appear.
- Letter-spacing `-.04em` on large numerals.

## Key component metrics

- **TopBar:** row `h-[26px]`; tab buttons `h-[26px] w-[26px]` (26 px), icon 15 px
  strokeWidth 1.8; active pill `absolute inset-0 rounded-full` in `#1c1c1c`
  shared `layoutId="active-tab"`.
- **PressButton:** spring `whileTap` 0.92 (stiffness 600 damping 30); reduced
  motion disables press scaling and shortens transitions to 120 ms.
- **Shell/panel motion:** spring 380/30/0.9 for width/height/radius
  (stiffness/damping/mass), opacity .22; content enter delay .13 dur .24 ease
  [.22,1,.36,1], exit .12; reduced motion opacity 150 ms / content 120 ms.
- **MusicCard (current uncommitted implementation):** card `rounded-[14px]
  border-[#1f1f1f] bg-[#121212] p-2.5`; artwork **72x72** `rounded-[12px]`
  with shadow `0 6px 18px rgba(0,0,0,.34)`; copy title 13 px semibold
  leading 18, artist 11 px white/60, source 10 px white/42; controls row
  `h-[28px]` starts at `pt-2`; prev/next 24 px, play/pause 28 px, lyrics/
  ellipsis 22 px; progress line h-1 (hover h-1.5, 150 ms), thumb dot 10 px;
  volume popover `w-40` `bg-[#202020] p-3`; menu ellipsis 22 px.
  - **Dynamic ambient background (implemented, uncommitted):**
    `src/live/albumArtPalette.ts` extracts a restrained primary/secondary
    gradient from the current album art (downscaled pixels; transparent,
    pure-black, pure-white and greyscale art yield `null`). `MusicCard`
    layers a `pointer-events-none absolute inset-0` palette gradient
    (`data-music-background`, `data-palette-active`) with a 0.45 s opacity
    transition (0.12 s reduced motion); when no palette is available it
    shows the existing `#121212` dark fallback at opacity 0. Palette results
    are cached by artwork identity; in-flight loads are cancelled on rapid
    track changes. This is local-only and makes no network request.
  - **Mock-only controls:** volume popover, lyrics button and ellipsis menu
    appear only in mock mode; real mode limits the card to centered
    transport/scrubber (no volume/lyrics/ellipsis) as wired in current source.
  - Reduced motion removes press scaling, artwork/transport scaling and
    `y` movement; equalizer/keyframes become resting states; opacity fades
    remain shortened to 120 ms; layout animation is disabled.
- **Home:** panel 500 wide, content row **156 px** tall (`HOME_CONTENT_HEIGHT`),
  shared chrome 52 px → panel 208. Two flex columns `gap-2` (8 px): left music
  column ≈ **296 px** (500 − 20 side padding − 8 gap − 176 mini-box), right
  mini-box fixed **176 px**.
- **Home left card when no music session:** `DotMatrixClock` fills the
  column (`rounded-[14px] border border-[#1f1f1f] bg-[#121212] px-2`);
  5x7 dot glyphs at 3 px dots / 2 px gap, 3x5 AM-PM letters, colon 5 px dots
  with 10 px gap, `h-[40px]`; date row 11 px medium with weekday `#ff453a`
  and rest white/90. It replaces the music card while no session is active.
- **Mini-box:** `h-full w-[176px] rounded-[16px] border-white/[0.08]
  bg-black px-2.5 pt-1 pb-1`; segmented tab row `h-[30px] mb-1.5 gap-[2px]`
  in `rounded-[8px] bg-[#1a1a1a] p-[2px]`; inactive tabs **24 px** wide
  (`w-[24px]`, icon 13 px), active tab icon + full label with px-1 compact
  padding; active destination keeps roving focus and `title`/`aria-label` on
  inactive tabs. Remaining body ≈ **110 px** (`156 - 2px border - 8 padding -
  30 tab - 6 mb`).
  - Calendar: month heading 10 px bold leading 3 + mt-2 weekday `mt-2` 9 px
    row, then `mt-1` six-row grid (flex-1); today circle **14 px**.
  - Events: heading 11 px bold; next-event title 13 px leading 18; event card
    `h-[56px] rounded-[9px] bg-[#1a1a1a] px-2 py-2`; second-line rows 9 px;
    empty state h-full centered 10–11 px.
  - Weather: 48x48 halftone glyph top-right; city 10 px blue; temperature
    20 px semibold leading 20; condition 9 px white/55; hourly strip
    `h-[28px] rounded-[6px] bg-[#1a1a1a]` with 8/7 px cells; attribution
    8 px white/30.
  - Battery: status label 11 px white/55; percentage 28 px semibold leading
    8; charge bar; unchanged approved layout.
- **EventCard (Home side card, mock/legacy layout):** width 148, radius 14,
  inner block h-58 radius 9; Join pill h-6 px-2 11 px `#30d158`.
- **Progress track (MusicCard):** `h-1` (hover `h-1.5`, 150 ms), thumb dot
  10 px.
- **Timer:** panel 190 in every state; content root `h-[148px]` fills the
  area below the 10 + 26 + 6 px top chrome with no bottom inset; time 44 px
  semibold tabular; idle −/+ ghost circles 28 px, 20 px away; digit caret
  2 px wide 34 px tall; chips 28 px h, gap 6, 11 px text, px 2.5; progress
  line **220x2** radius full, caption 11 px/13 with `mt-1.5`; primary pill
  **120x36** 12 px semibold; reset circle 36 px (`#1c1c1c`); content row
  gaps as approved.
- **CalendarView:** content `h-[178px]`; header `h-8`; event list
  `h-[138px]` (shrinks to `h-[96px]` with storage/sync error); rows
  `h-[42px] rounded-xl border-[#1f1f1f] bg-[#121212] px-2.5`; color bar
  3x24 radius full; time column `w-[52px]` 11 px tabular white/40; title
  11 px medium + detail 11 px white/40; Join opens HTTPS links. No-account
  empty card and connect sheet use `rounded-[14px] bg-[#121212]`, overlay
  `inset-0 z-30 p-3`; provider rows `h-7`; signin block h-130 (mock flow
  only). Empty day `h-[126px] rounded-[14px] bg-[#121212]`.
- **Notes card:** `rounded-[14px] bg-[#121212]`, `min-h-[120px]
  max-h-[288px]`, padding `px-3 pt-2.5`; title `h-6 text-[14px]`; body
  `min-h-[42px] text-[13px] leading-[1.5]`; footer `h-6 border-t
  white/[0.05]`; recent popover `w-56 bottom-7 rounded-xl bg-[#202020]
  p-1.5`, rows `h-10 rounded-lg`; open-folder row `h-7` (rendered but no-op
  in the session-only real service).
- **Capture tiles:** content `h-[133px]` gap-2.5; two `h-[100px] flex-1
  rounded-[14px] border-[#1f1f1f] bg-[#121212]` buttons; record ring
  24 px border 5 px `#ff453a`; recording glow `h-14 w-14`; all mock-only.
- **Settings:** panel 340; scroll `h-[288px]` (`notch-scroll`); toggle cards
  `rounded-[14px] border-[#1f1f1f] bg-[#121212]`; rows `h-8 px-2.5` with
  `border-b white/6`; toggle **36x20** (`h-5 w-9`), knob 14 px at x 3/19,
  top 3; shortcut capture field `w-[58px]` readOnly; weather search/results
  and attribution rows are as-built in `SettingsView.tsx`.
- **Compact bar:** shell `h-[30px]` content-fit `w-max`, `rounded-b-[15px]
  bg-black pl-1.5 pr-2.5 gap-1.5`; text 11 px medium; times/countdowns
  tabular; leading icon/art **20x20** radius 6; timer ring 14 px; equalizer
  bars `w-[2px] gap-[2px] h-3`; width 120–260 (min/max in `geometry.ts`).
- **Idle sliver:** 120x4, radius 2, transparent; border/padding unchanged.
- **ErrorBoundary fallback:** centered panel-styled fallback text
  "Something went wrong in {Tab}", "Try again", optional "Open notes
  folder" (Notes only); restores Notes 172 px minimum height.
- **Performance Bar:** overlay window max **680x34** logical (transparent;
  bar `w-max`, anchored to a corner); 14 px monitor margin; 9 px radius;
  `bg-[#070d12]/92`; hairline `white/[0.08]`; 34 px tall groups with px-2;
  1 px separators; 3 px accent dot; 8.5 px uppercase label at 0.14em in
  `white/40`; 12 px tabular values. Group minima: CPU 56, GPU 88, RAM 116,
  NET 176, LAN 58, FPS 54. GPU temperature 9.5 px `white/45`; RAM used/total
  9 px `white/40`; NET down/up 11 px; FPS integer-rounded readings; show/hide
  160 ms opacity + 4 px slide + 0.985 scale. Canvas was widened from 600→680
  (via 620) to fit optional FPS without changing the slim form factor.

## Spacing rhythm

- Panel padding 10 px; section gaps mt-1.5 (6 px), mt-2 (8 px), mt-2.5
  (10 px), mt-3 (12 px); card inner padding mostly p-2.5 (10 px) or px-3
  pt-2.5.
- Popovers offset `bottom-7`/`bottom-8` above their buttons.

## Prototype-only chrome (not in real app)

- 1920x1080 stage scale wrapper, external Unsplash background + gradient
  overlays, fake taskbar h-48 px bottom with Start/Search/system tray icons,
  fake clock "2:42 PM / 11/4/2026". `App.tsx` renders `<Notch />` only when
  running under Tauri.
