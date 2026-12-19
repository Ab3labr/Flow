//! Performance Bar overlay orchestration.
//!
//! Detects a supported foreground app, owns a dedicated click-through Tauri
//! window and publishes metric readings to it. All collection stops as soon as
//! the bar hides or the feature is switched off.

mod detection;
mod fps;
mod fps_service;
mod metrics;
mod overlay;

pub use fps::watchdog_main as fps_watchdog_main;
pub use overlay::OverlayPosition;

use crate::settings;
use detection::DebouncedVisibility;
use metrics::PerformanceMetrics;
use overlay::ScreenRect;
use serde::Serialize;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use tauri::{
  AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow,
  WebviewWindowBuilder,
};

pub const OVERLAY_LABEL: &str = "performance";

/// Detection poll; intentionally low frequency.
const POLL_INTERVAL: Duration = Duration::from_millis(250);
const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
const SHOW_DELAY: Duration = Duration::from_millis(650);
const HIDE_DELAY: Duration = Duration::from_millis(350);
/// Matches the frontend exit animation before the native window hides.
const HIDE_ANIMATION: Duration = Duration::from_millis(170);
/// One PDH interval plus margin so the first visible GPU reading is real.
const GPU_PRIME_WAIT: Duration = Duration::from_millis(900);
const GAME_BAR_REFRESH: Duration = Duration::from_secs(60);
/// Keep the overlay webview loaded across brief alt-tabs, then release the
/// second WebView's memory once it has been hidden for a while. Two minutes
/// covers pause menus, loading screens and short window switches without
/// paying a webview reload for them.
const OVERLAY_IDLE_CLOSE: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy)]
pub struct PerformanceSettings {
  pub enabled: bool,
  pub game_detection: bool,
  pub creative_detection: bool,
  pub fps: bool,
  pub position: OverlayPosition,
}

impl PerformanceSettings {
  pub fn from_notch(notch: &settings::NotchSettings) -> Self {
    Self {
      enabled: notch.performance_bar,
      game_detection: notch.performance_game_detection,
      creative_detection: notch.performance_creative_detection,
      fps: notch.performance_fps,
      position: notch.performance_position,
    }
  }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceSnapshot {
  pub visible: bool,
  pub position: OverlayPosition,
  pub metrics: Option<PerformanceMetrics>,
}

impl Default for PerformanceSnapshot {
  fn default() -> Self {
    Self {
      visible: false,
      position: OverlayPosition::TopRight,
      metrics: None,
    }
  }
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct VisibilityPayload {
  visible: bool,
  position: OverlayPosition,
}

static SNAPSHOT: LazyLock<Mutex<PerformanceSnapshot>> =
  LazyLock::new(|| Mutex::new(PerformanceSnapshot::default()));

/// The performance webview reports when its listeners are attached.
static READY: AtomicBool = AtomicBool::new(false);

/// The overlay webview may be released only when the feature still wants
/// detection, the bar is hidden, and it has been hidden for the grace period.
fn idle_close_due(
  feature_active: bool,
  visible: bool,
  hidden_for: Option<Duration>,
  grace: Duration,
) -> bool {
  feature_active && !visible && hidden_for.is_some_and(|elapsed| elapsed >= grace)
}

fn stop_fps(provider: &mut Option<fps::HybridFpsProvider>) {
  if let Some(mut provider) = provider.take() {
    provider.stop();
  }
}

fn set_snapshot(visible: bool, position: OverlayPosition, metrics: Option<PerformanceMetrics>) {
  let mut guard = match SNAPSHOT.lock() {
    Ok(guard) => guard,
    Err(poisoned) => poisoned.into_inner(),
  };
  *guard = PerformanceSnapshot {
    visible,
    position,
    metrics,
  };
}

/// Initial/late-join snapshot for the overlay page.
#[tauri::command]
pub fn performance_snapshot() -> PerformanceSnapshot {
  match SNAPSHOT.lock() {
    Ok(guard) => guard.clone(),
    Err(poisoned) => poisoned.into_inner().clone(),
  }
}

/// Called once by the overlay page after its event listeners are registered.
#[tauri::command]
pub fn performance_ready() {
  READY.store(true, Ordering::SeqCst);
  log::debug!("performance: overlay webview ready");
}

pub fn shutdown(resource_dir: Option<std::path::PathBuf>) {
  fps::cleanup_orphaned_session(resource_dir.as_deref());
}

pub fn start(app: AppHandle) {
  let spawned = std::thread::Builder::new()
    .name("float-performance".into())
    .spawn(move || run(app));
  if let Err(error) = spawned {
    log::error!("failed to start performance bar thread: {error}");
  }
}

fn run(app: AppHandle) {
  let mut debounce = DebouncedVisibility::default();
  let mut visible = false;
  let mut overlay_open = false;
  let mut collector: Option<metrics::Collector> = None;
  let mut last_sample: Option<Instant> = None;
  let mut last_rect: Option<ScreenRect> = None;
  let mut last_position: Option<OverlayPosition> = None;
  let mut game_bar_paths: HashSet<String> = HashSet::new();
  let mut game_bar_at: Option<Instant> = None;
  let mut hidden_since: Option<Instant> = None;
  let mut fps_provider: Option<fps::HybridFpsProvider> = None;

  loop {
    let config = settings::performance_settings();

    if !config.enabled {
      if visible {
        let position = config.position;
        if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
          emit_visibility(&window, false, position);
          std::thread::sleep(HIDE_ANIMATION);
          hide_overlay(&window);
        }
        visible = false;
        collector = None;
        stop_fps(&mut fps_provider);
        debounce.reset();
        set_snapshot(false, position, None);
        last_rect = None;
        last_sample = None;
        last_position = None;
        hidden_since = None;
      }
      // Feature off: no webview and no polling stay alive.
      stop_fps(&mut fps_provider);
      if overlay_open {
        if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
          let _ = window.close();
        }
        overlay_open = false;
        READY.store(false, Ordering::SeqCst);
        game_bar_at = None;
        game_bar_paths.clear();
      }
      std::thread::sleep(POLL_INTERVAL);
      continue;
    }

    // No detector selected: keep the overlay unloaded until one is enabled.
    if !config.game_detection && !config.creative_detection {
      stop_fps(&mut fps_provider);
      if visible {
        if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
          emit_visibility(&window, false, config.position);
          std::thread::sleep(HIDE_ANIMATION);
          hide_overlay(&window);
        }
        visible = false;
        collector = None;
        debounce.reset();
        set_snapshot(false, config.position, None);
        last_rect = None;
        last_sample = None;
        last_position = None;
        hidden_since = None;
      }
      if overlay_open {
        if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
          let _ = window.close();
        }
        overlay_open = false;
        READY.store(false, Ordering::SeqCst);
        game_bar_at = None;
        game_bar_paths.clear();
      }
      std::thread::sleep(POLL_INTERVAL);
      continue;
    }

    if config.game_detection {
      if game_bar_at.is_none_or(|at| at.elapsed() >= GAME_BAR_REFRESH) {
        game_bar_paths = detection::game_bar_registered_paths();
        game_bar_at = Some(Instant::now());
      }
    } else {
      game_bar_paths.clear();
      game_bar_at = None;
    }

    let foreground = detection::probe_foreground(&game_bar_paths);
    let wanted = detection::should_display(
      config.enabled,
      config.game_detection,
      config.creative_detection,
      foreground.as_ref().map(|info| &info.app),
    );
    let target = debounce.update(wanted, Instant::now(), SHOW_DELAY, HIDE_DELAY);

    // Warm the overlay as soon as an app is detected, so the webview load
    // overlaps the 650 ms show debounce instead of delaying the first frame.
    if wanted && !overlay_open {
      match ensure_overlay(&app) {
        Ok(_) => overlay_open = true,
        Err(error) => {
          log::warn!("performance: overlay window unavailable ({error})");
        }
      }
    }

    // While an app is detected (even before the show delay elapses) keep the
    // idle timer stopped; start it only once nothing supported is in front.
    if overlay_open && !visible {
      if wanted {
        hidden_since = None;
      } else if hidden_since.is_none() {
        hidden_since = Some(Instant::now());
      }
    }

    if target && !visible {
      // Lazy creation: the second webview only exists while the bar is in use
      // or recently was. This keeps the idle footprint at the single-window
      // baseline.
      if !overlay_open {
        match ensure_overlay(&app) {
          Ok(_) => overlay_open = true,
          Err(error) => {
            log::warn!("performance: overlay window unavailable ({error})");
            std::thread::sleep(POLL_INTERVAL);
            continue;
          }
        }
      }
      let Some(window) = app.get_webview_window(OVERLAY_LABEL) else {
        overlay_open = false;
        std::thread::sleep(POLL_INTERVAL);
        continue;
      };
      if !READY.load(Ordering::SeqCst) {
        // The first activation pays the webview load; the next tick shows it.
        std::thread::sleep(POLL_INTERVAL);
        continue;
      }

      let mut next_collector = metrics::Collector::new();
      next_collector.prime();
      // Prime the PDH rate counter before the first reading is shown.
      std::thread::sleep(GPU_PRIME_WAIT);

      // Re-check after the wait so a quick alt-tab cannot flash the bar.
      let foreground = detection::probe_foreground(&game_bar_paths);
      let still_wanted = detection::should_display(
        config.enabled,
        config.game_detection,
        config.creative_detection,
        foreground.as_ref().map(|info| &info.app),
      );
      let Some(info) = foreground.filter(|_| still_wanted) else {
        debounce.reset();
        last_rect = None;
        std::thread::sleep(POLL_INTERVAL);
        continue;
      };

      let rect = overlay::overlay_rect(config.position, info.monitor, info.scale);
      place_overlay(&window, rect);
      let reading = next_collector.sample();
      // Debug-only in practice: the logger is Error level unless FLOAT_DEBUG=1.
      // Numeric readings and match categories only; never the executable name.
      log::info!(
        "performance: show game={} creative={} corner={} cpu={:?} gpu={:?} gpu_temp={:?} ram={:?} net={:?}/{:?} lan={:?}",
        detection::is_game(&info.app),
        detection::is_creative(&info.app),
        config.position.as_str(),
        reading.cpu_percent,
        reading.gpu_percent,
        reading.gpu_temp_c,
        reading.ram_percent,
        reading.net_down_bytes_per_sec,
        reading.net_up_bytes_per_sec,
        reading.gateway_latency_ms,
      );
      set_snapshot(true, config.position, Some(reading.clone()));
      show_overlay(&window);
      emit_visibility(&window, true, config.position);
      let _ = window.emit("performance-metrics", &reading);

      collector = Some(next_collector);
      last_sample = Some(Instant::now());
      last_rect = Some(rect);
      last_position = Some(config.position);
      hidden_since = None;
      visible = true;
      continue;
    }

    if target && visible {
      let Some(window) = app.get_webview_window(OVERLAY_LABEL) else {
        overlay_open = false;
        visible = false;
        collector = None;
        stop_fps(&mut fps_provider);
        debounce.reset();
        hidden_since = None;
        set_snapshot(false, config.position, None);
        std::thread::sleep(POLL_INTERVAL);
        continue;
      };

      // Sync optional FPS independently; creative-only bars never start it.
      let fps_target_name = foreground
        .as_ref()
        .and_then(|info| fps::fps_target(config.enabled, config.game_detection, config.fps, &info.app))
        .map(str::to_owned);
      if let Some(exe_name) = fps_target_name {
        let target_matches = fps_provider
          .as_ref()
          .is_some_and(|provider| provider.target().eq_ignore_ascii_case(&exe_name));
        if !target_matches {
          stop_fps(&mut fps_provider);
          let pid = foreground.as_ref().map(|info| info.pid);
          let resource_dir = app.path().resource_dir().ok();
          let provider =
            fps::HybridFpsProvider::start(&exe_name, pid, resource_dir.as_deref());
          fps_provider = Some(provider);
        }
      } else {
        stop_fps(&mut fps_provider);
      }

      if let Some(info) = &foreground {
        let rect = overlay::overlay_rect(config.position, info.monitor, info.scale);
        if last_rect != Some(rect) {
          place_overlay(&window, rect);
          last_rect = Some(rect);
        }
      }

      // A live corner change re-anchors the bar without waiting for a hide.
      if last_position != Some(config.position) {
        emit_visibility(&window, true, config.position);
        last_position = Some(config.position);
      }

      if last_sample.is_none_or(|at| at.elapsed() >= SAMPLE_INTERVAL) {
        if let Some(active) = collector.as_mut() {
          let mut reading = active.sample();
          if let Some(provider) = fps_provider.as_mut() {
            let fps = provider.sample();
            reading.fps = fps.fps;
            reading.fps_status = fps.status;
          }
          set_snapshot(true, config.position, Some(reading.clone()));
          let _ = window.emit("performance-metrics", &reading);
        }
        last_sample = Some(Instant::now());
      }
      std::thread::sleep(POLL_INTERVAL);
      continue;
    }

    if !target {
      stop_fps(&mut fps_provider);
    }

    if !target && visible {
      if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
        emit_visibility(&window, false, config.position);
        std::thread::sleep(HIDE_ANIMATION);
        hide_overlay(&window);
      }
      log::info!("performance: hide");
      visible = false;
      collector = None;
      debounce.reset();
      set_snapshot(false, config.position, None);
      last_rect = None;
      last_sample = None;
      last_position = None;
      hidden_since = Some(Instant::now());
    }

    // Release the overlay webview after a long hidden stretch. Brief switches
    // keep it warm; nothing polls once it is gone.
    if overlay_open
      && idle_close_due(
        config.enabled && (config.game_detection || config.creative_detection),
        visible,
        hidden_since.map(|at| at.elapsed()),
        OVERLAY_IDLE_CLOSE,
      )
    {
      if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
        let _ = window.close();
      }
      overlay_open = false;
      READY.store(false, Ordering::SeqCst);
      hidden_since = None;
      log::debug!("performance: overlay closed after idle");
    }

    std::thread::sleep(POLL_INTERVAL);
  }
}

fn ensure_overlay(app: &AppHandle) -> Result<WebviewWindow, String> {
  if let Some(window) = app.get_webview_window(OVERLAY_LABEL) {
    return Ok(window);
  }
  READY.store(false, Ordering::SeqCst);
  let window = WebviewWindowBuilder::new(
    app,
    OVERLAY_LABEL,
    WebviewUrl::App("performance.html".into()),
  )
  .title("Float Performance")
  .inner_size(overlay::OVERLAY_WIDTH, overlay::OVERLAY_HEIGHT)
  .transparent(true)
  .decorations(false)
  .shadow(false)
  .resizable(false)
  .always_on_top(true)
  .skip_taskbar(true)
  .focusable(false)
  .visible(false)
  .build()
  .map_err(|error| error.to_string())?;
  window
    .set_ignore_cursor_events(true)
    .map_err(|error| error.to_string())?;
  Ok(window)
}

fn place_overlay(window: &WebviewWindow, rect: ScreenRect) {
  if let Err(error) = window.set_size(PhysicalSize::new(rect.width, rect.height)) {
    log::warn!("performance: set_size failed ({error})");
  }
  if let Err(error) = window.set_position(PhysicalPosition::new(rect.x, rect.y)) {
    log::warn!("performance: set_position failed ({error})");
  }
}

fn emit_visibility(window: &WebviewWindow, visible: bool, position: OverlayPosition) {
  let _ = window.emit(
    "performance-visibility",
    VisibilityPayload { visible, position },
  );
}

/// Show without activation so the foreground game keeps focus. Falls back to
/// the Tauri call if the native handle is unavailable.
#[cfg(target_os = "windows")]
fn show_overlay(window: &WebviewWindow) {
  use windows::Win32::Foundation::HWND;
  use windows::Win32::UI::WindowsAndMessaging::{
    SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SW_SHOWNOACTIVATE,
  };

  match window.hwnd() {
    Ok(handle) => unsafe {
      let hwnd = HWND(handle.0 as *mut _);
      let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
      let _ = SetWindowPos(
        hwnd,
        Some(HWND_TOPMOST),
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
      );
    },
    Err(_) => {
      let _ = window.show();
    }
  }
}

#[cfg(not(target_os = "windows"))]
fn show_overlay(window: &WebviewWindow) {
  let _ = window.show();
}

#[cfg(target_os = "windows")]
fn hide_overlay(window: &WebviewWindow) {
  use windows::Win32::Foundation::HWND;
  use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE};

  match window.hwnd() {
    Ok(handle) => unsafe {
      let _ = ShowWindow(HWND(handle.0 as *mut _), SW_HIDE);
    },
    Err(_) => {
      let _ = window.hide();
    }
  }
}

#[cfg(not(target_os = "windows"))]
fn hide_overlay(window: &WebviewWindow) {
  let _ = window.hide();
}

#[cfg(test)]
mod tests {
  use super::*;

  const GRACE: Duration = Duration::from_secs(120);

  #[test]
  fn idle_close_waits_for_the_grace_period() {
    assert!(!idle_close_due(
      true,
      false,
      Some(Duration::from_secs(119)),
      GRACE
    ));
    assert!(idle_close_due(
      true,
      false,
      Some(Duration::from_secs(120)),
      GRACE
    ));
    assert!(idle_close_due(
      true,
      false,
      Some(Duration::from_secs(600)),
      GRACE
    ));
  }

  #[test]
  fn idle_close_never_runs_while_visible_or_active_or_unknown() {
    assert!(!idle_close_due(true, true, Some(GRACE), GRACE));
    assert!(!idle_close_due(false, false, Some(GRACE), GRACE));
    assert!(!idle_close_due(true, false, None, GRACE));
  }

  #[test]
  fn idle_close_requires_a_strictly_elapsed_grace_period() {
    assert!(!idle_close_due(
      true,
      false,
      Some(Duration::from_millis(99)),
      Duration::from_millis(100)
    ));
    assert!(idle_close_due(
      true,
      false,
      Some(Duration::from_millis(100)),
      Duration::from_millis(100)
    ));
  }
}
