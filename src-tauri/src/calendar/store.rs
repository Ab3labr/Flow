use crate::calendar::model::{CalendarRuntimeError, StoredCalendarEvent};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const LOCAL_FILE: &str = "local.json";
const CACHE_FILE: &str = "cache.json";
const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;
const LOCAL_CORRUPT_CODE: &str = "local_storage_corrupt";
const CACHE_CORRUPT_CODE: &str = "provider_cache_corrupt";
const LOCAL_CORRUPT_MESSAGE: &str =
  "Float preserved the damaged local calendar file. Its events are unavailable until repaired.";
const CACHE_CORRUPT_MESSAGE: &str =
  "Float preserved the damaged provider calendar cache. Its events are unavailable until repaired.";

fn default_next_local_id() -> u64 {
  1
}

/// On-disk shape of `local.json`. Only canonical local events are stored.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalFile {
  #[serde(default)]
  events: Vec<StoredCalendarEvent>,
}

/// On-disk shape of `cache.json`. Provider events, reconciliation bookkeeping
/// and the monotonic local-ID counter are kept together.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CacheFile {
  #[serde(default)]
  cache_events: Vec<StoredCalendarEvent>,
  #[serde(default)]
  tombstones: BTreeMap<String, i64>,
  #[serde(default)]
  sync_cursors: BTreeMap<String, String>,
  #[serde(default)]
  validators: BTreeMap<String, String>,
  #[serde(default = "default_next_local_id")]
  next_local_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarCache {
  pub local_events: Vec<StoredCalendarEvent>,
  pub cache_events: Vec<StoredCalendarEvent>,
  pub tombstones: BTreeMap<String, i64>,
  pub sync_cursors: BTreeMap<String, String>,
  pub validators: BTreeMap<String, String>,
  #[serde(default = "default_next_local_id")]
  pub next_local_id: u64,
  #[serde(default)]
  pub storage_errors: Vec<CalendarRuntimeError>,
}

impl Default for CalendarCache {
  fn default() -> Self {
    Self {
      local_events: Vec::new(),
      cache_events: Vec::new(),
      tombstones: BTreeMap::new(),
      sync_cursors: BTreeMap::new(),
      validators: BTreeMap::new(),
      next_local_id: default_next_local_id(),
      storage_errors: Vec::new(),
    }
  }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
  Io(String),
  StorageUnavailable(&'static str),
}

enum FileBytes {
  Missing,
  Bytes(Vec<u8>),
  Oversized,
}

fn read_file(path: &Path) -> Result<FileBytes, StoreError> {
  let metadata = match fs::metadata(path) {
    Ok(metadata) => metadata,
    Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(FileBytes::Missing),
    Err(error) => {
      return Err(StoreError::Io(format!(
        "{}: {}",
        path.display(),
        error
      )))
    }
  };
  if !metadata.is_file() {
    return Err(StoreError::Io(format!("{} is not a file", path.display())));
  }
  if metadata.len() > MAX_FILE_BYTES {
    return Ok(FileBytes::Oversized);
  }
  fs::read(path)
    .map(FileBytes::Bytes)
    .map_err(|error| StoreError::Io(format!("{}: {}", path.display(), error)))
}

/// Move damaged bytes aside instead of overwriting them. If the rename fails,
/// the original file and its bytes are left untouched.
fn quarantine(path: &Path) -> Option<String> {
  let name = path.file_name()?.to_str()?;
  let nanos = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_nanos();
  let quarantine_name = format!("{name}.corrupt-{nanos}");
  fs::rename(path, path.with_file_name(&quarantine_name)).ok()?;
  Some(quarantine_name)
}

fn corruption_error(path: &Path, code: &str, message: &str) -> CalendarRuntimeError {
  CalendarRuntimeError {
    code: code.to_string(),
    message: message.to_string(),
    file_name: path
      .file_name()
      .and_then(|name| name.to_str())
      .unwrap_or("unknown")
      .to_string(),
    quarantine_file_name: quarantine(path),
  }
}

fn has_corruption(cache: &CalendarCache, code: &str) -> bool {
  cache.storage_errors.iter().any(|error| error.code == code)
}

fn cleanup_temp(path: &Path) {
  if fs::remove_file(path).is_err() {
    let _ = fs::remove_dir_all(path);
  }
}

/// Writes through a uniquely named temp file and renames over the target.
/// This gives atomic replacement against process crashes and failed writes;
/// it does not fsync the file or directory, so it is not a power-loss
/// durability guarantee.
fn atomic_write_bytes(path: &Path, content: &[u8]) -> Result<(), StoreError> {
  let parent = path
    .parent()
    .ok_or_else(|| StoreError::Io("Missing calendar directory".to_string()))?;
  fs::create_dir_all(parent).map_err(|error| StoreError::Io(error.to_string()))?;
  let name = path
    .file_name()
    .and_then(|name| name.to_str())
    .ok_or_else(|| StoreError::Io("Invalid calendar file name".to_string()))?;
  static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
  let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
  let temp = parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), sequence));
  if let Err(error) = fs::write(&temp, content) {
    cleanup_temp(&temp);
    return Err(StoreError::Io(error.to_string()));
  }
  if let Err(error) = fs::rename(&temp, path) {
    cleanup_temp(&temp);
    return Err(StoreError::Io(error.to_string()));
  }
  Ok(())
}

fn atomic_write(path: &Path, content: &str) -> Result<(), StoreError> {
  atomic_write_bytes(path, content.as_bytes())
}

pub struct CalendarStore;

impl CalendarStore {
  /// Loads both files independently; one damaged file never hides the other.
  pub fn load(config_dir: &Path) -> Result<CalendarCache, StoreError> {
    let mut cache = CalendarCache::default();
    let local_path = config_dir.join(LOCAL_FILE);
    match read_file(&local_path)? {
      FileBytes::Missing => {}
      FileBytes::Oversized => cache.storage_errors.push(corruption_error(
        &local_path,
        LOCAL_CORRUPT_CODE,
        LOCAL_CORRUPT_MESSAGE,
      )),
      FileBytes::Bytes(bytes) => match serde_json::from_slice::<LocalFile>(&bytes) {
        Ok(file) => cache.local_events = file.events,
        Err(_) => cache.storage_errors.push(corruption_error(
          &local_path,
          LOCAL_CORRUPT_CODE,
          LOCAL_CORRUPT_MESSAGE,
        )),
      },
    }

    let cache_path = config_dir.join(CACHE_FILE);
    match read_file(&cache_path)? {
      FileBytes::Missing => {}
      FileBytes::Oversized => cache.storage_errors.push(corruption_error(
        &cache_path,
        CACHE_CORRUPT_CODE,
        CACHE_CORRUPT_MESSAGE,
      )),
      FileBytes::Bytes(bytes) => match serde_json::from_slice::<CacheFile>(&bytes) {
        Ok(file) => {
          cache.cache_events = file.cache_events;
          cache.tombstones = file.tombstones;
          cache.sync_cursors = file.sync_cursors;
          cache.validators = file.validators;
          cache.next_local_id = file.next_local_id;
        }
        Err(_) => cache.storage_errors.push(corruption_error(
          &cache_path,
          CACHE_CORRUPT_CODE,
          CACHE_CORRUPT_MESSAGE,
        )),
      },
    }
    Ok(cache)
  }

  /// Writes each file whose matching corruption error is absent.
  pub fn save(config_dir: &Path, cache: &CalendarCache) -> Result<(), StoreError> {
    match (Self::save_local(config_dir, cache), Self::save_cache(config_dir, cache)) {
      (Ok(()), Ok(())) => Ok(()),
      (Err(error), _) => Err(error),
      (_, Err(error)) => Err(error),
    }
  }

  pub fn save_local(config_dir: &Path, cache: &CalendarCache) -> Result<(), StoreError> {
    if has_corruption(cache, LOCAL_CORRUPT_CODE) {
      return Err(StoreError::StorageUnavailable(LOCAL_FILE));
    }
    let file = LocalFile {
      events: cache.local_events.clone(),
    };
    let json = serde_json::to_string(&file).map_err(|error| StoreError::Io(error.to_string()))?;
    atomic_write(&config_dir.join(LOCAL_FILE), &json)
  }

  pub fn save_cache(config_dir: &Path, cache: &CalendarCache) -> Result<(), StoreError> {
    if has_corruption(cache, CACHE_CORRUPT_CODE) {
      return Err(StoreError::StorageUnavailable(CACHE_FILE));
    }
    let json = Self::cache_file_json(cache)?;
    atomic_write(&config_dir.join(CACHE_FILE), &json)
  }

  /// Serializes the exact on-disk `cache.json` representation without writing.
  /// Storage errors are runtime-only and intentionally excluded.
  pub fn cache_file_json(cache: &CalendarCache) -> Result<String, StoreError> {
    let file = CacheFile {
      cache_events: cache.cache_events.clone(),
      tombstones: cache.tombstones.clone(),
      sync_cursors: cache.sync_cursors.clone(),
      validators: cache.validators.clone(),
      next_local_id: cache.next_local_id,
    };
    serde_json::to_string(&file).map_err(|error| StoreError::Io(error.to_string()))
  }

  /// Atomically replaces a file with exact bytes. Used by the calendar
  /// transaction journal and its verified rollback/roll-forward paths.
  pub fn write_bytes(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    atomic_write_bytes(path, bytes)
  }
}

#[cfg(test)]
mod tests {
  use super::{CalendarCache, CalendarStore, StoreError};
  use crate::calendar::model::{
    CalendarRuntimeError, EventMoment, EventStatus, EventTiming, OriginalDateTime,
    OriginalDateTimeKind, ProviderKind, RecurrenceIdentity, StoredCalendarEvent, Transparency,
    Visibility,
  };
  use std::collections::BTreeMap;
  use std::fs;
  use std::path::{Path, PathBuf};
  use std::sync::atomic::{AtomicU64, Ordering};

  struct TestDir(PathBuf);

  impl TestDir {
    fn new(tag: &str) -> Self {
      static NEXT: AtomicU64 = AtomicU64::new(0);
      let dir = std::env::temp_dir().join(format!(
        "float-calendar-store-{}-{}-{}",
        tag,
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
      ));
      fs::create_dir_all(&dir).unwrap();
      Self(dir)
    }

    fn path(&self) -> &Path {
      &self.0
    }

    fn file(&self, name: &str) -> PathBuf {
      self.0.join(name)
    }
  }

  impl Drop for TestDir {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  fn empty_cache() -> CalendarCache {
    CalendarCache {
      local_events: Vec::new(),
      cache_events: Vec::new(),
      tombstones: BTreeMap::new(),
      sync_cursors: BTreeMap::new(),
      validators: BTreeMap::new(),
      next_local_id: 1,
      storage_errors: Vec::new(),
    }
  }

  fn event(id: &str, start_ms: i64, end_ms: i64) -> StoredCalendarEvent {
    let moment = |instant_ms: i64| EventMoment {
      instant_ms,
      original: OriginalDateTime {
        raw: "20261125T090000Z".to_string(),
        kind: OriginalDateTimeKind::Utc,
        timezone: None,
        offset_minutes: None,
      },
    };
    StoredCalendarEvent {
      id: id.to_string(),
      account_id: "local".to_string(),
      calendar_id: "local".to_string(),
      provider: ProviderKind::Local,
      source_id: id.to_string(),
      title: "Design review".to_string(),
      description: None,
      location: None,
      url: None,
      status: EventStatus::Confirmed,
      transparency: Transparency::Opaque,
      visibility: Visibility::Public,
      timing: EventTiming::Timed {
        start: moment(start_ms),
        end: moment(end_ms),
      },
      recurrence: RecurrenceIdentity {
        series_id: None,
        recurrence_id: None,
        is_exception: false,
        sequence: None,
        rrule: None,
        rdates: Vec::new(),
        exdates: Vec::new(),
      },
      meeting: None,
      source_updated_at: None,
    }
  }

  fn assert_preserved(dir: &TestDir, file_name: &str, original: &[u8], error: &CalendarRuntimeError) {
    assert!(!error.message.contains("Design review"));
    assert!(!error.message.contains(original.iter().map(|b| *b as char).collect::<String>().as_str()));
    match &error.quarantine_file_name {
      Some(quarantine) => {
        assert!(quarantine.starts_with(&format!("{file_name}.corrupt-")));
        assert_eq!(fs::read(dir.file(quarantine)).unwrap(), original);
        assert!(!dir.file(file_name).exists());
      }
      None => {
        // Quarantine rename failed; the original bytes must still be in place.
        assert_eq!(fs::read(dir.file(file_name)).unwrap(), original);
      }
    }
  }

  fn no_temp_files(dir: &TestDir) {
    let leftovers: Vec<String> = fs::read_dir(dir.path())
      .unwrap()
      .filter_map(Result::ok)
      .map(|entry| entry.file_name().to_string_lossy().into_owned())
      .filter(|name| name.starts_with(".local.json.") || name.starts_with(".cache.json."))
      .filter(|name| name.ends_with(".tmp"))
      .collect();
    assert!(leftovers.is_empty(), "temp files left behind: {leftovers:?}");
  }

  #[test]
  fn create_edit_delete_persists() {
    let dir = TestDir::new("crud");
    let mut cache = CalendarStore::load(dir.path()).unwrap();
    assert!(cache.local_events.is_empty());

    cache.local_events.push(event("local-event-1", 1000, 2000));
    CalendarStore::save_local(dir.path(), &cache).unwrap();
    let mut reloaded = CalendarStore::load(dir.path()).unwrap();
    assert_eq!(reloaded.local_events.len(), 1);
    assert_eq!(reloaded.local_events[0].title, "Design review");

    reloaded.local_events[0].title = "Updated review".to_string();
    CalendarStore::save_local(dir.path(), &reloaded).unwrap();
    let edited = CalendarStore::load(dir.path()).unwrap();
    assert_eq!(edited.local_events[0].title, "Updated review");

    let mut cleared = edited;
    cleared.local_events.clear();
    CalendarStore::save_local(dir.path(), &cleared).unwrap();
    let final_cache = CalendarStore::load(dir.path()).unwrap();
    assert!(final_cache.local_events.is_empty());
    assert!(final_cache.storage_errors.is_empty());
  }

  #[test]
  fn restart_reload_restores_events_and_id_counter() {
    let dir = TestDir::new("restart");
    let mut cache = empty_cache();
    cache.local_events.push(event("local-event-9", 1000, 2000));
    cache.cache_events.push(event("google-1", 3000, 4000));
    cache.tombstones.insert("google-2".to_string(), 1234);
    cache.sync_cursors.insert("google".to_string(), "cursor-1".to_string());
    cache.validators.insert("google".to_string(), "etag-1".to_string());
    cache.next_local_id = 12;
    CalendarStore::save(dir.path(), &cache).unwrap();

    let reloaded = CalendarStore::load(dir.path()).unwrap();
    assert_eq!(reloaded.local_events[0].id, "local-event-9");
    assert_eq!(reloaded.cache_events[0].id, "google-1");
    assert_eq!(reloaded.tombstones.get("google-2"), Some(&1234));
    assert_eq!(reloaded.sync_cursors.get("google").map(String::as_str), Some("cursor-1"));
    assert_eq!(reloaded.validators.get("google").map(String::as_str), Some("etag-1"));
    assert_eq!(reloaded.next_local_id, 12);
    assert!(reloaded.storage_errors.is_empty());
  }

  #[test]
  fn missing_files_start_empty() {
    let dir = TestDir::new("missing");
    let cache = CalendarStore::load(dir.path()).unwrap();
    assert!(cache.local_events.is_empty());
    assert!(cache.cache_events.is_empty());
    assert!(cache.tombstones.is_empty());
    assert!(cache.sync_cursors.is_empty());
    assert!(cache.validators.is_empty());
    assert_eq!(cache.next_local_id, 1);
    assert!(cache.storage_errors.is_empty());
  }

  #[test]
  fn corrupt_local_storage_is_quarantined_and_exposed() {
    let dir = TestDir::new("corrupt-local");
    let bytes = br#"{"events":[{"id":"local-event-1","provider":"local"}]}"#;
    fs::write(dir.file("local.json"), bytes).unwrap();

    let cache = CalendarStore::load(dir.path()).unwrap();
    assert_eq!(cache.storage_errors.len(), 1);
    let error = &cache.storage_errors[0];
    assert_eq!(error.code, "local_storage_corrupt");
    assert_eq!(error.file_name, "local.json");
    assert!(error.quarantine_file_name.is_some());
    assert!(error.message.contains("local"));
    assert_preserved(&dir, "local.json", bytes, error);
    assert!(cache.local_events.is_empty());
    assert!(cache.cache_events.is_empty());
  }

  #[test]
  fn corrupt_provider_cache_is_quarantined_and_exposed() {
    let dir = TestDir::new("corrupt-cache");
    let bytes = br#"{"cacheEvents":[{"id":"google-1","provider":"ics"}],"nextLocalId":3}"#;
    fs::write(dir.file("cache.json"), bytes).unwrap();

    let cache = CalendarStore::load(dir.path()).unwrap();
    assert_eq!(cache.storage_errors.len(), 1);
    let error = &cache.storage_errors[0];
    assert_eq!(error.code, "provider_cache_corrupt");
    assert_eq!(error.file_name, "cache.json");
    assert!(error.quarantine_file_name.is_some());
    assert!(error.message.contains("provider"));
    assert_preserved(&dir, "cache.json", bytes, error);
    assert!(cache.cache_events.is_empty());
    assert!(cache.local_events.is_empty());
  }

  #[test]
  fn corrupt_local_bytes_are_preserved() {
    let dir = TestDir::new("preserve-local");
    let bytes = br#"{"events":[{"id":"local-event-2","provider":"local","title":"Design review"}]}"#;
    fs::write(dir.file("local.json"), bytes).unwrap();

    let first = CalendarStore::load(dir.path()).unwrap();
    assert_preserved(&dir, "local.json", bytes, &first.storage_errors[0]);
    let second = CalendarStore::load(dir.path()).unwrap();
    assert!(second.storage_errors.is_empty());
    assert!(second.local_events.is_empty());
    assert!(!dir.file("local.json").exists());
  }

  #[test]
  fn corrupt_provider_bytes_are_preserved() {
    let dir = TestDir::new("preserve-cache");
    let bytes = br#"{"cacheEvents":[{"id":"google-1","provider":"google"}],"tombstones":"bad"}"#;
    fs::write(dir.file("cache.json"), bytes).unwrap();

    let first = CalendarStore::load(dir.path()).unwrap();
    assert_preserved(&dir, "cache.json", bytes, &first.storage_errors[0]);
    let second = CalendarStore::load(dir.path()).unwrap();
    assert!(second.storage_errors.is_empty());
    assert!(second.cache_events.is_empty());
    assert!(!dir.file("cache.json").exists());
  }

  #[test]
  fn corrupt_local_does_not_hide_valid_provider_cache() {
    let dir = TestDir::new("split-local");
    let bytes = br#"{"events":[{"id":"local-event-3","provider":"local"}]}"#;
    fs::write(dir.file("local.json"), bytes).unwrap();
    let mut valid = empty_cache();
    valid.cache_events.push(event("google-1", 1000, 2000));
    valid.tombstones.insert("google-2".to_string(), 99);
    valid.next_local_id = 8;
    CalendarStore::save_cache(dir.path(), &valid).unwrap();

    let mut loaded = CalendarStore::load(dir.path()).unwrap();
    assert_preserved(&dir, "local.json", bytes, &loaded.storage_errors[0]);
    assert_eq!(loaded.storage_errors.len(), 1);
    assert_eq!(loaded.storage_errors[0].code, "local_storage_corrupt");
    assert_eq!(loaded.cache_events[0].id, "google-1");
    assert_eq!(loaded.tombstones.get("google-2"), Some(&99));
    assert_eq!(loaded.next_local_id, 8);

    // The uncorrupted file remains writable even while the other is blocked.
    loaded.cache_events.clear();
    CalendarStore::save_cache(dir.path(), &loaded).unwrap();
    let after = CalendarStore::load(dir.path()).unwrap();
    assert!(after.cache_events.is_empty());
    // The damaged local file was quarantined, so it no longer produces an
    // error; the valid cache file survived both writes.
    assert!(after.storage_errors.is_empty());
    assert!(!dir.file("local.json").exists());
    assert!(dir.file("cache.json").exists());
  }

  #[test]
  fn corrupt_provider_cache_does_not_hide_valid_local_events() {
    let dir = TestDir::new("split-cache");
    let bytes = br#"{"cacheEvents":[{"id":"google-1","provider":"google"}]}"#;
    fs::write(dir.file("cache.json"), bytes).unwrap();
    let mut valid = empty_cache();
    valid.local_events.push(event("local-event-4", 1000, 2000));
    valid.next_local_id = 6;
    CalendarStore::save_local(dir.path(), &valid).unwrap();

    let loaded = CalendarStore::load(dir.path()).unwrap();
    assert_preserved(&dir, "cache.json", bytes, &loaded.storage_errors[0]);
    assert_eq!(loaded.storage_errors.len(), 1);
    assert_eq!(loaded.storage_errors[0].code, "provider_cache_corrupt");
    assert_eq!(loaded.local_events[0].id, "local-event-4");

    // The uncorrupted file remains writable even while the other is blocked.
    // nextLocalId lives in cache.json, which is damaged and stays untouched.
    CalendarStore::save_local(dir.path(), &loaded).unwrap();
    let after = CalendarStore::load(dir.path()).unwrap();
    assert_eq!(after.local_events[0].id, "local-event-4");
    // The damaged cache was quarantined; the second load finds no error, and
    // the valid local file still holds the surviving event.
    assert!(after.storage_errors.is_empty());
    assert!(!dir.file("cache.json").exists());
  }

  #[test]
  fn both_corrupt_files_return_two_errors() {
    let dir = TestDir::new("both-corrupt");
    let local_bytes = br#"{"events":[{"id":"local-event-5","provider":"local"}]}"#;
    let cache_bytes = br#"{"cacheEvents":[{"id":"google-1","provider":"google"}]}"#;
    fs::write(dir.file("local.json"), local_bytes).unwrap();
    fs::write(dir.file("cache.json"), cache_bytes).unwrap();

    let cache = CalendarStore::load(dir.path()).unwrap();
    assert_eq!(cache.storage_errors.len(), 2);
    let local = cache
      .storage_errors
      .iter()
      .find(|error| error.code == "local_storage_corrupt")
      .unwrap();
    let provider = cache
      .storage_errors
      .iter()
      .find(|error| error.code == "provider_cache_corrupt")
      .unwrap();
    assert_preserved(&dir, "local.json", local_bytes, local);
    assert_preserved(&dir, "cache.json", cache_bytes, provider);
    assert!(cache.local_events.is_empty());
    assert!(cache.cache_events.is_empty());

    assert_eq!(
      CalendarStore::save_local(dir.path(), &cache),
      Err(StoreError::StorageUnavailable("local.json"))
    );
    assert_eq!(
      CalendarStore::save_cache(dir.path(), &cache),
      Err(StoreError::StorageUnavailable("cache.json"))
    );
  }

  #[test]
  fn atomic_temp_files_are_cleaned_up() {
    let dir = TestDir::new("temp-cleanup");
    let cache = empty_cache();
    CalendarStore::save_local(dir.path(), &cache).unwrap();
    CalendarStore::save_cache(dir.path(), &cache).unwrap();
    no_temp_files(&dir);

    // A directory at the target path makes the final rename fail; the temp
    // copy must still be removed.
    fs::remove_file(dir.file("local.json")).unwrap();
    fs::create_dir(dir.file("local.json")).unwrap();
    assert!(matches!(
      CalendarStore::save_local(dir.path(), &cache),
      Err(StoreError::Io(_))
    ));
    no_temp_files(&dir);
  }

  #[test]
  fn temp_is_cleaned_up_when_write_fails() {
    let dir = TestDir::new("temp-write-failure");
    let cache = empty_cache();
    let pid = std::process::id();
    // Occupy every possible temp path with a directory so fs::write fails
    // after the unique temp path is chosen. Cleanup must remove that path.
    let occupied: Vec<PathBuf> = (0..512)
      .map(|sequence| dir.file(&format!(".local.json.{pid}.{sequence}.tmp")))
      .collect();
    for path in &occupied {
      fs::create_dir(path).unwrap();
    }
    assert!(matches!(
      CalendarStore::save_local(dir.path(), &cache),
      Err(StoreError::Io(_))
    ));
    // All other occupied paths are fixtures; exactly the chosen temp path
    // must have been cleaned up on the failed write.
    let remaining = occupied.iter().filter(|path| path.exists()).count();
    assert_eq!(
      remaining,
      occupied.len() - 1,
      "the temp path chosen for the failed write was left behind"
    );
    assert!(!dir.file("local.json").exists());
  }
}
