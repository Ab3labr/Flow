# FPS setup

Float FPS is **optional**: the TypeScript settings default and Rust's
serialized `DEFAULT_SETTINGS` seed set `performanceFps` to `false` (fresh
installs start with it off), and it works only when **Performance bar**,
**Games** detection and **FPS for games** are all enabled. **Source caveat:**
Rust `NotchSettings::default()` currently initializes `performance_fps: true`,
and `defaults_json_matches_frontend_defaults` does not compare
`performanceFps`; no test asserts the default. The persisted seed/UI default
is false, but the Rust struct default is inconsistent and is recorded as a
known risk in `docs/FEATURES.md` / `docs/PROGRESS.md`.

FPS runs only while a supported foreground *game* is shown; creative
applications and other bar metrics do not trigger it. FPS is independently
controllable and can always be left off without losing CPU, GPU, RAM, NET,
LAN, or GPU temperature.

## Status copy caveat (as built)

- The Settings row's static hint shows `"FPS is enabled and available."`
  whenever `performanceBar && performanceFps` is true, even before a provider
  has run; if Games detection is off it additionally shows `"FPS for games
  requires foreground game detection to be enabled."`. It is not derived from
  actual PresentMon permission/availability.
- Actual per-run status is rendered by the Performance Bar from `fpsStatus`
  (`permissionRequired`, `notInstalled`, unavailable/no-frames/starting etc.);
  FPS shows `—` until a real reading exists.
- `fps_target(enabled, game_detection, fps, app)` requires Performance bar +
  Games + FPS + a supported foreground game; creative-only apps never start
  PresentMon and no other metric depends on FPS.

## Verification status (honest boundary)

Recorded verification includes pure/unit Rust tests for parsing, aggregation,
lifecycle, permission and process-name filtering, plus CLI/PROGRESS runs:
real Just Cause 3 capture, and an installed NSIS run using a temporary D3D11
rendered stand-in (explicitly not counted as a real-game test). Last recorded
suite counts are 213 frontend / 345 Rust tests (not re-run by this docs
audit). **Not completed:** final interactive verification inside the running
Float app (FPS bar observed end-to-end from the app UI), real-game FPS from
the final installed bundle, permission-revocation test, and
multi-monitor/mixed-DPI testing. Do not claim FPS is fully verified inside
Float.

## What Float uses

Float bundles an unmodified **Intel PresentMon Console Application 2.6.1
(x64)**. PresentMon is MIT licensed; Float includes `LICENSE.txt` and
`README.txt` in `src-tauri/resources/presentmon`, with source, release, checksum
and attribution. No FPS data leaves your PC. Float does not request elevation,
install a driver/service, inject code, hook rendering APIs, or upload anything.

PresentMon receives only the supported game's executable *name*, not a window
title. Float reads per-frame `MsBetweenPresents` values from PresentMon CSV for
that executable, in memory, and calculates FPS per one-second sampling window:
**FPS = number of frames / total frame time**. Invalid/unavailable frame
intervals are not turned into a fabricated reading. FPS shows `—` when no real
value is available. CPU/GPU/RAM/network/LAN remain independent.

The child process uses a unique `FloatPerformanceFPS` ETW session. It starts
only when needed and is killed/reaped, its session terminated, and output
closed when FPS hides, switches inactive, stops, the game/app switches away,
or Float shuts down. Brief creative/foreground checks only apply when FPS is
active. Float-owned Windows-only self-watchdog checks its own PIDs and session
and cleans up `FloatPerformanceFPS` if Float or PresentMon exits; it never
targets other PresentMon sessions/processes. Only Float's own session named
`FloatPerformanceFPS` is touched. On Windows 10/11, no configuration is needed
for a supported foreground game if permissions below are satisfied.

## Permissions

PresentMon needs real-time ETW permission. **An administrator** (or Windows
setup) must add your normal Windows account to **Performance Log Users**; you
then sign out and back in. You do **not** run Float as administrator. Float
never requests elevation automatically. Other metrics work if FPS permission is
denied, and you can decline FPS at any time.

### Windows Pro / Enterprise: graphical administrator setup

Keep this existing route where **Local Users and Groups** is available. **Float
itself always remains non-elevated**; only an administrator performs this
one-time setup.

1. Run `compmgmt.msc` **as administrator**.
2. **System Tools → Local Users and Groups → Groups.**
3. Double-click **Performance Log Users → Add.**
4. Type your account name (`DOMAIN\user`, `PCNAME\user`, or `user`, as
   appropriate), then **Check Names → OK → OK.**
5. Sign out and back in (a restart also applies it), re-enable FPS if desired,
   and start a supported game.

### Windows Home / no Local Users and Groups: elevated terminal + `net localgroup`

Windows Home may not include the **Local Users and Groups** MMC snap-in
(`compmgmt.msc` does not provide it). Use a one-time elevated terminal instead;
**Float itself is never run elevated**. No permission change is automatic.

1. Find the correct account name. From a **non-elevated** terminal run:

   ```powershell
   whoami
   ```

   Copy the output, which has the form `PCNAME\user`, `DOMAIN\user`, or `user`
   (the exact `whoami` output is safest). Do **not** substitute your display
   name or a Microsoft marketing profile name. `PCNAME`, `DOMAIN`, `user`, and
   `PCNAME\user` in these examples are placeholders, not commands to run
   literally.

2. Open an **elevated** PowerShell or Command Prompt: choose **Run as
   administrator**. An administrator must perform this one-time action. In the
   elevated terminal, replace `PCNAME\user` with the account name printed by
   `whoami`, then run:

   ```powershell
   net localgroup "Performance Log Users" "PCNAME\user" /add
   ```

   For example, if `whoami` printed `laptop\alice`, use `"laptop\alice"`.
   Do not replace `PCNAME\user` with `Administrators`, and do **not** add your
   account to **Administrators**. Only **Performance Log Users** is needed.

3. Verify membership. First inspect direct membership list:

   ```powershell
   net localgroup "Performance Log Users"
   ```

   Confirm that the account name printed by `whoami` is listed, or that the
   account was already granted membership through an inherited group. Then
   verify your **effective** membership (`S-1-5-32-559` is Performance Log
   Users' security identifier):

   ```powershell
   ((whoami /groups) -join "`n") -match 'S-1-5-32-559'
   ```

   `$true` confirms Performance Log Users is in your current token. You can
   also scan `whoami /groups` for `Performance Log Users`. (`net localgroup`
   lists group members; `whoami /groups` checks your current account.)

4. **Sign out and back in** so your token picks up the new group (a restart
   also applies it); membership in Performance Log Users is sufficient, no
   Administrators membership is needed. Float remains run normally, without
   **Run as administrator**. Re-enable FPS if desired and start a supported
   game. If the machine uses a different account or policy restricts ETW, check
   the correct `whoami` account or leave FPS off.

If FPS reports **Permission required**, check that you added the correct
account and signed back in. On machines where **Performance Log Users** is not
available or ETW is restricted by policy, leave FPS off; no Float elevation or
extra provider is needed. `FPS unavailable`, `no frames`, or `not installed`
also leave every other metric working.

## Supported frame presentation

Real frame-presentation events are measured for supported DirectX, OpenGL, and
Vulkan games where PresentMon can observe presents, including games whose FPS
is rendered by a swap chain. FPS is not rendering quality, monitor refresh
rate, input latency, or a substitute for a benchmark. Menus, pauses, loading
screens, a stalled renderer, occluded windows, multi-swap-chain behavior, and
games using unsupported presentation paths can legitimately show `no frames`
or a low/zero reading. FPS applies to game detection only, not creative apps.
There is no per-game profile, history, export, telemetry, or capture.
