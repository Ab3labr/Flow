//! Now playing + transport from Windows SMTC (Phase 3A/3B).
//!
//! One dedicated thread owns the WinRT apartment, the session manager and the
//! album-art cache. Commands arrive over a std channel and are executed on that
//! same thread; the rest of the app only reads the cached snapshot (or listens
//! to `media-state`), so neither the UI thread nor the webview ever blocks on a
//! WinRT `.join()`.

#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use image::ImageEncoder;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::Manager;

/// Normal poll cadence for the SMTC thread.
pub const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// Fast cadence for 1.5 s after any transport/seek command.
pub const FAST_POLL_INTERVAL: Duration = Duration::from_millis(150);
pub const FAST_POLL_WINDOW: Duration = Duration::from_millis(1_500);
/// How far the UI's projected position may drift before we resync it.
pub const RESYNC_THRESHOLD_MS: i64 = 1_500;
/// Commands wait this long for the music thread before reporting failure.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(2);

/// Album art larger than this is decoded, downscaled and re-encoded as JPEG.
pub const ART_DOWNSCALE_BYTES: u64 = 400_000;
/// If decoding fails, the original bytes are only sent below this size.
pub const ART_MAX_ORIGINAL_BYTES: u64 = 3_000_000;
/// Longest side of the re-encoded art.
pub const ART_MAX_DIMENSION: u32 = 256;
pub const ART_JPEG_QUALITY: u8 = 85;
/// Late art (Apple Music) is retried this often...
pub const ART_RETRY_INTERVAL: Duration = Duration::from_secs(1);
/// ...for this long after each track change, while playing.
pub const ART_RETRY_WINDOW: Duration = Duration::from_secs(15);
/// Upper bound on one thumbnail stream, guarding against a malformed size.
pub const ART_MAX_STREAM_BYTES: u64 = 16 * 1024 * 1024;

/// What the frontend receives: `media_snapshot` + `media-state` payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSnapshot {
  pub title: String,
  pub artist: String,
  pub source: String,
  pub playing: bool,
  pub playback_rate: f64,
  pub position_ms: i64,
  pub duration_ms: Option<i64>,
  pub art_data_url: Option<String>,
  /// Dedicated music app (or a browser playing something with an album).
  /// Gates the compact live bar; the full panel still shows any media.
  pub is_music_app: bool,
  /// True when SMTC's source app is a browser. The compact bar only accepts
  /// these when the person enables browser media in Settings.
  pub is_browser: bool,
  pub album_title: Option<String>,
  pub captured_at_ms: i64,
}

impl MediaSnapshot {
  /// The fields that make a *new* track/state worth emitting. Position ticks
  /// are intentionally excluded; the UI interpolates those locally.
  pub fn same_state(&self, other: &Self) -> bool {
    self.title == other.title
      && self.artist == other.artist
      && self.source == other.source
      && self.playing == other.playing
      && (self.playback_rate - other.playback_rate).abs() < 1e-6
      && self.duration_ms == other.duration_ms
      && self.art_data_url == other.art_data_url
      && self.is_music_app == other.is_music_app
      && self.is_browser == other.is_browser
      && self.album_title == other.album_title
  }
}

/// True when only the artwork URL changed (same track, playback state and
/// metadata), e.g. Apple Music's first track replacing a placeholder cover
/// after the thumbnail becomes available.
pub fn is_artwork_only_update(previous: &MediaSnapshot, current: &MediaSnapshot) -> bool {
  previous.title == current.title
    && previous.artist == current.artist
    && previous.source == current.source
    && previous.playing == current.playing
    && (previous.playback_rate - current.playback_rate).abs() < 1e-6
    && previous.duration_ms == current.duration_ms
    && previous.is_music_app == current.is_music_app
    && previous.is_browser == current.is_browser
    && previous.album_title == current.album_title
    && previous.art_data_url != current.art_data_url
}

/// Transport command executed on the music thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
  Toggle,
  Next,
  Prev,
  Seek(i64),
}

struct CommandMessage {
  command: MediaCommand,
  reply: std::sync::mpsc::Sender<bool>,
}

#[derive(Default)]
struct Cache {
  current: Option<MediaSnapshot>,
  initialized: bool,
}

/// Change tracking for the poll thread: `media-state` is emitted only when
/// this moves between "no session" and a new track/status.
pub enum LastState {
  Uninitialized,
  NoSession,
  Session(MediaSnapshot),
}

impl LastState {
  /// True when the UI needs a fresh payload: track/status changed, the chosen
  /// session switched, or the locally interpolated position drifted too far
  /// from the corrected one (seek elsewhere).
  pub fn changed(
    &self,
    next: &Option<MediaSnapshot>,
    now_ms: i64,
    session_changed: bool,
  ) -> bool {
    if session_changed {
      return true;
    }
    match (self, next) {
      (LastState::Uninitialized, _) => true,
      (LastState::NoSession, None) => false,
      (LastState::NoSession, Some(_)) => true,
      (LastState::Session(_), None) => true,
      (LastState::Session(previous), Some(current)) => {
        !previous.same_state(current) || needs_resync(previous, current, now_ms)
      }
    }
  }
}

/// Rust-owned latest snapshot, shared with the `media_snapshot` command.
#[derive(Default)]
pub struct MediaState {
  cache: Mutex<Cache>,
  ready: Condvar,
  commands: Mutex<Option<std::sync::mpsc::Sender<CommandMessage>>>,
}

impl MediaState {
  fn lock(&self) -> std::sync::MutexGuard<'_, Cache> {
    match self.cache.lock() {
      Ok(guard) => guard,
      Err(poisoned) => poisoned.into_inner(),
    }
  }

  fn publish(&self, snapshot: Option<MediaSnapshot>) {
    let mut cache = self.lock();
    cache.current = snapshot;
    cache.initialized = true;
    self.ready.notify_all();
  }

  /// Queues a command for the music thread and waits (on a blocking thread)
  /// for its bool reply.
  pub fn send_command(&self, command: MediaCommand, timeout: Duration) -> bool {
    let sender = match self.commands.lock() {
      Ok(guard) => guard.clone(),
      Err(poisoned) => poisoned.into_inner().clone(),
    };
    let Some(sender) = sender else {
      return false;
    };

    let (reply, response) = std::sync::mpsc::channel();
    if sender.send(CommandMessage { command, reply }).is_err() {
      log::warn!("media: command channel closed");
      return false;
    }

    match response.recv_timeout(timeout) {
      Ok(result) => result,
      Err(_) => {
        log::warn!("media: command {command:?} timed out");
        false
      }
    }
  }

  /// Reads the latest snapshot, waiting up to `timeout` for the first poll.
  /// Called from a blocking task, never from the UI thread.
  pub fn wait_snapshot(&self, timeout: Duration) -> Option<MediaSnapshot> {
    let mut cache = self.lock();
    if !cache.initialized {
      cache = match self.ready.wait_timeout(cache, timeout) {
        Ok((guard, _)) => guard,
        Err(poisoned) => poisoned.into_inner().0,
      };
    }
    cache.current.clone()
  }
}

/// Returns the cached now-playing state. `None` means "no session" (idle home).
#[tauri::command]
pub async fn media_snapshot(
  state: tauri::State<'_, Arc<MediaState>>,
) -> Result<Option<MediaSnapshot>, String> {
  let state = state.inner().clone();
  tauri::async_runtime::spawn_blocking(move || state.wait_snapshot(Duration::from_millis(2_000)))
    .await
    .map_err(|err| err.to_string())
}

async fn run_command(state: Arc<MediaState>, command: MediaCommand) -> Result<bool, String> {
  tauri::async_runtime::spawn_blocking(move || state.send_command(command, COMMAND_TIMEOUT))
    .await
    .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn media_toggle(state: tauri::State<'_, Arc<MediaState>>) -> Result<bool, String> {
  run_command(state.inner().clone(), MediaCommand::Toggle).await
}

#[tauri::command]
pub async fn media_next(state: tauri::State<'_, Arc<MediaState>>) -> Result<bool, String> {
  run_command(state.inner().clone(), MediaCommand::Next).await
}

#[tauri::command]
pub async fn media_prev(state: tauri::State<'_, Arc<MediaState>>) -> Result<bool, String> {
  run_command(state.inner().clone(), MediaCommand::Prev).await
}

#[tauri::command]
pub async fn media_seek(
  state: tauri::State<'_, Arc<MediaState>>,
  position_ms: i64,
) -> Result<bool, String> {
  run_command(
    state.inner().clone(),
    MediaCommand::Seek(position_ms.max(0)),
  )
  .await
}

/// Starts the single SMTC polling thread.
pub fn start(app: tauri::AppHandle) {
  let shared = app.state::<Arc<MediaState>>().inner().clone();
  let (commands, receiver) = std::sync::mpsc::channel();
  match shared.commands.lock() {
    Ok(mut slot) => *slot = Some(commands),
    Err(poisoned) => *poisoned.into_inner() = Some(commands),
  }

  #[cfg(target_os = "windows")]
  imp::start(app, shared, receiver);

  #[cfg(not(target_os = "windows"))]
  {
    let _ = app;
    drop(receiver);
    // No WinRT off Windows: report "no session" once and let the app run.
    shared.publish(None);
  }
}

/// `TimeSpan::Duration` is in 100 ns units.
pub fn track_duration_ms(start_100ns: i64, end_100ns: i64) -> Option<i64> {
  let delta = end_100ns.saturating_sub(start_100ns);
  if delta <= 0 {
    None
  } else {
    Some(delta / 10_000)
  }
}

pub fn ticks_to_ms(ticks_100ns: i64) -> i64 {
  (ticks_100ns / 10_000).max(0)
}

/// Maps a Windows app user-model ID to the label shown in the card.
pub fn source_label(app_id: &str) -> String {
  let lower = app_id.to_ascii_lowercase();
  let known = [
    ("spotify", "Spotify"),
    ("applemusic", "Apple Music"),
    ("itunes", "Apple Music"),
    ("chrome", "Chrome"),
    ("msedge", "Edge"),
    ("brave", "Brave"),
    ("firefox", "Firefox"),
    ("opera", "Opera"),
  ];
  for (needle, label) in known {
    if lower.contains(needle) {
      return label.to_string();
    }
  }
  readable_app_id(app_id)
}

/// Fallback label: the human-readable part of an AUMID / executable path.
fn readable_app_id(app_id: &str) -> String {
  let trimmed = app_id.trim();
  if trimmed.is_empty() {
    return "Unknown".to_string();
  }
  let file = trimmed
    .rsplit(|character| character == '\\' || character == '/')
    .next()
    .unwrap_or(trimmed);
  let after_bang = file.rsplit('!').next().unwrap_or(file);
  let no_ext = after_bang
    .strip_suffix(".exe")
    .or_else(|| after_bang.strip_suffix(".EXE"))
    .unwrap_or(after_bang);
  let base = no_ext.split('_').next().unwrap_or(no_ext);
  if base.is_empty() {
    trimmed.to_string()
  } else {
    base.to_string()
  }
}

/// Session priority: lower classes win while several apps are playing.
pub const SESSION_CLASS_MUSIC: u8 = 0;
pub const SESSION_CLASS_OTHER: u8 = 1;
pub const SESSION_CLASS_BROWSER: u8 = 2;

/// AUMID substrings (case-insensitive) that count as dedicated music apps.
pub const MUSIC_APPS: [&str; 8] = [
  "spotify",
  "applemusic",
  "itunes",
  "youtubemusic",
  "youtube music",
  "amazonmusic",
  "tidal",
  "deezer",
];

/// AUMID substrings (case-insensitive) that count as browsers. Browsers go
/// last because their SMTC entry is usually a tab, not a dedicated player.
pub const BROWSER_APPS: [&str; 7] = [
  "chrome",
  "msedge",
  "edge",
  "brave",
  "firefox",
  "opera",
  "vivaldi",
];

/// Browser tabs are not music apps unless SMTC reports an album. One place to
/// turn the heuristic off if it proves too eager.
pub const BROWSER_ALBUM_HEURISTIC: bool = true;

/// 0 = music app, 1 = other, 2 = browser.
pub fn session_class(app_id: &str) -> u8 {
  let lower = app_id.to_ascii_lowercase();
  if MUSIC_APPS.iter().any(|needle| lower.contains(needle)) {
    SESSION_CLASS_MUSIC
  } else if BROWSER_APPS.iter().any(|needle| lower.contains(needle)) {
    SESSION_CLASS_BROWSER
  } else {
    SESSION_CLASS_OTHER
  }
}

/// True for a browser-owned SMTC session. Browser media stays out of the
/// compact bar unless the person enables the browser-media setting.
pub fn is_browser(app_id: &str) -> bool {
  session_class(app_id) == SESSION_CLASS_BROWSER
}

/// Pure compact-bar gate: dedicated music apps always qualify, browsers only
/// with a non-empty album title, and other sessions never do.
pub fn is_music_app(app_id: &str, album_title: Option<&str>) -> bool {
  match session_class(app_id) {
    SESSION_CLASS_MUSIC => true,
    SESSION_CLASS_BROWSER => {
      BROWSER_ALBUM_HEURISTIC && album_title.is_some_and(|album| !album.trim().is_empty())
    }
    _ => false,
  }
}

/// One SMTC session as seen by the pure chooser. `key` is the app ID, or
/// `app-id#index` when two sessions share an AUMID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
  pub key: String,
  pub app_id: String,
  pub playing: bool,
  pub system_current: bool,
}

/// What the poll thread remembers about a session between ticks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SessionTrack {
  /// When it was first seen playing in the current playing stretch.
  pub playing_since: Option<i64>,
  /// Last time it was seen playing (kept while paused for the fallback).
  pub last_playing_at: Option<i64>,
}

/// Per-session bookkeeping, pruned as sessions disappear.
#[derive(Debug, Default, Clone)]
pub struct SessionHistory {
  entries: std::collections::BTreeMap<String, SessionTrack>,
}

impl SessionHistory {
  /// Updates every session that currently exists and drops vanished ones.
  pub fn observe(&mut self, sessions: &[SessionInfo], now_ms: i64) {
    let mut next = std::collections::BTreeMap::new();
    for session in sessions {
      let mut track = self.entries.get(&session.key).copied().unwrap_or_default();
      if session.playing {
        track.playing_since.get_or_insert(now_ms);
        track.last_playing_at = Some(now_ms);
      } else {
        track.playing_since = None;
      }
      next.insert(session.key.clone(), track);
    }
    self.entries = next;
  }

  pub fn track(&self, key: &str) -> SessionTrack {
    self.entries.get(key).copied().unwrap_or_default()
  }
}

/// Why the chooser picked a session (for the switch log).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceReason {
  PlayingLowestClass,
  PlayingEarliest,
  PlayingSystemCurrent,
  PausedMostRecent,
  SystemCurrent,
}

impl ChoiceReason {
  pub fn as_str(self) -> &'static str {
    match self {
      ChoiceReason::PlayingLowestClass => "playing:lowest-class",
      ChoiceReason::PlayingEarliest => "playing:earliest",
      ChoiceReason::PlayingSystemCurrent => "playing:system-current",
      ChoiceReason::PausedMostRecent => "paused:most-recent",
      ChoiceReason::SystemCurrent => "paused:system-current",
    }
  }
}

/// Picks the session to display.
///
/// Playing sessions win, ordered by class (music, other, browser) and then by
/// how long they have been playing; ties prefer the system's current session,
/// then the `GetSessions()` order. With nothing playing, the most recently
/// playing session is shown, then the system's current session, then nothing.
pub fn choose_candidate<'a>(
  sessions: &'a [SessionInfo],
  history: &SessionHistory,
) -> Option<(&'a SessionInfo, ChoiceReason)> {
  let playing: Vec<&SessionInfo> = sessions.iter().filter(|session| session.playing).collect();

  if !playing.is_empty() {
    let best_class = playing
      .iter()
      .map(|session| session_class(&session.app_id))
      .min()
      .unwrap_or(SESSION_CLASS_OTHER);
    let mut candidates: Vec<&SessionInfo> = playing
      .into_iter()
      .filter(|session| session_class(&session.app_id) == best_class)
      .collect();

    if candidates.len() == 1 {
      return Some((candidates[0], ChoiceReason::PlayingLowestClass));
    }

    let earliest = candidates
      .iter()
      .filter_map(|session| history.track(&session.key).playing_since)
      .min();
    if let Some(earliest) = earliest {
      candidates.retain(|session| history.track(&session.key).playing_since == Some(earliest));
      if candidates.len() == 1 {
        return Some((candidates[0], ChoiceReason::PlayingEarliest));
      }
    }

    if let Some(current) = candidates.iter().find(|session| session.system_current) {
      return Some((current, ChoiceReason::PlayingSystemCurrent));
    }
    return Some((candidates[0], ChoiceReason::PlayingEarliest));
  }

  let mut paused: Vec<&SessionInfo> = sessions
    .iter()
    .filter(|session| history.track(&session.key).last_playing_at.is_some())
    .collect();
  if !paused.is_empty() {
    let latest = paused
      .iter()
      .filter_map(|session| history.track(&session.key).last_playing_at)
      .max();
    if let Some(latest) = latest {
      paused.retain(|session| history.track(&session.key).last_playing_at == Some(latest));
      if let Some(current) = paused.iter().find(|session| session.system_current) {
        return Some((current, ChoiceReason::PausedMostRecent));
      }
      return Some((paused[0], ChoiceReason::PausedMostRecent));
    }
  }

  sessions
    .iter()
    .find(|session| session.system_current)
    .map(|session| (session, ChoiceReason::SystemCurrent))
}

/// True when `FLOAT_DEBUG=1` (or `true`) asks for the verbose media logs.
pub fn debug_enabled() -> bool {
  std::env::var("FLOAT_DEBUG")
    .map(|value| {
      let value = value.trim();
      value == "1" || value.eq_ignore_ascii_case("true")
    })
    .unwrap_or(false)
}

/// Image formats recognised from the thumbnail's leading bytes. SMTC's
/// `ContentType()` is unreliable, so it is never used to build the data URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtFormat {
  Png,
  Jpeg,
  Gif,
  Bmp,
  WebP,
}

impl ArtFormat {
  /// MIME type of the bytes as they will be embedded in the data URL.
  pub fn mime(self) -> &'static str {
    match self {
      Self::Png => "image/png",
      Self::Jpeg => "image/jpeg",
      Self::Gif => "image/gif",
      Self::Bmp => "image/bmp",
      Self::WebP => "image/webp",
    }
  }

  /// PNG and JPEG can be embedded verbatim; other formats are re-encoded.
  pub fn is_native(self) -> bool {
    matches!(self, Self::Png | Self::Jpeg)
  }
}

/// Sniffs the thumbnail format from its magic bytes. `None` means unknown.
pub fn sniff_art_format(bytes: &[u8]) -> Option<ArtFormat> {
  if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
    return Some(ArtFormat::Png);
  }
  if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
    return Some(ArtFormat::Jpeg);
  }
  if bytes.starts_with(b"GIF8") {
    return Some(ArtFormat::Gif);
  }
  if bytes.starts_with(b"BM") {
    return Some(ArtFormat::Bmp);
  }
  if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
    return Some(ArtFormat::WebP);
  }
  None
}

/// Album-art cache identity: selected session + title + artist + album.
/// A new key means new art; including the session prevents art from one
/// window/session being attached to another with the same track metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtKey {
  pub session: String,
  pub title: String,
  pub artist: String,
  pub album: String,
}

impl ArtKey {
  pub fn track_key(&self) -> String {
    format!("{}|{}|{}", self.title, self.artist, self.album)
  }
}

/// Decodes `bytes` (any format the image crate can read), shrinks anything
/// over 256 px (longest side) and re-encodes it as JPEG quality 85. Returns
/// `None` when the bytes cannot be decoded.
pub fn downscale_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
  let image = image::load_from_memory(bytes).ok()?;
  let thumbnail = if image.width() > ART_MAX_DIMENSION || image.height() > ART_MAX_DIMENSION {
    image.thumbnail(ART_MAX_DIMENSION, ART_MAX_DIMENSION)
  } else {
    image
  };
  let rgb = thumbnail.to_rgb8();
  let (width, height) = rgb.dimensions();
  let mut output = Vec::new();
  image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, ART_JPEG_QUALITY)
    .write_image(rgb.as_raw(), width, height, image::ExtendedColorType::Rgb8)
    .ok()?;
  Some(output)
}

/// Last resort for bytes with no recognisable magic header: decode them and
/// re-encode as PNG. `None` means the bytes are not a decodable image.
pub fn reencode_png(bytes: &[u8]) -> Option<Vec<u8>> {
  let image = image::load_from_memory(bytes).ok()?;
  let mut output = Vec::new();
  image
    .write_to(&mut std::io::Cursor::new(&mut output), image::ImageFormat::Png)
    .ok()?;
  Some(output)
}

const BASE64_ALPHABET: &[u8; 64] =
  b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Tiny base64 encoder (no new dependency for one data URL).
pub fn base64_encode(input: &[u8]) -> String {
  let mut output = String::with_capacity(input.len().div_ceil(3) * 4);
  for chunk in input.chunks(3) {
    let first = chunk[0] as u32;
    let second = *chunk.get(1).unwrap_or(&0) as u32;
    let third = *chunk.get(2).unwrap_or(&0) as u32;
    let combined = (first << 16) | (second << 8) | third;

    output.push(BASE64_ALPHABET[((combined >> 18) & 63) as usize] as char);
    output.push(BASE64_ALPHABET[((combined >> 12) & 63) as usize] as char);
    output.push(if chunk.len() > 1 {
      BASE64_ALPHABET[((combined >> 6) & 63) as usize] as char
    } else {
      '='
    });
    output.push(if chunk.len() > 2 {
      BASE64_ALPHABET[(combined & 63) as usize] as char
    } else {
      '='
    });
  }
  output
}

/// Exact data URL shape the webview expects: `data:<mime>;base64,<data>`.
pub fn art_data_url(mime: &str, bytes: &[u8]) -> String {
  format!("data:{mime};base64,{}", base64_encode(bytes))
}

/// Platform boundary for one artwork retrieval. The Windows implementation in
/// `imp` wraps SMTC; tests use a scripted fake. `fetch_properties(true)` may
/// reuse the properties already read for the current snapshot, while `false`
/// must fetch fresh properties from the session (late-arrival retries).
pub trait ArtIo {
  type Properties;
  type Thumbnail;
  type Stream;

  fn fetch_properties(&mut self, prefer_initial: bool) -> Result<Self::Properties, String>;
  fn thumbnail(&mut self, properties: &Self::Properties) -> Result<Self::Thumbnail, String>;
  fn open_stream(&mut self, thumbnail: Self::Thumbnail) -> Result<Self::Stream, String>;
  fn stream_size(&self, stream: &Self::Stream) -> Result<u64, String>;
  fn content_type(&self, stream: &Self::Stream) -> String;
  fn read_chunk(&mut self, stream: &mut Self::Stream, max_bytes: u32) -> Result<Vec<u8>, String>;

  /// Cheap signature of the session's current thumbnail (stream size and
  /// content type), used during the bounded post-activation verification
  /// window to notice a placeholder/transient thumbnail being replaced
  /// without repeatedly downloading the full image. `Ok(None)` means no
  /// thumbnail reference is currently exposed.
  fn probe_art_signature(
    &mut self,
    _prefer_initial: bool,
  ) -> Result<Option<ArtSignature>, String> {
    Ok(None)
  }

  /// Cheap presence probe used after the retry window is exhausted. It never
  /// opens the thumbnail stream.
  fn probe_thumbnail(&mut self, prefer_initial: bool) -> Result<bool, String> {
    let properties = self.fetch_properties(prefer_initial)?;
    Ok(self.thumbnail(&properties).is_ok())
  }
}

/// Lightweight identity of the thumbnail stream currently exposed by SMTC.
/// Comparing this catches Apple Music's placeholder -> real cover swap
/// without reading or hashing the image on every verification probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtSignature {
  pub expected_bytes: u64,
  pub content_type: String,
}

#[derive(Debug, Default)]
struct ArtAttemptOutcome {
  retry: u32,
  properties_ok: bool,
  thumbnail_present: bool,
  opened: bool,
  expected_bytes: u64,
  read_bytes: usize,
  content_type: String,
  format: Option<ArtFormat>,
  conversion: String,
  data_url_len: usize,
  url: Option<String>,
  failure: Option<String>,
  /// Transient failures (I/O, truncated stream, missing data) may be retried
  /// after an exhausted window on playback resume; invalid/undecodable bytes
  /// are permanent.
  retryable: bool,
}

impl ArtAttemptOutcome {
  /// Structured one-line diagnostic for an attempt. Deliberately contains only
  /// metadata and lengths, never the image bytes or the base64 data URL.
  fn diagnostic_line(&self, key: &ArtKey) -> String {
    let sniffed = self.format.map(ArtFormat::mime).unwrap_or("unknown");
    let conversion = if self.conversion.is_empty() {
      "none"
    } else {
      self.conversion.as_str()
    };
    let result = if self.url.is_some() { "ok" } else { "null" };
    let reason = self.failure.as_deref().unwrap_or("");
    format!(
      "media: art session={:?} title={:?} artist={:?} key={:?} retry={} properties_ok={} thumbnail={} opened={} expected_bytes={} read_bytes={} contentType={:?} sniffed={:?} conversion={:?} data-url-len={} result={} reason={:?}",
      key.session,
      key.title,
      key.artist,
      key.track_key(),
      self.retry,
      self.properties_ok,
      self.thumbnail_present,
      self.opened,
      self.expected_bytes,
      self.read_bytes,
      self.content_type,
      sniffed,
      conversion,
      self.data_url_len,
      result,
      reason
    )
  }

  fn stale_line(&self, key: &ArtKey, discard_reason: &str) -> String {
    let result = if self.url.is_some() { "ok" } else { "null" };
    format!(
      "media: art session={:?} title={:?} artist={:?} key={:?} retry={} discarded=true discard_reason={:?} data-url-len={} result={}",
      key.session,
      key.title,
      key.artist,
      key.track_key(),
      self.retry,
      discard_reason,
      self.data_url_len,
      result
    )
  }
}

#[derive(Debug)]
struct PreparedArt {
  bytes: Vec<u8>,
  mime: &'static str,
  conversion: &'static str,
}

/// Validates and normalises thumbnail bytes. Native PNG/JPEG are embedded
/// verbatim only after a decode check succeeds, so truncated or corrupt bytes
/// can never be cached as artwork. Everything else is re-encoded.
fn prepare_art(bytes: &[u8], format: Option<ArtFormat>) -> Result<PreparedArt, String> {
  let length = bytes.len() as u64;
  match format {
    Some(fmt) if fmt.is_native() => {
      if length > ART_DOWNSCALE_BYTES {
        if let Some(jpeg) = downscale_jpeg(bytes) {
          return Ok(PreparedArt {
            bytes: jpeg,
            mime: "image/jpeg",
            conversion: "downscaled-jpeg",
          });
        }
        if length < ART_MAX_ORIGINAL_BYTES && image::load_from_memory(bytes).is_ok() {
          return Ok(PreparedArt {
            bytes: bytes.to_vec(),
            mime: fmt.mime(),
            conversion: "verbatim-downscale-failed",
          });
        }
        Err(format!(
          "decode-or-downscale-failed format={} bytes={length}",
          fmt.mime()
        ))
      } else if image::load_from_memory(bytes).is_ok() {
        Ok(PreparedArt {
          bytes: bytes.to_vec(),
          mime: fmt.mime(),
          conversion: "verbatim",
        })
      } else {
        Err(format!("decode-failed format={} bytes={length}", fmt.mime()))
      }
    }
    Some(fmt) => match downscale_jpeg(bytes) {
      Some(jpeg) => Ok(PreparedArt {
        bytes: jpeg,
        mime: "image/jpeg",
        conversion: "reencoded-jpeg",
      }),
      None => Err(format!(
        "decode-or-reencode-failed format={} bytes={length}",
        fmt.mime()
      )),
    },
    None => match reencode_png(bytes) {
      Some(png) => Ok(PreparedArt {
        bytes: png,
        mime: "image/png",
        conversion: "reencoded-png",
      }),
      None => Err(format!("unrecognised-bytes-undecodable bytes={length}")),
    },
  }
}

fn finish_art_attempt(key: &ArtKey, outcome: ArtAttemptOutcome, debug: bool) -> ArtAttemptOutcome {
  if debug {
    log::info!("{}", outcome.diagnostic_line(key));
  }
  outcome
}

/// One complete art attempt with stage-by-stage failure classification and
/// structured diagnostics (never logging the base64/data URL payload).
fn art_attempt<S: ArtIo>(
  io: &mut S,
  prefer_initial: bool,
  key: &ArtKey,
  retry: u32,
  debug: bool,
) -> ArtAttemptOutcome {
  let mut outcome = ArtAttemptOutcome {
    retry: retry,
    retryable: true,
    ..Default::default()
  };

  let properties = match io.fetch_properties(prefer_initial) {
    Ok(properties) => {
      outcome.properties_ok = true;
      properties
    }
    Err(err) => {
      outcome.failure = Some(format!("properties: {err}"));
      return finish_art_attempt(key, outcome, debug);
    }
  };

  let thumbnail = match io.thumbnail(&properties) {
    Ok(thumbnail) => {
      outcome.thumbnail_present = true;
      thumbnail
    }
    Err(err) => {
      outcome.failure = Some(format!("thumbnail: {err}"));
      return finish_art_attempt(key, outcome, debug);
    }
  };

  let mut stream = match io.open_stream(thumbnail) {
    Ok(stream) => {
      outcome.opened = true;
      stream
    }
    Err(err) => {
      outcome.failure = Some(format!("open: {err}"));
      return finish_art_attempt(key, outcome, debug);
    }
  };

  let expected = match io.stream_size(&stream) {
    Ok(size) => size,
    Err(err) => {
      outcome.failure = Some(format!("size: {err}"));
      return finish_art_attempt(key, outcome, debug);
    }
  };
  outcome.expected_bytes = expected;
  outcome.content_type = io.content_type(&stream);
  if expected == 0 {
    outcome.failure = Some("empty-stream".into());
    return finish_art_attempt(key, outcome, debug);
  }
  if expected > ART_MAX_STREAM_BYTES {
    outcome.failure = Some(format!(
      "stream-too-large expected={expected} limit={ART_MAX_STREAM_BYTES}"
    ));
    return finish_art_attempt(key, outcome, debug);
  }

  let mut bytes = Vec::with_capacity(expected as usize);
  let mut read_error: Option<String> = None;
  while (bytes.len() as u64) < expected {
    let remaining = expected - bytes.len() as u64;
    let max_bytes = remaining.min(u32::MAX as u64) as u32;
    match io.read_chunk(&mut stream, max_bytes) {
      Ok(chunk) if chunk.is_empty() => break,
      Ok(chunk) => bytes.extend_from_slice(&chunk),
      Err(err) => {
        read_error = Some(format!("read: {err}"));
        break;
      }
    }
  }
  outcome.read_bytes = bytes.len();

  if let Some(err) = read_error {
    outcome.failure = Some(err);
    return finish_art_attempt(key, outcome, debug);
  }
  if bytes.is_empty() {
    outcome.failure = Some("empty-read".into());
    return finish_art_attempt(key, outcome, debug);
  }
  if (bytes.len() as u64) < expected {
    outcome.failure = Some(format!(
      "truncated-stream expected={expected} read={}",
      bytes.len()
    ));
    return finish_art_attempt(key, outcome, debug);
  }

  outcome.format = sniff_art_format(&bytes);
  match prepare_art(&bytes, outcome.format) {
    Ok(prepared) => {
      outcome.conversion = format!(
        "{} output_bytes={}",
        prepared.conversion,
        prepared.bytes.len()
      );
      let url = art_data_url(prepared.mime, &prepared.bytes);
      outcome.data_url_len = url.len();
      outcome.url = Some(url);
    }
    Err(reason) => {
      outcome.failure = Some(reason);
      outcome.retryable = false;
    }
  }

  finish_art_attempt(key, outcome, debug)
}

/// Album-art cache and retry state. Retry time only advances while the track
/// is playing, so a paused/buffering track cannot burn the 15 s retry window.
/// After the window is exhausted, a single new attempt is allowed if SMTC
/// later starts exposing a thumbnail reference where none existed before.
///
/// A first successful attempt is also kept under a bounded verification
/// window: Apple Music can briefly expose a placeholder thumbnail while the
/// real cover is still loading, then swap the thumbnail without changing the
/// track metadata. The verification probe compares the thumbnail stream
/// signature at the same retry cadence and refreshes only when it changes.
#[derive(Default)]
pub struct ArtCache {
  key: Option<ArtKey>,
  generation: u64,
  url: Option<String>,
  signature: Option<ArtSignature>,
  verifying: bool,
  next_verify: Option<Instant>,
  attempts: u32,
  retry_elapsed: Duration,
  last_seen: Option<Instant>,
  last_playing: bool,
  next_retry: Option<Instant>,
  exhausted: bool,
  last_thumbnail_present: Option<bool>,
  last_retryable: bool,
  resume_retry_used: bool,
}

impl ArtCache {
  fn activate(&mut self, key: &ArtKey, now: Instant, playing: bool) -> u64 {
    if self.key.as_ref() != Some(key) {
      self.key = Some(key.clone());
      self.generation = self.generation.wrapping_add(1);
      self.url = None;
      self.signature = None;
      self.verifying = false;
      self.next_verify = None;
      self.attempts = 0;
      self.retry_elapsed = Duration::ZERO;
      self.last_seen = Some(now);
      self.last_playing = playing;
      self.next_retry = None;
      self.exhausted = false;
      self.last_thumbnail_present = None;
      self.last_retryable = false;
      self.resume_retry_used = false;
    }
    self.generation
  }

  fn advance(&mut self, now: Instant, playing: bool) {
    if let Some(last) = self.last_seen {
      let delta = now.saturating_duration_since(last);
      // Only time between two playing observations counts toward the retry
      // window. A pause (or a long gap while paused) must not burn it.
      if playing && self.last_playing && !self.exhausted {
        self.retry_elapsed = self.retry_elapsed.saturating_add(delta);
      }
    }
    self.last_seen = Some(now);
    self.last_playing = playing;
  }

  fn apply_attempt(
    &mut self,
    key: &ArtKey,
    generation: u64,
    outcome: &ArtAttemptOutcome,
    debug: bool,
  ) -> Option<String> {
    if self.generation != generation || self.key.as_ref() != Some(key) {
      if debug {
        log::info!(
          "{}",
          outcome.stale_line(key, "track-or-session-changed")
        );
      }
      return None;
    }

    if outcome.properties_ok {
      self.last_thumbnail_present = Some(outcome.thumbnail_present);
    }
    self.last_retryable = outcome.retryable;
    if let Some(url) = &outcome.url {
      if self.url.is_none() {
        // Start the verification window from the first usable artwork, not
        // from earlier missing-thumbnail retries.
        self.retry_elapsed = Duration::ZERO;
      }
      self.url = Some(url.clone());
      self.signature = Some(ArtSignature {
        expected_bytes: outcome.expected_bytes,
        content_type: outcome.content_type.clone(),
      });
      self.verifying = true;
      self.next_verify = self.last_seen.map(|seen| seen + ART_RETRY_INTERVAL);
      self.next_retry = None;
      self.exhausted = false;
      return Some(url.clone());
    }
    None
  }
}

/// Returns the current artwork data URL, attempting/retrying as needed.
fn art_for<S: ArtIo>(
  io: &mut S,
  key: &ArtKey,
  playing: bool,
  now: Instant,
  cache: &mut ArtCache,
  debug: bool,
) -> Option<String> {
  if cache.key.as_ref() != Some(key) {
    let generation = cache.activate(key, now, playing);
    cache.attempts = 1;
    if debug {
      log::info!(
        "media: initial_art_attempt at_ms={} session={:?} title={:?} artist={:?} album={:?} key={:?} attempt=1 playing={}",
        unix_now().0,
        key.session,
        key.title,
        key.artist,
        key.album,
        key.track_key(),
        playing
      );
    }
    let outcome = art_attempt(io, true, key, 1, debug);
    let result = cache.apply_attempt(key, generation, &outcome, debug);
    if result.is_none() {
      cache.retry_elapsed = Duration::ZERO;
      cache.next_retry = Some(now + ART_RETRY_INTERVAL);
      if debug {
        log::info!(
          "media: retry_scheduled at_ms={} session={:?} title={:?} artist={:?} key={:?} attempt={} next_retry_in_ms={} reason={:?}",
          unix_now().0,
          key.session,
          key.title,
          key.artist,
          key.track_key(),
          cache.attempts,
          ART_RETRY_INTERVAL.as_millis(),
          "initial-art-unavailable"
        );
      }
    }
    return result;
  }

  let generation = cache.generation;
  let resumed = playing && !cache.last_playing;
  cache.advance(now, playing);

  if let Some(url) = cache.url.clone() {
    if !cache.verifying {
      return Some(url);
    }
    if cache.retry_elapsed >= ART_RETRY_WINDOW {
      cache.verifying = false;
      cache.next_verify = None;
      if debug {
        log::info!(
          "media: artwork_verification_done at_ms={} session={:?} title={:?} artist={:?} key={:?} attempts={} reason={:?}",
          unix_now().0,
          key.session,
          key.title,
          key.artist,
          key.track_key(),
          cache.attempts,
          "verification-window-elapsed"
        );
      }
      return Some(url);
    }
    if !playing {
      return Some(url);
    }
    if cache.next_verify.is_some_and(|at| now < at) {
      return Some(url);
    }
    cache.next_verify = Some(now + ART_RETRY_INTERVAL);
    match io.probe_art_signature(false) {
      Ok(Some(signature)) if cache.signature.as_ref() != Some(&signature) => {
        if debug {
          let previous = cache.signature.as_ref();
          log::info!(
            "media: thumbnail_became_available at_ms={} session={:?} title={:?} artist={:?} key={:?} prev_bytes={} new_bytes={} prev_content_type={:?} new_content_type={:?} trigger={:?}",
            unix_now().0,
            key.session,
            key.title,
            key.artist,
            key.track_key(),
            previous.map(|value| value.expected_bytes).unwrap_or(0),
            signature.expected_bytes,
            previous
              .map(|value| value.content_type.as_str())
              .unwrap_or(""),
            signature.content_type,
            "thumbnail-signature-changed"
          );
        }
        cache.attempts += 1;
        let retry = cache.attempts;
        let outcome = art_attempt(io, false, key, retry, debug);
        let updated = cache.apply_attempt(key, generation, &outcome, debug);
        if let Some(new_url) = updated {
          if new_url != url && debug {
            log::info!(
              "media: artwork_updated at_ms={} session={:?} title={:?} artist={:?} key={:?} attempt={} artwork_only=true old_url_len={} new_url_len={}",
              unix_now().0,
              key.session,
              key.title,
              key.artist,
              key.track_key(),
              retry,
              url.len(),
              new_url.len()
            );
          }
          return Some(new_url);
        }
        cache.next_verify = Some(now + ART_RETRY_INTERVAL);
        if debug {
          log::info!(
            "media: artwork_update_failed at_ms={} session={:?} title={:?} artist={:?} key={:?} attempt={} keeping_cached=true",
            unix_now().0,
            key.session,
            key.title,
            key.artist,
            key.track_key(),
            retry
          );
        }
        return cache.url.clone().or(Some(url));
      }
      Ok(_) => Some(url),
      Err(err) => {
        if debug {
          log::info!(
            "media: art_signature_probe at_ms={} session={:?} title={:?} artist={:?} key={:?} result=err error={:?} keeping_cached=true",
            unix_now().0,
            key.session,
            key.title,
            key.artist,
            key.track_key(),
            err
          );
        }
        Some(url)
      }
    }
  } else {
    if playing && !cache.exhausted && cache.retry_elapsed >= ART_RETRY_WINDOW {
      cache.exhausted = true;
      cache.next_retry = None;
      if debug {
        log::info!(
          "media: art session={:?} title={:?} artist={:?} key={:?} retry=exhausted attempts={} reason={:?} at_ms={}",
          key.session,
          key.title,
          key.artist,
          key.track_key(),
          cache.attempts,
          "retry-window-exhausted",
          unix_now().0
        );
      }
    }
    if !playing {
      return None;
    }

    if cache.exhausted {
      // No more timed polling. But a fresh snapshot property can still reveal
      // that a previously absent thumbnail became available later (e.g. Apple
      // Music populated it after a network/cache delay), and resuming playback
      // gets one bounded retry for transients that outlasted the window.
      let probe = io.probe_thumbnail(true);
      match &probe {
        Ok(present) => {
          if debug {
            log::info!(
              "media: presence_probe at_ms={} session={:?} title={:?} artist={:?} key={:?} present={} attempts={}",
              unix_now().0,
              key.session,
              key.title,
              key.artist,
              key.track_key(),
              present,
              cache.attempts
            );
          }
        }
        Err(err) => {
          if debug {
            log::info!(
              "media: presence_probe at_ms={} session={:?} title={:?} artist={:?} key={:?} result=err error={:?}",
              unix_now().0,
              key.session,
              key.title,
              key.artist,
              key.track_key(),
              err
            );
          }
        }
      }
      if let Ok(present) = probe {
        let was_present = cache.last_thumbnail_present;
        cache.last_thumbnail_present = Some(present);
        let new_reference = present && was_present != Some(true);
        let resume_retry =
          present && resumed && cache.last_retryable && !cache.resume_retry_used;
        if new_reference || resume_retry {
          cache.resume_retry_used = true;
          cache.attempts += 1;
          let retry = cache.attempts;
          if debug {
            log::info!(
              "media: initial_art_retry at_ms={} session={:?} title={:?} artist={:?} key={:?} attempt={} trigger={:?}",
              unix_now().0,
              key.session,
              key.title,
              key.artist,
              key.track_key(),
              retry,
              if new_reference {
                "thumbnail-became-available"
              } else {
                "playback-resumed"
              }
            );
          }
          let outcome = art_attempt(io, false, key, retry, debug);
          return cache.apply_attempt(key, generation, &outcome, debug);
        }
      }
      return None;
    }

    if cache.next_retry.is_some_and(|at| now < at) {
      return None;
    }
    cache.next_retry = Some(now + ART_RETRY_INTERVAL);
    cache.attempts += 1;
    let retry = cache.attempts;
    if debug {
      log::info!(
        "media: initial_art_retry at_ms={} session={:?} title={:?} artist={:?} key={:?} attempt={} trigger={:?} next_retry_in_ms={}",
        unix_now().0,
        key.session,
        key.title,
        key.artist,
        key.track_key(),
        retry,
        "scheduled-retry",
        ART_RETRY_INTERVAL.as_millis()
      );
    }
    let outcome = art_attempt(io, false, key, retry, debug);
    let result = cache.apply_attempt(key, generation, &outcome, debug);
    if result.is_none() && debug {
      log::info!(
        "media: retry_scheduled at_ms={} session={:?} title={:?} artist={:?} key={:?} attempt={} next_retry_in_ms={} reason={:?}",
        unix_now().0,
        key.session,
        key.title,
        key.artist,
        key.track_key(),
        cache.attempts,
        ART_RETRY_INTERVAL.as_millis(),
        "retry-failed"
      );
    }
    result
  }
}

/// Unix milliseconds and WinRT ticks (100 ns since 1601-01-01 UTC) from the
/// same instant.
pub fn unix_now() -> (i64, i64) {
  match SystemTime::now().duration_since(UNIX_EPOCH) {
    Ok(duration) => {
      let seconds = duration.as_secs() as i64;
      let nanos = duration.subsec_nanos() as i64;
      (
        seconds * 1_000 + nanos / 1_000_000,
        (seconds + 11_644_473_600) * 10_000_000 + nanos / 100,
      )
    }
    Err(_) => (0, 0),
  }
}

/// Corrects `TimelineProperties::Position()`, which is only a snapshot taken at
/// `LastUpdatedTime()`. While playing, advance it by the elapsed wall time
/// scaled by `playback_rate`. Zero/future timestamps are ignored, and the
/// result is clamped to the track duration when one is known.
pub fn corrected_position_ticks(
  snapshot_ticks: i64,
  last_updated_ticks: i64,
  now_ticks: i64,
  playback_rate: f64,
  playing: bool,
  duration_ticks: Option<i64>,
) -> i64 {
  let adjusted = if playing && last_updated_ticks > 0 && now_ticks >= last_updated_ticks {
    let rate = if playback_rate.is_finite() {
      playback_rate
    } else {
      1.0
    };
    let elapsed = (now_ticks - last_updated_ticks) as f64;
    snapshot_ticks.saturating_add((elapsed * rate).round() as i64)
  } else {
    snapshot_ticks
  };

  match duration_ticks {
    Some(duration) if duration > 0 => adjusted.clamp(0, duration),
    _ => adjusted.max(0),
  }
}

/// Position the UI is currently showing, from the last emitted payload.
pub fn projected_position_ms(snapshot: &MediaSnapshot, now_ms: i64) -> i64 {
  let projected = if snapshot.playing {
    let elapsed = (now_ms - snapshot.captured_at_ms).max(0);
    let delta = (elapsed as f64 * snapshot.playback_rate).round() as i64;
    snapshot.position_ms.saturating_add(delta)
  } else {
    snapshot.position_ms
  };

  match snapshot.duration_ms {
    Some(duration) if duration > 0 => projected.clamp(0, duration),
    _ => projected.max(0),
  }
}

/// True when the real position is far enough from what the UI projects that a
/// fresh `media-state` is needed (a seek that did not change the track/status).
pub fn needs_resync(previous: &MediaSnapshot, current: &MediaSnapshot, now_ms: i64) -> bool {
  (projected_position_ms(previous, now_ms) - current.position_ms).abs() > RESYNC_THRESHOLD_MS
}

#[cfg(target_os = "windows")]
mod imp {
  use super::{
    art_for, choose_candidate, corrected_position_ticks, debug_enabled, is_artwork_only_update,
    is_browser, is_music_app, session_class, source_label, ticks_to_ms, track_duration_ms,
    unix_now, ArtCache, ArtIo, ArtKey, ArtSignature, ChoiceReason, CommandMessage, LastState,
    MediaCommand, MediaSnapshot, MediaState, SessionHistory, SessionInfo, BROWSER_ALBUM_HEURISTIC,
    FAST_POLL_INTERVAL, FAST_POLL_WINDOW, POLL_INTERVAL, SESSION_CLASS_BROWSER,
  };
  use std::collections::{HashMap, HashSet};
  use std::sync::mpsc::{Receiver, RecvTimeoutError};
  use std::sync::Arc;
  use std::time::{Duration, Instant};
  use tauri::Emitter;
  use windows::core::Result as WinResult;
  use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
  };
  use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
  use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

  type Manager = GlobalSystemMediaTransportControlsSessionManager;
  type Session = GlobalSystemMediaTransportControlsSession;

  struct WinArtIo<'a> {
    session: &'a Session,
    initial: Option<GlobalSystemMediaTransportControlsSessionMediaProperties>,
  }

  struct WinArtStream {
    reader: DataReader,
    size: u64,
    content_type: String,
  }

  impl ArtIo for WinArtIo<'_> {
    type Properties = GlobalSystemMediaTransportControlsSessionMediaProperties;
    type Thumbnail = IRandomAccessStreamReference;
    type Stream = WinArtStream;

    fn fetch_properties(&mut self, prefer_initial: bool) -> Result<Self::Properties, String> {
      if prefer_initial {
        if let Some(properties) = self.initial.take() {
          return Ok(properties);
        }
      }
      self
        .session
        .TryGetMediaPropertiesAsync()
        .and_then(|operation| operation.join())
        .map_err(|err| err.to_string())
    }

    fn thumbnail(&mut self, properties: &Self::Properties) -> Result<Self::Thumbnail, String> {
      properties.Thumbnail().map_err(|err| err.to_string())
    }

    fn open_stream(&mut self, thumbnail: Self::Thumbnail) -> Result<Self::Stream, String> {
      let stream = thumbnail
        .OpenReadAsync()
        .and_then(|operation| operation.join())
        .map_err(|err| format!("OpenReadAsync: {err}"))?;
      let size = stream
        .Size()
        .map_err(|err| format!("Size: {err}"))? as u64;
      let content_type = stream
        .ContentType()
        .map(|value| value.to_string())
        .unwrap_or_default();
      let input = stream
        .GetInputStreamAt(0)
        .map_err(|err| format!("GetInputStreamAt: {err}"))?;
      let reader = DataReader::CreateDataReader(&input)
        .map_err(|err| format!("CreateDataReader: {err}"))?;
      Ok(WinArtStream {
        reader,
        size,
        content_type,
      })
    }

    fn stream_size(&self, stream: &Self::Stream) -> Result<u64, String> {
      Ok(stream.size)
    }

    fn content_type(&self, stream: &Self::Stream) -> String {
      stream.content_type.clone()
    }

    fn probe_art_signature(
      &mut self,
      prefer_initial: bool,
    ) -> Result<Option<ArtSignature>, String> {
      let properties = self.fetch_properties(prefer_initial)?;
      let thumbnail = match self.thumbnail(&properties) {
        Ok(thumbnail) => thumbnail,
        Err(_) => return Ok(None),
      };
      let stream = thumbnail
        .OpenReadAsync()
        .and_then(|operation| operation.join())
        .map_err(|err| format!("OpenReadAsync: {err}"))?;
      let expected_bytes = stream
        .Size()
        .map_err(|err| format!("Size: {err}"))? as u64;
      let content_type = stream
        .ContentType()
        .map(|value| value.to_string())
        .unwrap_or_default();
      Ok(Some(ArtSignature {
        expected_bytes,
        content_type,
      }))
    }

    fn read_chunk(&mut self, stream: &mut Self::Stream, max_bytes: u32) -> Result<Vec<u8>, String> {
      let loaded = stream
        .reader
        .LoadAsync(max_bytes)
        .and_then(|operation| operation.join())
        .map_err(|err| format!("LoadAsync: {err}"))?;
      if loaded == 0 {
        return Ok(Vec::new());
      }
      let mut chunk = vec![0u8; loaded as usize];
      stream
        .reader
        .ReadBytes(&mut chunk)
        .map_err(|err| format!("ReadBytes: {err}"))?;
      Ok(chunk)
    }
  }

  struct Polled {
    key: Option<String>,
    app_id: Option<String>,
    class: u8,
    reason: Option<ChoiceReason>,
    snapshot: Option<MediaSnapshot>,
  }

  impl Polled {
    fn none() -> Self {
      Self {
        key: None,
        app_id: None,
        class: 0,
        reason: None,
        snapshot: None,
      }
    }
  }

  pub fn start(
    app: tauri::AppHandle,
    shared: Arc<MediaState>,
    commands: Receiver<CommandMessage>,
  ) {
    let spawned = std::thread::Builder::new()
      .name("float-media".into())
      .spawn(move || run(app, shared, commands));

    if let Err(err) = spawned {
      log::error!("media: failed to start poll thread: {err}");
    }
  }

  fn run(
    app: tauri::AppHandle,
    shared: Arc<MediaState>,
    commands: Receiver<CommandMessage>,
  ) {
    // SAFETY: this is the first WinRT call on this dedicated thread.
    if let Err(err) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
      log::error!("media: RoInitialize(MTA) failed: {err}");
      shared.publish(None);
      return;
    }

    log::info!(
      "media: SMTC polling every {} ms",
      POLL_INTERVAL.as_millis()
    );
    if debug_enabled() {
      log::info!("media: art diagnostics active (FLOAT_DEBUG=1)");
    }

    let mut manager: Option<Manager> = None;
    let mut art = ArtCache::default();
    let mut last = LastState::Uninitialized;
    let mut history = SessionHistory::default();
    let mut shown: Option<Session> = None;
    let mut shown_key: Option<String> = None;
    let mut tracked_identity: Option<(String, String, String, String)> = None;
    let mut logged_ids: HashSet<String> = HashSet::new();
    let mut last_debug: Option<Instant> = None;
    let mut manager_error_logged = false;
    let mut session_error_logged = false;
    let mut fast_until: Option<Instant> = None;

    loop {
      let polled = poll_once(
        &mut manager,
        &mut art,
        &mut history,
        &mut shown,
        &mut logged_ids,
        &mut last_debug,
        &mut manager_error_logged,
        &mut session_error_logged,
      );

      let now_ms = unix_now().0;
      let session_changed = polled.key != shown_key;
      if session_changed {
        let initial_selection = shown_key.is_none();
        match (&polled.key, &polled.app_id, polled.reason) {
          (Some(key), Some(app_id), Some(reason)) => log::info!(
            "media: switch -> {key} (app={app_id}, class={}, reason={})",
            polled.class,
            reason.as_str()
          ),
          _ => log::info!("media: switch -> none"),
        }
        if debug_enabled() {
          match (&polled.key, &polled.app_id, polled.reason) {
            (Some(key), Some(app_id), Some(reason)) => log::info!(
              "media: selected_music_session at_ms={} session={:?} app={:?} class={} playing={} reason={:?} initial={}",
              now_ms,
              key,
              app_id,
              polled.class,
              polled.snapshot.as_ref().map(|s| s.playing).unwrap_or(false),
              reason.as_str(),
              initial_selection
            ),
            _ => log::info!(
              "media: selected_music_session at_ms={} session=none initial={}",
              now_ms,
              initial_selection
            ),
          }
        }
        shown_key = polled.key.clone();
      }

      let identity = polled.snapshot.as_ref().map(|snapshot| {
        (
          polled.key.clone().unwrap_or_default(),
          snapshot.title.clone(),
          snapshot.artist.clone(),
          snapshot.album_title.clone().unwrap_or_default(),
        )
      });
      if identity != tracked_identity {
        if debug_enabled() {
          if let Some((key, title, artist, album)) = &identity {
            log::info!(
              "media: session_track_changed at_ms={} session={:?} title={:?} artist={:?} album={:?} playing={} metadata_result={:?} art_present={} art_url_len={}",
              now_ms,
              key,
              title,
              artist,
              album,
              polled.snapshot.as_ref().map(|s| s.playing).unwrap_or(false),
              "ok",
              polled
                .snapshot
                .as_ref()
                .and_then(|s| s.art_data_url.as_ref())
                .is_some(),
              polled
                .snapshot
                .as_ref()
                .and_then(|s| s.art_data_url.as_ref())
                .map(|u| u.len())
                .unwrap_or(0)
            );
          } else {
            log::info!(
              "media: session_track_changed at_ms={} session=none metadata_result={:?}",
              now_ms,
              "none"
            );
          }
        }
        tracked_identity = identity;
      }

      if last.changed(&polled.snapshot, now_ms, session_changed) {
        match &polled.snapshot {
          Some(snapshot) => log::info!(
            "media: state -> {} / {} [{}] playing={} rate={} position={}ms duration={:?}ms",
            snapshot.title,
            snapshot.artist,
            snapshot.source,
            snapshot.playing,
            snapshot.playback_rate,
            snapshot.position_ms,
            snapshot.duration_ms
          ),
          None => log::info!("media: state -> no session"),
        }

        let artwork_only = match (&last, &polled.snapshot) {
          (LastState::Session(previous), Some(current)) => {
            is_artwork_only_update(previous, current)
          }
          _ => false,
        };
        let emit_result = app.emit("media-state", polled.snapshot.clone());
        if debug_enabled() {
          match &polled.snapshot {
            Some(snapshot) => log::info!(
              "media: frontend_emission at_ms={} event={:?} session={:?} title={:?} artist={:?} playing={} captured_at_ms={} artwork_only={} has_art={} art_url_len={} emit_result={}",
              now_ms,
              "media-state",
              polled.key,
              snapshot.title,
              snapshot.artist,
              snapshot.playing,
              snapshot.captured_at_ms,
              artwork_only,
              snapshot.art_data_url.is_some(),
              snapshot.art_data_url.as_ref().map(|u| u.len()).unwrap_or(0),
              if emit_result.is_ok() { "ok" } else { "err" }
            ),
            None => log::info!(
              "media: frontend_emission at_ms={} event={:?} session={:?} artwork_only=false has_art=false emit_result={}",
              now_ms,
              "media-state",
              polled.key,
              if emit_result.is_ok() { "ok" } else { "err" }
            ),
          }
        }
        if let Err(err) = emit_result {
          log::warn!("media: failed to emit media-state: {err}");
        }
        last = match polled.snapshot.clone() {
          Some(snapshot) => LastState::Session(snapshot),
          None => LastState::NoSession,
        };
      }

      shared.publish(polled.snapshot);

      // Wait for the next poll or a command. Commands run on this thread; a
      // command shortens the next poll to 150 ms for 1.5 s.
      let interval = match fast_until {
        Some(until) if Instant::now() < until => FAST_POLL_INTERVAL,
        _ => {
          fast_until = None;
          POLL_INTERVAL
        }
      };
      let deadline = Instant::now() + interval;

      loop {
        let now = Instant::now();
        if now >= deadline {
          break;
        }
        match commands.recv_timeout(deadline - now) {
          Ok(message) => {
            let ok = handle_command(shown.as_ref(), message.command);
            let _ = message.reply.send(ok);
            fast_until = Some(Instant::now() + FAST_POLL_WINDOW);
            break;
          }
          Err(RecvTimeoutError::Timeout) => break,
          Err(RecvTimeoutError::Disconnected) => return,
        }
      }
    }
  }

  fn poll_once(
    manager: &mut Option<Manager>,
    art: &mut ArtCache,
    history: &mut SessionHistory,
    shown: &mut Option<Session>,
    logged_ids: &mut HashSet<String>,
    last_debug: &mut Option<Instant>,
    manager_error_logged: &mut bool,
    session_error_logged: &mut bool,
  ) -> Polled {
    if manager.is_none() {
      match Manager::RequestAsync().and_then(|operation| operation.join()) {
        Ok(value) => {
          *manager = Some(value);
          *manager_error_logged = false;
        }
        Err(err) => {
          if !*manager_error_logged {
            log::warn!("media: session manager unavailable: {err}");
            *manager_error_logged = true;
          }
          *shown = None;
          return Polled::none();
        }
      }
    }

    let Some(manager) = manager.as_ref() else {
      *shown = None;
      return Polled::none();
    };

    let (sessions, infos) = match enumerate_sessions(manager) {
      Ok(value) => value,
      Err(err) => {
        if !*session_error_logged {
          log::warn!("media: could not enumerate sessions: {err}");
          *session_error_logged = true;
        }
        *shown = None;
        return Polled::none();
      }
    };

    history.observe(&infos, unix_now().0);

    if debug_enabled() {
      for info in &infos {
        if logged_ids.insert(info.key.clone()) {
          log::info!(
            "media: session_discovered at_ms={} session={:?} app={:?} class={} playing={} system_current={}",
            unix_now().0,
            info.key,
            info.app_id,
            session_class(&info.app_id),
            info.playing,
            info.system_current
          );
        }
      }
    }

    let Some((choice, reason)) = choose_candidate(&infos, history) else {
      *shown = None;
      *session_error_logged = false;
      return Polled::none();
    };

    let Some(index) = infos.iter().position(|info| info.key == choice.key) else {
      *shown = None;
      return Polled::none();
    };
    let session = sessions[index].clone();
    *shown = Some(session.clone());

    let app_id = choice.app_id.clone();
    let class = session_class(&app_id);
    let key = choice.key.clone();

    match read_snapshot(&session, &key, art, last_debug) {
      Ok(snapshot) => {
        *session_error_logged = false;
        Polled {
          key: Some(key),
          app_id: Some(app_id),
          class,
          reason: Some(reason),
          snapshot: Some(snapshot),
        }
      }
      Err(err) => {
        if !*session_error_logged {
          log::warn!("media: session read failed: {err}");
          *session_error_logged = true;
        }
        Polled {
          key: Some(key),
          app_id: Some(app_id),
          class,
          reason: Some(reason),
          snapshot: None,
        }
      }
    }
  }

  /// Reads every session once, giving duplicates of the same AUMID a distinct
  /// key. `SessionInfo` is what the pure chooser sees; the objects are kept in
  /// the same order so the chosen one can be stored for transport commands.
  fn enumerate_sessions(manager: &Manager) -> WinResult<(Vec<Session>, Vec<SessionInfo>)> {
    let sessions = manager.GetSessions()?;
    let count = sessions.Size()?;
    let mut objects = Vec::with_capacity(count as usize);
    let mut app_ids = Vec::with_capacity(count as usize);
    let mut counts: HashMap<String, usize> = HashMap::new();

    for index in 0..count {
      let session = sessions.GetAt(index)?;
      let app_id = session_app_id(&session).unwrap_or_default();
      if debug_enabled() && session_class(&app_id) == SESSION_CLASS_BROWSER {
        let album_title = session
          .TryGetMediaPropertiesAsync()
          .ok()
          .and_then(|operation| operation.join().ok())
          .and_then(|properties| properties.AlbumTitle().map(|value| value.to_string()).ok())
          .filter(|album| !album.trim().is_empty());
        log::info!(
          "media: browser album decision #{index} {app_id}: albumTitle={:?} isMusicApp={} heuristic={}",
          album_title.as_deref().unwrap_or(""),
          is_music_app(&app_id, album_title.as_deref()),
          BROWSER_ALBUM_HEURISTIC
        );
      }
      *counts.entry(app_id.clone()).or_insert(0) += 1;
      app_ids.push(app_id);
      objects.push(session);
    }

    let current_app_id = manager
      .GetCurrentSession()
      .ok()
      .and_then(|session| session_app_id(&session));
    let mut current_marked = false;

    let mut infos = Vec::with_capacity(objects.len());
    for (index, (session, app_id)) in objects.iter().zip(app_ids).enumerate() {
      let key = if counts.get(&app_id).copied().unwrap_or(0) > 1 {
        format!("{app_id}#{index}")
      } else {
        app_id.clone()
      };
      let system_current = !current_marked && current_app_id.as_deref() == Some(app_id.as_str());
      if system_current {
        current_marked = true;
      }
      infos.push(SessionInfo {
        key,
        app_id,
        playing: is_playing(session),
        system_current,
      });
    }

    Ok((objects, infos))
  }

  fn session_app_id(session: &Session) -> Option<String> {
    session
      .SourceAppUserModelId()
      .map(|id| id.to_string())
      .ok()
  }

  fn is_playing(session: &Session) -> bool {
    session
      .GetPlaybackInfo()
      .and_then(|info| info.PlaybackStatus())
      .map(|status| status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
      .unwrap_or(false)
  }

  /// Runs a transport command on exactly the displayed session object. It never
  /// re-finds a session by app ID and never falls back to `GetCurrentSession`,
  /// so other players (and browser media keys) are not touched.
  fn handle_command(session: Option<&Session>, command: MediaCommand) -> bool {
    let Some(session) = session else {
      log::warn!("media: command {command:?} with no displayed session");
      return false;
    };
    let app_id = session_app_id(session).unwrap_or_else(|| "unknown".to_string());

    let result = match command {
      MediaCommand::Toggle => session
        .TryTogglePlayPauseAsync()
        .and_then(|operation| operation.join()),
      MediaCommand::Next => session
        .TrySkipNextAsync()
        .and_then(|operation| operation.join()),
      MediaCommand::Prev => session
        .TrySkipPreviousAsync()
        .and_then(|operation| operation.join()),
      MediaCommand::Seek(position_ms) => session
        .TryChangePlaybackPositionAsync(position_ms.saturating_mul(10_000))
        .and_then(|operation| operation.join()),
    };

    match result {
      Ok(true) => {
        log::info!("media: command {command:?} -> {app_id}: true");
        true
      }
      Ok(false) => {
        log::warn!("media: command {command:?} -> {app_id}: false");
        false
      }
      Err(err) => {
        log::warn!("media: command {command:?} -> {app_id} failed: {err}");
        false
      }
    }
  }

  fn read_snapshot(
    session: &Session,
    session_key: &str,
    art: &mut ArtCache,
    last_debug: &mut Option<Instant>,
  ) -> WinResult<MediaSnapshot> {
    let debug = debug_enabled();
    let app_id = session.SourceAppUserModelId()?.to_string();
    let properties_started_ms = unix_now().0;
    let properties = match session.TryGetMediaPropertiesAsync().and_then(|operation| operation.join())
    {
      Ok(properties) => properties,
      Err(err) => {
        if debug {
          log::info!(
            "media: initial_properties_ready at_ms={} session={:?} app={:?} result=err error={:?}",
            unix_now().0,
            session_key,
            app_id,
            err.to_string()
          );
        }
        return Err(err);
      }
    };
    let initial_thumbnail_ref = properties.Thumbnail().is_ok();
    let title = properties.Title()?.to_string();
    let artist = properties.Artist()?.to_string();
    let album_title = properties
      .AlbumTitle()
      .map(|value| value.to_string())
      .ok()
      .filter(|album| !album.trim().is_empty());

    let playback = session.GetPlaybackInfo()?;
    let status = playback.PlaybackStatus()?;
    let playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let playback_rate = playback
      .PlaybackRate()
      .ok()
      .and_then(|reference| reference.Value().ok())
      .filter(|rate| rate.is_finite())
      .unwrap_or(1.0);

    let timeline = session.GetTimelineProperties()?;
    let start = timeline.StartTime()?.Duration;
    let end = timeline.EndTime()?.Duration;
    let snapshot_position = timeline.Position()?.Duration;
    let last_updated = timeline
      .LastUpdatedTime()
      .map(|time| time.UniversalTime)
      .unwrap_or(0);
    let duration_ticks = end.checked_sub(start).filter(|ticks| *ticks > 0);

    let (captured_at_ms, now_ticks) = unix_now();
    let position = corrected_position_ticks(
      snapshot_position,
      last_updated,
      now_ticks,
      playback_rate,
      playing,
      duration_ticks,
    );

    if debug {
      let due = last_debug.map_or(true, |at| at.elapsed() >= Duration::from_secs(5));
      if due {
        log::info!(
          "media: debug {app_id}: raw={snapshot_position} lastUpdated={last_updated} rate={playback_rate} position={position} capturedAt={captured_at_ms}ms"
        );
        *last_debug = Some(Instant::now());
      }
    }

    let music_app = is_music_app(&app_id, album_title.as_deref());
    let browser = is_browser(&app_id);
    let art_key = ArtKey {
      session: session_key.to_string(),
      title: title.clone(),
      artist: artist.clone(),
      album: album_title.clone().unwrap_or_default(),
    };
    if debug && art.key.as_ref() != Some(&art_key) {
      log::info!(
        "media: initial_properties_ready at_ms={} session={:?} app={:?} result=ok started_at_ms={} title={:?} artist={:?} album={:?} initial_thumbnail_ref={}",
        unix_now().0,
        session_key,
        app_id,
        properties_started_ms,
        title,
        artist,
        album_title.as_deref().unwrap_or(""),
        initial_thumbnail_ref
      );
    }
    let mut art_io = WinArtIo {
      session,
      initial: Some(properties),
    };
    let art_data_url = art_for(
      &mut art_io,
      &art_key,
      playing,
      Instant::now(),
      art,
      debug,
    );

    Ok(MediaSnapshot {
      title,
      artist,
      source: source_label(&app_id),
      playing,
      playback_rate,
      position_ms: ticks_to_ms(position),
      duration_ms: track_duration_ms(start, end),
      art_data_url,
      is_music_app: music_app,
      is_browser: browser,
      album_title,
      captured_at_ms,
    })
  }

}

#[cfg(test)]
mod tests {
  use super::*;

  fn session(key: &str, app_id: &str, playing: bool, current: bool) -> SessionInfo {
    SessionInfo {
      key: key.to_string(),
      app_id: app_id.to_string(),
      playing,
      system_current: current,
    }
  }

  #[test]
  fn session_classes_match_case_insensitively() {
    assert_eq!(session_class("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), SESSION_CLASS_MUSIC);
    assert_eq!(session_class("AppleMusic.exe"), SESSION_CLASS_MUSIC);
    assert_eq!(session_class("YouTube Music"), SESSION_CLASS_MUSIC);
    assert_eq!(session_class("Google.Chrome"), SESSION_CLASS_BROWSER);
    assert_eq!(session_class("MSEdge.exe"), SESSION_CLASS_BROWSER);
    assert_eq!(session_class("Vivaldi.exe"), SESSION_CLASS_BROWSER);
    assert_eq!(session_class("C:\\Program Files\\VLC\\vlc.exe"), SESSION_CLASS_OTHER);
  }

  #[test]
  fn browser_owned_sessions_are_flagged_for_the_frontend_gate() {
    assert!(is_browser("Google.Chrome"));
    assert!(is_browser("MSEdge.exe"));
    assert!(is_browser("firefox.exe"));
    assert!(!is_browser("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"));
    assert!(!is_browser("VLC.exe"));
  }

  #[test]
  fn compact_bar_uses_music_app_classification() {
    assert!(is_music_app("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", None));
    assert!(is_music_app("AppleMusic.exe", None));
    assert!(!is_music_app("MSEdge.exe", Some("")));
    assert!(is_music_app("MSEdge.exe", Some("Album Name")));
    assert!(!is_music_app("VLC.exe", Some("Album Name")));
  }

  #[test]
  fn playing_music_app_beats_an_older_browser_session() {
    let browser = session("chrome", "Chrome", true, false);
    let music = session("spotify", "Spotify.exe", true, false);
    let mut history = SessionHistory::default();
    history.observe(std::slice::from_ref(&browser), 1_000);
    history.observe(&[browser.clone(), music.clone()], 2_000);

    let candidates = [browser, music];
    let (chosen, reason) = choose_candidate(&candidates, &history).unwrap();
    assert_eq!(chosen.key, "spotify");
    assert_eq!(reason, ChoiceReason::PlayingLowestClass);
  }

  #[test]
  fn two_browser_sessions_pick_the_one_playing_longest() {
    let older = session("chrome", "chrome.exe", true, false);
    let newer = session("brave", "brave.exe", true, false);
    let mut history = SessionHistory::default();
    history.observe(std::slice::from_ref(&older), 1_000);
    history.observe(&[older.clone(), newer.clone()], 2_000);

    let candidates = [older, newer];
    let (chosen, reason) = choose_candidate(&candidates, &history).unwrap();
    assert_eq!(chosen.key, "chrome");
    assert_eq!(reason, ChoiceReason::PlayingEarliest);
  }

  #[test]
  fn paused_fallback_picks_the_most_recently_playing_session() {
    let spotify = session("spotify", "Spotify.exe", true, false);
    let chrome = session("chrome", "chrome.exe", true, false);
    let mut history = SessionHistory::default();
    history.observe(&[spotify.clone(), chrome.clone()], 1_000);
    history.observe(
      &[
        session("spotify", "Spotify.exe", false, false),
        chrome.clone(),
      ],
      2_000,
    );

    let paused_spotify = session("spotify", "Spotify.exe", false, false);
    let paused_chrome = session("chrome", "chrome.exe", false, false);
    let candidates = [paused_spotify, paused_chrome];
    let (chosen, reason) = choose_candidate(&candidates, &history).unwrap();
    assert_eq!(chosen.key, "chrome");
    assert_eq!(reason, ChoiceReason::PausedMostRecent);
  }

  #[test]
  fn a_playing_tie_prefers_the_system_current_session() {
    let chrome = session("chrome", "chrome.exe", true, true);
    let brave = session("brave", "brave.exe", true, false);
    let mut history = SessionHistory::default();
    history.observe(&[chrome.clone(), brave.clone()], 1_000);

    let candidates = [chrome, brave];
    let (chosen, reason) = choose_candidate(&candidates, &history).unwrap();
    assert_eq!(chosen.key, "chrome");
    assert_eq!(reason, ChoiceReason::PlayingSystemCurrent);
  }

  #[test]
  fn a_playing_tie_without_a_system_current_uses_session_order() {
    let first = session("brave", "brave.exe", true, false);
    let second = session("chrome", "chrome.exe", true, false);
    let mut history = SessionHistory::default();
    history.observe(&[first.clone(), second.clone()], 1_000);

    let candidates = [first, second];
    let (chosen, reason) = choose_candidate(&candidates, &history).unwrap();
    assert_eq!(chosen.key, "brave");
    assert_eq!(reason, ChoiceReason::PlayingEarliest);
  }

  #[test]
  fn a_disappearing_session_loses_its_bookkeeping_and_choice() {
    let spotify = session("spotify", "Spotify.exe", true, false);
    let chrome = session("chrome", "chrome.exe", true, false);
    let mut history = SessionHistory::default();
    history.observe(&[spotify, chrome.clone()], 1_000);

    let paused_chrome = session("chrome", "chrome.exe", false, false);
    history.observe(std::slice::from_ref(&paused_chrome), 2_000);

    assert_eq!(history.track("spotify"), SessionTrack::default());
    let candidates = [paused_chrome];
    let (chosen, reason) = choose_candidate(&candidates, &history).unwrap();
    assert_eq!(chosen.key, "chrome");
    assert_eq!(reason, ChoiceReason::PausedMostRecent);
  }

  #[test]
  fn with_no_history_the_system_current_session_is_shown() {
    let chrome = session("chrome", "chrome.exe", false, true);
    let history = SessionHistory::default();
    let candidates = [chrome];
    let (chosen, reason) = choose_candidate(&candidates, &history).unwrap();
    assert_eq!(chosen.key, "chrome");
    assert_eq!(reason, ChoiceReason::SystemCurrent);
  }

  #[test]
  fn no_sessions_means_no_choice() {
    assert!(choose_candidate(&[], &SessionHistory::default()).is_none());
  }

  #[test]
  fn oversized_art_is_fitted_into_256px_jpeg() {
    let source =
      image::RgbImage::from_fn(512, 256, |x, y| image::Rgb([x as u8, y as u8, 128]));
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(source)
      .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
      .expect("png encode");
    let jpeg = downscale_jpeg(&png).expect("jpeg encode");
    let decoded = image::load_from_memory(&jpeg).expect("jpeg decode");
    assert_eq!((decoded.width(), decoded.height()), (256, 128));
  }

  #[test]
  fn small_art_is_not_upscaled() {
    let source = image::RgbImage::from_fn(64, 32, |x, y| image::Rgb([x as u8, y as u8, 0]));
    let mut png = Vec::new();
    image::DynamicImage::ImageRgb8(source)
      .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
      .expect("png encode");
    let jpeg = downscale_jpeg(&png).expect("jpeg encode");
    let decoded = image::load_from_memory(&jpeg).expect("jpeg decode");
    assert_eq!((decoded.width(), decoded.height()), (64, 32));
  }

  #[test]
  fn undecodable_art_has_no_downscale() {
    assert!(downscale_jpeg(b"not an image").is_none());
  }

  #[test]
  fn art_format_is_sniffed_from_magic_bytes() {
    assert_eq!(sniff_art_format(&[0x89, b'P', b'N', b'G', 1]), Some(ArtFormat::Png));
    assert_eq!(sniff_art_format(&[0xFF, 0xD8, 0xFF, 1]), Some(ArtFormat::Jpeg));
    assert_eq!(sniff_art_format(b"GIF89a..."), Some(ArtFormat::Gif));
    assert_eq!(sniff_art_format(b"BM\x00\x00"), Some(ArtFormat::Bmp));
    assert_eq!(
      sniff_art_format(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
      Some(ArtFormat::WebP)
    );
    assert_eq!(sniff_art_format(&[]), None);
    assert_eq!(sniff_art_format(b"image/jpeg bytes"), None);
    // RIFF with a non-WebP form type is not WebP.
    assert_eq!(sniff_art_format(b"RIFF\x00\x00\x00\x00WAVEfmt "), None);
  }

  #[test]
  fn native_formats_have_their_own_mime_and_are_not_reencoded() {
    assert_eq!(ArtFormat::Png.mime(), "image/png");
    assert_eq!(ArtFormat::Jpeg.mime(), "image/jpeg");
    assert_eq!(ArtFormat::Gif.mime(), "image/gif");
    assert_eq!(ArtFormat::Bmp.mime(), "image/bmp");
    assert_eq!(ArtFormat::WebP.mime(), "image/webp");
    assert!(ArtFormat::Png.is_native());
    assert!(ArtFormat::Jpeg.is_native());
    assert!(!ArtFormat::Gif.is_native());
    assert!(!ArtFormat::Bmp.is_native());
    assert!(!ArtFormat::WebP.is_native());
  }

  #[test]
  fn gif_is_reencoded_as_a_256px_jpeg() {
    let mut bytes = Vec::new();
    image::RgbImage::from_fn(512, 256, |x, y| image::Rgb([x as u8, y as u8, 0]))
      .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Gif)
      .expect("gif encode");
    assert_eq!(sniff_art_format(&bytes), Some(ArtFormat::Gif));

    let jpeg = downscale_jpeg(&bytes).expect("jpeg encode");
    assert_eq!(sniff_art_format(&jpeg), Some(ArtFormat::Jpeg));
    let decoded = image::load_from_memory(&jpeg).expect("jpeg decode");
    assert_eq!((decoded.width(), decoded.height()), (256, 128));
  }

  #[test]
  fn unknown_bytes_are_reencoded_as_png_or_dropped() {
    // Unrecognised-but-decodable bytes take the PNG fallback path; a BMP body
    // is used here because its decoded pixels are easy to verify.
    let mut bmp = Vec::new();
    image::RgbImage::from_fn(16, 16, |x, y| image::Rgb([x as u8, y as u8, 128]))
      .write_to(&mut std::io::Cursor::new(&mut bmp), image::ImageFormat::Bmp)
      .expect("bmp encode");
    assert_eq!(sniff_art_format(&bmp), Some(ArtFormat::Bmp));

    let png = reencode_png(&bmp).expect("png encode");
    assert_eq!(sniff_art_format(&png), Some(ArtFormat::Png));
    assert!(reencode_png(b"not an image").is_none());
  }

  #[test]
  fn data_url_has_the_exact_required_shape() {
    assert_eq!(art_data_url("image/png", b"f"), "data:image/png;base64,Zg==");
    assert_eq!(
      art_data_url("image/jpeg", b"foobar"),
      "data:image/jpeg;base64,Zm9vYmFy"
    );
  }

  #[test]
  fn base64_matches_rfc4648_vectors() {
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
    assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
    assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
  }

  struct FakeStream {
    size: Result<u64, String>,
    content_type: String,
    chunks: std::collections::VecDeque<Result<Vec<u8>, String>>,
  }

  impl FakeStream {
    fn of(bytes: &[u8]) -> Self {
      Self {
        size: Ok(bytes.len() as u64),
        content_type: "image/png".into(),
        chunks: std::collections::VecDeque::from([Ok(bytes.to_vec())]),
      }
    }
  }

  #[derive(Default)]
  struct FakeIo {
    initial_properties: Option<Result<(), String>>,
    refetched_properties: std::collections::VecDeque<Result<(), String>>,
    thumbnails: std::collections::VecDeque<Result<(), String>>,
    opens: std::collections::VecDeque<Result<FakeStream, String>>,
    probes: std::collections::VecDeque<Result<bool, String>>,
    signature_probes: std::collections::VecDeque<Result<Option<ArtSignature>, String>>,
    property_fetches: usize,
    fresh_property_fetches: usize,
    open_calls: usize,
    read_calls: usize,
    probe_calls: usize,
    signature_probe_calls: usize,
    last_probe_prefer_initial: Option<bool>,
    last_signature_probe_prefer_initial: Option<bool>,
  }

  impl ArtIo for FakeIo {
    type Properties = ();
    type Thumbnail = ();
    type Stream = FakeStream;

    fn fetch_properties(&mut self, prefer_initial: bool) -> Result<(), String> {
      self.property_fetches += 1;
      if prefer_initial {
        if let Some(result) = self.initial_properties.take() {
          return result;
        }
      }
      self.fresh_property_fetches += 1;
      self
        .refetched_properties
        .pop_front()
        .unwrap_or_else(|| Err("no scripted fresh properties".into()))
    }

    fn thumbnail(&mut self, _properties: &()) -> Result<(), String> {
      self
        .thumbnails
        .pop_front()
        .unwrap_or_else(|| Err("no scripted thumbnail".into()))
    }

    fn open_stream(&mut self, _thumbnail: ()) -> Result<FakeStream, String> {
      self.open_calls += 1;
      self
        .opens
        .pop_front()
        .unwrap_or_else(|| Err("no scripted stream".into()))
    }

    fn stream_size(&self, stream: &FakeStream) -> Result<u64, String> {
      stream.size.clone()
    }

    fn content_type(&self, stream: &FakeStream) -> String {
      stream.content_type.clone()
    }

    fn read_chunk(&mut self, stream: &mut FakeStream, _max_bytes: u32) -> Result<Vec<u8>, String> {
      self.read_calls += 1;
      match stream.chunks.pop_front() {
        Some(result) => result,
        None => Ok(Vec::new()),
      }
    }

    fn probe_art_signature(
      &mut self,
      prefer_initial: bool,
    ) -> Result<Option<ArtSignature>, String> {
      self.signature_probe_calls += 1;
      self.last_signature_probe_prefer_initial = Some(prefer_initial);
      self.signature_probes.pop_front().unwrap_or(Ok(None))
    }

    fn probe_thumbnail(&mut self, prefer_initial: bool) -> Result<bool, String> {
      self.probe_calls += 1;
      self.last_probe_prefer_initial = Some(prefer_initial);
      self.probes.pop_front().unwrap_or(Ok(false))
    }
  }

  fn art_key(session: &str, title: &str) -> ArtKey {
    ArtKey {
      session: session.to_string(),
      title: title.to_string(),
      artist: "Artist".to_string(),
      album: "Album".to_string(),
    }
  }

  fn encoded_image(format: image::ImageFormat, width: u32, height: u32) -> Vec<u8> {
    let source = image::RgbImage::from_fn(width, height, |x, y| {
      image::Rgb([(x % 256) as u8, (y % 256) as u8, 96])
    });
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(source)
      .write_to(&mut std::io::Cursor::new(&mut bytes), format)
      .expect("encode test image");
    bytes
  }

  fn png_art() -> Vec<u8> {
    encoded_image(image::ImageFormat::Png, 32, 16)
  }

  fn success_io(bytes: &[u8]) -> FakeIo {
    FakeIo {
      initial_properties: Some(Ok(())),
      thumbnails: std::collections::VecDeque::from([Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream::of(bytes))]),
      ..Default::default()
    }
  }

  fn success_outcome(key: &ArtKey, bytes: &[u8]) -> ArtAttemptOutcome {
    let mut io = success_io(bytes);
    let outcome = art_attempt(&mut io, true, key, 1, false);
    assert!(outcome.url.is_some());
    outcome
  }

  #[test]
  fn successful_thumbnail_retrieval_returns_data_url_and_caches_it() {
    let bytes = png_art();
    let key = art_key("apple", "Fire Fire");
    let mut io = success_io(&bytes);
    let mut cache = ArtCache::default();
    let t0 = Instant::now();

    let url = art_for(&mut io, &key, true, t0, &mut cache, false).expect("data url");
    assert_eq!(url, art_data_url("image/png", &bytes));
    assert_eq!(io.open_calls, 1);

    let cached = art_for(
      &mut io,
      &key,
      true,
      t0 + Duration::from_secs(5),
      &mut cache,
      false,
    )
    .expect("cached data url");
    assert_eq!(cached, url);
    assert_eq!(io.open_calls, 1, "cached art must not reopen the stream");
    assert_eq!(io.property_fetches, 1);
  }

  #[test]
  fn thumbnail_missing_then_available_on_fresh_properties() {
    let bytes = png_art();
    let key = art_key("apple", "Saheb");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: std::collections::VecDeque::from([Ok(())]),
      thumbnails: std::collections::VecDeque::from([Err("missing".into()), Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream::of(&bytes))]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();

    assert_eq!(art_for(&mut io, &key, true, t0, &mut cache, false), None);
    let url = art_for(
      &mut io,
      &key,
      true,
      t0 + ART_RETRY_INTERVAL,
      &mut cache,
      false,
    )
    .expect("late art url");
    assert_eq!(url, art_data_url("image/png", &bytes));
    assert_eq!(io.property_fetches, 2);
    assert_eq!(io.fresh_property_fetches, 1);
    assert_eq!(io.open_calls, 1);
  }

  #[test]
  fn stream_open_failure_is_retried_with_fresh_properties() {
    let bytes = png_art();
    let key = art_key("apple", "Fire Fire");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: std::collections::VecDeque::from([Ok(())]),
      thumbnails: std::collections::VecDeque::from([Ok(()), Ok(())]),
      opens: std::collections::VecDeque::from([
        Err("OpenReadAsync: transient".into()),
        Ok(FakeStream::of(&bytes)),
      ]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();

    assert_eq!(art_for(&mut io, &key, true, t0, &mut cache, false), None);
    assert_eq!(io.open_calls, 1);
    let url = art_for(
      &mut io,
      &key,
      true,
      t0 + ART_RETRY_INTERVAL,
      &mut cache,
      false,
    )
    .expect("retry after open failure");
    assert_eq!(url, art_data_url("image/png", &bytes));
    assert_eq!(io.fresh_property_fetches, 1);
    assert_eq!(io.open_calls, 2);
  }

  #[test]
  fn empty_stream_and_empty_read_are_rejected() {
    let key = art_key("apple", "Empty");
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      thumbnails: std::collections::VecDeque::from([Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream {
        size: Ok(0),
        content_type: "image/jpeg".into(),
        chunks: std::collections::VecDeque::new(),
      })]),
      ..Default::default()
    };
    assert_eq!(art_for(&mut io, &key, true, t0, &mut cache, false), None);
    assert!(cache.url.is_none());
    assert_eq!(io.read_calls, 0);

    let key = art_key("apple", "Empty Read");
    let mut cache = ArtCache::default();
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      thumbnails: std::collections::VecDeque::from([Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream {
        size: Ok(128),
        content_type: "image/jpeg".into(),
        chunks: std::collections::VecDeque::new(),
      })]),
      ..Default::default()
    };
    assert_eq!(art_for(&mut io, &key, true, t0, &mut cache, false), None);
    assert!(cache.url.is_none());
  }

  #[test]
  fn partial_stream_chunks_are_accumulated_until_expected_size() {
    let bytes = png_art();
    let key = art_key("apple", "Partial");
    let first = bytes[..1].to_vec();
    let second = bytes[1..8].to_vec();
    let rest = bytes[8..].to_vec();
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      thumbnails: std::collections::VecDeque::from([Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream {
        size: Ok(bytes.len() as u64),
        content_type: "image/png".into(),
        chunks: std::collections::VecDeque::from([
          Ok(first),
          Ok(second),
          Ok(rest),
          Ok(Vec::new()),
        ]),
      })]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let url = art_for(&mut io, &key, true, Instant::now(), &mut cache, false)
      .expect("partial chunks should form full image");
    assert_eq!(url, art_data_url("image/png", &bytes));
    assert_eq!(io.read_calls, 3);
  }

  #[test]
  fn truncated_stream_is_rejected_and_not_cached() {
    let bytes = png_art();
    let key = art_key("apple", "Truncated");
    let partial = bytes[..bytes.len() / 2].to_vec();
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      thumbnails: std::collections::VecDeque::from([Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream {
        size: Ok(bytes.len() as u64),
        content_type: "image/png".into(),
        chunks: std::collections::VecDeque::from([Ok(partial)]),
      })]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    assert_eq!(
      art_for(&mut io, &key, true, Instant::now(), &mut cache, false),
      None
    );
    assert!(cache.url.is_none());
    assert!(cache.last_thumbnail_present == Some(true));
  }

  #[test]
  fn oversized_stream_size_is_rejected_before_reading() {
    let key = art_key("apple", "Oversized");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      thumbnails: std::collections::VecDeque::from([Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream {
        size: Ok(ART_MAX_STREAM_BYTES + 1),
        content_type: "image/jpeg".into(),
        chunks: std::collections::VecDeque::new(),
      })]),
      ..Default::default()
    };
    let outcome = art_attempt(&mut io, true, &key, 1, false);
    assert_eq!(io.read_calls, 0);
    assert!(outcome.url.is_none());
    let line = outcome.diagnostic_line(&key);
    assert!(
      line.contains("stream-too-large expected=16777217 limit=16777216"),
      "unexpected diagnostic: {line}"
    );
    assert!(line.contains("result=null"));
  }

  #[test]
  fn invalid_image_data_is_rejected_including_bad_native_header() {
    let t0 = Instant::now();
    for (title, bytes) in [
      ("Garbage", b"not an image at all".to_vec()),
      ("Bad JPEG", vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x00]),
      ("Bad PNG", vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00]),
    ] {
      let key = art_key("apple", title);
      let mut io = FakeIo {
        initial_properties: Some(Ok(())),
        thumbnails: std::collections::VecDeque::from([Ok(())]),
        opens: std::collections::VecDeque::from([Ok(FakeStream::of(&bytes))]),
        ..Default::default()
      };
      let mut cache = ArtCache::default();
      assert_eq!(
        art_for(&mut io, &key, true, t0, &mut cache, false),
        None,
        "{title} should be rejected"
      );
      assert!(cache.url.is_none(), "{title} must not be cached");
    }
  }

  #[test]
  fn valid_supported_formats_are_normalised_to_safe_data_urls() {
    let png = png_art();
    let jpeg = downscale_jpeg(&png).expect("jpeg fixture");
    let gif = encoded_image(image::ImageFormat::Gif, 32, 16);
    let bmp = encoded_image(image::ImageFormat::Bmp, 32, 16);
    let webp = encoded_image(image::ImageFormat::WebP, 32, 16);
    let cases = [
      ("PNG", png, "data:image/png;base64,"),
      ("JPEG", jpeg, "data:image/jpeg;base64,"),
      ("GIF", gif, "data:image/jpeg;base64,"),
      ("BMP", bmp, "data:image/jpeg;base64,"),
      ("WebP", webp, "data:image/jpeg;base64,"),
    ];

    for (title, bytes, prefix) in cases {
      let key = art_key("apple", title);
      let mut io = success_io(&bytes);
      let mut cache = ArtCache::default();
      let url = art_for(&mut io, &key, true, Instant::now(), &mut cache, false)
        .unwrap_or_else(|| panic!("{title} should produce art"));
      assert!(url.starts_with(prefix), "{title} got {url:.40}");
    }
  }

  #[test]
  fn properties_refetch_failure_is_retried_then_recovers() {
    let bytes = png_art();
    let key = art_key("apple", "Properties");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: std::collections::VecDeque::from([
        Err("properties unavailable".into()),
        Ok(()),
      ]),
      thumbnails: std::collections::VecDeque::from([Err("missing".into()), Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream::of(&bytes))]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    assert_eq!(art_for(&mut io, &key, true, t0, &mut cache, false), None);
    assert_eq!(
      art_for(
        &mut io,
        &key,
        true,
        t0 + ART_RETRY_INTERVAL,
        &mut cache,
        false
      ),
      None
    );
    let url = art_for(
      &mut io,
      &key,
      true,
      t0 + ART_RETRY_INTERVAL * 2,
      &mut cache,
      false,
    )
    .expect("third attempt recovers");
    assert_eq!(url, art_data_url("image/png", &bytes));
    assert_eq!(io.fresh_property_fetches, 2);
    assert_eq!(io.open_calls, 1);
  }

  #[test]
  fn paused_time_does_not_expire_the_retry_window() {
    let bytes = png_art();
    let key = art_key("apple", "Paused");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: std::collections::VecDeque::from([Ok(())]),
      thumbnails: std::collections::VecDeque::from([Err("missing".into()), Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream::of(&bytes))]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    assert_eq!(art_for(&mut io, &key, false, t0, &mut cache, false), None);
    assert_eq!(
      art_for(
        &mut io,
        &key,
        false,
        t0 + Duration::from_secs(120),
        &mut cache,
        false
      ),
      None
    );
    assert_eq!(io.fresh_property_fetches, 0);

    let url = art_for(
      &mut io,
      &key,
      true,
      t0 + Duration::from_secs(121),
      &mut cache,
      false,
    )
    .expect("playback resume should retry");
    assert_eq!(url, art_data_url("image/png", &bytes));
    assert_eq!(io.fresh_property_fetches, 1);
  }

  #[test]
  fn unpolled_pause_gap_before_resume_does_not_burn_the_retry_window() {
    let bytes = png_art();
    let key = art_key("apple", "Paused Gap");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: std::collections::VecDeque::from([Ok(())]),
      thumbnails: std::collections::VecDeque::from([Err("missing".into()), Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream::of(&bytes))]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    assert_eq!(art_for(&mut io, &key, false, t0, &mut cache, false), None);

    // No snapshots are read during the two-minute pause. The resume call must
    // not count that gap as active playback and exhaust the window.
    let url = art_for(
      &mut io,
      &key,
      true,
      t0 + Duration::from_secs(120),
      &mut cache,
      false,
    )
    .expect("resume should still retry");
    assert_eq!(url, art_data_url("image/png", &bytes));
    assert_eq!(cache.attempts, 2);
    assert!(!cache.exhausted);
  }

  #[test]
  fn retries_terminate_after_active_playback_window() {
    let key = art_key("apple", "Missing Art");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: (0..40).map(|_| Ok(())).collect(),
      thumbnails: (0..40).map(|_| Err("missing".into())).collect(),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    assert_eq!(art_for(&mut io, &key, true, t0, &mut cache, false), None);

    for second in 1..=30 {
      assert_eq!(
        art_for(
          &mut io,
          &key,
          true,
          t0 + Duration::from_secs(second),
          &mut cache,
          false
        ),
        None
      );
    }
    assert!(cache.exhausted);
    assert_eq!(cache.attempts, 15, "initial attempt + 14 timed retries");
    assert_eq!(io.fresh_property_fetches, 14);
    let stale_fetches = io.fresh_property_fetches;
    let probes_before = io.probe_calls;
    for second in 31..=40 {
      assert_eq!(
        art_for(
          &mut io,
          &key,
          true,
          t0 + Duration::from_secs(second),
          &mut cache,
          false
        ),
        None
      );
    }
    assert_eq!(io.fresh_property_fetches, stale_fetches);
    assert!(io.probe_calls > probes_before, "exhausted state uses cheap probes");
    assert_eq!(io.last_probe_prefer_initial, Some(true));
  }

  #[test]
  fn exhausted_retry_window_reopens_once_when_thumbnail_appears_late() {
    let bytes = png_art();
    let key = art_key("apple", "Late Art");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: (0..20).map(|_| Ok(())).collect(),
      // Initial attempt + 14 timed retries consume these 15 missing refs.
      thumbnails: (0..15).map(|_| Err("missing".into())).collect(),
      opens: std::collections::VecDeque::from([Ok(FakeStream::of(&bytes))]),
      probes: std::collections::VecDeque::from([Ok(false), Ok(true)]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    assert_eq!(art_for(&mut io, &key, true, t0, &mut cache, false), None);
    for second in 1..=15 {
      assert_eq!(
        art_for(
          &mut io,
          &key,
          true,
          t0 + Duration::from_secs(second),
          &mut cache,
          false
        ),
        None
      );
      if cache.exhausted {
        break;
      }
    }
    assert!(cache.exhausted);
    assert_eq!(cache.attempts, 15);
    assert_eq!(io.probe_calls, 1, "exhaustion poll uses a cheap presence probe");

    // The thumbnail ref starts existing later; that new presence earns one
    // stream attempt using freshly fetched properties.
    io.thumbnails.push_back(Ok(()));
    let url = art_for(
      &mut io,
      &key,
      true,
      t0 + Duration::from_secs(16),
      &mut cache,
      false,
    );
    assert_eq!(url, Some(art_data_url("image/png", &bytes)));
    assert_eq!(cache.attempts, 16);
    assert_eq!(io.probe_calls, 2);
    assert_eq!(io.open_calls, 1);

    // Once cached, later snapshots reuse the URL without probing or opening.
    let cached = art_for(
      &mut io,
      &key,
      true,
      t0 + Duration::from_secs(17),
      &mut cache,
      false,
    );
    assert_eq!(cached, Some(art_data_url("image/png", &bytes)));
    assert_eq!(io.probe_calls, 2);
    assert_eq!(io.open_calls, 1);
  }

  #[test]
  fn late_probe_does_not_spin_when_fresh_properties_fail() {
    let key = art_key("apple", "Late Failure");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: (0..14)
        .map(|_| Ok(()))
        .chain(std::iter::once(Err("fresh properties failed".into())))
        .collect(),
      thumbnails: (0..15).map(|_| Err("missing".into())).collect(),
      probes: std::collections::VecDeque::from([Ok(false), Ok(true), Ok(true)]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    assert_eq!(art_for(&mut io, &key, true, t0, &mut cache, false), None);
    for second in 1..=15 {
      assert_eq!(
        art_for(
          &mut io,
          &key,
          true,
          t0 + Duration::from_secs(second),
          &mut cache,
          false
        ),
        None
      );
      if cache.exhausted {
        break;
      }
    }
    assert!(cache.exhausted);
    assert_eq!(
      art_for(
        &mut io,
        &key,
        true,
        t0 + Duration::from_secs(16),
        &mut cache,
        false
      ),
      None
    );
    assert_eq!(cache.attempts, 16);
    assert_eq!(io.probe_calls, 2);
    assert_eq!(io.fresh_property_fetches, 15);

    // The probe still sees a thumbnail ref, but the failed fresh-properties
    // fetch must not erase that knowledge and cause an attempt every poll.
    assert_eq!(
      art_for(
        &mut io,
        &key,
        true,
        t0 + Duration::from_secs(17),
        &mut cache,
        false
      ),
      None
    );
    assert_eq!(cache.attempts, 16);
    assert_eq!(io.probe_calls, 3);
    assert_eq!(io.fresh_property_fetches, 15);
  }

  #[test]
  fn resumed_playback_retries_an_exhausted_transient_failure_once() {
    let bytes = png_art();
    let key = art_key("apple", "Transient");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: (0..15).map(|_| Ok(())).collect(),
      thumbnails: (0..16).map(|_| Ok(())).collect(),
      opens: (0..15)
        .map(|_| Err("OpenReadAsync: busy".into()))
        .chain(std::iter::once(Ok(FakeStream::of(&bytes))))
        .collect(),
      probes: std::collections::VecDeque::from([Ok(true), Ok(true)]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    assert_eq!(art_for(&mut io, &key, true, t0, &mut cache, false), None);
    for second in 1..=15 {
      assert_eq!(
        art_for(
          &mut io,
          &key,
          true,
          t0 + Duration::from_secs(second),
          &mut cache,
          false
        ),
        None
      );
      if cache.exhausted {
        break;
      }
    }
    assert!(cache.exhausted);
    assert_eq!(cache.attempts, 15);
    assert_eq!(io.open_calls, 15);
    assert_eq!(io.probe_calls, 1);

    assert_eq!(
      art_for(
        &mut io,
        &key,
        false,
        t0 + Duration::from_secs(16),
        &mut cache,
        false
      ),
      None
    );
    let url = art_for(
      &mut io,
      &key,
      true,
      t0 + Duration::from_secs(17),
      &mut cache,
      false,
    )
    .expect("resume grants a bounded retry");
    assert_eq!(url, art_data_url("image/png", &bytes));
    assert_eq!(cache.attempts, 16);
    assert_eq!(io.open_calls, 16);
    assert_eq!(io.probe_calls, 2);

    let cached = art_for(
      &mut io,
      &key,
      true,
      t0 + Duration::from_secs(18),
      &mut cache,
      false,
    );
    assert_eq!(cached, Some(art_data_url("image/png", &bytes)));
    assert_eq!(io.probe_calls, 2);
  }

  #[test]
  fn resumed_playback_failure_consumes_the_one_recovery_attempt() {
    let key = art_key("apple", "Still Busy");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: (0..30).map(|_| Ok(())).collect(),
      thumbnails: (0..30).map(|_| Ok(())).collect(),
      opens: (0..30)
        .map(|_| Err("OpenReadAsync: busy".into()))
        .collect(),
      probes: (0..5).map(|_| Ok(true)).collect(),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    assert_eq!(art_for(&mut io, &key, true, t0, &mut cache, false), None);
    for second in 1..=15 {
      assert_eq!(
        art_for(
          &mut io,
          &key,
          true,
          t0 + Duration::from_secs(second),
          &mut cache,
          false
        ),
        None
      );
      if cache.exhausted {
        break;
      }
    }
    assert!(cache.exhausted);
    assert_eq!(cache.attempts, 15);

    assert_eq!(
      art_for(
        &mut io,
        &key,
        false,
        t0 + Duration::from_secs(16),
        &mut cache,
        false
      ),
      None
    );
    assert_eq!(
      art_for(
        &mut io,
        &key,
        true,
        t0 + Duration::from_secs(17),
        &mut cache,
        false
      ),
      None
    );
    assert_eq!(cache.attempts, 16);

    // A second pause/resume does not grant another retry for the same track.
    assert_eq!(
      art_for(
        &mut io,
        &key,
        false,
        t0 + Duration::from_secs(18),
        &mut cache,
        false
      ),
      None
    );
    assert_eq!(
      art_for(
        &mut io,
        &key,
        true,
        t0 + Duration::from_secs(19),
        &mut cache,
        false
      ),
      None
    );
    assert_eq!(cache.attempts, 16);
    assert_eq!(io.open_calls, 16);
  }

  #[test]
  fn resumed_playback_does_not_retry_permanent_invalid_art() {
    let key = art_key("apple", "Corrupt");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: (0..20).map(|_| Ok(())).collect(),
      thumbnails: (0..20).map(|_| Ok(())).collect(),
      opens: (0..20)
        .map(|_| Ok(FakeStream::of(b"not an image")))
        .collect(),
      probes: std::collections::VecDeque::from([Ok(true), Ok(true)]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    assert_eq!(art_for(&mut io, &key, true, t0, &mut cache, false), None);
    for second in 1..=15 {
      assert_eq!(
        art_for(
          &mut io,
          &key,
          true,
          t0 + Duration::from_secs(second),
          &mut cache,
          false
        ),
        None
      );
      if cache.exhausted {
        break;
      }
    }
    assert!(cache.exhausted);
    assert_eq!(cache.attempts, 15);
    assert!(!cache.last_retryable);

    assert_eq!(
      art_for(
        &mut io,
        &key,
        false,
        t0 + Duration::from_secs(16),
        &mut cache,
        false
      ),
      None
    );
    assert_eq!(
      art_for(
        &mut io,
        &key,
        true,
        t0 + Duration::from_secs(17),
        &mut cache,
        false
      ),
      None
    );
    assert_eq!(cache.attempts, 15);
    assert_eq!(io.open_calls, 15);
  }

  #[test]
  fn diagnostics_are_structured_and_never_log_image_bytes() {
    let bytes = png_art();
    let key = art_key("apple", "Diagnostic Song");
    let mut io = success_io(&bytes);
    let outcome = art_attempt(&mut io, true, &key, 3, false);
    let line = outcome.diagnostic_line(&key);
    for field in [
      "media: art",
      "session=\"apple\"",
      "title=\"Diagnostic Song\"",
      "artist=\"Artist\"",
      "key=\"Diagnostic Song|Artist|Album\"",
      "retry=3",
      "properties_ok=true",
      "thumbnail=true",
      "opened=true",
      "expected_bytes=",
      "read_bytes=",
      "sniffed=\"image/png\"",
      "conversion=",
      "data-url-len=",
      "result=ok",
      "reason=\"\"",
    ] {
      assert!(line.contains(field), "missing {field:?} in {line}");
    }
    assert!(!line.contains("data:image"));
    assert!(!line.contains("base64"));
    assert!(!line.contains(&base64_encode(&bytes)));

    let bad_key = art_key("apple", "Broken");
    let mut bad_io = FakeIo {
      initial_properties: Some(Ok(())),
      thumbnails: std::collections::VecDeque::from([Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream::of(b"not an image"))]),
      ..Default::default()
    };
    let failed = art_attempt(&mut bad_io, true, &bad_key, 2, false);
    let failed_line = failed.diagnostic_line(&bad_key);
    assert!(failed_line.contains("retry=2"));
    assert!(failed_line.contains("result=null"));
    assert!(failed_line.contains("reason=\"unrecognised-bytes-undecodable bytes=12\""));

    let stale = failed.stale_line(&bad_key, "track-or-session-changed");
    assert!(stale.starts_with("media: art "));
    assert!(stale.contains("discarded=true"));
    assert!(stale.contains("discard_reason=\"track-or-session-changed\""));
    assert!(stale.contains("result=null"));
  }

  #[test]
  fn stale_track_result_is_discarded_after_new_track_starts() {
    let bytes = png_art();
    let key_a = art_key("apple", "Track A");
    let key_b = art_key("apple", "Track B");
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    let gen_a = cache.activate(&key_a, t0, true);
    let gen_b = cache.activate(&key_b, t0, true);
    assert_ne!(gen_a, gen_b);

    let outcome_a = success_outcome(&key_a, &bytes);
    assert_eq!(
      cache.apply_attempt(&key_a, gen_a, &outcome_a, false),
      None
    );
    assert_eq!(cache.key.as_ref(), Some(&key_b));
    assert!(cache.url.is_none(), "stale art must not attach to Track B");

    let outcome_b = success_outcome(&key_b, &bytes);
    let result_b = cache.apply_attempt(&key_b, gen_b, &outcome_b, false);
    assert_eq!(result_b, outcome_b.url);
    assert_eq!(cache.url, outcome_b.url);
  }

  #[test]
  fn session_change_discards_inflight_result_and_resets_cache() {
    let bytes_a = png_art();
    let bytes_b = encoded_image(image::ImageFormat::Png, 16, 16);
    let key_a = art_key("apple#0", "Same Song");
    let key_b = art_key("apple#1", "Same Song");
    assert_ne!(key_a, key_b);

    let mut cache = ArtCache::default();
    let mut io_a = success_io(&bytes_a);
    let url_a = art_for(&mut io_a, &key_a, true, Instant::now(), &mut cache, false)
      .expect("session A art");
    assert_eq!(url_a, art_data_url("image/png", &bytes_a));

    // An in-flight result from session A arriving after session B begins is
    // discarded even though title/artist/album match.
    let stale = success_outcome(&key_a, &bytes_a);
    let gen_a = cache.generation;
    let mut io_b = success_io(&bytes_b);
    let url_b = art_for(&mut io_b, &key_b, true, Instant::now(), &mut cache, false)
      .expect("session B art");
    assert_eq!(url_b, art_data_url("image/png", &bytes_b));
    assert_eq!(cache.apply_attempt(&key_a, gen_a, &stale, false), None);
    assert_eq!(cache.url.as_deref(), Some(url_b.as_str()));
    assert_eq!(io_b.open_calls, 1);
  }

  #[test]
  fn cache_invalidates_on_track_change_and_refetches() {
    let bytes_a = png_art();
    let bytes_b = encoded_image(image::ImageFormat::Png, 16, 16);
    let key_a = art_key("apple", "Track A");
    let key_b = art_key("apple", "Track B");
    let mut cache = ArtCache::default();
    let t0 = Instant::now();

    let mut io_a = success_io(&bytes_a);
    let url_a = art_for(&mut io_a, &key_a, true, t0, &mut cache, false).unwrap();
    let mut io_b = success_io(&bytes_b);
    let url_b = art_for(&mut io_b, &key_b, true, t0, &mut cache, false).unwrap();
    assert_ne!(url_a, url_b);
    assert_eq!(io_b.open_calls, 1);

    let mut io_a_again = success_io(&bytes_a);
    let url_a_again = art_for(&mut io_a_again, &key_a, true, t0, &mut cache, false).unwrap();
    assert_eq!(url_a_again, url_a);
    assert_eq!(io_a_again.open_calls, 1, "switching back must refetch");
  }

  fn snapshot_for_art(key: &ArtKey, art_data_url: Option<String>) -> MediaSnapshot {
    let mut snapshot = base_snapshot();
    snapshot.title = key.title.clone();
    snapshot.artist = key.artist.clone();
    snapshot.album_title = if key.album.is_empty() {
      None
    } else {
      Some(key.album.clone())
    };
    snapshot.art_data_url = art_data_url;
    snapshot
  }

  fn fake_stream_with_type(bytes: &[u8], content_type: &str) -> FakeStream {
    FakeStream {
      size: Ok(bytes.len() as u64),
      content_type: content_type.to_string(),
      chunks: std::collections::VecDeque::from([Ok(bytes.to_vec())]),
    }
  }

  fn signature_of(bytes: &[u8], content_type: &str) -> ArtSignature {
    ArtSignature {
      expected_bytes: bytes.len() as u64,
      content_type: content_type.to_string(),
    }
  }

  #[test]
  fn regression_a_delayed_initial_thumbnail_retries_then_emits_art_without_metadata_change() {
    let bytes = png_art();
    let key = art_key("apple", "Delayed Initial");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: std::collections::VecDeque::from([Ok(()), Ok(())]),
      thumbnails: std::collections::VecDeque::from([
        Err("thumbnail not ready".into()),
        Err("still missing".into()),
        Ok(()),
      ]),
      opens: std::collections::VecDeque::from([Ok(FakeStream::of(&bytes))]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();

    let first_art = art_for(&mut io, &key, true, t0, &mut cache, false);
    assert_eq!(first_art, None);
    assert_eq!(cache.attempts, 1);
    assert_eq!(cache.next_retry, Some(t0 + ART_RETRY_INTERVAL));
    let first = snapshot_for_art(&key, first_art);
    let mut last = LastState::Uninitialized;
    assert!(last.changed(&Some(first.clone()), 10, false));
    last = LastState::Session(first.clone());

    // Before the scheduled retry: no properties refetch or stream open.
    assert_eq!(
      art_for(
        &mut io,
        &key,
        true,
        t0 + Duration::from_millis(400),
        &mut cache,
        false
      ),
      None
    );
    assert_eq!(io.fresh_property_fetches, 0);
    assert_eq!(io.open_calls, 0);

    // Retry #1 still sees no thumbnail; retry #2 reveals the real thumbnail.
    assert_eq!(
      art_for(
        &mut io,
        &key,
        true,
        t0 + ART_RETRY_INTERVAL,
        &mut cache,
        false
      ),
      None
    );
    assert_eq!(cache.attempts, 2);
    assert_eq!(io.fresh_property_fetches, 1);

    let art = art_for(
      &mut io,
      &key,
      true,
      t0 + 2 * ART_RETRY_INTERVAL,
      &mut cache,
      false,
    )
    .expect("delayed thumbnail should appear after scheduled retries");
    assert_eq!(art, art_data_url("image/png", &bytes));
    assert_eq!(cache.attempts, 3);
    assert_eq!(io.fresh_property_fetches, 2);
    assert_eq!(io.open_calls, 1);

    let second = snapshot_for_art(&key, Some(art));
    assert!(is_artwork_only_update(&first, &second));
    assert!(!first.same_state(&second));
    assert!(
      last.changed(&Some(second.clone()), 10, false),
      "late art for the same metadata must emit a media-state update"
    );
    last = LastState::Session(second.clone());
    let mut ticked = second;
    ticked.position_ms += 100;
    ticked.captured_at_ms += 100;
    assert!(!last.changed(&Some(ticked), 110, false));
  }

  #[test]
  fn regression_b_immediate_initial_artwork_is_cached_and_unchanged_probe_does_not_refetch() {
    let bytes = png_art();
    let key = art_key("apple", "Immediate Art");
    let signature = signature_of(&bytes, "image/png");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      thumbnails: std::collections::VecDeque::from([Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream::of(&bytes))]),
      signature_probes: std::collections::VecDeque::from([
        Ok(Some(signature.clone())),
        Ok(Some(signature)),
      ]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();

    let art = art_for(&mut io, &key, true, t0, &mut cache, false).expect("immediate art");
    let url = art_data_url("image/png", &bytes);
    assert_eq!(art, url);
    assert_eq!(cache.attempts, 1);
    assert!(cache.verifying);
    let first = snapshot_for_art(&key, Some(art.clone()));
    let last = LastState::Session(first.clone());
    assert!(!last.changed(&Some(first), 10, false));

    // Before the verification interval: no probe or refetch.
    assert_eq!(
      art_for(
        &mut io,
        &key,
        true,
        t0 + Duration::from_millis(400),
        &mut cache,
        false,
      ),
      Some(url.clone())
    );
    assert_eq!(io.signature_probe_calls, 0);
    assert_eq!(io.fresh_property_fetches, 0);

    // First verification probe sees the same thumbnail signature.
    assert_eq!(
      art_for(
        &mut io,
        &key,
        true,
        t0 + ART_RETRY_INTERVAL,
        &mut cache,
        false,
      ),
      Some(url.clone())
    );
    assert_eq!(io.signature_probe_calls, 1);
    assert_eq!(io.last_signature_probe_prefer_initial, Some(false));
    assert_eq!(io.fresh_property_fetches, 0);
    assert_eq!(io.open_calls, 1);
    assert_eq!(cache.attempts, 1);
    assert!(!last.changed(&Some(snapshot_for_art(&key, Some(url))), 10, false));
  }

  #[test]
  fn regression_c_transient_initial_failure_retries_and_emits_artwork_only_update() {
    let bytes = png_art();
    let key = art_key("apple", "Transient Initial");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: std::collections::VecDeque::from([Ok(())]),
      thumbnails: std::collections::VecDeque::from([Ok(()), Ok(())]),
      opens: std::collections::VecDeque::from([
        Err("OpenReadAsync: busy".into()),
        Ok(FakeStream::of(&bytes)),
      ]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();

    let initial_art = art_for(&mut io, &key, true, t0, &mut cache, false);
    assert_eq!(initial_art, None);
    let before = snapshot_for_art(&key, initial_art);
    let last = LastState::Session(before.clone());

    let art = art_for(
      &mut io,
      &key,
      true,
      t0 + ART_RETRY_INTERVAL,
      &mut cache,
      false,
    )
    .expect("transient initial stream failure should retry");
    assert_eq!(art, art_data_url("image/png", &bytes));
    assert_eq!(cache.attempts, 2);
    assert_eq!(io.fresh_property_fetches, 1);
    assert_eq!(io.open_calls, 2);

    let after = snapshot_for_art(&key, Some(art));
    assert!(is_artwork_only_update(&before, &after));
    assert!(last.changed(&Some(after), 10, false));
  }

  #[test]
  fn regression_c_placeholder_initial_artwork_is_replaced_when_thumbnail_signature_changes() {
    let placeholder = png_art();
    let real = downscale_jpeg(&placeholder).expect("real jpeg fixture");
    let placeholder_sig = signature_of(&placeholder, "image/png");
    let real_sig = signature_of(&real, "image/jpeg");
    assert_ne!(placeholder_sig, real_sig);
    let key = art_key("apple", "Apple Music Placeholder");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: std::collections::VecDeque::from([Ok(())]),
      thumbnails: std::collections::VecDeque::from([Ok(()), Ok(())]),
      opens: std::collections::VecDeque::from([
        Ok(FakeStream::of(&placeholder)),
        Ok(fake_stream_with_type(&real, "image/jpeg")),
      ]),
      signature_probes: std::collections::VecDeque::from([
        Ok(Some(placeholder_sig.clone())),
        Ok(Some(real_sig.clone())),
      ]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();

    let initial = art_for(&mut io, &key, true, t0, &mut cache, false)
      .expect("initial placeholder should still produce a usable image");
    assert_eq!(initial, art_data_url("image/png", &placeholder));
    assert_eq!(cache.attempts, 1);
    let before = snapshot_for_art(&key, Some(initial.clone()));
    let last = LastState::Session(before.clone());

    // Same placeholder signature: cached art is kept, no refetch/open.
    assert_eq!(
      art_for(
        &mut io,
        &key,
        true,
        t0 + ART_RETRY_INTERVAL,
        &mut cache,
        false,
      ),
      Some(initial.clone())
    );
    assert_eq!(io.signature_probe_calls, 1);
    assert_eq!(io.fresh_property_fetches, 0);
    assert_eq!(io.open_calls, 1);
    assert_eq!(cache.attempts, 1);

    // Signature changed even though title/artist/album/playback did not.
    let updated = art_for(
      &mut io,
      &key,
      true,
      t0 + 2 * ART_RETRY_INTERVAL,
      &mut cache,
      false,
    )
    .expect("real thumbnail should replace placeholder art");
    let expected = art_data_url("image/jpeg", &real);
    assert_eq!(updated, expected);
    assert_ne!(updated, initial);
    assert_eq!(io.signature_probe_calls, 2);
    assert_eq!(io.fresh_property_fetches, 1);
    assert_eq!(io.open_calls, 2);
    assert_eq!(cache.attempts, 2);
    assert_eq!(cache.signature.as_ref(), Some(&real_sig));

    let after = snapshot_for_art(&key, Some(updated));
    assert!(is_artwork_only_update(&before, &after));
    assert!(last.changed(&Some(after), 10, false));
  }

  #[test]
  fn regression_d_subsequent_track_change_fetches_new_art_immediately() {
    let bytes_a = png_art();
    let bytes_b = encoded_image(image::ImageFormat::Png, 16, 16);
    let key_a = art_key("apple", "First Track");
    let key_b = art_key("apple", "Second Track");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      // The fake's one-shot initial properties are consumed by track A.
      refetched_properties: std::collections::VecDeque::from([Ok(())]),
      thumbnails: std::collections::VecDeque::from([Ok(()), Ok(())]),
      opens: std::collections::VecDeque::from([
        Ok(FakeStream::of(&bytes_a)),
        Ok(FakeStream::of(&bytes_b)),
      ]),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();

    let art_a = art_for(&mut io, &key_a, true, t0, &mut cache, false).expect("first track art");
    assert_eq!(art_a, art_data_url("image/png", &bytes_a));
    let art_b = art_for(
      &mut io,
      &key_b,
      true,
      t0 + Duration::from_millis(500),
      &mut cache,
      false,
    )
    .expect("second track art");
    assert_eq!(art_b, art_data_url("image/png", &bytes_b));
    assert_ne!(art_a, art_b);
    assert_eq!(cache.key.as_ref(), Some(&key_b));
    assert_eq!(cache.url.as_deref(), Some(art_b.as_str()));
    assert_eq!(cache.attempts, 1);
    assert_eq!(io.open_calls, 2);

    let first = snapshot_for_art(&key_a, Some(art_a));
    let second = snapshot_for_art(&key_b, Some(art_b));
    assert!(LastState::Session(first).changed(&Some(second), 10, false));
  }

  #[test]
  fn regression_e_session_replacement_discards_stale_delayed_artwork() {
    let placeholder = png_art();
    let real_a = encoded_image(image::ImageFormat::Png, 16, 16);
    let real_b = downscale_jpeg(&placeholder).expect("session B jpeg");
    let key_a = art_key("apple#0", "Same Song");
    let key_b = art_key("apple#1", "Same Song");
    assert_ne!(key_a, key_b);

    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    let mut io_a = FakeIo {
      initial_properties: Some(Ok(())),
      thumbnails: std::collections::VecDeque::from([Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream::of(&placeholder))]),
      ..Default::default()
    };
    let stale_placeholder =
      art_for(&mut io_a, &key_a, true, t0, &mut cache, false).expect("session A placeholder");
    let gen_a = cache.generation;

    // A delayed result for session A (same title/artist/album) finishes after
    // session B has replaced it.
    let stale_outcome = {
      let mut io_delayed = FakeIo {
        refetched_properties: std::collections::VecDeque::from([Ok(())]),
        thumbnails: std::collections::VecDeque::from([Ok(())]),
        opens: std::collections::VecDeque::from([Ok(FakeStream::of(&real_a))]),
        ..Default::default()
      };
      let outcome = art_attempt(&mut io_delayed, false, &key_a, 2, false);
      assert!(outcome.url.is_some());
      outcome
    };

    let mut io_b = success_io(&real_b);
    let url_b = art_for(
      &mut io_b,
      &key_b,
      true,
      t0 + Duration::from_secs(1),
      &mut cache,
      false,
    )
    .expect("session B art");
    let gen_b = cache.generation;
    assert_ne!(gen_a, gen_b);
    assert_ne!(stale_placeholder, url_b);

    assert_eq!(
      cache.apply_attempt(&key_a, gen_a, &stale_outcome, false),
      None,
      "stale session A result must be discarded"
    );
    assert_eq!(cache.key.as_ref(), Some(&key_b));
    assert_eq!(cache.url.as_deref(), Some(url_b.as_str()));
    assert_eq!(cache.generation, gen_b);
  }

  #[test]
  fn regression_f_no_thumbnail_ever_keeps_placeholder_stable_with_bounded_retries() {
    let key = art_key("apple", "Never Art");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      refetched_properties: (0..30).map(|_| Ok(())).collect(),
      thumbnails: (0..30).map(|_| Err("thumbnail missing".into())).collect(),
      probes: (0..30).map(|_| Ok(false)).collect(),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();

    let first_art = art_for(&mut io, &key, true, t0, &mut cache, false);
    assert_eq!(first_art, None);
    let first = snapshot_for_art(&key, None);
    let mut last = LastState::Session(first);
    for second in 1..=30u64 {
      let art = art_for(
        &mut io,
        &key,
        true,
        t0 + Duration::from_secs(second),
        &mut cache,
        false,
      );
      assert_eq!(art, None);
      let current = snapshot_for_art(&key, None);
      assert!(
        !last.changed(&Some(current.clone()), 10, false),
        "placeholder state must stay stable at second {second}"
      );
      last = LastState::Session(current);
    }
    assert!(cache.exhausted);
    assert_eq!(cache.attempts, 15, "initial attempt + 14 bounded retries");
    assert_eq!(cache.retry_elapsed, ART_RETRY_WINDOW);
    assert_eq!(cache.url, None);
    assert_eq!(io.open_calls, 0);
    assert!(io.probe_calls > 0, "cheap presence probes still run after exhaustion");
    let attempts = cache.attempts;
    let probes = io.probe_calls;
    for second in 31..=35u64 {
      assert_eq!(
        art_for(
          &mut io,
          &key,
          true,
          t0 + Duration::from_secs(second),
          &mut cache,
          false
        ),
        None
      );
    }
    assert_eq!(cache.attempts, attempts, "no additional stream attempts");
    assert!(io.probe_calls > probes, "presence probe is cheap and bounded per poll");
    assert_eq!(io.open_calls, 0);
  }

  #[test]
  fn placeholder_artwork_verification_probes_are_bounded_when_thumbnail_never_changes() {
    let placeholder = png_art();
    let placeholder_sig = signature_of(&placeholder, "image/png");
    let key = art_key("apple", "Stuck Placeholder");
    let mut io = FakeIo {
      initial_properties: Some(Ok(())),
      thumbnails: std::collections::VecDeque::from([Ok(())]),
      opens: std::collections::VecDeque::from([Ok(FakeStream::of(&placeholder))]),
      signature_probes: (0..40)
        .map(|_| Ok(Some(placeholder_sig.clone())))
        .collect(),
      ..Default::default()
    };
    let mut cache = ArtCache::default();
    let t0 = Instant::now();
    let initial = art_for(&mut io, &key, true, t0, &mut cache, false)
      .expect("placeholder art");
    assert_eq!(initial, art_data_url("image/png", &placeholder));

    for second in 1..=30u64 {
      assert_eq!(
        art_for(
          &mut io,
          &key,
          true,
          t0 + Duration::from_secs(second),
          &mut cache,
          false
        ),
        Some(initial.clone())
      );
    }
    assert_eq!(cache.attempts, 1);
    assert_eq!(io.open_calls, 1);
    assert_eq!(io.fresh_property_fetches, 0);
    assert!(!cache.verifying);
    assert!(
      io.signature_probe_calls >= 1
        && io.signature_probe_calls <= ART_RETRY_WINDOW.as_secs() as usize,
      "verification probes must be bounded, got {}",
      io.signature_probe_calls
    );
    let probes = io.signature_probe_calls;
    for second in 31..=40u64 {
      assert_eq!(
        art_for(
          &mut io,
          &key,
          true,
          t0 + Duration::from_secs(second),
          &mut cache,
          false
        ),
        Some(initial.clone())
      );
    }
    assert_eq!(io.signature_probe_calls, probes, "verification must stop after window");
  }

  #[test]
  fn art_key_without_session_would_collide_but_current_key_does_not() {
    let key_a = art_key("apple#0", "Same Song");
    let key_b = art_key("apple#1", "Same Song");
    assert_eq!(key_a.track_key(), key_b.track_key());
    assert_ne!(key_a, key_b);
  }

  #[test]
  fn duration_is_null_when_end_is_not_after_start() {
    assert_eq!(track_duration_ms(0, 0), None);
    assert_eq!(track_duration_ms(10, 10), None);
    assert_eq!(track_duration_ms(10, 5), None);
    assert_eq!(track_duration_ms(0, 2_420_000_000), Some(242_000));
    assert_eq!(track_duration_ms(1_000_000, 2_421_000_000), Some(242_000));
  }

  #[test]
  fn ticks_are_converted_from_100ns_and_clamped() {
    assert_eq!(ticks_to_ms(10_000), 1);
    assert_eq!(ticks_to_ms(1_080_000_000), 108_000);
    assert_eq!(ticks_to_ms(-10_000), 0);
  }

  #[test]
  fn known_sources_are_labelled_case_insensitively() {
    assert_eq!(source_label("Spotify.exe"), "Spotify");
    assert_eq!(source_label("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
    assert_eq!(source_label("AppleMusic.exe"), "Apple Music");
    assert_eq!(source_label("iTunes.exe"), "Apple Music");
    assert_eq!(source_label("Google.Chrome"), "Chrome");
    assert_eq!(source_label("MSEdge.exe"), "Edge");
    assert_eq!(source_label("BraveSoftware.Brave"), "Brave");
    assert_eq!(source_label("firefox.exe"), "Firefox");
    assert_eq!(source_label("Opera.exe"), "Opera");
  }

  #[test]
  fn unknown_source_falls_back_to_the_readable_id() {
    assert_eq!(
      source_label("C:\\Program Files\\VLC\\vlc.exe"),
      "vlc"
    );
    assert_eq!(
      source_label("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
      "Microsoft.ZuneMusic"
    );
    assert_eq!(source_label(""), "Unknown");
  }

  fn base_snapshot() -> MediaSnapshot {
    MediaSnapshot {
      title: "Song".into(),
      artist: "Artist".into(),
      source: "Spotify".into(),
      playing: true,
      playback_rate: 1.0,
      position_ms: 1_000,
      duration_ms: Some(200_000),
      art_data_url: None,
      is_music_app: true,
      is_browser: false,
      album_title: None,
      captured_at_ms: 10,
    }
  }

  #[test]
  fn only_track_state_changes_count_as_new_state() {
    let base = base_snapshot();

    let mut ticked = base.clone();
    ticked.position_ms = 2_000;
    ticked.captured_at_ms = 20;
    assert!(base.same_state(&ticked));

    let mut painted = base.clone();
    painted.art_data_url = Some("data:image/png;base64,AA==".into());
    assert!(!base.same_state(&painted));

    let mut slowed = base.clone();
    slowed.playback_rate = 0.5;
    assert!(!base.same_state(&slowed));

    let mut paused = base.clone();
    paused.playing = false;
    assert!(!base.same_state(&paused));

    let mut renamed = base.clone();
    renamed.title = "Other".into();
    assert!(!base.same_state(&renamed));

    let mut resized = base.clone();
    resized.duration_ms = None;
    assert!(!base.same_state(&resized));
  }

  #[test]
  fn late_art_marks_the_snapshot_changed_without_any_metadata_change() {
    let base = base_snapshot();
    let mut painted = base.clone();
    painted.art_data_url = Some("data:image/png;base64,AA==".into());

    let previous = LastState::Session(base.clone());
    assert!(
      previous.changed(&Some(painted.clone()), 10, false),
      "art arriving for the same track must emit a media-state update"
    );
    assert!(!LastState::Session(painted).changed(
      &Some({
        let mut same = base.clone();
        same.art_data_url = Some("data:image/png;base64,AA==".into());
        same.position_ms = 1_200;
        same
      }),
      10,
      false
    ));
  }

  /// WinRT ticks: one second is 10_000_000 * 100 ns units.
  const SECOND: i64 = 10_000_000;

  #[test]
  fn paused_position_does_not_advance() {
    let last = 100 * SECOND;
    assert_eq!(
      corrected_position_ticks(
        5 * SECOND,
        last,
        last + 15 * SECOND,
        2.0,
        false,
        Some(200 * SECOND),
      ),
      5 * SECOND
    );
  }

  #[test]
  fn playing_advances_by_elapsed_time_since_last_update() {
    let last = 100 * SECOND;
    assert_eq!(
      corrected_position_ticks(
        5 * SECOND,
        last,
        last + 15 * SECOND,
        1.0,
        true,
        Some(200 * SECOND),
      ),
      20 * SECOND
    );
  }

  #[test]
  fn playback_rate_scales_the_elapsed_time() {
    let last = 100 * SECOND;
    assert_eq!(
      corrected_position_ticks(0, last, last + 10 * SECOND, 2.0, true, None),
      20 * SECOND
    );
  }

  #[test]
  fn zero_or_future_last_updated_time_is_ignored() {
    let now = 100 * SECOND;
    assert_eq!(
      corrected_position_ticks(5 * SECOND, 0, now, 2.0, true, None),
      5 * SECOND
    );
    assert_eq!(
      corrected_position_ticks(5 * SECOND, now + SECOND, now, 2.0, true, None),
      5 * SECOND
    );
  }

  #[test]
  fn position_is_clamped_to_the_duration() {
    let last = 100 * SECOND;
    assert_eq!(
      corrected_position_ticks(
        15 * SECOND,
        last,
        last + 15 * SECOND,
        5.0,
        true,
        Some(20 * SECOND),
      ),
      20 * SECOND
    );
  }

  #[test]
  fn drift_only_triggers_above_the_resync_threshold() {
    let base = base_snapshot();
    let mut moved = base.clone();
    moved.position_ms += 1_000;
    assert!(!needs_resync(&base, &moved, base.captured_at_ms));

    moved.position_ms += 1_000;
    assert!(needs_resync(&base, &moved, base.captured_at_ms));
  }

  #[test]
  fn last_state_emits_on_track_session_or_seek_changes() {
    let snapshot = base_snapshot();
    let now = snapshot.captured_at_ms;

    let mut last = LastState::Uninitialized;
    assert!(last.changed(&None, now, false));
    last = LastState::NoSession;
    assert!(!last.changed(&None, now, false));
    assert!(last.changed(&Some(snapshot.clone()), now, false));

    last = LastState::Session(snapshot.clone());
    let mut tick = snapshot.clone();
    tick.position_ms += 100;
    assert!(!last.changed(&Some(tick), now, false));

    assert!(last.changed(&Some(snapshot.clone()), now, true));

    let mut seeked = snapshot.clone();
    seeked.position_ms += RESYNC_THRESHOLD_MS + 1;
    assert!(last.changed(&Some(seeked), now, false));

    assert!(last.changed(&None, now, false));
  }
}
