use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::Manager;

mod hotkeys;
mod music;
mod power;
mod privacy_indicator;
mod timer;
mod notes;
pub mod performance;
mod triggers;
mod window_mode;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
  let result = tauri::Builder::default()
    .invoke_handler(tauri::generate_handler![
      settings_get,
      settings_set,
      music::media_snapshot,
      music::media_toggle,
      music::media_next,
      music::media_prev,
      music::media_seek,
      window_mode::set_ui_mode,
      window_mode::ui_ready,
      timer::timer_get,
      timer::timer_set,
      timer::timer_start,
      timer::timer_pause,
      timer::timer_resume,
      timer::timer_reset,
      timer::timer_adjust,
      timer::timer_restart,
      notes::notes_list,
      notes::notes_get,
      notes::notes_save,
      notes::notes_create,
      notes::notes_delete,
      notes::notes_open_folder,
      notes::notes_folder_path,
      notes::notes_reveal,
      hotkeys_status,
      fullscreen_active,
      performance::performance_snapshot,
      performance::performance_ready
    ])
    .plugin(tauri_plugin_notification::init())
    .setup(|app| {
      #[cfg(target_os = "windows")]
      {
        use windows::Win32::System::Threading::CreateMutexW;
        use windows::core::PCWSTR;

        let mutex_name: Vec<u16> = "com.float.app.windows\0".encode_utf16().collect();
        let _mutex = unsafe { CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())) };

        let last_error = unsafe { windows::Win32::Foundation::GetLastError() };
        if last_error.0 == 183 {
          eprintln!("Float is already running");
          std::process::exit(0);
        }
      }

      // Privacy rule (docs/PRIVACY.md): debug/info logging is off unless
      // FLOAT_DEBUG=1. Error-level lines (view crashes) are always recorded so
      // a crash can be diagnosed. Everything stays on this PC in float.log
      // under %APPDATA%\Float\logs (app > appDirectoriesOverride.log), capped
      // at 1 MB with one-file rotation. No stdout target, no upload, and no
      // note text or file content in any line.
      let debug_logging = music::debug_enabled();
      app.handle().plugin(
        tauri_plugin_log::Builder::default()
          .level(if debug_logging {
            log::LevelFilter::Info
          } else {
            log::LevelFilter::Error
          })
          .clear_targets()
          .target(tauri_plugin_log::Target::new(
            tauri_plugin_log::TargetKind::LogDir {
              file_name: Some("float".into()),
            },
          ))
          .max_file_size(1_000_000)
          .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepOne)
          .build(),
      )?;

      let window = app.get_webview_window("main").unwrap();

      // Rust owns open/pinned/rect for the close triggers.
      app.manage(window_mode::AppState::default());

      // Startup mode is idle: hidden and click-through. The webview is not
      // allowed to open anything until it calls `ui_ready` (see ui_ready).
      {
        let state = app.state::<window_mode::AppState>();
        if let Err(err) = window_mode::apply(
          &window,
          state.inner(),
          window_mode::UiMode::Idle,
          window_mode::UiPhase::Stable,
          0.0,
          0.0,
          0.0,
          false,
          false,
        ) {
          log::warn!("failed to apply startup idle mode: {err}");
          let _ = window.set_ignore_cursor_events(true);
          let _ = window.hide();
        }
        if music::debug_enabled() {
          log::info!(
            "[window] startup: mode=idle phase=stable logical_open=false ui_ready=false window_visible={} ignore_cursor=true",
            window.is_visible().unwrap_or(false)
          );
        }
      }

      let handle = app.handle();
      let open_item = MenuItem::with_id(handle, "open-float", "Open Float", true, None::<&str>)?;
      let settings_item = MenuItem::with_id(handle, "settings", "Settings", true, None::<&str>)?;
      let quit_item = MenuItem::with_id(handle, "quit", "Quit", true, None::<&str>)?;
      let menu = Menu::with_items(handle, &[&open_item, &settings_item, &quit_item])?;

      let mut tray = TrayIconBuilder::with_id("main")
        // Updated to "Float" by the ui_ready handshake (window_mode::ui_ready).
        .tooltip("Float (starting...)")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
          "open-float" => {
            window_mode::emit_open_request(
              app,
              serde_json::json!({ "source": "tray", "pinned": true }),
            );
          }
          "settings" => {
            window_mode::emit_open_request(
              app,
              serde_json::json!({ "tab": "settings", "source": "tray", "pinned": true }),
            );
          }
          "quit" => app.exit(0),
          _ => {}
        });
      if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
      }
      tray.build(app)?;

      // Seed the live settings before any trigger thread starts.
      settings::ensure_settings_file(app.handle());
      settings::init(app.handle());

      // Phase 4A: Rust-authoritative timer. Only the configured duration and
      // the sound toggle persist; a running timer does not survive restart.
      let timer_settings = settings::load_or_default(app.handle());
      timer::start(
        app.handle().clone(),
        timer_settings.timer_duration_ms,
        timer_settings.timer_sound,
        timer_settings.timer_last_custom_ms,
      );

      // SMTC snapshot: one MTA thread, cached for `media_snapshot`, emitted as
      // `media-state` only when the track/status changes.
      app.manage(std::sync::Arc::new(music::MediaState::default()));
      music::start(app.handle().clone());

      // AC/battery changes are emitted as `power-state`; startup is silent.
      power::start(app.handle().clone());

      // Mic/camera starts come only from HKCU usage timestamps; startup is a
      // silent baseline and no audio/video device is ever opened.
      privacy_indicator::start(app.handle().clone());

      // Performance Bar: detection runs at a low rate but the metric collectors
      // and the overlay webview only exist while the bar is visible.
      performance::start(app.handle().clone());

      // Rebindable global hotkeys are registered on the keyboard-hook message
      // thread below. They call the media/state code paths in Rust directly
      // (no simulated keys).

      #[cfg(target_os = "windows")]
      {
        let handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
          triggers::start(handle.clone());
          triggers::start_alt_hook(handle.clone());
          triggers::start_mouse_hook(handle);
        });
      }

      Ok(())
    })
    .build(tauri::generate_context!());

  match result {
    Ok(app) => {
      let resource_dir = app.path().resource_dir().ok();
      app.run(move |_, event| {
        if matches!(event, tauri::RunEvent::Exit) {
          performance::shutdown(resource_dir.clone());
        }
      });
    }
    Err(error) => {
      log::error!("Float failed to start: {error}");
      std::process::exit(1);
    }
  }
}

mod settings {
  use serde::{Deserialize, Serialize};
  use std::fs;
  use std::sync::{LazyLock, RwLock};
  use tauri::Manager;

  /// Bump when a release must reset the four live toggles once.
  pub const SETTINGS_VERSION: u32 = 2;

  fn default_true() -> bool {
    true
  }

  fn default_shortcut() -> String {
    "Alt Alt".to_string()
  }

  fn default_hotkey_notes() -> String {
    "Alt+N".to_string()
  }

  fn default_hotkey_next() -> String {
    "Alt+C".to_string()
  }

  fn default_hotkey_prev() -> String {
    "Alt+Z".to_string()
  }

  fn default_notes_new_after_minutes() -> u32 {
    720
  }

  /// Shared with the frontend: the same camelCase names, and every
  /// `#[serde(default)]` below keeps a partial settings.json usable. Old keys
  /// from earlier versions ("fullscreen", "launch") are simply ignored.
  #[derive(Debug, Clone, Serialize, Deserialize)]
  #[serde(rename_all = "camelCase")]
  pub struct NotchSettings {
    #[serde(default = "default_true")]
    pub top_edge: bool,
    #[serde(default = "default_true")]
    pub alt_alt: bool,
    #[serde(default = "default_true")]
    pub hide_in_fullscreen: bool,
    #[serde(default = "default_true")]
    pub launch_at_startup: bool,
    #[serde(default = "default_true")]
    pub upcoming_event: bool,
    #[serde(default)]
    pub no_calendars: bool,
    #[serde(default = "default_true")]
    pub compact_bar: bool,
    #[serde(default = "default_true")]
    pub compact_music: bool,
    #[serde(default = "default_true")]
    pub compact_timer: bool,
    #[serde(default = "default_true")]
    pub compact_recording: bool,
    #[serde(default = "default_true")]
    pub compact_charging: bool,
    #[serde(default = "default_true")]
    pub compact_privacy: bool,
    #[serde(default = "default_shortcut")]
    pub shortcut: String,
    #[serde(default = "default_true")]
    pub hotkeys_enabled: bool,
    #[serde(default = "default_hotkey_notes")]
    pub hotkey_notes: String,
    #[serde(default = "default_hotkey_next")]
    pub hotkey_next: String,
    #[serde(default = "default_hotkey_prev")]
    pub hotkey_prev: String,
    /// Minutes before Notes opens a fresh draft; 0 = never.
    #[serde(default = "default_notes_new_after_minutes")]
    pub notes_new_after_minutes: u32,
    /// Last note shown, used to reopen it after a restart.
    #[serde(default)]
    pub notes_last_id: Option<String>,
    /// Last edit timestamp for `notes_last_id`.
    #[serde(default)]
    pub notes_last_edited_ms: u64,
    /// Performance Bar master switch (off by default).
    #[serde(default)]
    pub performance_bar: bool,
    /// Foreground game detection (conservative, local only).
    #[serde(default)]
    pub performance_game_detection: bool,
    /// Foreground creative-application detection (local allowlist).
    #[serde(default)]
    pub performance_creative_detection: bool,
    /// Optional FPS for supported foreground games (PresentMon; no elevation).
    #[serde(default)]
    pub performance_fps: bool,
    /// Overlay corner; unknown values fall back to top-right.
    #[serde(default)]
    pub performance_position: crate::performance::OverlayPosition,
  }

  /// Must agree with the serde defaults above: `#[derive(Default)]` would turn
  /// every bool into false.
  impl Default for NotchSettings {
    fn default() -> Self {
      Self {
        top_edge: true,
        alt_alt: true,
        hide_in_fullscreen: true,
        launch_at_startup: true,
        upcoming_event: true,
        no_calendars: false,
        compact_bar: true,
        compact_music: true,
        compact_timer: true,
        compact_recording: true,
        compact_charging: true,
        compact_privacy: true,
        shortcut: default_shortcut(),
        hotkeys_enabled: true,
        hotkey_notes: default_hotkey_notes(),
        hotkey_next: default_hotkey_next(),
        hotkey_prev: default_hotkey_prev(),
        notes_new_after_minutes: default_notes_new_after_minutes(),
        notes_last_id: None,
        notes_last_edited_ms: 0,
        performance_bar: false,
        performance_game_detection: false,
        performance_creative_detection: false,
        performance_fps: false,
        performance_position: crate::performance::OverlayPosition::TopRight,
      }
    }
  }

  fn default_timer_duration_ms() -> u64 {
    25 * 60_000
  }

  #[derive(Debug, Serialize, Deserialize)]
  #[serde(rename_all = "camelCase")]
  pub struct AppSettings {
    /// 0 when the field is missing from an older file, which triggers the
    /// one-time migration in `apply_version_migration`.
    #[serde(default)]
    pub settings_version: u32,
    #[serde(default)]
    pub notch: NotchSettings,
    #[serde(default)]
    pub notes_folder: Option<String>,
    #[serde(default)]
    pub calendar_accounts: Vec<CalendarAccountMeta>,
    #[serde(default)]
    pub timer_custom_times: Vec<u32>,
    #[serde(default = "default_timer_duration_ms")]
    pub timer_duration_ms: u64,
    #[serde(default)]
    pub timer_last_custom_ms: Option<u64>,
    #[serde(default = "default_true")]
    pub timer_sound: bool,
  }

  /// Must agree with the serde defaults above (a corrupt/missing file lands
  /// here too, so `Default` cannot derive booleans as false).
  impl Default for AppSettings {
    fn default() -> Self {
      Self {
        settings_version: 0,
        notch: NotchSettings::default(),
        notes_folder: None,
        calendar_accounts: Vec::new(),
        timer_custom_times: Vec::new(),
        timer_duration_ms: default_timer_duration_ms(),
        timer_last_custom_ms: None,
        timer_sound: true,
      }
    }
  }

  /// Live settings read by the trigger threads every cycle. `settings_set`
  /// replaces the contents immediately, so toggles apply without a restart.
  static LIVE: LazyLock<RwLock<NotchSettings>> =
    LazyLock::new(|| RwLock::new(NotchSettings::default()));

  fn read_live<R>(f: impl FnOnce(&NotchSettings) -> R) -> R {
    match LIVE.read() {
      Ok(guard) => f(&guard),
      Err(poisoned) => f(&poisoned.into_inner()),
    }
  }

  /// True when the top-edge hover zone is enabled.
  pub fn top_edge() -> bool {
    read_live(|notch| notch.top_edge)
  }

  /// True when double-Alt is enabled.
  pub fn alt_alt() -> bool {
    read_live(|notch| notch.alt_alt)
  }

  /// True when hover is suppressed by fullscreen apps.
  pub fn hide_in_fullscreen() -> bool {
    read_live(|notch| notch.hide_in_fullscreen)
  }

  /// True when the three global hotkeys are enabled.
  pub fn hotkeys_enabled() -> bool {
    read_live(|notch| notch.hotkeys_enabled)
  }

  /// Live Performance Bar settings, read by the detection thread each tick.
  pub fn performance_settings() -> crate::performance::PerformanceSettings {
    read_live(crate::performance::PerformanceSettings::from_notch)
  }

  pub fn set_live(notch: &NotchSettings) {
    let mut guard = match LIVE.write() {
      Ok(guard) => guard,
      Err(poisoned) => poisoned.into_inner(),
    };
    *guard = notch.clone();
  }

  pub fn log_values(notch: &NotchSettings) {
    log::info!(
      "settings: topEdge={} altAlt={} hideInFullscreen={} launchAtStartup={} hotkeysEnabled={}",
      notch.top_edge,
      notch.alt_alt,
      notch.hide_in_fullscreen,
      notch.launch_at_startup,
      notch.hotkeys_enabled
    );
  }

  #[derive(Debug, Serialize, Deserialize, Clone)]
  #[serde(rename_all = "camelCase")]
  pub struct CalendarAccountMeta {
    pub id: String,
    pub provider: String,
    pub name: String,
    pub email: String,
    pub color: String,
    pub visible: bool,
    pub status: String,
  }

  const DEFAULT_SETTINGS: &str = r#"{
    "settingsVersion": 2,
    "notch": {
      "topEdge": true,
      "altAlt": true,
      "hideInFullscreen": true,
      "launchAtStartup": true,
      "upcomingEvent": true,
      "noCalendars": false,
      "compactBar": true,
      "compactMusic": true,
      "compactTimer": true,
      "compactRecording": true,
      "compactCharging": true,
      "compactPrivacy": true,
      "shortcut": "Alt Alt",
      "hotkeysEnabled": true,
      "hotkeyNotes": "Alt+N",
      "hotkeyNext": "Alt+C",
      "hotkeyPrev": "Alt+Z",
      "notesNewAfterMinutes": 720,
      "notesLastId": null,
      "notesLastEditedMs": 0,
      "performanceBar": false,
      "performanceGameDetection": false,
      "performanceCreativeDetection": false,
      "performanceFps": false,
      "performancePosition": "topRight"
    },
    "notesFolder": null,
    "calendarAccounts": [],
    "timerCustomTimes": [],
    "timerDurationMs": 1500000,
    "timerLastCustomMs": null,
    "timerSound": true
  }"#;

  pub fn ensure_settings_file(handle: &tauri::AppHandle) {
    let config_dir = handle.path().app_config_dir().expect("Failed to get config dir");
    fs::create_dir_all(&config_dir).expect("Failed to create config dir");

    let settings_path = config_dir.join("settings.json");
    if !settings_path.exists() {
      fs::write(&settings_path, DEFAULT_SETTINGS).expect("Failed to write default settings");
    }
  }

  #[allow(dead_code)]
  pub fn load_settings(handle: &tauri::AppHandle) -> Result<AppSettings, String> {
    let config_dir = handle.path().app_config_dir().map_err(|e| e.to_string())?;
    let settings_path = config_dir.join("settings.json");
    let content = fs::read_to_string(&settings_path).map_err(|e| e.to_string())?;
    serde_json::from_str(&content).map_err(|e| e.to_string())
  }

  #[allow(dead_code)]
  pub fn save_settings(handle: &tauri::AppHandle, settings: &AppSettings) -> Result<(), String> {
    // Two quick toggles can run `settings_set` concurrently; the shared temp
    // file would otherwise race.
    static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = SAVE_LOCK
      .lock()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    let config_dir = handle.path().app_config_dir().map_err(|e| e.to_string())?;
    let settings_path = config_dir.join("settings.json");
    let temp_path = config_dir.join("settings.json.tmp");
    let content = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(&temp_path, content).map_err(|e| e.to_string())?;
    fs::rename(&temp_path, &settings_path).map_err(|e| e.to_string())?;
    Ok(())
  }

  /// Reads the file, or falls back to defaults when it is missing/corrupt.
  pub fn load_or_default(handle: &tauri::AppHandle) -> AppSettings {
    match load_settings(handle) {
      Ok(settings) => settings,
      Err(err) => {
        log::warn!("settings: using defaults ({err})");
        AppSettings::default()
      }
    }
  }

  /// Missing (0) or older versions reset the four live toggles to true once.
  /// Returns true when the file needs to be written back. Pure so it can be
  /// unit-tested without touching disk.
  fn apply_version_migration(settings: &mut AppSettings) -> bool {
    if settings.settings_version >= SETTINGS_VERSION {
      return false;
    }
    settings.notch.top_edge = true;
    settings.notch.alt_alt = true;
    settings.notch.hide_in_fullscreen = true;
    settings.notch.launch_at_startup = true;
    settings.settings_version = SETTINGS_VERSION;
    true
  }

  /// Loads once at startup: migrate if needed, seed the live state, log the
  /// four toggles. Missing/corrupt files end up at the defaults.
  pub fn init(handle: &tauri::AppHandle) {
    let mut settings = load_or_default(handle);
    if apply_version_migration(&mut settings) {
      if let Err(err) = save_settings(handle, &settings) {
        log::warn!("settings: failed to save migrated file ({err})");
      }
    }
    set_live(&settings.notch);
    log_values(&settings.notch);
  }

  #[cfg(test)]
  mod tests {
    use super::*;

    #[test]
    fn partial_notch_settings_use_defaults() {
      let notch: NotchSettings = serde_json::from_str("{}").unwrap();
      assert!(notch.top_edge);
      assert!(notch.alt_alt);
      assert!(notch.hide_in_fullscreen);
      assert!(notch.launch_at_startup);
      assert!(notch.upcoming_event);
      assert!(!notch.no_calendars);
      assert!(notch.compact_bar);
      assert!(notch.compact_music);
      assert!(notch.compact_timer);
      assert!(notch.compact_recording);
      assert!(notch.compact_charging);
      assert!(notch.compact_privacy);
      assert_eq!(notch.shortcut, "Alt Alt");
      assert!(notch.hotkeys_enabled);
      assert_eq!(notch.hotkey_notes, "Alt+N");
      assert_eq!(notch.hotkey_next, "Alt+C");
      assert_eq!(notch.hotkey_prev, "Alt+Z");
      assert_eq!(notch.notes_new_after_minutes, 720);
      assert_eq!(notch.notes_last_id, None);
      assert_eq!(notch.notes_last_edited_ms, 0);
    }

    #[test]
    fn missing_toggles_default_to_true() {
      let notch: NotchSettings =
        serde_json::from_str(r#"{ "shortcut": "Ctrl + Shift + Space" }"#).unwrap();
      assert!(notch.top_edge);
      assert!(notch.alt_alt);
      assert!(notch.hide_in_fullscreen);
      assert!(notch.launch_at_startup);
      assert!(notch.compact_bar);
      assert!(notch.compact_music);
      assert!(notch.compact_timer);
      assert!(notch.compact_recording);
      assert!(notch.compact_charging);
      assert!(notch.compact_privacy);
      assert_eq!(notch.shortcut, "Ctrl + Shift + Space");
      assert!(notch.hotkeys_enabled);
      assert_eq!(notch.hotkey_notes, "Alt+N");
      assert_eq!(notch.hotkey_next, "Alt+C");
      assert_eq!(notch.hotkey_prev, "Alt+Z");
    }

    #[test]
    fn legacy_keys_are_ignored() {
      let notch: NotchSettings =
        serde_json::from_str(r#"{ "fullscreen": false, "launch": false }"#).unwrap();
      assert!(notch.hide_in_fullscreen);
      assert!(notch.launch_at_startup);
    }

    #[test]
    fn notch_settings_default_is_all_true() {
      let notch = NotchSettings::default();
      assert!(notch.top_edge);
      assert!(notch.alt_alt);
      assert!(notch.hide_in_fullscreen);
      assert!(notch.launch_at_startup);
      assert!(notch.upcoming_event);
      assert!(!notch.no_calendars);
      assert!(notch.compact_bar);
      assert!(notch.compact_music);
      assert!(notch.compact_timer);
      assert!(notch.compact_recording);
      assert!(notch.compact_charging);
      assert!(notch.compact_privacy);
      assert_eq!(notch.shortcut, "Alt Alt");
      assert!(notch.hotkeys_enabled);
      assert_eq!(notch.hotkey_notes, "Alt+N");
      assert_eq!(notch.hotkey_next, "Alt+C");
      assert_eq!(notch.hotkey_prev, "Alt+Z");
      assert_eq!(notch.notes_new_after_minutes, 720);
      assert_eq!(notch.notes_last_id, None);
      assert_eq!(notch.notes_last_edited_ms, 0);
    }

    #[test]
    fn missing_version_migrates_and_resets_the_four_toggles() {
      let mut settings: AppSettings = serde_json::from_str(
        r#"{ "notch": {
          "topEdge": false,
          "altAlt": false,
          "hideInFullscreen": false,
          "launchAtStartup": false,
          "noCalendars": true
        } }"#,
      )
      .unwrap();
      assert_eq!(settings.settings_version, 0);
      assert!(apply_version_migration(&mut settings));
      assert_eq!(settings.settings_version, SETTINGS_VERSION);
      assert!(settings.notch.top_edge);
      assert!(settings.notch.alt_alt);
      assert!(settings.notch.hide_in_fullscreen);
      assert!(settings.notch.launch_at_startup);
      // Unrelated values are untouched, and migration only runs once.
      assert!(settings.notch.no_calendars);
      assert!(!apply_version_migration(&mut settings));
    }

    #[test]
    fn current_version_keeps_saved_toggles() {
      let mut settings: AppSettings = serde_json::from_str(
        r#"{ "settingsVersion": 2, "notch": {
          "topEdge": false,
          "altAlt": false,
          "hideInFullscreen": false,
          "launchAtStartup": false
        } }"#,
      )
      .unwrap();
      assert!(!apply_version_migration(&mut settings));
      assert!(!settings.notch.top_edge);
      assert!(!settings.notch.alt_alt);
      assert!(!settings.notch.hide_in_fullscreen);
      assert!(!settings.notch.launch_at_startup);
    }

    #[test]
    fn empty_object_loads_all_defaults() {
      let settings: AppSettings = serde_json::from_str("{}").unwrap();
      assert_eq!(settings.settings_version, 0);
      assert!(settings.notch.top_edge);
      assert!(settings.notes_folder.is_none());
      assert!(settings.calendar_accounts.is_empty());
      assert!(settings.timer_custom_times.is_empty());
      assert_eq!(settings.timer_duration_ms, 25 * 60_000);
      assert!(settings.timer_last_custom_ms.is_none());
      assert!(settings.timer_sound);
    }

    #[test]
    fn defaults_json_matches_frontend_defaults() {
      let settings = serde_json::from_str::<AppSettings>(DEFAULT_SETTINGS).unwrap();
      assert_eq!(settings.settings_version, SETTINGS_VERSION);
      let notch = settings.notch;
      assert!(notch.top_edge);
      assert!(notch.alt_alt);
      assert!(notch.hide_in_fullscreen);
      assert!(notch.launch_at_startup);
      assert!(notch.upcoming_event);
      assert!(!notch.no_calendars);
      assert!(notch.compact_bar);
      assert!(notch.compact_music);
      assert!(notch.compact_timer);
      assert!(notch.compact_recording);
      assert!(notch.compact_charging);
      assert!(notch.compact_privacy);
      assert_eq!(notch.shortcut, "Alt Alt");
      assert!(notch.hotkeys_enabled);
      assert_eq!(notch.hotkey_notes, "Alt+N");
      assert_eq!(notch.hotkey_next, "Alt+C");
      assert_eq!(notch.hotkey_prev, "Alt+Z");
      assert_eq!(settings.timer_duration_ms, 25 * 60_000);
      assert!(settings.timer_last_custom_ms.is_none());
      assert!(settings.timer_sound);
    }
  }
}

use settings::AppSettings;

/// True while a fullscreen app is in front; the compact bar hides when the
/// `hideInFullscreen` setting is on.
#[tauri::command]
fn fullscreen_active() -> bool {
  triggers::foreground_fullscreen_active()
}

/// Last hotkey registration result, also emitted as `hotkeys-status`.
#[tauri::command]
fn hotkeys_status() -> hotkeys::HotkeyFailures {
  hotkeys::status()
}

#[tauri::command]
async fn settings_get(handle: tauri::AppHandle) -> Result<AppSettings, String> {
  let settings = settings::load_or_default(&handle);
  settings::set_live(&settings.notch);
  Ok(settings)
}

#[tauri::command]
async fn settings_set(
  handle: tauri::AppHandle,
  mut settings: AppSettings,
) -> Result<(), String> {
  // Never let a frontend payload downgrade the version and re-trigger the
  // one-time migration.
  settings.settings_version = settings::SETTINGS_VERSION;
  settings::save_settings(&handle, &settings)?;
  settings::set_live(&settings.notch);
  hotkeys::reload(&handle, &settings.notch);
  timer::apply_sound_setting(&handle, settings.timer_sound);
  settings::log_values(&settings.notch);
  Ok(())
}

