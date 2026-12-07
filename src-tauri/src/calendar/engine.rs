use crate::calendar::model::{
  CalendarAccountMeta, CalendarAccountState, CalendarEventView, CalendarRuntimeInfo,
  CalendarSnapshot, EventMoment, EventStatus, EventTiming, OriginalDateTimeKind, ProviderKind,
  RecurrenceView, StoredCalendarEvent, SyncStatus, Transparency,
};
use crate::calendar::reminders::normalize_floating_start_ms;
use crate::calendar::store::CalendarCache;
use chrono::{DateTime, LocalResult, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use std::str::FromStr;

const DEFAULT_COLOR: &str = "#8e8e93";

fn timezone(tz_id: &str) -> Tz {
  Tz::from_str(tz_id).unwrap_or(Tz::UTC)
}

fn naive_ms(naive: NaiveDateTime, tz_id: &str) -> i64 {
  match timezone(tz_id).from_local_datetime(&naive) {
    LocalResult::Single(value) | LocalResult::Ambiguous(value, _) => value.timestamp_millis(),
    LocalResult::None => naive.and_utc().timestamp_millis(),
  }
}

fn recompute_ms(moment: &EventMoment, tz_id: &str) -> i64 {
  match moment.original.kind {
    // A floating value has no zone of its own, so it moves with the viewer.
    OriginalDateTimeKind::Floating => {
      normalize_floating_start_ms(&moment.original.raw, tz_id).unwrap_or(moment.instant_ms)
    }
    // A named zone keeps its original IANA identity: only the display zone
    // changes when the user moves. One shared parser with reminders: a raw
    // trailing Z stays authoritative as UTC.
    OriginalDateTimeKind::NamedTz => {
      let zone = moment
        .original
        .timezone
        .as_deref()
        .filter(|candidate| Tz::from_str(candidate).is_ok())
        .unwrap_or(tz_id);
      normalize_floating_start_ms(&moment.original.raw, zone).unwrap_or(moment.instant_ms)
    }
    OriginalDateTimeKind::Utc | OriginalDateTimeKind::DateOnly => moment.instant_ms,
  }
}

fn all_day_ms(date: NaiveDate, tz_id: &str) -> i64 {
  date
    .and_hms_opt(0, 0, 0)
    .map(|naive| naive_ms(naive, tz_id))
    .unwrap_or(0)
}

fn time_label(starts_at: i64, ends_at: i64, tz_id: &str) -> String {
  let tz = timezone(tz_id);
  match (
    DateTime::<Utc>::from_timestamp_millis(starts_at).map(|value| value.with_timezone(&tz)),
    DateTime::<Utc>::from_timestamp_millis(ends_at).map(|value| value.with_timezone(&tz)),
  ) {
    (Some(start), Some(end)) => format!(
      "{:02}:{:02} - {:02}:{:02}",
      start.hour(),
      start.minute(),
      end.hour(),
      end.minute()
    ),
    _ => String::new(),
  }
}

struct DerivedEvent {
  source: StoredCalendarEvent,
  starts_at: i64,
  ends_at: i64,
  all_day: bool,
  time: String,
  timezone: Option<String>,
}

/// Turns canonical stored events into display views and selects the next
/// upcoming event. Everything is derived on demand; the cache is never
/// rewritten here.
pub struct CalendarEngine {
  cache: CalendarCache,
  accounts: Vec<CalendarAccountMeta>,
  events: Vec<DerivedEvent>,
}

impl CalendarEngine {
  pub fn new(cache: CalendarCache, accounts: Vec<CalendarAccountMeta>, tz_id: &str) -> Self {
    let mut events: Vec<DerivedEvent> = cache
      .local_events
      .iter()
      .chain(cache.cache_events.iter())
      .filter(|event| event.transparency == Transparency::Opaque)
      .map(|event| {
        let (starts_at, ends_at, all_day, timezone) = match &event.timing {
          EventTiming::Timed { start, end } => (
            recompute_ms(start, tz_id),
            recompute_ms(end, tz_id),
            false,
            Some(
              start
                .original
                .timezone
                .clone()
                .unwrap_or_else(|| match start.original.kind {
                  OriginalDateTimeKind::Utc | OriginalDateTimeKind::DateOnly => "UTC".to_string(),
                  OriginalDateTimeKind::Floating | OriginalDateTimeKind::NamedTz => {
                    tz_id.to_string()
                  }
                }),
            ),
          ),
          EventTiming::AllDay {
            start_date,
            end_date_exclusive,
            calendar_timezone,
          } => (
            all_day_ms(*start_date, tz_id),
            all_day_ms(*end_date_exclusive, tz_id),
            true,
            calendar_timezone.clone(),
          ),
        };
        DerivedEvent {
          source: event.clone(),
          starts_at,
          ends_at,
          all_day,
          time: if all_day {
            "All day".to_string()
          } else {
            time_label(starts_at, ends_at, tz_id)
          },
          timezone,
        }
      })
      .collect();
    // All-day first, then soonest start, then id for a stable tie-break.
    events.sort_by(|a, b| {
      b.all_day
        .cmp(&a.all_day)
        .then(a.starts_at.cmp(&b.starts_at))
        .then(a.source.id.cmp(&b.source.id))
    });
    Self {
      cache,
      accounts,
      events,
    }
  }

  fn account(&self, id: &str) -> Option<&CalendarAccountMeta> {
    self.accounts.iter().find(|account| account.id == id)
  }

  fn visible(&self, event: &DerivedEvent) -> bool {
    match self.account(&event.source.account_id) {
      None => true,
      Some(account) => {
        account.visible
          && *account
            .calendar_visibility
            .get(&event.source.calendar_id)
            .unwrap_or(&true)
      }
    }
  }

  fn view(&self, event: &DerivedEvent, now_ms: i64) -> CalendarEventView {
    let color = self
      .account(&event.source.account_id)
      .map(|account| account.color.clone())
      .unwrap_or_else(|| DEFAULT_COLOR.to_string());
    let is_editable =
      event.source.account_id == "local" && event.source.provider == ProviderKind::Local;
    CalendarEventView {
      id: event.source.id.clone(),
      account_id: event.source.account_id.clone(),
      calendar_id: event.source.calendar_id.clone(),
      title: event.source.title.clone(),
      detail: event.source.description.clone().unwrap_or_default(),
      time: event.time.clone(),
      starts_at: event.starts_at,
      ends_at: event.ends_at,
      all_day: event.all_day,
      timezone: event.timezone.clone(),
      color,
      location: event.source.location.clone(),
      meeting_url: event.source.meeting.as_ref().map(|meeting| meeting.url.clone()),
      meeting_provider: event.source.meeting.as_ref().map(|meeting| meeting.provider),
      status: event.source.status,
      live: event.starts_at <= now_ms && now_ms < event.ends_at,
      is_editable,
      recurrence: RecurrenceView {
        series_id: event.source.recurrence.series_id.clone(),
        recurrence_id: event.source
          .recurrence
          .recurrence_id
          .as_ref()
          .map(|original| original.raw.clone()),
        is_exception: event.source.recurrence.is_exception,
      },
    }
  }

  pub fn snapshot(&self, now_ms: i64) -> CalendarSnapshot {
    let events = self
      .events
      .iter()
      .filter(|event| self.visible(event) && event.source.status != EventStatus::Cancelled)
      .map(|event| self.view(event, now_ms))
      .collect();
    CalendarSnapshot {
      accounts: self
        .accounts
        .iter()
        .map(|account| CalendarAccountState {
          id: account.id.clone(),
          status: SyncStatus::Synced,
          last_synced_at: None,
          error: None,
          calendars: account
            .calendar_names
            .iter()
            .map(|(id, name)| CalendarRuntimeInfo {
              id: id.clone(),
              name: name.clone(),
              color: account.color.clone(),
              visible: *account.calendar_visibility.get(id).unwrap_or(&true),
            })
            .collect(),
        })
        .collect(),
      events,
      next_event: self.next_event(now_ms),
      storage_errors: self.cache.storage_errors.clone(),
    }
  }

  pub fn next_event(&self, now_ms: i64) -> Option<CalendarEventView> {
    // Display ordering (all-day first) must not decide the next meeting: an
    // imminent timed event outranks a later all-day event. Select by soonest
    // eligible start, with id as a stable tie-break.
    let mut eligible: Vec<&DerivedEvent> = self
      .events
      .iter()
      .filter(|event| {
        self.visible(event)
          && event.source.status != EventStatus::Cancelled
          && event.ends_at > now_ms
      })
      .collect();
    eligible.sort_by(|a, b| {
      a.starts_at
        .cmp(&b.starts_at)
        .then(a.source.id.cmp(&b.source.id))
    });
    eligible.first().map(|event| self.view(event, now_ms))
  }
}

#[cfg(test)]
mod tests {
  use super::CalendarEngine;
  use crate::calendar::model::{
    CalendarAccountMeta, EventMoment, EventStatus, EventTiming, MeetingInfo, MeetingProvider,
    OriginalDateTime, OriginalDateTimeKind, ProviderKind, RecurrenceIdentity, StoredCalendarEvent,
    SyncStatus, Transparency, Visibility,
  };
  use crate::calendar::store::CalendarCache;
  use chrono::NaiveDate;
  use std::collections::BTreeMap;

  fn utc_ms(day: u32, hour: u32, minute: u32) -> i64 {
    NaiveDate::from_ymd_opt(2026, 11, day)
      .unwrap()
      .and_hms_opt(hour, minute, 0)
      .unwrap()
      .and_utc()
      .timestamp_millis()
  }

  fn moment(ms: i64, raw: &str, kind: OriginalDateTimeKind) -> EventMoment {
    EventMoment {
      instant_ms: ms,
      original: OriginalDateTime {
        raw: raw.to_string(),
        kind,
        timezone: None,
        offset_minutes: None,
      },
    }
  }

  fn timed(
    id: &str,
    account_id: &str,
    calendar_id: &str,
    start_ms: i64,
    end_ms: i64,
    status: EventStatus,
    transparency: Transparency,
  ) -> StoredCalendarEvent {
    timed_raw(
      id,
      account_id,
      calendar_id,
      start_ms,
      end_ms,
      "20261125T090000Z",
      "20261125T100000Z",
      OriginalDateTimeKind::Utc,
      status,
      transparency,
    )
  }

  fn named_tz(
    id: &str,
    tz_id: &str,
    start_raw: &str,
    end_raw: &str,
  ) -> StoredCalendarEvent {
    let mut event = timed_raw(
      id,
      "local",
      "local",
      0,
      0,
      start_raw,
      end_raw,
      OriginalDateTimeKind::NamedTz,
      EventStatus::Confirmed,
      Transparency::Opaque,
    );
    if let EventTiming::Timed { start, end } = &mut event.timing {
      start.original.timezone = Some(tz_id.to_string());
      end.original.timezone = Some(tz_id.to_string());
    }
    event
  }

  fn utc_date_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    NaiveDate::from_ymd_opt(year, month, day)
      .unwrap()
      .and_hms_opt(hour, minute, 0)
      .unwrap()
      .and_utc()
      .timestamp_millis()
  }

  fn timed_raw(
    id: &str,
    account_id: &str,
    calendar_id: &str,
    start_ms: i64,
    end_ms: i64,
    start_raw: &str,
    end_raw: &str,
    kind: OriginalDateTimeKind,
    status: EventStatus,
    transparency: Transparency,
  ) -> StoredCalendarEvent {
    StoredCalendarEvent {
      id: id.to_string(),
      account_id: account_id.to_string(),
      calendar_id: calendar_id.to_string(),
      provider: ProviderKind::Local,
      source_id: id.to_string(),
      title: format!("Event {id}"),
      description: None,
      location: None,
      url: None,
      status,
      transparency,
      visibility: Visibility::Public,
      timing: EventTiming::Timed {
        start: moment(start_ms, start_raw, kind),
        end: moment(end_ms, end_raw, kind),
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

  fn all_day(id: &str, day: u32) -> StoredCalendarEvent {
    let mut event = timed(id, "local", "local", utc_ms(day, 9, 0), utc_ms(day, 10, 0),
      EventStatus::Confirmed, Transparency::Opaque);
    event.timing = EventTiming::AllDay {
      start_date: NaiveDate::from_ymd_opt(2026, 11, day).unwrap(),
      end_date_exclusive: NaiveDate::from_ymd_opt(2026, 11, day + 1).unwrap(),
      calendar_timezone: None,
    };
    event
  }

  fn account(id: &str, visible: bool, hidden_calendar: Option<&str>) -> CalendarAccountMeta {
    let mut calendar_visibility = BTreeMap::new();
    if let Some(calendar) = hidden_calendar {
      calendar_visibility.insert(calendar.to_string(), false);
    }
    CalendarAccountMeta {
      id: id.to_string(),
      provider: ProviderKind::Local,
      name: id.to_string(),
      email: None,
      color: "#ff0000".to_string(),
      visible,
      calendar_visibility,
      calendar_names: BTreeMap::new(),
      source_ref: None,
    }
  }

  fn cache(events: Vec<StoredCalendarEvent>) -> CalendarCache {
    CalendarCache {
      local_events: events,
      ..CalendarCache::default()
    }
  }

  #[test]
  fn sorts_all_day_before_timed_events() {
    let events = vec![
      timed(
        "timed-1",
        "local",
        "local",
        utc_ms(24, 23, 0),
        utc_ms(25, 0, 0),
        EventStatus::Confirmed,
        Transparency::Opaque,
      ),
      all_day("all-day-1", 25),
    ];
    let engine = CalendarEngine::new(cache(events), vec![account("local", true, None)], "UTC");
    let snapshot = engine.snapshot(utc_ms(24, 22, 0));
    let ids: Vec<&str> = snapshot.events.iter().map(|event| event.id.as_str()).collect();
    assert_eq!(ids, vec!["all-day-1", "timed-1"]);
  }

  #[test]
  fn sorts_equal_starts_by_id() {
    let events = vec![
      timed(
        "b-event",
        "local",
        "local",
        utc_ms(25, 9, 0),
        utc_ms(25, 10, 0),
        EventStatus::Confirmed,
        Transparency::Opaque,
      ),
      timed(
        "a-event",
        "local",
        "local",
        utc_ms(25, 9, 0),
        utc_ms(25, 10, 0),
        EventStatus::Confirmed,
        Transparency::Opaque,
      ),
    ];
    let engine = CalendarEngine::new(cache(events), vec![account("local", true, None)], "UTC");
    let snapshot = engine.snapshot(utc_ms(25, 8, 0));
    let ids: Vec<&str> = snapshot.events.iter().map(|event| event.id.as_str()).collect();
    assert_eq!(ids, vec!["a-event", "b-event"]);
  }

  #[test]
  fn next_event_excludes_past_cancelled_transparent_and_hidden_calendars() {
    let events = vec![
      timed(
        "past",
        "local",
        "local",
        utc_ms(25, 8, 0),
        utc_ms(25, 8, 30),
        EventStatus::Confirmed,
        Transparency::Opaque,
      ),
      timed(
        "cancelled",
        "local",
        "local",
        utc_ms(25, 10, 0),
        utc_ms(25, 11, 0),
        EventStatus::Cancelled,
        Transparency::Opaque,
      ),
      timed(
        "transparent",
        "local",
        "local",
        utc_ms(25, 9, 45),
        utc_ms(25, 10, 0),
        EventStatus::Confirmed,
        Transparency::Transparent,
      ),
      timed(
        "hidden-account",
        "hidden",
        "local",
        utc_ms(25, 10, 0),
        utc_ms(25, 11, 0),
        EventStatus::Confirmed,
        Transparency::Opaque,
      ),
      timed(
        "hidden-calendar",
        "local",
        "work",
        utc_ms(25, 10, 0),
        utc_ms(25, 11, 0),
        EventStatus::Confirmed,
        Transparency::Opaque,
      ),
      timed(
        "keep",
        "local",
        "local",
        utc_ms(25, 10, 0),
        utc_ms(25, 11, 0),
        EventStatus::Confirmed,
        Transparency::Opaque,
      ),
    ];
    let accounts = vec![
      account("local", true, Some("work")),
      account("hidden", false, None),
    ];
    let engine = CalendarEngine::new(cache(events), accounts, "UTC");
    let next = engine.next_event(utc_ms(25, 9, 30)).unwrap();
    assert_eq!(next.id, "keep");
  }

  #[test]
  fn next_event_selects_all_day_event() {
    let events = vec![all_day("all-day-1", 26)];
    let engine = CalendarEngine::new(cache(events), vec![account("local", true, None)], "UTC");
    let next = engine.next_event(utc_ms(25, 9, 0)).unwrap();
    assert_eq!(next.id, "all-day-1");
    assert!(next.all_day);
  }

  #[test]
  fn next_event_prefers_soonest_start_over_later_all_day() {
    let events = vec![
      all_day("later-all-day", 27),
      timed(
        "soon-timed",
        "local",
        "local",
        utc_ms(25, 10, 0),
        utc_ms(25, 11, 0),
        EventStatus::Confirmed,
        Transparency::Opaque,
      ),
    ];
    let engine = CalendarEngine::new(cache(events), vec![account("local", true, None)], "UTC");
    let snapshot = engine.snapshot(utc_ms(25, 9, 30));
    // Display order still places all-day rows first.
    let displayed: Vec<&str> = snapshot.events.iter().map(|event| event.id.as_str()).collect();
    assert_eq!(displayed, vec!["later-all-day", "soon-timed"]);
    // Next-event selection uses soonest eligible start, not display order.
    let next = snapshot.next_event.unwrap();
    assert_eq!(next.id, "soon-timed");
    assert_eq!(engine.next_event(utc_ms(25, 9, 30)).unwrap().id, "soon-timed");
  }

  #[test]
  fn floating_event_recomputed_with_timezone() {
    let events = vec![timed_raw(
      "floating",
      "local",
      "local",
      0,
      0,
      "20261125T090000",
      "20261125T100000",
      OriginalDateTimeKind::Floating,
      EventStatus::Confirmed,
      Transparency::Opaque,
    )];
    let before = cache(events);
    let stored = before.clone();
    let engine = CalendarEngine::new(before, vec![account("local", true, None)], "America/New_York");
    let view = engine.next_event(utc_ms(25, 13, 0)).unwrap();
    assert_eq!(view.starts_at, utc_ms(25, 14, 0));
    assert_eq!(view.ends_at, utc_ms(25, 15, 0));
    match &stored.local_events[0].timing {
      EventTiming::Timed { start, end } => {
        assert_eq!(start.instant_ms, 0);
        assert_eq!(end.instant_ms, 0);
        assert_eq!(start.original.raw, "20261125T090000");
      }
      _ => panic!("floating fixture must be timed"),
    }
  }

  #[test]
  fn named_tz_utc_suffixed_raw_is_recomputed() {
    // A NamedTz raw carrying a Z suffix is still authoritative; the stored
    // instant_ms is deliberately wrong so a fallback is visible.
    let events = vec![timed_raw(
      "named-z",
      "local",
      "local",
      utc_ms(25, 8, 30),
      utc_ms(25, 8, 45),
      "20261125T090000Z",
      "20261125T100000Z",
      OriginalDateTimeKind::NamedTz,
      EventStatus::Confirmed,
      Transparency::Opaque,
    )];
    let before = cache(events);
    let engine = CalendarEngine::new(
      before,
      vec![account("local", true, None)],
      "America/New_York",
    );
    let view = engine.next_event(utc_ms(25, 8, 0)).unwrap();
    assert_eq!(view.starts_at, utc_ms(25, 9, 0));
    assert_eq!(view.ends_at, utc_ms(25, 10, 0));
  }

  #[test]
  fn named_tz_recomputed_in_original_zone_not_display_zone() {
    // 09:00 Europe/Berlin is 08:00 UTC in December. The stored instants are
    // deliberately zero so only the recomputed value can satisfy the asserts.
    let events = vec![named_tz(
      "berlin",
      "Europe/Berlin",
      "20261201T090000",
      "20261201T100000",
    )];
    let new_york = CalendarEngine::new(
      cache(events.clone()),
      vec![account("local", true, None)],
      "America/New_York",
    );
    let snapshot = new_york.snapshot(utc_ms(25, 9, 30));
    let event = &snapshot.events[0];
    assert_eq!(event.starts_at, utc_date_ms(2026, 12, 1, 8, 0));
    assert_eq!(event.ends_at, utc_date_ms(2026, 12, 1, 9, 0));
    assert_eq!(event.time, "03:00 - 04:00");
    assert_eq!(event.timezone.as_deref(), Some("Europe/Berlin"));

    let tokyo = CalendarEngine::new(
      cache(events),
      vec![account("local", true, None)],
      "Asia/Tokyo",
    );
    let snapshot = tokyo.snapshot(utc_ms(25, 9, 30));
    let event = &snapshot.events[0];
    assert_eq!(event.starts_at, utc_date_ms(2026, 12, 1, 8, 0));
    assert_eq!(event.ends_at, utc_date_ms(2026, 12, 1, 9, 0));
    assert_eq!(event.time, "17:00 - 18:00");
  }

  #[test]
  fn named_tz_recomputation_uses_offset_at_event_instant() {
    let events = vec![
      named_tz(
        "winter",
        "Europe/Berlin",
        "20261201T090000",
        "20261201T100000",
      ),
      named_tz(
        "summer",
        "Europe/Berlin",
        "20270721T090000",
        "20270721T100000",
      ),
    ];
    let engine = CalendarEngine::new(cache(events), vec![account("local", true, None)], "UTC");
    let snapshot = engine.snapshot(utc_ms(25, 9, 0));
    let starts: Vec<i64> = snapshot.events.iter().map(|event| event.starts_at).collect();
    assert_eq!(
      starts,
      vec![
        utc_date_ms(2026, 12, 1, 8, 0),
        utc_date_ms(2027, 7, 21, 7, 0),
      ]
    );
    assert_eq!(snapshot.events[0].time, "08:00 - 09:00");
    assert_eq!(snapshot.events[1].time, "07:00 - 08:00");
  }

  #[test]
  fn snapshot_derives_view_fields_without_mutating_cache() {
    let mut event = timed(
      "local-event-1",
      "local",
      "local",
      utc_ms(25, 9, 0),
      utc_ms(25, 10, 0),
      EventStatus::Confirmed,
      Transparency::Opaque,
    );
    event.title = "Design review".to_string();
    event.description = Some("Roadmap".to_string());
    event.location = Some("Room 1".to_string());
    event.meeting = Some(MeetingInfo {
      url: "https://meet.google.com/abc".to_string(),
      provider: MeetingProvider::GoogleMeet,
    });
    event.recurrence.series_id = Some("series-1".to_string());
    event.recurrence.is_exception = true;
    event.recurrence.rdates.push("20261202".to_string());
    if let EventTiming::Timed { start, .. } = &mut event.timing {
      start.original.timezone = Some("Europe/Berlin".to_string());
    }
    let before = cache(vec![event]);
    let stored = before.clone();
    let engine = CalendarEngine::new(before, vec![account("local", true, None)], "UTC");
    let snapshot = engine.snapshot(utc_ms(25, 9, 30));

    let view = &snapshot.events[0];
    assert_eq!(view.title, "Design review");
    assert_eq!(view.detail, "Roadmap");
    assert_eq!(view.time, "09:00 - 10:00");
    assert_eq!(view.starts_at, utc_ms(25, 9, 0));
    assert_eq!(view.ends_at, utc_ms(25, 10, 0));
    assert_eq!(view.timezone.as_deref(), Some("Europe/Berlin"));
    assert!(view.live);
    assert!(view.is_editable);
    assert_eq!(view.meeting_url.as_deref(), Some("https://meet.google.com/abc"));
    assert_eq!(view.meeting_provider, Some(MeetingProvider::GoogleMeet));
    assert_eq!(view.recurrence.series_id.as_deref(), Some("series-1"));
    assert!(view.recurrence.is_exception);
    assert_eq!(snapshot.accounts.len(), 1);
    assert_eq!(snapshot.accounts[0].id, "local");
    assert_eq!(snapshot.accounts[0].status, SyncStatus::Synced);
    assert_eq!(snapshot.events[0].color, "#ff0000");
    // Repeated derivation at the same instant is stable: no stored value is
    // rewritten while building views.
    let again = engine.snapshot(utc_ms(25, 9, 30));
    assert_eq!(snapshot, again);
    match &stored.local_events[0].timing {
      EventTiming::Timed { start, .. } => {
        assert_eq!(start.instant_ms, utc_ms(25, 9, 0));
        assert_eq!(start.original.raw, "20261125T090000Z");
        assert_eq!(start.original.timezone.as_deref(), Some("Europe/Berlin"));
      }
      _ => panic!("fixture must be timed"),
    }
  }

  #[test]
  fn local_event_is_editable() {
    let event = timed(
      "local-event-1",
      "local",
      "local",
      utc_ms(25, 9, 0),
      utc_ms(25, 10, 0),
      EventStatus::Confirmed,
      Transparency::Opaque,
    );
    let engine = CalendarEngine::new(cache(vec![event]), vec![account("local", true, None)], "UTC");
    let snapshot = engine.snapshot(utc_ms(25, 9, 30));
    assert!(snapshot.events[0].is_editable);
  }

  #[test]
  fn imported_cache_event_is_not_editable() {
    let mut event = timed(
      "file-import-1-event-1",
      "local",
      "ics-import-1",
      utc_ms(25, 9, 0),
      utc_ms(25, 10, 0),
      EventStatus::Confirmed,
      Transparency::Opaque,
    );
    event.provider = ProviderKind::Ics;
    event.source_id = "file-import-1".to_string();
    let engine = CalendarEngine::new(cache(vec![event]), vec![account("local", true, None)], "UTC");
    let snapshot = engine.snapshot(utc_ms(25, 9, 30));
    assert_eq!(snapshot.events.len(), 1);
    assert!(!snapshot.events[0].is_editable);
  }

  #[test]
  fn cancelled_event_is_not_in_the_snapshot() {
    let event = timed(
      "local-event-cancelled",
      "local",
      "local",
      utc_ms(25, 9, 0),
      utc_ms(25, 10, 0),
      EventStatus::Cancelled,
      Transparency::Opaque,
    );
    let engine = CalendarEngine::new(cache(vec![event]), vec![account("local", true, None)], "UTC");
    let snapshot = engine.snapshot(utc_ms(25, 9, 30));
    assert!(snapshot.events.is_empty());
    assert!(snapshot.next_event.is_none());
  }
}
