use crate::calendar::meetings::extract_meeting_url;
use crate::calendar::model::{
  EventMoment, EventStatus, EventTiming, OriginalDateTime, OriginalDateTimeKind, ProviderKind,
  RecurrenceIdentity, StoredCalendarEvent, Transparency, Visibility,
};
use crate::calendar::store::{CalendarCache, CalendarStore, StoreError};
use chrono::{DateTime, Datelike, NaiveDate, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalEventDraft {
  pub title: String,
  pub start_ms: i64,
  pub end_ms: i64,
  #[serde(default)]
  pub all_day: bool,
  #[serde(default)]
  pub description: Option<String>,
  #[serde(default)]
  pub location: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalendarError {
  NotFound(String),
  Invalid(String),
  StorageUnavailable(&'static str),
  Io(String),
}

fn map_store_error(error: StoreError) -> CalendarError {
  match error {
    StoreError::Io(message) => CalendarError::Io(message),
    StoreError::StorageUnavailable(file) => CalendarError::StorageUnavailable(file),
  }
}

fn raw_utc(ms: i64) -> Result<String, CalendarError> {
  let naive = DateTime::<Utc>::from_timestamp_millis(ms)
    .map(|value| value.naive_utc())
    .ok_or_else(|| CalendarError::Invalid("Event date is out of range".to_string()))?;
  Ok(format!(
    "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
    naive.year(),
    naive.month(),
    naive.day(),
    naive.hour(),
    naive.minute(),
    naive.second()
  ))
}

fn moment(ms: i64) -> Result<EventMoment, CalendarError> {
  Ok(EventMoment {
    instant_ms: ms,
    original: OriginalDateTime {
      raw: raw_utc(ms)?,
      kind: OriginalDateTimeKind::Utc,
      timezone: None,
      offset_minutes: None,
    },
  })
}

fn date_utc(ms: i64) -> Result<NaiveDate, CalendarError> {
  DateTime::<Utc>::from_timestamp_millis(ms)
    .map(|value| value.date_naive())
    .ok_or_else(|| CalendarError::Invalid("Event date is out of range".to_string()))
}

fn build_event(id: u64, draft: LocalEventDraft) -> Result<StoredCalendarEvent, CalendarError> {
  if draft.title.trim().is_empty() {
    return Err(CalendarError::Invalid("Title is required".to_string()));
  }
  if draft.end_ms <= draft.start_ms {
    return Err(CalendarError::Invalid(
      "Event end must be after start".to_string(),
    ));
  }
  let timing = if draft.all_day {
    let start_date = date_utc(draft.start_ms)?;
    let end_date_exclusive = date_utc(draft.end_ms)?;
    if end_date_exclusive <= start_date {
      return Err(CalendarError::Invalid(
        "All-day end date must follow the start date".to_string(),
      ));
    }
    EventTiming::AllDay {
      start_date,
      end_date_exclusive,
      calendar_timezone: None,
    }
  } else {
    EventTiming::Timed {
      start: moment(draft.start_ms)?,
      end: moment(draft.end_ms)?,
    }
  };
  let id = format!("local-event-{id}");
  let meeting = extract_meeting_url(
    None,
    draft.location.as_deref(),
    draft.description.as_deref(),
  );
  Ok(StoredCalendarEvent {
    source_id: id.clone(),
    id,
    account_id: "local".to_string(),
    calendar_id: "local".to_string(),
    provider: ProviderKind::Local,
    title: draft.title,
    description: draft.description,
    location: draft.location,
    url: None,
    status: EventStatus::Confirmed,
    transparency: Transparency::Opaque,
    visibility: Visibility::Public,
    timing,
    recurrence: RecurrenceIdentity {
      series_id: None,
      recurrence_id: None,
      is_exception: false,
      sequence: None,
      rrule: None,
      rdates: Vec::new(),
      exdates: Vec::new(),
    },
    meeting,
    source_updated_at: None,
  })
}

/// Local-event CRUD over the persisted `local.json` store. Every successful
/// mutation is written atomically; IDs are never reused after deletion.
pub struct LocalAdapter {
  config_dir: PathBuf,
  cache: CalendarCache,
}

impl LocalAdapter {
  pub fn new(config_dir: PathBuf, cache: CalendarCache) -> Self {
    Self { config_dir, cache }
  }

  fn commit_local(&mut self, cache: CalendarCache) -> Result<(), CalendarError> {
    CalendarStore::save_local(&self.config_dir, &cache).map_err(map_store_error)?;
    self.cache = cache;
    Ok(())
  }

  pub fn create(&mut self, draft: LocalEventDraft) -> Result<StoredCalendarEvent, CalendarError> {
    let mut next = self.cache.clone();
    let event = build_event(next.next_local_id, draft)?;
    next.next_local_id += 1;
    next.local_events.push(event.clone());
    // The counter lives in cache.json; persist it before the event so a failed
    // local write can never cause an ID to be reused.
    CalendarStore::save_cache(&self.config_dir, &next).map_err(map_store_error)?;
    CalendarStore::save_local(&self.config_dir, &next).map_err(map_store_error)?;
    self.cache = next;
    Ok(event)
  }

  pub fn update(
    &mut self,
    id: &str,
    draft: LocalEventDraft,
  ) -> Result<StoredCalendarEvent, CalendarError> {
    let mut next = self.cache.clone();
    let current = next
      .local_events
      .iter()
      .find(|event| event.id == id)
      .ok_or_else(|| CalendarError::NotFound(id.to_string()))?;
    let counter = current
      .id
      .strip_prefix("local-event-")
      .and_then(|value| value.parse::<u64>().ok())
      .ok_or_else(|| CalendarError::Invalid("Invalid local event id".to_string()))?;
    let event = build_event(counter, draft)?;
    let slot = next
      .local_events
      .iter_mut()
      .find(|event| event.id == id)
      .expect("checked above");
    *slot = event.clone();
    self.commit_local(next)?;
    Ok(event)
  }

  pub fn delete(&mut self, id: &str) -> Result<(), CalendarError> {
    let mut next = self.cache.clone();
    let position = next
      .local_events
      .iter()
      .position(|event| event.id == id)
      .ok_or_else(|| CalendarError::NotFound(id.to_string()))?;
    next.local_events.remove(position);
    self.commit_local(next)
  }

  pub fn cache(&self) -> &CalendarCache {
    &self.cache
  }

  pub fn into_cache(self) -> CalendarCache {
    self.cache
  }
}

#[cfg(test)]
mod tests {
  use super::{CalendarError, LocalAdapter, LocalEventDraft};
  use crate::calendar::model::{
    CalendarRuntimeError, EventStatus, EventTiming, ProviderKind, StoredCalendarEvent,
    Transparency,
  };
  use crate::calendar::store::CalendarStore;
  use chrono::NaiveDate;
  use std::fs;
  use std::path::{Path, PathBuf};
  use std::sync::atomic::{AtomicU64, Ordering};

  struct TestDir(PathBuf);

  impl TestDir {
    fn new(tag: &str) -> Self {
      static NEXT: AtomicU64 = AtomicU64::new(0);
      let dir = std::env::temp_dir().join(format!(
        "float-calendar-adapter-{}-{}-{}",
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
  }

  impl Drop for TestDir {
    fn drop(&mut self) {
      let _ = fs::remove_dir_all(&self.0);
    }
  }

  fn draft(title: &str, start_ms: i64) -> LocalEventDraft {
    LocalEventDraft {
      title: title.to_string(),
      start_ms,
      end_ms: start_ms + 3_600_000,
      all_day: false,
      description: Some("Bring the roadmap".to_string()),
      location: Some("Room 1".to_string()),
    }
  }

  #[test]
  fn create_update_delete_uses_monotonic_ids_and_persists() {
    let dir = TestDir::new("crud");
    let cache = CalendarStore::load(dir.path()).unwrap();
    let mut adapter = LocalAdapter::new(dir.path().to_path_buf(), cache);

    let first = adapter.create(draft("Design review", 1_764_000_000_000)).unwrap();
    assert_eq!(first.id, "local-event-1");
    assert_eq!(first.source_id, "local-event-1");
    assert_eq!(first.account_id, "local");
    assert_eq!(first.calendar_id, "local");
    assert_eq!(first.provider, ProviderKind::Local);
    assert_eq!(first.status, EventStatus::Confirmed);
    assert_eq!(first.transparency, Transparency::Opaque);
    assert_eq!(first.description.as_deref(), Some("Bring the roadmap"));
    assert_eq!(first.location.as_deref(), Some("Room 1"));
    assert!(matches!(first.timing, EventTiming::Timed { .. }));
    assert_eq!(adapter.cache().local_events.len(), 1);

    let second = adapter.create(draft("Standup", 1_764_003_600_000)).unwrap();
    assert_eq!(second.id, "local-event-2");

    let updated = adapter
      .update(
        "local-event-1",
        LocalEventDraft {
          title: "Renamed review".to_string(),
          ..draft("unused", 1_764_000_000_000)
        },
      )
      .unwrap();
    assert_eq!(updated.id, "local-event-1");
    assert_eq!(updated.title, "Renamed review");
    assert_eq!(adapter.cache().local_events[0].title, "Renamed review");

    adapter.delete("local-event-2").unwrap();
    let third = adapter.create(draft("Retro", 1_764_007_200_000)).unwrap();
    assert_eq!(third.id, "local-event-3");

    let reloaded = CalendarStore::load(dir.path()).unwrap();
    let ids: Vec<&str> = reloaded.local_events.iter().map(|event| event.id.as_str()).collect();
    assert_eq!(ids, vec!["local-event-1", "local-event-3"]);
    assert_eq!(reloaded.local_events[0].title, "Renamed review");
    assert_eq!(reloaded.next_local_id, 4);
    assert_eq!(adapter.into_cache().next_local_id, 4);
  }

  #[test]
  fn invalid_drafts_and_missing_ids_are_rejected() {
    let dir = TestDir::new("invalid");
    let cache = CalendarStore::load(dir.path()).unwrap();
    let mut adapter = LocalAdapter::new(dir.path().to_path_buf(), cache);

    assert!(matches!(
      adapter.create(draft("", 1_764_000_000_000)),
      Err(CalendarError::Invalid(_))
    ));
    let mut bad_range = draft("Bad range", 1_764_000_000_000);
    bad_range.end_ms = bad_range.start_ms;
    assert!(matches!(
      adapter.create(bad_range),
      Err(CalendarError::Invalid(_))
    ));
    assert_eq!(
      adapter.update("missing", draft("Update", 1_764_000_000_000)),
      Err(CalendarError::NotFound("missing".to_string()))
    );
    assert_eq!(
      adapter.delete("missing"),
      Err(CalendarError::NotFound("missing".to_string()))
    );
    assert!(adapter.cache().local_events.is_empty());
  }

  #[test]
  fn all_day_draft_uses_exclusive_date_range() {
    let dir = TestDir::new("all-day");
    let cache = CalendarStore::load(dir.path()).unwrap();
    let mut adapter = LocalAdapter::new(dir.path().to_path_buf(), cache);
    let start = NaiveDate::from_ymd_opt(2026, 11, 25)
      .unwrap()
      .and_hms_opt(0, 0, 0)
      .unwrap()
      .and_utc()
      .timestamp_millis();
    let end = NaiveDate::from_ymd_opt(2026, 11, 26)
      .unwrap()
      .and_hms_opt(0, 0, 0)
      .unwrap()
      .and_utc()
      .timestamp_millis();

    let mut all_day = draft("Travel", start);
    all_day.end_ms = start + 86_400_000;
    all_day.all_day = true;
    all_day.description = None;
    all_day.location = None;
    let event = adapter.create(all_day).unwrap().timing;

    let StoredCalendarEvent { timing, .. } = adapter.cache().local_events[0].clone();
    assert_eq!(
      timing,
      EventTiming::AllDay {
        start_date: NaiveDate::from_ymd_opt(2026, 11, 25).unwrap(),
        end_date_exclusive: NaiveDate::from_ymd_opt(2026, 11, 26).unwrap(),
        calendar_timezone: None,
      }
    );
    assert!(matches!(event, EventTiming::AllDay { .. }));
    assert_eq!(end - start, 86_400_000);
    assert_eq!(adapter.cache().local_events[0].description, None);
  }

  #[test]
  fn storage_corruption_blocks_local_writes() {
    let dir = TestDir::new("blocked");
    let mut cache = CalendarStore::load(dir.path()).unwrap();
    cache.storage_errors.push(CalendarRuntimeError {
      code: "local_storage_corrupt".to_string(),
      message: "Float preserved the damaged local calendar file.".to_string(),
      file_name: "local.json".to_string(),
      quarantine_file_name: None,
    });
    let mut adapter = LocalAdapter::new(dir.path().to_path_buf(), cache);

    assert_eq!(
      adapter.create(draft("Blocked", 1_764_000_000_000)),
      Err(CalendarError::StorageUnavailable("local.json"))
    );
    assert!(adapter.cache().local_events.is_empty());
    assert!(!dir.path().join("local.json").exists());
  }

  #[test]
  fn draft_defaults_are_camel_case() {
    let draft: LocalEventDraft =
      serde_json::from_str(r#"{"title":"Lunch","startMs":1000,"endMs":2000}"#).unwrap();
    assert_eq!(draft.title, "Lunch");
    assert_eq!(draft.start_ms, 1000);
    assert_eq!(draft.end_ms, 2000);
    assert!(!draft.all_day);
    assert_eq!(draft.description, None);
    assert_eq!(draft.location, None);
  }
}
