use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::Manager;

pub mod calendar;
mod hotkeys;
mod music;
mod power;
mod privacy_indicator;
mod timer;
mod notes;
pub mod performance;
mod triggers;
mod weather;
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
      power_snapshot,
      // Phase 6A + later local Calendar integration.
      calendar::state::calendar_get_state,
      calendar::state::calendar_add_event,
      calendar::state::calendar_update_event,
      calendar::state::calendar_delete_event,
      calendar::state::calendar_set_account_visible,
      calendar::state::calendar_set_calendar_visible,
      calendar::state::calendar_refresh,
      calendar::state::calendar_open_url,
      calendar::state::calendar_changes,
      calendar::state::calendar_import_local_ics,
      calendar::state::calendar_remove_local_import,
      performance::performance_snapshot,
      performance::performance_ready,
      weather_search,
      weather_snapshot,
      weather_open_attribution,
    ])
    .plugin(tauri_plugin_notification::init())
    .plugin(tauri_plugin_dialog::init())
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
          None,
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

      // Phase 6A: finish any interrupted calendar transaction and load the
      // calendar state before any settings consumer can read stale bytes.
      let calendar_config_dir = app.path().app_config_dir().expect("Failed to get config dir");
      let mut calendar_state =
        match calendar::state::CalendarState::new(calendar_config_dir.clone()) {
          Ok(state) => state,
          Err(error) => {
            log::error!("calendar startup failed: {error}");
            return Err(std::io::Error::other(error).into());
          }
        };

      let event_app = app.handle().clone();
      let event_emitter: calendar::state::CalendarEventEmitter =
        std::sync::Arc::new(move |name: &str, payload: serde_json::Value| {
          let _ = tauri::Emitter::emit(&event_app, name, payload);
        });
      calendar_state.set_event_emitter(event_emitter);

      let settings_app = app.handle().clone();
      calendar_state.set_accounts_saver(std::sync::Arc::new(
        move |accounts: &[calendar::model::CalendarAccountMeta]| {
          settings::set_calendar_accounts(&settings_app, accounts)
        },
      ));

      // Exact-byte writer: the transaction already holds the settings lock, so
      // this closure must not deserialize/re-serialize or re-take the lock.
      let settings_writer_dir = calendar_config_dir.clone();
      calendar_state.set_settings_bytes_saver(std::sync::Arc::new(
        move |bytes: &[u8]| settings::write_bytes_at(&settings_writer_dir, bytes),
      ));

      let calendar_state = std::sync::Arc::new(std::sync::Mutex::new(calendar_state));
      app.manage(calendar_state.clone());
      calendar::state::start_reminder_thread(calendar_state);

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

pub mod settings {
  use crate::calendar::model::{ensure_local_account, CalendarAccountMeta};
  use serde::{Deserialize, Serialize};
  use std::fs;
  use std::path::{Path, PathBuf};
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

  /// Home card shown when Float starts. Unknown saved values are treated as
  /// Calendar instead of rejecting the whole settings file.
  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
  #[serde(rename_all = "camelCase")]
  pub enum HomeMiniBox {
    #[default]
    Calendar,
    Events,
    Weather,
    Battery,
  }

  fn default_performance_fps() -> bool {
  true
}

fn default_home_mini_box() -> HomeMiniBox {
    HomeMiniBox::Calendar
  }

  fn deserialize_home_mini_box<'de, D>(deserializer: D) -> Result<HomeMiniBox, D::Error>
  where
    D: serde::Deserializer<'de>,
  {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value.as_str() {
      Some("events") => HomeMiniBox::Events,
      Some("weather") => HomeMiniBox::Weather,
      Some("battery") => HomeMiniBox::Battery,
      _ => HomeMiniBox::Calendar,
    })
  }

  /// A hand-edited or older value must not disable Weather or kill the file.
  fn deserialize_weather_enabled<'de, D>(deserializer: D) -> Result<bool, D::Error>
  where
    D: serde::Deserializer<'de>,
  {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value.as_bool().unwrap_or(false))
  }

  /// Invalid coordinates are dropped instead of being sent to a provider.
  fn deserialize_weather_location<'de, D>(
    deserializer: D,
  ) -> Result<Option<crate::weather::WeatherLocation>, D::Error>
  where
    D: serde::Deserializer<'de>,
  {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(
      serde_json::from_value::<crate::weather::WeatherLocation>(value)
        .ok()
        .filter(crate::weather::WeatherLocation::is_usable),
    )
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
    /// Browser-owned SMTC sessions in the compact bar (off by default).
    #[serde(default)]
    pub compact_browser_media: bool,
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
    #[serde(default = "default_performance_fps")]
    pub performance_fps: bool,
    /// Overlay corner; unknown values fall back to top-right.
    #[serde(default)]
    pub performance_position: crate::performance::OverlayPosition,
    /// Default Home mini-box on startup (Calendar for existing installs).
    #[serde(
      default = "default_home_mini_box",
      deserialize_with = "deserialize_home_mini_box"
    )]
    pub home_mini_box: HomeMiniBox,
    /// Opt-in Open-Meteo weather; off for every existing install.
    #[serde(
      default,
      deserialize_with = "deserialize_weather_enabled"
    )]
    pub weather_enabled: bool,
    /// Explicitly selected city; never inferred from the machine.
    #[serde(
      default,
      deserialize_with = "deserialize_weather_location"
    )]
    pub weather_location: Option<crate::weather::WeatherLocation>,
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
        compact_browser_media: false,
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
        performance_fps: true,
        performance_position: crate::performance::OverlayPosition::TopRight,
        home_mini_box: HomeMiniBox::Calendar,
        weather_enabled: false,
        weather_location: None,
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

  /// Weather is gated in the backend too, not just by the card being visible.
  pub fn weather_enabled() -> bool {
    read_live(|notch| notch.weather_enabled)
  }

  pub fn weather_location() -> Option<crate::weather::WeatherLocation> {
    read_live(|notch| notch.weather_location.clone())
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
      "compactBrowserMedia": false,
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
      "performancePosition": "topRight",
      "homeMiniBox": "calendar",
      "weatherEnabled": false,
      "weatherLocation": null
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

  /// Serialises every settings read-modify-write, including calendar account
  /// metadata, so a frontend save cannot clobber a concurrent calendar save.
  static SAVE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

  fn config_dir(handle: &tauri::AppHandle) -> Result<PathBuf, String> {
    handle.path().app_config_dir().map_err(|e| e.to_string())
  }

  fn settings_path(dir: &Path) -> PathBuf {
    dir.join("settings.json")
  }

  fn load_settings(handle: &tauri::AppHandle) -> Result<AppSettings, String> {
    let dir = config_dir(handle)?;
    let content = fs::read_to_string(settings_path(&dir)).map_err(|e| e.to_string())?;
    serde_json::from_str(&content).map_err(|e| e.to_string())
  }

  /// Disk value used by read-modify-write; missing/corrupt uses defaults.
  fn load_from_dir(dir: &Path) -> AppSettings {
    match fs::read_to_string(settings_path(dir)) {
      Ok(content) => match serde_json::from_str(&content) {
        Ok(settings) => settings,
        Err(err) => {
          log::warn!("settings: using defaults ({err})");
          AppSettings::default()
        }
      },
      Err(err) => {
        log::warn!("settings: using defaults ({err})");
        AppSettings::default()
      }
    }
  }

  fn write_to_dir(dir: &Path, settings: &AppSettings) -> Result<(), String> {
    let path = settings_path(dir);
    let temp_path = dir.join("settings.json.tmp");
    let content = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(&temp_path, content).map_err(|e| e.to_string())?;
    fs::rename(&temp_path, &path).map_err(|e| e.to_string())?;
    Ok(())
  }

  fn save_lock() -> std::sync::MutexGuard<'static, ()> {
    SAVE_LOCK
      .lock()
      .unwrap_or_else(|poisoned| poisoned.into_inner())
  }

  /// Held by the calendar transaction path across the full settings
  /// read-modify-write so a frontend save cannot interleave with a commit.
  pub(crate) fn lock_settings() -> std::sync::MutexGuard<'static, ()> {
    save_lock()
  }

  /// Finishes any interrupted calendar transaction before a settings write.
  /// A surviving `Committed` journal is rolled forward first, so it can never
  /// overwrite settings written afterwards.
  pub(crate) fn recover_for_write(dir: &Path) -> Result<(), String> {
    crate::calendar::transaction::recover(dir)
      .map(|_| ())
      .map_err(|error| error.to_string())
  }

  /// Reads the current on-disk settings exactly as the transaction will see
  /// them. Callers must already hold [`lock_settings`].
  pub fn load_settings_at(dir: &Path) -> Result<AppSettings, String> {
    let content = fs::read_to_string(settings_path(dir)).map_err(|e| e.to_string())?;
    serde_json::from_str(&content).map_err(|e| e.to_string())
  }

  /// Serializes settings without writing. The transaction stores these exact
  /// bytes and the writer must not re-serialize them.
  pub fn serialize_settings(settings: &AppSettings) -> Result<Vec<u8>, String> {
    serde_json::to_vec(settings).map_err(|e| e.to_string())
  }

  /// Exact-byte atomic settings replacement used by the transaction writer.
  /// It deliberately does not take the save lock: the caller already holds it.
  pub fn write_bytes_at(dir: &Path, bytes: &[u8]) -> Result<(), String> {
    crate::calendar::store::CalendarStore::write_bytes(&settings_path(dir), bytes)
      .map_err(|_| "Settings write failed.".to_string())
  }

  /// Atomic read-modify-write. The lock is held for the whole operation, not
  /// only the final file write.
  pub fn update_at<F>(dir: &Path, f: F) -> Result<AppSettings, String>
  where
    F: FnOnce(&mut AppSettings),
  {
    let _guard = save_lock();
    // A stale `Committed` journal must never overwrite this newer write, so
    // finish recovery before reading the current file.
    recover_for_write(dir)?;
    let mut settings = load_from_dir(dir);
    f(&mut settings);
    write_to_dir(dir, &settings)?;
    Ok(settings)
  }

  pub fn update<F>(handle: &tauri::AppHandle, f: F) -> Result<AppSettings, String>
  where
    F: FnOnce(&mut AppSettings),
  {
    update_at(&config_dir(handle)?, f)
  }

  pub fn set_calendar_accounts_at(
    dir: &Path,
    accounts: &[CalendarAccountMeta],
  ) -> Result<(), String> {
    update_at(dir, |settings| settings.calendar_accounts = accounts.to_vec()).map(|_| ())
  }

  pub fn set_calendar_accounts(
    handle: &tauri::AppHandle,
    accounts: &[CalendarAccountMeta],
  ) -> Result<(), String> {
    set_calendar_accounts_at(&config_dir(handle)?, accounts)
  }

  /// Saves a frontend settings payload while keeping backend-authoritative
  /// calendar metadata from disk.
  pub fn save_from_frontend_at(
    dir: &Path,
    incoming: AppSettings,
  ) -> Result<AppSettings, String> {
    update_at(dir, move |disk| {
      let accounts = std::mem::take(&mut disk.calendar_accounts);
      *disk = incoming;
      disk.calendar_accounts = accounts;
      disk.settings_version = SETTINGS_VERSION;
    })
  }

  pub fn save_from_frontend(
    handle: &tauri::AppHandle,
    incoming: AppSettings,
  ) -> Result<AppSettings, String> {
    save_from_frontend_at(&config_dir(handle)?, incoming)
  }

  /// Replaces the file under the same lock. Startup migration uses this.
  fn save_settings(handle: &tauri::AppHandle, settings: &AppSettings) -> Result<(), String> {
    let dir = config_dir(handle)?;
    let _guard = save_lock();
    recover_for_write(&dir)?;
    write_to_dir(&dir, settings)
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

  /// Loads once at startup: migrate if needed, seed the built-in local
  /// calendar account, seed the live state, log the four toggles.
  /// Missing/corrupt files end up at the defaults.
  pub fn init(handle: &tauri::AppHandle) {
    let mut settings = load_or_default(handle);
    let migrated = apply_version_migration(&mut settings);
    let seeded = ensure_local_account(&mut settings.calendar_accounts);
    if migrated || seeded {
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
      assert!(!notch.compact_browser_media);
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
      assert!(!notch.compact_browser_media);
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
    fn browser_media_setting_round_trips_with_camel_case() {
      let mut notch = NotchSettings::default();
      notch.compact_browser_media = true;
      let json = serde_json::to_string(&notch).unwrap();
      assert!(json.contains(r#""compactBrowserMedia":true"#));
      let restored: NotchSettings = serde_json::from_str(&json).unwrap();
      assert!(restored.compact_browser_media);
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
      assert!(!notch.compact_browser_media);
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
    fn home_mini_box_defaults_to_calendar_for_existing_settings() {
      let notch: NotchSettings = serde_json::from_str("{}").unwrap();
      assert_eq!(notch.home_mini_box, HomeMiniBox::Calendar);
      assert_eq!(NotchSettings::default().home_mini_box, HomeMiniBox::Calendar);
    }

    #[test]
    fn unknown_home_mini_box_values_fall_back_to_calendar() {
      let unknown: NotchSettings =
        serde_json::from_str(r#"{ "homeMiniBox": "moon" }"#).unwrap();
      assert_eq!(unknown.home_mini_box, HomeMiniBox::Calendar);

      let wrong_type: NotchSettings =
        serde_json::from_str(r#"{ "homeMiniBox": 42 }"#).unwrap();
      assert_eq!(wrong_type.home_mini_box, HomeMiniBox::Calendar);

      // The rest of the file must still load instead of being discarded.
      let preserved: NotchSettings = serde_json::from_str(
        r#"{ "homeMiniBox": "moon", "shortcut": "Ctrl + Alt + Space" }"#,
      )
      .unwrap();
      assert_eq!(preserved.shortcut, "Ctrl + Alt + Space");
    }

    #[test]
    fn home_mini_box_round_trips_every_choice() {
      for (choice, wire) in [
        (HomeMiniBox::Calendar, "calendar"),
        (HomeMiniBox::Events, "events"),
        (HomeMiniBox::Weather, "weather"),
        (HomeMiniBox::Battery, "battery"),
      ] {
        let mut notch = NotchSettings::default();
        notch.home_mini_box = choice;
        let json = serde_json::to_string(&notch).unwrap();
        assert!(json.contains(&format!(r#""homeMiniBox":"{wire}""#)));
        let back: NotchSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.home_mini_box, choice);
      }
    }

    #[test]
    fn home_mini_box_survives_a_disk_save_and_load() {
      let dir = temp_dir("mini-box");
      let mut incoming = AppSettings::default();
      incoming.notch.home_mini_box = HomeMiniBox::Battery;
      save_from_frontend_at(&dir, incoming).unwrap();

      let disk = load_from_dir(&dir);
      assert_eq!(disk.notch.home_mini_box, HomeMiniBox::Battery);
      let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn weather_is_off_by_default_for_existing_installs() {
      let notch: NotchSettings = serde_json::from_str("{ \"homeMiniBox\": \"calendar\" }").unwrap();
      assert!(!notch.weather_enabled);
      assert!(notch.weather_location.is_none());

      let defaults = NotchSettings::default();
      assert!(!defaults.weather_enabled);
      assert!(defaults.weather_location.is_none());

      let weather: NotchSettings =
        serde_json::from_str(r#"{ "homeMiniBox": "weather" }"#).unwrap();
      assert_eq!(weather.home_mini_box, HomeMiniBox::Weather);
    }

    #[test]
    fn invalid_weather_settings_fall_back_without_losing_other_fields() {
      let bad_location: NotchSettings = serde_json::from_str(
        r#"{
          "weatherEnabled": "yes",
          "weatherLocation": { "name": "", "latitude": 999, "longitude": 0, "timezone": "" },
          "shortcut": "Ctrl + Alt + Space"
        }"#,
      )
      .unwrap();
      assert!(!bad_location.weather_enabled);
      assert!(bad_location.weather_location.is_none());
      assert_eq!(bad_location.shortcut, "Ctrl + Alt + Space");

      let wrong_type: NotchSettings =
        serde_json::from_str(r#"{ "weatherLocation": 42 }"#).unwrap();
      assert!(wrong_type.weather_location.is_none());
    }

    #[test]
    fn weather_settings_survive_a_disk_save_and_load() {
      let dir = temp_dir("weather-settings");
      let mut incoming = AppSettings::default();
      incoming.notch.weather_enabled = true;
      incoming.notch.weather_location = Some(crate::weather::WeatherLocation {
        name: "Berlin".to_string(),
        latitude: 52.52437,
        longitude: 13.41053,
        timezone: "Europe/Berlin".to_string(),
        country: Some("Germany".to_string()),
        admin1: Some("Land Berlin".to_string()),
      });
      save_from_frontend_at(&dir, incoming).unwrap();

      let disk = load_from_dir(&dir);
      assert!(disk.notch.weather_enabled);
      let place = disk.notch.weather_location.unwrap();
      assert_eq!(place.name, "Berlin");
      assert_eq!(place.latitude, 52.52437);
      assert_eq!(place.timezone, "Europe/Berlin");
      let _ = std::fs::remove_dir_all(&dir);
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
      assert!(!notch.compact_browser_media);
      assert_eq!(notch.shortcut, "Alt Alt");
      assert!(notch.hotkeys_enabled);
      assert_eq!(notch.hotkey_notes, "Alt+N");
      assert_eq!(notch.hotkey_next, "Alt+C");
      assert_eq!(notch.hotkey_prev, "Alt+Z");
      assert_eq!(settings.timer_duration_ms, 25 * 60_000);
      assert!(settings.timer_last_custom_ms.is_none());
      assert!(settings.timer_sound);
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
      let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
      let dir = std::env::temp_dir().join(format!(
        "float-settings-{tag}-{}-{nanos}",
        std::process::id()
      ));
      let _ = std::fs::remove_dir_all(&dir);
      std::fs::create_dir_all(&dir).unwrap();
      dir
    }

    #[test]
    fn calendar_visibility_survives_stale_frontend_settings_save() {
      let dir = temp_dir("visibility");
      let mut account = CalendarAccountMeta::local_default();
      account.visible = false;
      account.calendar_visibility.insert("local".to_string(), false);
      set_calendar_accounts_at(&dir, &[account]).unwrap();

      // A stale webview snapshot has no accounts and must not overwrite them.
      save_from_frontend_at(&dir, AppSettings::default()).unwrap();

      let disk = load_from_dir(&dir);
      assert_eq!(disk.calendar_accounts.len(), 1);
      assert!(!disk.calendar_accounts[0].visible);
      assert_eq!(
        disk.calendar_accounts[0].calendar_visibility.get("local"),
        Some(&false)
      );
      let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn imported_calendar_metadata_survives_stale_frontend_settings_save() {
      let dir = temp_dir("imported");
      let mut account = CalendarAccountMeta::local_default();
      account
        .calendar_names
        .insert("ics-import-1".to_string(), "Team feed".to_string());
      account
        .calendar_visibility
        .insert("ics-import-1".to_string(), true);
      set_calendar_accounts_at(&dir, &[account]).unwrap();

      let mut stale = AppSettings::default();
      stale.notch.shortcut = "Ctrl + Alt + Space".to_string();
      stale.calendar_accounts = vec![CalendarAccountMeta::local_default()];
      save_from_frontend_at(&dir, stale).unwrap();

      let disk = load_from_dir(&dir);
      assert_eq!(disk.notch.shortcut, "Ctrl + Alt + Space");
      assert_eq!(disk.calendar_accounts.len(), 1);
      assert_eq!(
        disk.calendar_accounts[0]
          .calendar_names
          .get("ics-import-1")
          .map(String::as_str),
        Some("Team feed")
      );
      assert_eq!(
        disk.calendar_accounts[0].calendar_visibility.get("ics-import-1"),
        Some(&true)
      );
      let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_settings_and_calendar_updates_are_not_lost() {
      let dir = temp_dir("race");
      let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));

      let settings_dir = dir.clone();
      let settings_barrier = barrier.clone();
      let settings_thread = std::thread::spawn(move || {
        settings_barrier.wait();
        for i in 0..200 {
          let mut incoming = AppSettings::default();
          incoming.notch.shortcut = format!("s-{i}");
          save_from_frontend_at(&settings_dir, incoming).unwrap();
          std::thread::yield_now();
        }
      });

      let calendar_dir = dir.clone();
      let calendar_barrier = barrier.clone();
      let calendar_thread = std::thread::spawn(move || {
        calendar_barrier.wait();
        for i in 0..200 {
          let mut account = CalendarAccountMeta::local_default();
          account
            .calendar_names
            .insert("local".to_string(), format!("cal-{i}"));
          set_calendar_accounts_at(&calendar_dir, &[account]).unwrap();
          std::thread::yield_now();
        }
      });

      settings_thread.join().unwrap();
      calendar_thread.join().unwrap();

      let disk = load_from_dir(&dir);
      assert_eq!(disk.notch.shortcut, "s-199");
      assert_eq!(disk.calendar_accounts.len(), 1);
      assert_eq!(
        disk.calendar_accounts[0]
          .calendar_names
          .get("local")
          .map(String::as_str),
        Some("cal-199")
      );
      let _ = std::fs::remove_dir_all(&dir);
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

/// One-shot AC/battery read for the Home battery card. Transition events stay
/// on `power-state`; this never polls and never emits an activity.
#[tauri::command]
fn power_snapshot() -> Option<power::PowerPayload> {
  power::snapshot()
}

fn now_ms() -> i64 {
  std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|duration| duration.as_millis() as i64)
    .unwrap_or(0)
}

/// Explicit city search. Gated by the live Weather toggle so a disabled
/// install can never send the typed city to Open-Meteo.
#[tauri::command]
async fn weather_search(query: String) -> Result<Vec<weather::WeatherLocation>, String> {
  let enabled = settings::weather_enabled();
  tauri::async_runtime::spawn_blocking(move || {
    weather::search(&weather::NetHttpGet, enabled, &query)
  })
  .await
  .map_err(|_| weather::WeatherError::Unavailable.message().to_string())?
  .map_err(|error| error.message().to_string())
}

/// Current conditions for the explicitly selected city. `force` is the manual
/// refresh action; otherwise a snapshot younger than an hour is reused.
#[tauri::command]
async fn weather_snapshot(force: bool) -> Result<weather::WeatherSnapshot, String> {
  let enabled = settings::weather_enabled();
  let location = settings::weather_location();
  tauri::async_runtime::spawn_blocking(move || {
    weather::snapshot(&weather::NetHttpGet, enabled, location, force, now_ms())
  })
  .await
  .map_err(|_| weather::WeatherError::Unavailable.message().to_string())?
  .map_err(|error| error.message().to_string())
}

/// Opens the fixed Open-Meteo attribution page; accepts no URL from the webview.
#[tauri::command]
fn weather_open_attribution() -> Result<(), String> {
  crate::calendar::state::CalendarState::open_url(weather::PROVIDER_URL)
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
  // Calendar metadata is backend-owned: re-read it from disk while saving.
  let saved = settings::save_from_frontend(&handle, settings)?;
  settings::set_live(&saved.notch);
  hotkeys::reload(&handle, &saved.notch);
  timer::apply_sound_setting(&handle, saved.timer_sound);
  settings::log_values(&saved.notch);
  Ok(())
}

