//! Optional real frame-presentation FPS provider.

use serde::Serialize;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const SESSION_NAME: &str = "FloatPerformanceFPS";
const PRESENTMON_VERSION: &str = "PresentMon-2.6.1-x64.exe";
const PRESENTMON_RESOURCE_DIR: &str = "presentmon";

pub fn fps_target<'a>(
  enabled: bool,
  game_detection: bool,
  fps: bool,
  app: &'a super::detection::ForegroundApp,
) -> Option<&'a str> {
  (enabled && game_detection && fps && super::detection::is_game(app))
    .then_some(app.exe_name.as_str())
}

/// FPS over frames in a sampling window. `MsBetweenPresents` samples are
/// milliseconds between successive presentations; invalid/unavailable values
/// are omitted. With N frames and total frame time T, FPS is N / T. `None`
/// means no usable frame intervals were observed; nothing is substituted
/// (neither refresh rate nor a fabricated value).
pub fn fps_from_ms_between_presents(ms_between_presents: &[f64]) -> Option<f64> {
  let valid: Vec<f64> = ms_between_presents
    .iter()
    .copied()
    .filter(|value| value.is_finite() && *value > 0.0)
    .collect();
  if valid.is_empty() {
    return None;
  }
  let total_ms: f64 = valid.iter().sum();
  if !total_ms.is_finite() || total_ms <= 0.0 {
    return None;
  }
  let fps = valid.len() as f64 * 1000.0 / total_ms;
  fps.is_finite().then_some(fps)
}

/// Parse one PresentMon CSV line. PresentMon fields may be quoted; `""` inside
/// a quoted field is an escaped quote.
pub fn parse_csv_line(line: &str) -> Vec<String> {
  let mut fields = Vec::new();
  let mut field = String::new();
  let mut in_quotes = false;
  let mut chars = line.chars().peekable();

  while let Some(c) = chars.next() {
    if c == '"' {
      if in_quotes && chars.peek() == Some(&'"') {
        field.push('"');
        chars.next();
      } else {
        in_quotes = !in_quotes;
      }
    } else if c == ',' && !in_quotes {
      fields.push(field.trim().to_string());
      field.clear();
    } else {
      field.push(c);
    }
  }
  fields.push(field.trim().to_string());
  fields
}

/// Extract one valid `MsBetweenPresents` value for `app_name` from a
/// PresentMon CSV record. Columns are located by header name, not fixed index;
/// invalid/unavailable (`NA`, negative, zero, non-finite…) values return
/// `None`. Executable matching is case-insensitive; window titles are not read.
pub fn parse_ms_between_presents(
  header: &[String],
  row: &[String],
  app_name: &str,
) -> Option<f64> {
  let find = |name: &str| header.iter().position(|h| h.trim().eq_ignore_ascii_case(name));
  let app_idx = find("Application")?;
  let ms_idx = find("MsBetweenPresents")?;
  let app = row.get(app_idx)?.trim();
  if !app.eq_ignore_ascii_case(app_name) {
    return None;
  }
  let value = row.get(ms_idx)?.trim().parse::<f64>().ok()?;
  (value.is_finite() && value > 0.0).then_some(value)
}

/// PresentMon's documented user-access error ("failed to start trace session
/// (access denied)"); matching is intentionally diagnostic-only.
pub fn permission_denied_in_lines(lines: &[String]) -> bool {
  lines.iter().any(|line| {
    let line = line.to_ascii_lowercase();
    line.contains("failed to start trace session (access denied)")
      || line.contains("user access denied")
      || line.contains("access denied")
      || line.contains("access_denied")
      || line.contains("error_access_denied")
      || line.contains("0x80070005")
      || line.contains("e_accessdenied")
  })
}

#[cfg(not(target_os = "windows"))]
pub fn watchdog_main() {}

#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum FpsLifecycleAction {
  #[default]
  None,
  Start(String),
  Stop,
  Restart(String),
}

/// Pure target lifecycle used by tests and runtime checks; inputs are executable
/// file names only, never titles/paths. Target names are case-insensitive.
#[cfg(test)]
#[derive(Debug, Default)]
pub struct FpsLifecycle {
  target: Option<String>,
}

#[cfg(test)]
impl FpsLifecycle {
  pub fn update(&mut self, desired: Option<&str>) -> FpsLifecycleAction {
    let desired = desired
      .map(|name| name.trim().to_ascii_lowercase())
      .filter(|name| !name.is_empty());
    match (&self.target, desired) {
      (None, None) => FpsLifecycleAction::None,
      (None, Some(target)) => {
        self.target = Some(target.clone());
        FpsLifecycleAction::Start(target)
      }
      (Some(_), None) => {
        self.target = None;
        FpsLifecycleAction::Stop
      }
      (Some(current), Some(target)) if current == &target => FpsLifecycleAction::None,
      (Some(_), Some(target)) => {
        self.target = Some(target.clone());
        FpsLifecycleAction::Restart(target)
      }
    }
  }

  pub fn stop(&mut self) -> FpsLifecycleAction {
    if self.target.take().is_some() {
      FpsLifecycleAction::Stop
    } else {
      FpsLifecycleAction::None
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FpsStatus {
  Disabled,
  Unavailable,
  Starting,
  Running,
  NoFrames,
  PermissionRequired,
  NotInstalled,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct FpsReading {
  pub fps: Option<f64>,
  pub status: FpsStatus,
}

pub struct PresentMonFpsProvider {
  target: String,
  child: Option<Child>,
  receiver: Receiver<f64>,
  stderr_lines: Arc<Mutex<VecDeque<String>>>,
  reader: Option<std::thread::JoinHandle<()>>,
  stderr_reader: Option<std::thread::JoinHandle<()>>,
  presentmon_exe: Option<PathBuf>,
  status: FpsStatus,
  started_at: Instant,
  watchdog: Option<Child>,
}

impl PresentMonFpsProvider {
  pub fn start(exe_name: &str, resource_dir: Option<&Path>) -> Self {
    let target = Path::new(exe_name)
      .file_name()
      .and_then(|name| name.to_str())
      .unwrap_or(exe_name)
      .trim()
      .to_ascii_lowercase();
    let (tx, receiver) = mpsc::channel::<f64>();
    let mut provider = Self {
      target,
      child: None,
      receiver,
      stderr_lines: Arc::new(Mutex::new(VecDeque::new())),
      reader: None,
      stderr_reader: None,
      presentmon_exe: None,
      status: FpsStatus::Unavailable,
      started_at: Instant::now(),
      watchdog: None,
    };

    let Some(presentmon_exe) = find_presentmon(resource_dir) else {
      log::warn!("performance: PresentMon executable not found");
      provider.status = FpsStatus::NotInstalled;
      return provider;
    };
    provider.presentmon_exe = Some(presentmon_exe.clone());

    let mut command = Command::new(&presentmon_exe);
    command
      .arg("--process_name")
      .arg(&provider.target)
      .arg("--output_stdout")
      .arg("--no_console_stats")
      .arg("--session_name")
      .arg(SESSION_NAME)
      .arg("--stop_existing_session")
      .stdin(Stdio::null())
      .stdout(Stdio::piped())
      .stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
      use std::os::windows::process::CommandExt;
      const CREATE_NO_WINDOW: u32 = 0x0800_0000;
      command.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match command.spawn() {
      Ok(child) => child,
      Err(error) => {
        log::warn!("performance: failed to spawn PresentMon: {error}");
        provider.status = if error.kind() == std::io::ErrorKind::NotFound {
          FpsStatus::NotInstalled
        } else {
          FpsStatus::Unavailable
        };
        provider.presentmon_exe = None;
        return provider;
      }
    };

    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
      kill_and_reap(&mut child);
      provider.status = FpsStatus::Unavailable;
      return provider;
    };

    let app_filter = provider.target.clone();
    let reader = std::thread::Builder::new()
      .name("float-fps-presentmon".into())
      .spawn(move || read_presentmon_stdout(stdout, app_filter, tx));
    let stderr_sink = provider.stderr_lines.clone();
    let stderr_reader = std::thread::Builder::new()
      .name("float-fps-presentmon-errors".into())
      .spawn(move || read_presentmon_stderr(stderr, stderr_sink));
    let watchdog = spawn_watchdog(&presentmon_exe, &child);

    match (reader, stderr_reader) {
      (Ok(reader), Ok(stderr_reader)) => {
        log::info!("performance: PresentMon started for target={}", provider.target);
        provider.reader = Some(reader);
        provider.stderr_reader = Some(stderr_reader);
        provider.child = Some(child);
        provider.watchdog = watchdog;
        provider.status = FpsStatus::Starting;
      }
      _ => {
        kill_and_reap(&mut child);
        terminate_session(&presentmon_exe);
        provider.presentmon_exe = None;
        provider.status = FpsStatus::Unavailable;
      }
    }
    provider
  }

  pub fn target(&self) -> &str {
    &self.target
  }

  pub fn sample(&mut self) -> FpsReading {
    let mut intervals_ms = Vec::new();
    while let Ok(value) = self.receiver.try_recv() {
      intervals_ms.push(value);
    }

    if self.permission_denied() {
      if self.status != FpsStatus::PermissionRequired {
        log::warn!("performance: PresentMon ETW session access denied (Performance Log Users or elevation required)");
      }
      self.status = FpsStatus::PermissionRequired;
      return FpsReading { fps: None, status: self.status };
    }
    if self.child.is_none() {
      return FpsReading { fps: None, status: self.status };
    }

    let child_exited = match self.child.as_mut().and_then(|child| child.try_wait().ok()) {
      Some(Some(status)) => {
        log::warn!("performance: PresentMon exited unexpectedly with {status}");
        true
      }
      _ => false,
    };
    if child_exited {
      self.status = FpsStatus::Unavailable;
      return FpsReading { fps: None, status: self.status };
    }

    match fps_from_ms_between_presents(&intervals_ms) {
      Some(fps) => {
        if self.status != FpsStatus::Running {
          log::info!("performance: FPS running ({:.1} fps, {} samples)", fps, intervals_ms.len());
        }
        self.status = FpsStatus::Running;
        FpsReading { fps: Some(fps), status: FpsStatus::Running }
      }
      None => {
        let next_status = if self.started_at.elapsed() < std::time::Duration::from_secs(1) {
          FpsStatus::Starting
        } else {
          if self.status != FpsStatus::NoFrames {
            log::info!("performance: FPS noFrames for target={}", self.target);
          }
          FpsStatus::NoFrames
        };
        self.status = next_status;
        FpsReading { fps: None, status: self.status }
      }
    }
  }

  fn permission_denied(&self) -> bool {
    let lines = match self.stderr_lines.lock() {
      Ok(lines) => lines.iter().cloned().collect::<Vec<_>>(),
      Err(poisoned) => poisoned.into_inner().iter().cloned().collect::<Vec<_>>(),
    };
    permission_denied_in_lines(&lines)
  }

  pub fn stop(&mut self) {
    if let Some(mut watchdog) = self.watchdog.take() {
      kill_and_reap(&mut watchdog);
    }
    if let Some(mut child) = self.child.take() {
      kill_and_reap(&mut child);
    }
    if let Some(presentmon_exe) = self.presentmon_exe.take() {
      terminate_session(&presentmon_exe);
    }
    if let Some(reader) = self.reader.take() {
      let _ = reader.join();
    }
    if let Some(stderr_reader) = self.stderr_reader.take() {
      let _ = stderr_reader.join();
    }
    self.status = FpsStatus::Unavailable;
  }
}

impl Drop for PresentMonFpsProvider {
  fn drop(&mut self) {
    self.stop();
  }
}

enum FpsBackend {
  Service(super::fps_service::PresentMonServiceProvider),
  Cli(PresentMonFpsProvider),
}

/// Hybrid FPS provider: prefers the official PresentMon Service API (which
/// creates its ETW session at boot and works with EA AntiCheat) and falls back
/// to the bundled PresentMon CLI when the service is not installed/running.
pub struct HybridFpsProvider {
  target: String,
  backend: FpsBackend,
}

impl HybridFpsProvider {
  pub fn start(exe_name: &str, pid: Option<u32>, resource_dir: Option<&Path>) -> Self {
    let target = Path::new(exe_name)
      .file_name()
      .and_then(|name| name.to_str())
      .unwrap_or(exe_name)
      .trim()
      .to_ascii_lowercase();

    if let Some(pid) = pid {
      if let Some(service) = super::fps_service::PresentMonServiceProvider::try_start(pid) {
        return Self {
          target,
          backend: FpsBackend::Service(service),
        };
      }
    }

    log::info!("performance: PresentMon Service unavailable, falling back to bundled CLI");
    Self {
      target,
      backend: FpsBackend::Cli(PresentMonFpsProvider::start(exe_name, resource_dir)),
    }
  }

  pub fn target(&self) -> &str {
    &self.target
  }

  pub fn sample(&mut self) -> FpsReading {
    match &mut self.backend {
      FpsBackend::Service(service) => service.sample(),
      FpsBackend::Cli(cli) => cli.sample(),
    }
  }

  pub fn stop(&mut self) {
    match &mut self.backend {
      FpsBackend::Service(service) => service.stop(),
      FpsBackend::Cli(cli) => cli.stop(),
    }
  }
}

#[cfg(target_os = "windows")]
fn spawn_watchdog(presentmon_exe: &Path, child: &Child) -> Option<Child> {
  let current_exe = std::env::current_exe().ok()?;
  let mut command = Command::new(current_exe);
  command
    .arg("--fps-watchdog")
    .arg(std::process::id().to_string())
    .arg(child.id().to_string())
    .arg(presentmon_exe)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
  {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
  }
  command.spawn().ok()
}

#[cfg(not(target_os = "windows"))]
fn spawn_watchdog(_presentmon_exe: &Path, _child: &Child) -> Option<Child> {
  None
}

/// Windows-only self-watchdog. No second long-lived helper stays after Float
/// exits; this mode monitors only Float-owned PIDs and FloatPerformanceFPS.
#[cfg(target_os = "windows")]
pub fn watchdog_main() {
  use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT};
  use windows::Win32::System::Threading::{
    OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
  };

  let mut args = std::env::args_os().skip(2);
  let Some(parent_pid) = args.next().and_then(|v| v.to_string_lossy().parse::<u32>().ok()) else { return };
  let Some(child_pid) = args.next().and_then(|v| v.to_string_lossy().parse::<u32>().ok()) else { return };
  let Some(presentmon_exe) = args.next().map(PathBuf::from) else { return };

  let null_handle = HANDLE(std::ptr::null_mut());
  let parent = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, parent_pid).unwrap_or(null_handle) };
  let child = unsafe {
    OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, child_pid).unwrap_or(null_handle)
  };

  let process_alive = |handle: HANDLE| -> bool {
    !handle.0.is_null() && unsafe { WaitForSingleObject(handle, 0) == WAIT_TIMEOUT }
  };

  if !parent.0.is_null() || !child.0.is_null() {
    loop {
      let parent_alive = process_alive(parent);
      let child_alive = process_alive(child);
      // If Float exits OR Float's PresentMon disappears, stop and clean the
      // session. `stop()` kills this watchdog first for intentional stops.
      if !parent_alive || !child_alive { break }
      std::thread::sleep(std::time::Duration::from_millis(250));
    }
  }

  if !child.0.is_null() {
    let _ = unsafe { TerminateProcess(child, 0) };
    let _ = unsafe { WaitForSingleObject(child, 5000) };
  }
  terminate_session(&presentmon_exe);

  if !parent.0.is_null() { let _ = unsafe { CloseHandle(parent) }; }
  if !child.0.is_null() { let _ = unsafe { CloseHandle(child) }; }
}

pub fn kill_and_reap(child: &mut Child) {
  let _ = child.kill();
  let _ = child.wait();
}

pub fn cleanup_orphaned_session(resource_dir: Option<&Path>) {
  if let Some(presentmon_exe) = find_presentmon(resource_dir) {
    terminate_session(&presentmon_exe);
  }
}

fn terminate_session(presentmon_exe: &Path) {
  let mut command = Command::new(presentmon_exe);
  command
    .arg("--terminate_existing_session")
    .arg("--session_name")
    .arg(SESSION_NAME)
    .arg("--no_csv")
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());
  #[cfg(target_os = "windows")]
  {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
  }
  let _ = command.status();
}

fn read_presentmon_stdout(
  stdout: impl std::io::Read,
  app_filter: String,
  tx: std::sync::mpsc::Sender<f64>,
) {
  let mut reader = BufReader::new(stdout);
  let mut header: Option<Vec<String>> = None;
  let mut line = String::new();

  loop {
    line.clear();
    let Ok(bytes) = reader.read_line(&mut line) else { break };
    if bytes == 0 { break }
    let trimmed = line.trim();
    if trimmed.is_empty() { continue }

    if header.is_none() {
      let candidate = parse_csv_line(trimmed);
      if candidate.iter().any(|field| field.eq_ignore_ascii_case("MsBetweenPresents"))
        && candidate.iter().any(|field| field.eq_ignore_ascii_case("Application"))
      {
        header = Some(candidate);
      }
      continue;
    }

    let row = parse_csv_line(trimmed);
    if let Some(headers) = &header {
      if let Some(ms_between_presents) = parse_ms_between_presents(headers, &row, &app_filter) {
        if tx.send(ms_between_presents).is_err() { break }
      }
    }
  }
}

fn read_presentmon_stderr(stderr: impl std::io::Read, lines: Arc<Mutex<VecDeque<String>>>) {
  let reader = BufReader::new(stderr);
  for line in reader.lines().map_while(Result::ok) {
    let mut guard = match lines.lock() {
      Ok(guard) => guard,
      Err(poisoned) => poisoned.into_inner(),
    };
    if guard.len() >= 32 { guard.pop_front(); }
    guard.push_back(line);
  }
}

fn find_presentmon(resource_dir: Option<&Path>) -> Option<PathBuf> {
  #[cfg(not(target_os = "windows"))]
  {
    let _ = resource_dir;
    return None;
  }

  #[cfg(target_os = "windows")]
  {
    let mut candidates = Vec::new();
    if let Some(resource_dir) = resource_dir {
      let pm = resource_dir.join(PRESENTMON_RESOURCE_DIR);
      candidates.push(pm.join(PRESENTMON_VERSION));
      candidates.push(pm.join("PresentMon.exe"));
      candidates.push(resource_dir.join(PRESENTMON_VERSION));
      candidates.push(resource_dir.join("PresentMon.exe"));
    }
    if let Ok(exe) = std::env::current_exe() {
      if let Some(dir) = exe.parent() {
        candidates.push(dir.join(PRESENTMON_RESOURCE_DIR).join(PRESENTMON_VERSION));
        candidates.push(dir.join(PRESENTMON_RESOURCE_DIR).join("PresentMon.exe"));
        candidates.push(dir.join("resources").join(PRESENTMON_RESOURCE_DIR).join(PRESENTMON_VERSION));
      }
    }
    if let Ok(dir) = std::env::current_dir() {
      candidates.push(dir.join("src-tauri").join("resources").join(PRESENTMON_RESOURCE_DIR).join(PRESENTMON_VERSION));
      candidates.push(dir.join("resources").join(PRESENTMON_RESOURCE_DIR).join(PRESENTMON_VERSION));
      candidates.push(dir.join(PRESENTMON_RESOURCE_DIR).join(PRESENTMON_VERSION));
    }
    if let Some(found) = candidates.into_iter().find(|path| path.is_file()) { return Some(found); }
    if let Some(paths) = std::env::var_os("PATH") {
      for dir in std::env::split_paths(&paths) {
        for name in [PRESENTMON_VERSION, "PresentMon.exe"] {
          let candidate = dir.join(name);
          if candidate.is_file() { return Some(candidate); }
        }
      }
    }
    None
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn fps_is_only_requested_for_supported_foreground_games() {
    let game = super::super::detection::ForegroundApp::new(
      r"D:\Games\JustCause3\JustCause3.exe",
      true,
      true,
      false,
    );
    let creative = super::super::detection::ForegroundApp::new(
      r"C:\Apps\Blender\blender.exe",
      false,
      false,
      false,
    );
    assert_eq!(fps_target(true, true, true, &game), Some("justcause3.exe"));
    assert_eq!(fps_target(false, true, true, &game), None);
    assert_eq!(fps_target(true, false, true, &game), None);
    assert_eq!(fps_target(true, true, false, &game), None);
    assert_eq!(fps_target(true, true, true, &creative), None);
  }

  #[test]
  fn fps_is_total_frames_over_total_frame_time() {
    assert_eq!(fps_from_ms_between_presents(&[10.0, 10.0, 10.0, 10.0]), Some(100.0));
    assert_eq!(fps_from_ms_between_presents(&[5.0, 15.0, 10.0]), Some(100.0));
    assert_eq!(fps_from_ms_between_presents(&[10.0, 10.0, 20.0]), Some(75.0));
  }

  #[test]
  fn fps_matches_real_just_cause_3_present_intervals() {
    let samples = vec![31.7467; 31];
    let fps = fps_from_ms_between_presents(&samples).unwrap();
    assert!((fps - 31.499).abs() < 0.02, "fps={fps}");
  }

  #[test]
  fn invalid_or_empty_frame_intervals_are_unavailable_not_zero() {
    assert_eq!(fps_from_ms_between_presents(&[]), None);
    assert_eq!(fps_from_ms_between_presents(&[0.0, -1.0, f64::NAN]), None);
    assert_eq!(fps_from_ms_between_presents(&[f64::INFINITY]), None);
    assert_eq!(fps_from_ms_between_presents(&[f64::NEG_INFINITY]), None);
  }

  #[test]
  fn frame_interval_aggregation_is_windowed_and_updates() {
    let first = fps_from_ms_between_presents(&[10.0; 10]).unwrap(); // 100 FPS
    let second = fps_from_ms_between_presents(&[20.0; 10]).unwrap(); // 50 FPS
    let third = fps_from_ms_between_presents(&[20.0; 5]).unwrap(); // 50 FPS, shorter window
    assert!((first - 100.0).abs() < 0.001);
    assert!((second - 50.0).abs() < 0.001);
    assert!((third - 50.0).abs() < 0.001);
    assert_ne!(first, second);
  }

  #[test]
  fn csv_parser_reads_presentmon_ms_between_presents_by_header_name() {
    let header = parse_csv_line(
      "Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,AllowsTearing,PresentMode,CPUStartTimeInMs,MsBetweenSimulationStart,MsBetweenPresents,MsBetweenDisplayChange,MsInPresentAPI,MsRenderPresentLatency,MsUntilDisplayed,CPUStartTime,MsBetweenAppStart,MsCPUBusy,MsCPUWait,MsGPULatency,MsGPUTime,MsGPUBusy,MsGPUWait,MsAnimationError,AnimationTime,MsFlipDelay,MsAllInputToPhotonLatency,MsClickToPhotonLatency",
    );
    let row = parse_csv_line(
      "JustCause3.exe,2676,0x130969980,DXGI,2,0,0,Hardware Composed: Independent Flip,31.1585,31.7424,31.71820000000000,27.78260000000000,0.14430000000000,2.05040000000000,3.6846,31.1585,31.7424,31.5981,0.1443,31.7174,1.9311,1.8954,0.0357,NA,31.1585,NA,NA,NA",
    );
    assert_eq!(
      parse_ms_between_presents(&header, &row, "justcause3.exe"),
      Some(31.7182)
    );
    assert_eq!(parse_ms_between_presents(&header, &row, "other.exe"), None);
  }

  #[test]
  fn csv_parser_supports_quoted_commas_and_escaped_quotes() {
    let fields = parse_csv_line(r#""Game, Fun.exe",1,"say ""hello""",31.5"#);
    assert_eq!(
      fields,
      vec![
        "Game, Fun.exe".to_string(),
        "1".to_string(),
        "say \"hello\"".to_string(),
        "31.5".to_string(),
      ]
    );
  }

  #[test]
  fn invalid_presentmon_interval_values_do_not_create_samples() {
    let header = vec!["Application".to_string(), "MsBetweenPresents".to_string()];
    for value in ["NA", "", "nan", "inf", "-1", "0", "abc", "-inf"] {
      let row = vec!["game.exe".to_string(), value.to_string()];
      assert_eq!(parse_ms_between_presents(&header, &row, "game.exe"), None);
    }
  }

  #[test]
  fn streaming_reader_filters_real_frames_by_header_and_executable() {
    let csv = "\
warning: PresentMon diagnostic without frame data
Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,AllowsTearing,PresentMode,CPUStartTimeInMs,MsBetweenSimulationStart,MsBetweenPresents,MsBetweenDisplayChange
JustCause3.exe,1,0x1,DXGI,2,0,0,Hardware Composed: Independent Flip,10,NA,31.5,30
OtherGame.exe,2,0x1,DXGI,2,0,0,Composed: Flip,10,NA,12.0,12
JustCause3.exe,1,0x1,DXGI,2,0,0,Hardware Composed: Independent Flip,42,NA,NA,30
JustCause3.exe,1,0x1,DXGI,2,0,0,Hardware Composed: Independent Flip,74,NA,32.5,30
";
    let (tx, rx) = std::sync::mpsc::channel();
    read_presentmon_stdout(csv.as_bytes(), "justcause3.exe".to_string(), tx);
    let samples = rx.try_iter().collect::<Vec<_>>();
    assert_eq!(samples, vec![31.5, 32.5]);
  }

  #[test]
  fn sample_reports_permission_required_when_presentmon_access_denied() {
    let (_tx, receiver) = std::sync::mpsc::channel();
    let mut provider = PresentMonFpsProvider {
      target: "game.exe".to_string(),
      child: None,
      receiver,
      stderr_lines: Arc::new(Mutex::new(VecDeque::from([
        "failed to start trace session: access denied.".to_string(),
      ]))),
      reader: None,
      stderr_reader: None,
      presentmon_exe: None,
      status: FpsStatus::Unavailable,
      started_at: Instant::now(),
      watchdog: None,
    };
    let reading = provider.sample();
    assert_eq!(reading.status, FpsStatus::PermissionRequired);
    assert_eq!(reading.fps, None);
  }

  #[test]
  fn permission_errors_are_classified_without_requesting_elevation() {
    assert!(permission_denied_in_lines(&[
      "failed to start trace session (access denied)".to_string(),
    ]));
    assert!(permission_denied_in_lines(&[
      "failed to start trace session: access denied.".to_string(),
    ]));
    assert!(permission_denied_in_lines(&["User Access Denied".to_string()]));
    assert!(permission_denied_in_lines(&["ERROR_ACCESS_DENIED".to_string()]));
    assert!(!permission_denied_in_lines(&["no frames captured".to_string()]));
    assert!(!permission_denied_in_lines(&[]));
  }

  #[test]
  fn lifecycle_starts_only_for_a_target_and_stops_when_inactive() {
    let mut lifecycle = FpsLifecycle::default();
    assert_eq!(lifecycle.update(None), FpsLifecycleAction::None);
    assert_eq!(
      lifecycle.update(Some("JustCause3.exe")),
      FpsLifecycleAction::Start("justcause3.exe".to_string())
    );
    assert_eq!(
      lifecycle.update(Some("justcause3.exe")),
      FpsLifecycleAction::None
    );
    assert_eq!(lifecycle.update(None), FpsLifecycleAction::Stop);
    assert_eq!(lifecycle.update(None), FpsLifecycleAction::None);
  }

  #[test]
  fn lifecycle_restarts_on_game_switch_and_stops_on_feature_off_or_shutdown() {
    let mut lifecycle = FpsLifecycle::default();
    lifecycle.update(Some("a.exe"));
    assert_eq!(
      lifecycle.update(Some("b.exe")),
      FpsLifecycleAction::Restart("b.exe".to_string())
    );
    assert_eq!(lifecycle.update(Some("b.exe")), FpsLifecycleAction::None);
    assert_eq!(lifecycle.stop(), FpsLifecycleAction::Stop);
    assert_eq!(lifecycle.stop(), FpsLifecycleAction::None);
  }

  #[cfg(target_os = "windows")]
  #[test]
  fn kill_and_reap_terminates_and_collects_a_spawned_child() {
    let mut child = Command::new("cmd.exe")
      .args(["/C", "ping -n 30 127.0.0.1"])
      .stdin(Stdio::null())
      .stdout(Stdio::null())
      .stderr(Stdio::null())
      .spawn()
      .unwrap();
    kill_and_reap(&mut child);
    assert!(child.try_wait().unwrap().is_some());
  }
}
