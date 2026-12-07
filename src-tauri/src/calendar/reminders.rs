use crate::calendar::model::{CalendarEventView, EventStatus};
use chrono::{LocalResult, NaiveDate, NaiveDateTime, TimeZone};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::str::FromStr;

const WINDOW_MS: i64 = 5 * 60 * 1000;
const REMINDER_MINUTES: i64 = 5;
const ACTIVITY_ID: &str = "meeting";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderCandidate {
  pub event_id: String,
  pub title: String,
  pub starts_at: i64,
  /// Always "meeting" so compact-bar priority/TTL behavior is unchanged.
  pub activity_id: String,
}

fn timezone(tz_id: &str) -> Tz {
  Tz::from_str(tz_id).unwrap_or(Tz::UTC)
}

fn digits(value: &str, start: usize, len: usize) -> Option<u32> {
  value.get(start..start + len)?.parse::<u32>().ok()
}

fn parse_naive(value: &str) -> Option<NaiveDateTime> {
  let (date, time) = if value.len() >= 15 && value.as_bytes().get(8) == Some(&b'T') {
    (&value[..8], Some(&value[9..15]))
  } else {
    (value, None)
  };
  if date.len() != 8 {
    return None;
  }
  let date = NaiveDate::from_ymd_opt(
    digits(date, 0, 4)? as i32,
    digits(date, 4, 2)?,
    digits(date, 6, 2)?,
  )?;
  let (hour, minute, second) = match time {
    Some(time) => (digits(time, 0, 2)?, digits(time, 2, 2)?, digits(time, 4, 2)?),
    None => (0, 0, 0),
  };
  date.and_hms_opt(hour, minute, second)
}

/// Recomputes a floating/named-zone RFC 5545 raw value in `tz_id`. Invalid
/// timezone ids fall back to UTC; malformed raw values return `None`.
pub fn normalize_floating_start_ms(raw: &str, tz_id: &str) -> Option<i64> {
  let text = raw.trim();
  if let Some(utc) = text.strip_suffix('Z') {
    return parse_naive(utc).map(|naive| naive.and_utc().timestamp_millis());
  }
  let naive = parse_naive(text)?;
  match timezone(tz_id).from_local_datetime(&naive) {
    LocalResult::Single(value) | LocalResult::Ambiguous(value, _) => Some(value.timestamp_millis()),
    LocalResult::None => Some(naive.and_utc().timestamp_millis()),
  }
}

fn eligible(event: &CalendarEventView, now_ms: i64) -> bool {
  !event.all_day
    && event.status != EventStatus::Cancelled
    && event.starts_at > now_ms
    && event.starts_at.saturating_sub(now_ms) <= WINDOW_MS
}

fn key(event: &CalendarEventView) -> (String, i64, i64) {
  (event.id.clone(), event.starts_at, REMINDER_MINUTES)
}

/// In-memory reminder lifecycle. Dedup keys never leave this process.
#[derive(Debug, Default)]
pub struct ReminderState {
  fired: BTreeSet<(String, i64, i64)>,
  last_now_ms: Option<i64>,
  last_tz_id: Option<String>,
}

impl ReminderState {
  pub fn new() -> Self {
    Self::default()
  }

  pub fn evaluate(
    &mut self,
    now_ms: i64,
    tz_id: &str,
    events: &[CalendarEventView],
  ) -> Vec<ReminderCandidate> {
    // Cancellation removes the pending key and leaves the compact bar to the
    // caller, which clears its activity when no candidate is emitted.
    for event in events.iter().filter(|event| event.status == EventStatus::Cancelled) {
      self.fired.retain(|key| key.0 != event.id);
    }

    if self.last_tz_id.as_deref() != Some(tz_id) {
      // A timezone identity change invalidates every previously normalized
      // start; a still-eligible event may fire once under the new key.
      self.fired.clear();
    } else if self
      .last_now_ms
      .is_some_and(|last| now_ms.saturating_sub(last) > WINDOW_MS)
    {
      // Forward clock/sleep-wake jump: keep only keys still in the current
      // window so stale ones never survive into the resumed session.
      let current: BTreeSet<_> = events.iter().filter(|event| eligible(event, now_ms)).map(key).collect();
      self.fired.retain(|key| current.contains(key));
    }
    self.last_now_ms = Some(now_ms);
    self.last_tz_id = Some(tz_id.to_string());

    let mut candidates = Vec::new();
    for event in events.iter().filter(|event| eligible(event, now_ms)) {
      if self.fired.insert(key(event)) {
        candidates.push(ReminderCandidate {
          event_id: event.id.clone(),
          title: event.title.clone(),
          starts_at: event.starts_at,
          activity_id: ACTIVITY_ID.to_string(),
        });
      }
    }
    candidates.sort_by(|a, b| a.starts_at.cmp(&b.starts_at).then(a.event_id.cmp(&b.event_id)));
    candidates
  }
}

#[cfg(test)]
mod tests {
  use super::{normalize_floating_start_ms, ReminderState};
  use crate::calendar::model::{CalendarEventView, EventStatus, RecurrenceView};
  use chrono::NaiveDate;

  const WINDOW_MS: i64 = 300_000;

  fn utc_ms(day: u32, hour: u32, minute: u32) -> i64 {
    NaiveDate::from_ymd_opt(2026, 11, day)
      .unwrap()
      .and_hms_opt(hour, minute, 0)
      .unwrap()
      .and_utc()
      .timestamp_millis()
  }

  fn view(id: &str, starts_at: i64, status: EventStatus) -> CalendarEventView {
    CalendarEventView {
      id: id.to_string(),
      account_id: "local".to_string(),
      calendar_id: "local".to_string(),
      title: format!("Event {id}"),
      detail: String::new(),
      time: String::new(),
      starts_at,
      ends_at: starts_at + 3_600_000,
      all_day: false,
      timezone: Some("UTC".to_string()),
      color: "#ff0000".to_string(),
      location: None,
      meeting_url: None,
      meeting_provider: None,
      status,
      live: false,
      is_editable: true,
      recurrence: RecurrenceView {
        series_id: None,
        recurrence_id: None,
        is_exception: false,
      },
    }
  }

  #[test]
  fn startup_fires_within_five_minutes() {
    let now = 1_000_000;
    let events = vec![
      view("eligible", now + WINDOW_MS, EventStatus::Confirmed),
      view("too-far", now + WINDOW_MS + 1, EventStatus::Confirmed),
    ];
    let candidates = ReminderState::new().evaluate(now, "UTC", &events);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].event_id, "eligible");
    assert_eq!(candidates[0].title, "Event eligible");
    assert_eq!(candidates[0].starts_at, now + WINDOW_MS);
    assert_eq!(candidates[0].activity_id, "meeting");
  }

  #[test]
  fn startup_skips_started_event() {
    let now = 1_000_000;
    let events = vec![
      view("started", now - 1, EventStatus::Confirmed),
      view("future", now + 60_000, EventStatus::Confirmed),
    ];
    let candidates = ReminderState::new().evaluate(now, "UTC", &events);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].event_id, "future");
  }

  #[test]
  fn sleep_wake_skips_missed_event() {
    let now = 1_000_000;
    let events = vec![view("missed", now + 120_000, EventStatus::Confirmed)];
    let mut state = ReminderState::new();
    assert_eq!(state.evaluate(now, "UTC", &events).len(), 1);
    assert!(state.evaluate(now + 600_000, "UTC", &events).is_empty());
  }

  #[test]
  fn clock_jump_backward_does_not_duplicate() {
    let now = 1_000_000;
    let events = vec![view("back", now + 180_000, EventStatus::Confirmed)];
    let mut state = ReminderState::new();
    assert_eq!(state.evaluate(now, "UTC", &events).len(), 1);
    // A one-minute backward jump leaves the event eligible, but its key was
    // already fired in this process.
    assert!(state.evaluate(now - 60_000, "UTC", &events).is_empty());
  }

  #[test]
  fn timezone_change_invalidates_old_key() {
    let now = 1_000_000;
    let events = vec![view("tz", now + 120_000, EventStatus::Confirmed)];
    let mut state = ReminderState::new();
    assert_eq!(state.evaluate(now, "UTC", &events).len(), 1);
    assert_eq!(state.evaluate(now, "Europe/Berlin", &events).len(), 1);
    assert!(state.evaluate(now, "Europe/Berlin", &events).is_empty());
  }

  #[test]
  fn floating_time_uses_current_local_timezone() {
    let raw = "20261125T090000";
    assert_eq!(
      normalize_floating_start_ms(raw, "America/New_York"),
      Some(utc_ms(25, 14, 0))
    );
    assert_eq!(normalize_floating_start_ms(raw, "UTC"), Some(utc_ms(25, 9, 0)));
    assert_eq!(normalize_floating_start_ms(raw, "Not/AZone"), Some(utc_ms(25, 9, 0)));
    assert_eq!(normalize_floating_start_ms("not-a-date", "UTC"), None);
  }

  #[test]
  fn floating_time_key_changes_after_timezone_change() {
    let raw = "20261125T090000";
    let utc_start = normalize_floating_start_ms(raw, "UTC").unwrap();
    let ny_start = normalize_floating_start_ms(raw, "America/New_York").unwrap();
    assert_ne!(utc_start, ny_start);

    let utc_events = vec![view("floating", utc_start, EventStatus::Confirmed)];
    let ny_events = vec![view("floating", ny_start, EventStatus::Confirmed)];
    let mut state = ReminderState::new();
    assert_eq!(state.evaluate(utc_start - 120_000, "UTC", &utc_events).len(), 1);
    assert_eq!(
      state.evaluate(ny_start - 120_000, "America/New_York", &ny_events).len(),
      1
    );
  }

  #[test]
  fn reminder_dedup_does_not_survive_restart() {
    let now = 1_000_000;
    let events = vec![view("restart", now + 120_000, EventStatus::Confirmed)];
    let mut before_restart = ReminderState::new();
    assert_eq!(before_restart.evaluate(now, "UTC", &events).len(), 1);
    assert!(before_restart.evaluate(now, "UTC", &events).is_empty());
    // A fresh process has no in-memory dedup keys.
    assert_eq!(ReminderState::new().evaluate(now, "UTC", &events).len(), 1);
  }

  #[test]
  fn rescheduled_event_invalidates_old_key() {
    let now = 1_000_000;
    let mut state = ReminderState::new();
    let original = vec![view("moved", now + 120_000, EventStatus::Confirmed)];
    assert_eq!(state.evaluate(now, "UTC", &original).len(), 1);

    let rescheduled = vec![view("moved", now + 240_000, EventStatus::Confirmed)];
    assert_eq!(state.evaluate(now, "UTC", &rescheduled).len(), 1);
    assert!(state.evaluate(now, "UTC", &rescheduled).is_empty());
  }

  #[test]
  fn cancelled_event_clears_reminder() {
    let now = 1_000_000;
    let mut state = ReminderState::new();
    let confirmed = vec![view("cancelled", now + 120_000, EventStatus::Confirmed)];
    assert_eq!(state.evaluate(now, "UTC", &confirmed).len(), 1);

    let cancelled = vec![view("cancelled", now + 120_000, EventStatus::Cancelled)];
    assert!(state.evaluate(now, "UTC", &cancelled).is_empty());
    assert_eq!(state.evaluate(now, "UTC", &confirmed).len(), 1);
  }

  #[test]
  fn overlap_selects_earliest_start() {
    let now = 1_000_000;
    let events = vec![
      view("late", now + 240_000, EventStatus::Confirmed),
      view("early", now + 60_000, EventStatus::Confirmed),
    ];
    let candidates = ReminderState::new().evaluate(now, "UTC", &events);
    assert_eq!(
      candidates.iter().map(|candidate| candidate.event_id.as_str()).collect::<Vec<_>>(),
      vec!["early", "late"]
    );
    assert!(candidates.iter().all(|candidate| candidate.activity_id == "meeting"));
  }

  #[test]
  fn all_day_events_do_not_remind() {
    let now = 1_000_000;
    let mut all_day = view("holiday", now + 120_000, EventStatus::Confirmed);
    all_day.all_day = true;
    let events = vec![all_day, view("standup", now + 180_000, EventStatus::Confirmed)];
    let candidates = ReminderState::new().evaluate(now, "UTC", &events);
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].event_id, "standup");
  }
}
