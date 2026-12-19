//! Foreground application detection for the Performance Bar.
//!
//! Detection is deliberately conservative: an app only counts as a game when
//! Windows gives a strong signal (a registered Xbox Game Bar title, or a D3D
//! fullscreen window that covers its monitor) and its executable is not on the
//! non-game exclusion list. Creative apps use a small, data-driven allowlist.
//!
//! Everything here is local and in-memory. Executable names and window titles
//! are never logged, stored or sent anywhere.

use std::path::Path;
use std::time::{Duration, Instant};

/// The foreground app as far as detection is concerned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundApp {
  /// Lowercase executable file name, e.g. `photoshop.exe`.
  pub exe_name: String,
  /// Lowercase full executable path.
  pub exe_path: String,
  /// The window covers (almost) its whole monitor.
  pub covers_monitor: bool,
  /// Windows reports a D3D fullscreen app (`SHQueryUserNotificationState`).
  pub d3d_fullscreen: bool,
  /// The path is registered with Xbox Game Bar (`GameConfigStore\Children`).
  pub game_bar_registered: bool,
}

impl ForegroundApp {
  pub fn new(
    exe_path: &str,
    covers_monitor: bool,
    d3d_fullscreen: bool,
    game_bar_registered: bool,
  ) -> Self {
    Self {
      exe_name: exe_basename(exe_path),
      exe_path: exe_path.to_ascii_lowercase(),
      covers_monitor,
      d3d_fullscreen,
      game_bar_registered,
    }
  }
}

/// Lowercase file name from a Windows path. `Path` is used without touching
/// the filesystem; a bare name is returned unchanged.
pub fn exe_basename(path: &str) -> String {
  Path::new(path)
    .file_name()
    .and_then(|name| name.to_str())
    .unwrap_or(path)
    .to_ascii_lowercase()
}

/// Executables that can look fullscreen or are used to launch games but are
/// never treated as a game themselves. Keep this list easy to extend.
pub const GAME_EXCLUSIONS: &[&str] = &[
  // Float itself.
  "float.exe",
  // Browsers (fullscreen video, presentations, web apps).
  "chrome.exe",
  "msedge.exe",
  "firefox.exe",
  "opera.exe",
  "opera_gx.exe",
  "brave.exe",
  "vivaldi.exe",
  "arc.exe",
  "librewolf.exe",
  "waterfox.exe",
  // Game launchers and stores.
  "steam.exe",
  "steamwebhelper.exe",
  "epicgameslauncher.exe",
  "battle.net.exe",
  "riotclientservices.exe",
  "riotclientux.exe",
  "goggalaxy.exe",
  "galaxyclient.exe",
  "eaapp.exe",
  "eadesktop.exe",
  "ubisoftconnect.exe",
  "upc.exe",
  "playnite.desktopapp.exe",
  "heroic.exe",
  "itch.exe",
  // Terminals, shells and developer tools.
  "windowsterminal.exe",
  "conhost.exe",
  "openconsole.exe",
  "powershell.exe",
  "pwsh.exe",
  "cmd.exe",
  "wsl.exe",
  "mintty.exe",
  "wezterm-gui.exe",
  "alacritty.exe",
  "kitty.exe",
  "code.exe",
  "code - insiders.exe",
  "cursor.exe",
  "devenv.exe",
  "rider64.exe",
  "idea64.exe",
  "pycharm64.exe",
  "webstorm64.exe",
  "goland64.exe",
  "clion64.exe",
  "sublime_text.exe",
  "notepad++.exe",
  "neovide.exe",
  // Office, media and communication.
  "explorer.exe",
  "searchhost.exe",
  "startmenuexperiencehost.exe",
  "shellexperiencehost.exe",
  "applicationframehost.exe",
  "dwm.exe",
  "winlogon.exe",
  "lockapp.exe",
  "taskmgr.exe",
  "powerpnt.exe",
  "winword.exe",
  "excel.exe",
  "olk.exe",
  "spotify.exe",
  "discord.exe",
  "slack.exe",
  "teams.exe",
  "ms-teams.exe",
  "zoom.exe",
  "obs64.exe",
  "obs32.exe",
  "vlc.exe",
  "mpv.exe",
  "potplayermini64.exe",
  "mpc-hc64.exe",
  "wmplayer.exe",
  // Video players and fullscreen media UWP apps (they use D3D fullscreen for
  // video output but are not games).
  "mpc-hc.exe",
  "mpc-be.exe",
  "mpc-be64.exe",
  "potplayer.exe",
  "potplayermini.exe",
  "kmplayer.exe",
  "gomplayer.exe",
  "zoomplayer.exe",
  "video.ui.exe",
  "music.ui.exe",
  "microsoft.media.player.exe",
  "microsoft.zunemusic.exe",
  "microsoft.zunevideo.exe",
  "plexmediaplayer.exe",
  "plex.exe",
  "jellyfinmediaplayer.exe",
  "embytheater.exe",
  "kodi.exe",
  "stremio.exe",
  "quicktimeplayer.exe",
  "itunes.exe",
  // Fullscreen document and image viewers.
  "acrobat.exe",
  "acrord32.exe",
  "foxitpdfreader.exe",
  "sumatrapdf.exe",
  "soffice.exe",
  "libreoffice.exe",
  "wpspresentation.exe",
  "microsoft.photos.exe",
  "photosapp.exe",
  "photos.exe",
  "imageglass.exe",
  "honeyview.exe",
  // Remote desktop, streaming clients and video conferencing.
  "mstsc.exe",
  "teamviewer.exe",
  "anydesk.exe",
  "rustdesk.exe",
  "parsec.exe",
  "parsecd.exe",
  "moonlight.exe",
  "webexmta.exe",
  "ciscowebexstart.exe",
  "gotomeeting.exe",
  "bluejeans.exe",
];

/// Creative applications that get the bar when they are in front.
/// Match is on the lowercase executable file name only.
pub const CREATIVE_APPLICATIONS: &[&str] = &[
  // Adobe
  "photoshop.exe",
  "adobe premiere pro.exe",
  "afterfx.exe",
  // Blackmagic Design
  "resolve.exe",
  // 3D / CAD
  "blender.exe",
  "acad.exe",
  "sldworks.exe",
  "fusion360.exe",
  "3dsmax.exe",
  "maya.exe",
  // Game engines
  "unrealeditor.exe",
  "unity.exe",
  // Affinity (v2 uses Photo.exe; v1 uses "Affinity Photo.exe")
  "photo.exe",
  "affinity photo.exe",
];

fn contains_ignore_case(list: &[&str], value: &str) -> bool {
  list.iter().any(|entry| entry.eq_ignore_ascii_case(value))
}

pub fn is_game_excluded(exe_name: &str) -> bool {
  contains_ignore_case(GAME_EXCLUSIONS, exe_name)
    || contains_ignore_case(CREATIVE_APPLICATIONS, exe_name)
}

/// Conservative game decision: an excluded executable is never a game; an
/// Xbox Game Bar registered title is a game; otherwise a D3D fullscreen app
/// must also cover its monitor. A plain maximized window is not enough.
pub fn is_game(app: &ForegroundApp) -> bool {
  if is_game_excluded(&app.exe_name) {
    return false;
  }
  app.game_bar_registered || (app.d3d_fullscreen && app.covers_monitor)
}

pub fn is_creative(app: &ForegroundApp) -> bool {
  contains_ignore_case(CREATIVE_APPLICATIONS, &app.exe_name)
}

/// The single bar visibility decision. Both detectors are independent and
/// either one is enough; both matching still results in one bar.
pub fn should_display(
  enabled: bool,
  game_detection: bool,
  creative_detection: bool,
  app: Option<&ForegroundApp>,
) -> bool {
  if !enabled {
    return false;
  }
  let Some(app) = app else {
    return false;
  };
  (game_detection && is_game(app)) || (creative_detection && is_creative(app))
}

/// Debounces visibility so alt-tabbing or loading screens do not flicker.
#[derive(Debug, Default)]
pub struct DebouncedVisibility {
  visible: bool,
  pending: Option<(bool, Instant)>,
}

impl DebouncedVisibility {
  /// Call every detection tick. Returns the debounced visibility.
  pub fn update(
    &mut self,
    wanted: bool,
    now: Instant,
    show_after: Duration,
    hide_after: Duration,
  ) -> bool {
    if wanted == self.visible {
      self.pending = None;
      return self.visible;
    }

    let delay = if wanted { show_after } else { hide_after };
    match self.pending {
      Some((pending, since)) if pending == wanted => {
        if now.saturating_duration_since(since) >= delay {
          self.visible = wanted;
          self.pending = None;
        }
      }
      _ => self.pending = Some((wanted, now)),
    }
    self.visible
  }

  pub fn reset(&mut self) {
    self.visible = false;
    self.pending = None;
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn app(path: &str, covers: bool, d3d: bool, registered: bool) -> ForegroundApp {
    ForegroundApp::new(path, covers, d3d, registered)
  }

  #[test]
  fn fullscreen_browser_is_not_a_game() {
    let chrome = app(r"C:\Program Files\Google\Chrome\chrome.exe", true, true, false);
    assert!(!is_game(&chrome));
  }

  #[test]
  fn fullscreen_video_players_are_not_games() {
    for path in [
      r"C:\Program Files\VideoLAN\VLC\vlc.exe",
      r"C:\Program Files\mpv\mpv.exe",
      r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe",
      r"C:\Program Files\MPC-BE x64\mpc-be64.exe",
      r"C:\Program Files\WindowsApps\Microsoft.ZuneVideo_10.0\Video.UI.exe",
    ] {
      let player = app(path, true, true, false);
      assert!(!is_game(&player), "{path} should not be a game");
    }
  }

  #[test]
  fn fullscreen_document_and_remote_desktop_apps_are_not_games() {
    for path in [
      r"C:\Program Files\Adobe\Acrobat\Acrobat.exe",
      r"C:\Program Files\SumatraPDF\SumatraPDF.exe",
      r"C:\Program Files\LibreOffice\program\soffice.exe",
      r"C:\Windows\System32\mstsc.exe",
      r"C:\Program Files\TeamViewer\TeamViewer.exe",
      r"C:\Program Files\Parsec\parsecd.exe",
    ] {
      let visitor = app(path, true, true, false);
      assert!(!is_game(&visitor), "{path} should not be a game");
    }
  }

  #[test]
  fn video_players_stay_excluded_even_if_game_bar_registered() {
    let vlc = app(r"C:\Program Files\VideoLAN\VLC\vlc.exe", true, true, true);
    assert!(!is_game(&vlc));
  }

  #[test]
  fn launcher_and_ide_are_not_games() {
    assert!(!is_game(&app(r"C:\Program Files (x86)\Steam\steam.exe", true, false, true)));
    assert!(!is_game(&app(r"C:\Program Files\Microsoft VS Code\Code.exe", true, true, false)));
    assert!(!is_game(&app(r"C:\Windows\System32\WindowsTerminal.exe", true, true, false)));
  }

  #[test]
  fn unknown_fullscreen_without_a_strong_signal_is_not_a_game() {
    assert!(!is_game(&app(r"C:\Tools\Slides.exe", true, false, false)));
    assert!(!is_game(&app(r"C:\Tools\Slides.exe", false, true, false)));
  }

  #[test]
  fn d3d_fullscreen_covering_the_monitor_is_a_game() {
    assert!(is_game(&app(r"D:\Games\Example\Example.exe", true, true, false)));
  }

  #[test]
  fn game_bar_registration_is_enough_even_in_a_window() {
    assert!(is_game(&app(r"D:\Games\Example\Example.exe", false, false, true)));
  }

  #[test]
  fn game_bar_registration_does_not_override_the_exclusion_list() {
    assert!(!is_game(&app(r"C:\Program Files\Google\Chrome\chrome.exe", true, true, true)));
    assert!(!is_game(&app(r"C:\Program Files\Adobe\Photoshop.exe", true, false, true)));
  }

  #[test]
  fn creative_allowlist_matches_executable_names_case_insensitively() {
    assert!(is_creative(&app(
      r"C:\Program Files\Adobe\Adobe Photoshop 2026\Photoshop.exe",
      false,
      false,
      false
    )));
    assert!(is_creative(&app(
      r"C:\Program Files\Blackmagic Design\DaVinci Resolve\Resolve.exe",
      false,
      false,
      false
    )));
    assert!(is_creative(&app(r"C:\Program Files\Blender\blender.exe", false, false, false)));
    assert!(!is_creative(&app(r"C:\Tools\NotCreative.exe", false, false, false)));
  }

  #[test]
  fn independent_toggles_control_the_single_bar() {
    let game = app(r"D:\Games\Example\Example.exe", true, true, false);
    let creative = app(r"C:\Program Files\Blender\blender.exe", false, false, false);

    assert!(!should_display(false, true, true, Some(&game)));
    assert!(should_display(true, true, true, Some(&game)));
    assert!(should_display(true, true, false, Some(&game)));
    assert!(!should_display(true, false, false, Some(&game)));
    assert!(should_display(true, false, true, Some(&creative)));
    assert!(!should_display(true, true, false, Some(&creative)));
    assert!(!should_display(true, true, true, None));
  }

  #[test]
  fn show_requires_the_full_delay_and_cancels_on_mismatch() {
    let start = Instant::now();
    let show = Duration::from_millis(600);
    let hide = Duration::from_millis(300);
    let mut state = DebouncedVisibility::default();

    assert!(!state.update(true, start, show, hide));
    assert!(!state.update(true, start + Duration::from_millis(599), show, hide));
    assert!(state.update(true, start + Duration::from_millis(600), show, hide));

    // A brief mismatch does not hide the bar.
    assert!(state.update(false, start + Duration::from_millis(700), show, hide));
    assert!(state.update(true, start + Duration::from_millis(750), show, hide));
    assert!(state.visible);
  }

  #[test]
  fn hide_requires_a_sustained_mismatch() {
    let start = Instant::now();
    let show = Duration::from_millis(50);
    let hide = Duration::from_millis(300);
    let mut state = DebouncedVisibility::default();

    assert!(!state.update(true, start, show, hide));
    state.update(true, start + Duration::from_millis(50), show, hide);
    assert!(state.visible);

    assert!(state.update(false, start + Duration::from_millis(200), show, hide));
    assert!(state.update(false, start + Duration::from_millis(499), show, hide));
    assert!(!state.update(false, start + Duration::from_millis(500), show, hide));
  }

  #[test]
  fn reset_returns_to_hidden() {
    let start = Instant::now();
    let mut state = DebouncedVisibility::default();
    assert!(!state.update(true, start, Duration::ZERO, Duration::ZERO));
    assert!(state.update(true, start, Duration::ZERO, Duration::ZERO));
    assert!(state.visible);
    state.reset();
    assert!(!state.visible);
  }
}

#[cfg(target_os = "windows")]
pub use win::*;

#[cfg(target_os = "windows")]
mod win {
  use super::ForegroundApp;
  use crate::performance::overlay::ScreenRect;
  use std::collections::HashSet;
  use windows::core::PCWSTR;
  use windows::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HWND, RECT,
  };
  use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
  };
  use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    RRF_RT_REG_SZ,
  };
  use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
  };
  use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
  use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
  use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
  };

  /// Desktop/shell windows are never treated as apps.
  const SHELL_CLASSES: [&str; 3] = ["Progman", "WorkerW", "Shell_TrayWnd"];

  #[derive(Debug, Clone)]
  pub struct ForegroundInfo {
    pub pid: u32,
    pub app: ForegroundApp,
    pub monitor: ScreenRect,
    pub scale: f64,
  }

  fn window_class(hwnd: HWND) -> String {
    let mut buffer = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut buffer) };
    if len <= 0 {
      String::new()
    } else {
      String::from_utf16_lossy(&buffer[..len as usize])
    }
  }

  fn monitor_info(hwnd: HWND) -> Option<(ScreenRect, f64)> {
    unsafe {
      let hmonitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
      let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
      };
      if !GetMonitorInfoW(hmonitor, &mut info).as_bool() {
        return None;
      }
      let rect = info.rcMonitor;
      let mut dpi_x = 96u32;
      let mut dpi_y = 96u32;
      let _ = GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
      Some((
        ScreenRect {
          x: rect.left,
          y: rect.top,
          width: (rect.right - rect.left).max(0) as u32,
          height: (rect.bottom - rect.top).max(0) as u32,
        },
        dpi_x as f64 / 96.0,
      ))
    }
  }

  fn window_covers_monitor(hwnd: HWND, monitor: ScreenRect) -> bool {
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
      return false;
    }
    // Borderless games sometimes land one or two pixels inside the monitor.
    const TOLERANCE: i32 = 4;
    let left = monitor.x as i32;
    let top = monitor.y as i32;
    let right = left + monitor.width as i32;
    let bottom = top + monitor.height as i32;
    rect.left <= left + TOLERANCE
      && rect.top <= top + TOLERANCE
      && rect.right >= right - TOLERANCE
      && rect.bottom >= bottom - TOLERANCE
  }

  fn executable_path(pid: u32) -> Option<String> {
    unsafe {
      let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
      let mut buffer = [0u16; 1024];
      let mut len = buffer.len() as u32;
      let result = QueryFullProcessImageNameW(
        process,
        PROCESS_NAME_WIN32,
        windows::core::PWSTR(buffer.as_mut_ptr()),
        &mut len,
      );
      let _ = CloseHandle(process);
      result.ok()?;
      Some(String::from_utf16_lossy(&buffer[..len as usize]))
    }
  }

  /// Probe the foreground window. `game_bar_paths` contains lowercase full
  /// executable paths registered with Xbox Game Bar.
  pub fn probe_foreground(game_bar_paths: &HashSet<String>) -> Option<ForegroundInfo> {
    unsafe {
      let hwnd = GetForegroundWindow();
      if hwnd.0.is_null() {
        return None;
      }
      if SHELL_CLASSES.contains(&window_class(hwnd).as_str()) {
        return None;
      }

      let mut pid = 0u32;
      GetWindowThreadProcessId(hwnd, Some(&mut pid));
      if pid == 0 {
        return None;
      }
      let exe_path = executable_path(pid)?;
      let (monitor, scale) = monitor_info(hwnd)?;
      let covers_monitor = window_covers_monitor(hwnd, monitor);
      let d3d_fullscreen =
        SHQueryUserNotificationState().map(|state| state == QUNS_RUNNING_D3D_FULL_SCREEN)
          .unwrap_or(false);
      let registered = game_bar_paths.contains(&exe_path.to_ascii_lowercase());

      Some(ForegroundInfo {
        pid,
        app: ForegroundApp::new(&exe_path, covers_monitor, d3d_fullscreen, registered),
        monitor,
        scale,
      })
    }
  }

  /// Read Xbox Game Bar's known-app registry. Values are only kept in memory
  /// for the detection cache; nothing is written or logged.
  pub fn game_bar_registered_paths() -> HashSet<String> {
    let mut paths = HashSet::new();
    unsafe {
      let mut children = HKEY::default();
      let key_path: Vec<u16> = "System\\GameConfigStore\\Children\0".encode_utf16().collect();
      if RegOpenKeyExW(
        HKEY_CURRENT_USER,
        PCWSTR(key_path.as_ptr()),
        Some(0),
        KEY_READ,
        &mut children,
      ) != ERROR_SUCCESS
      {
        return paths;
      }

      let mut index = 0u32;
      loop {
        let mut name = [0u16; 256];
        let mut name_len = name.len() as u32;
        let status = RegEnumKeyExW(
          children,
          index,
          Some(windows::core::PWSTR(name.as_mut_ptr())),
          &mut name_len,
          None,
          None,
          None,
          None,
        );
        if status == ERROR_NO_MORE_ITEMS {
          break;
        }
        if status != ERROR_SUCCESS {
          break;
        }
        index += 1;

        let name = String::from_utf16_lossy(&name[..name_len as usize]);
        let entry = format!("System\\GameConfigStore\\Children\\{name}");
        let entry: Vec<u16> = entry.encode_utf16().chain(std::iter::once(0)).collect();
        let value: Vec<u16> = "MatchedExeFullPath\0".encode_utf16().collect();

        let mut size = 0u32;
        if RegGetValueW(
          HKEY_CURRENT_USER,
          PCWSTR(entry.as_ptr()),
          PCWSTR(value.as_ptr()),
          RRF_RT_REG_SZ,
          None,
          None,
          Some(&mut size),
        ) != ERROR_SUCCESS
          || size == 0
        {
          continue;
        }

        let mut buffer = vec![0u16; (size as usize).div_ceil(2).max(1)];
        if RegGetValueW(
          HKEY_CURRENT_USER,
          PCWSTR(entry.as_ptr()),
          PCWSTR(value.as_ptr()),
          RRF_RT_REG_SZ,
          None,
          Some(buffer.as_mut_ptr() as *mut _),
          Some(&mut size),
        ) != ERROR_SUCCESS
        {
          continue;
        }
        let len = buffer
          .iter()
          .position(|value| *value == 0)
          .unwrap_or(buffer.len());
        if len > 0 {
          paths.insert(String::from_utf16_lossy(&buffer[..len]).to_ascii_lowercase());
        }
      }

      let _ = RegCloseKey(children);
    }
    paths
  }
}
