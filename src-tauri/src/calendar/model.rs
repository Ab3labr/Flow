use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
  Local,
  Ics,
  Google,
  Outlook,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncStatus {
  Connecting,
  Syncing,
  Synced,
  Error,
  NeedsAuth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventStatus {
  Confirmed,
  Tentative,
  Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transparency {
  Opaque,
  Transparent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
  Public,
  Private,
  Confidential,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MeetingProvider {
  GoogleMeet,
  Zoom,
  Teams,
  Webex,
}

/// Persisted account metadata. Runtime status, errors, and per-provider sync
/// state live in `CalendarAccountState` and are never written to settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarAccountMeta {
  pub id: String,
  pub provider: ProviderKind,
  pub name: String,
  pub email: Option<String>,
  pub color: String,
  pub visible: bool,
  #[serde(default)]
  pub calendar_visibility: BTreeMap<String, bool>,
  #[serde(default)]
  pub calendar_names: BTreeMap<String, String>,
  pub source_ref: Option<String>,
}

/// Identity of the always-present, local-only account. Imported calendars are
/// extra `calendar_id`s under this account.
pub const LOCAL_ACCOUNT_ID: &str = "local";
pub const LOCAL_CALENDAR_ID: &str = "local";
pub const LOCAL_ACCOUNT_COLOR: &str = "#8e8e93";

impl CalendarAccountMeta {
  pub fn local_default() -> Self {
    let mut calendar_visibility = BTreeMap::new();
    calendar_visibility.insert(LOCAL_CALENDAR_ID.to_string(), true);
    let mut calendar_names = BTreeMap::new();
    calendar_names.insert(LOCAL_CALENDAR_ID.to_string(), "Local calendar".to_string());
    Self {
      id: LOCAL_ACCOUNT_ID.to_string(),
      provider: ProviderKind::Local,
      name: "Local".to_string(),
      email: None,
      color: LOCAL_ACCOUNT_COLOR.to_string(),
      visible: true,
      calendar_visibility,
      calendar_names,
      source_ref: None,
    }
  }
}

/// Adds the built-in local account when it is missing. Idempotent: an existing
/// `local` account (including imported calendar metadata) is never replaced.
/// Returns true when the account was inserted.
pub fn ensure_local_account(accounts: &mut Vec<CalendarAccountMeta>) -> bool {
  if accounts.iter().any(|account| account.id == LOCAL_ACCOUNT_ID) {
    return false;
  }
  accounts.insert(0, CalendarAccountMeta::local_default());
  true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarRuntimeInfo {
  pub id: String,
  pub name: String,
  pub color: String,
  pub visible: bool,
}

/// Runtime-only account state for one `CalendarSnapshot`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarAccountState {
  pub id: String,
  pub status: SyncStatus,
  pub last_synced_at: Option<i64>,
  pub error: Option<String>,
  pub calendars: Vec<CalendarRuntimeInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingInfo {
  pub url: String,
  pub provider: MeetingProvider,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginalDateTime {
  pub raw: String,
  pub kind: OriginalDateTimeKind,
  pub timezone: Option<String>,
  pub offset_minutes: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OriginalDateTimeKind {
  Utc,
  NamedTz,
  Floating,
  DateOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventMoment {
  pub instant_ms: i64,
  pub original: OriginalDateTime,
}

// `rename_all` covers the variant tags; `rename_all_fields` is needed for the
// struct-variant fields so the JSON matches the camelCase frontend DTOs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EventTiming {
  Timed { start: EventMoment, end: EventMoment },
  AllDay {
    start_date: NaiveDate,
    end_date_exclusive: NaiveDate,
    calendar_timezone: Option<String>,
  },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurrenceIdentity {
  pub series_id: Option<String>,
  pub recurrence_id: Option<OriginalDateTime>,
  pub is_exception: bool,
  pub sequence: Option<i64>,
  pub rrule: Option<String>,
  pub rdates: Vec<String>,
  pub exdates: Vec<String>,
}

/// Canonical event as persisted in `local.json`/`cache.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredCalendarEvent {
  pub id: String,
  pub account_id: String,
  pub calendar_id: String,
  pub provider: ProviderKind,
  pub source_id: String,
  pub title: String,
  pub description: Option<String>,
  pub location: Option<String>,
  pub url: Option<String>,
  pub status: EventStatus,
  pub transparency: Transparency,
  pub visibility: Visibility,
  pub timing: EventTiming,
  pub recurrence: RecurrenceIdentity,
  pub meeting: Option<MeetingInfo>,
  pub source_updated_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurrenceView {
  pub series_id: Option<String>,
  pub recurrence_id: Option<String>,
  pub is_exception: bool,
}

/// Derived display event for the frontend. Never persisted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEventView {
  pub id: String,
  pub account_id: String,
  pub calendar_id: String,
  pub title: String,
  pub detail: String,
  pub time: String,
  pub starts_at: i64,
  pub ends_at: i64,
  pub all_day: bool,
  pub timezone: Option<String>,
  pub color: String,
  pub location: Option<String>,
  pub meeting_url: Option<String>,
  pub meeting_provider: Option<MeetingProvider>,
  pub status: EventStatus,
  pub live: bool,
  pub is_editable: bool,
  pub recurrence: RecurrenceView,
}

/// File-scoped storage corruption surfaced to the UI in a snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarRuntimeError {
  pub code: String,
  pub message: String,
  pub file_name: String,
  pub quarantine_file_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarSnapshot {
  pub accounts: Vec<CalendarAccountState>,
  pub events: Vec<CalendarEventView>,
  pub next_event: Option<CalendarEventView>,
  pub storage_errors: Vec<CalendarRuntimeError>,
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::settings::AppSettings;

  #[test]
  fn local_account_default_is_local_only() {
    let account = CalendarAccountMeta::local_default();
    assert_eq!(account.id, LOCAL_ACCOUNT_ID);
    assert_eq!(account.provider, ProviderKind::Local);
    assert_eq!(account.email, None);
    assert_eq!(account.source_ref, None);
    assert!(account.visible);
    assert_eq!(account.calendar_visibility.get(LOCAL_CALENDAR_ID), Some(&true));
    assert_eq!(
      account.calendar_names.get(LOCAL_CALENDAR_ID).map(String::as_str),
      Some("Local calendar")
    );
  }

  #[test]
  fn ensure_local_account_is_idempotent_and_preserves_metadata() {
    let mut accounts = Vec::new();
    assert!(ensure_local_account(&mut accounts));
    assert_eq!(accounts.len(), 1);

    accounts[0]
      .calendar_names
      .insert("ics-import-1".to_string(), "Team feed".to_string());
    assert!(!ensure_local_account(&mut accounts));
    assert_eq!(accounts.len(), 1);
    assert_eq!(
      accounts[0].calendar_names.get("ics-import-1").map(String::as_str),
      Some("Team feed")
    );
  }

  #[test]
  fn settings_deserializes_without_runtime_status() {
    let settings: AppSettings = serde_json::from_str(
      r##"{
        "calendarAccounts": [{
          "id": "local",
          "provider": "local",
          "name": "Local",
          "color": "#ff0000",
          "visible": true,
          "calendarVisibility": { "local": true },
          "calendarNames": { "local": "Local calendar" },
          "sourceRef": null
        }]
      }"##,
    )
    .unwrap();

    let accounts: &Vec<CalendarAccountMeta> = &settings.calendar_accounts;
    assert_eq!(accounts.len(), 1);
    let account = &accounts[0];
    assert_eq!(account.id, "local");
    assert_eq!(account.provider, ProviderKind::Local);
    assert_eq!(account.email, None);
    assert_eq!(account.calendar_visibility.get("local"), Some(&true));
    assert_eq!(
      account.calendar_names.get("local").map(String::as_str),
      Some("Local calendar")
    );
    assert_eq!(account.source_ref, None);

    let json = serde_json::to_string(&settings).unwrap();
    assert!(!json.contains("\"status\""));
    assert!(!json.contains("\"error\""));
  }

  #[test]
  fn legacy_status_field_is_ignored_on_load() {
    let account: CalendarAccountMeta = serde_json::from_str(
      r##"{
        "id": "work",
        "provider": "google",
        "name": "Work",
        "email": "me@example.com",
        "color": "#123456",
        "visible": true,
        "status": "synced"
      }"##,
    )
    .unwrap();

    assert_eq!(account.provider, ProviderKind::Google);
    assert!(account.calendar_visibility.is_empty());
    assert!(account.calendar_names.is_empty());
    assert_eq!(account.source_ref, None);

    let json = serde_json::to_string(&account).unwrap();
    assert!(!json.contains("\"status\""));
  }

  #[test]
  fn stored_event_cache_omits_derived_fields() {
    let event = StoredCalendarEvent {
      id: "local-1".to_string(),
      account_id: "local".to_string(),
      calendar_id: "local".to_string(),
      provider: ProviderKind::Local,
      source_id: "local-1".to_string(),
      title: "Design review".to_string(),
      description: Some("Review the calendar phase".to_string()),
      location: None,
      url: None,
      status: EventStatus::Confirmed,
      transparency: Transparency::Opaque,
      visibility: Visibility::Private,
      timing: EventTiming::AllDay {
        start_date: NaiveDate::from_ymd_opt(2026, 11, 25).unwrap(),
        end_date_exclusive: NaiveDate::from_ymd_opt(2026, 11, 26).unwrap(),
        calendar_timezone: Some("Europe/Berlin".to_string()),
      },
      recurrence: RecurrenceIdentity {
        series_id: Some("series-1".to_string()),
        recurrence_id: Some(OriginalDateTime {
          raw: "20261125".to_string(),
          kind: OriginalDateTimeKind::DateOnly,
          timezone: None,
          offset_minutes: None,
        }),
        is_exception: false,
        sequence: Some(2),
        rrule: Some("FREQ=WEEKLY".to_string()),
        rdates: vec!["20261202".to_string()],
        exdates: vec!["20261209".to_string()],
      },
      meeting: None,
      source_updated_at: Some(1_764_000_000),
    };

    let value = serde_json::to_value(&event).unwrap();
    let json = value.to_string();
    assert!(!json.contains("\"time\""));
    assert!(!json.contains("\"detail\""));
    assert!(!json.contains("\"live\""));
    assert!(!json.contains("\"isEditable\""));

    assert_eq!(value["timing"]["kind"], "allDay");
    assert_eq!(value["timing"]["startDate"], "2026-11-25");
    assert_eq!(value["timing"]["endDateExclusive"], "2026-11-26");
    assert_eq!(value["timing"]["calendarTimezone"], "Europe/Berlin");
    assert_eq!(value["recurrence"]["seriesId"], "series-1");
    assert_eq!(value["recurrence"]["recurrenceId"]["raw"], "20261125");
    assert_eq!(value["recurrence"]["recurrenceId"]["kind"], "dateOnly");
    assert_eq!(value["recurrence"]["rdates"][0], "20261202");
    assert_eq!(value["recurrence"]["exdates"][0], "20261209");
  }
}
