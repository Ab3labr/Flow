use crate::calendar::model::{
  EventMoment, EventStatus, EventTiming, OriginalDateTime, OriginalDateTimeKind, ProviderKind,
  RecurrenceIdentity, StoredCalendarEvent, Transparency, Visibility,
};
use chrono::{DateTime, Duration as ChronoDuration, NaiveDateTime, Offset as _, TimeZone as _, Utc};
use chrono_tz::Tz;
use icalendar::{
  Calendar, CalendarComponent, CalendarEvent, Component as _, Event, EventLike as _, Property,
  Tz as RecurrenceTz,
};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

pub const IMPORT_HORIZON_DAYS: i64 = 365;
pub const MAX_OCCURRENCES_PER_SERIES: u16 = 1000;
pub const EXPANSION_PROBE_LIMIT: u16 = MAX_OCCURRENCES_PER_SERIES + 2;
pub const PARSED_CALENDAR_ID: &str = "ics-import-parsed";
pub const PARSED_SOURCE_ID: &str = "file-import-parsed";

const DATE_FORMAT: &str = "%Y%m%d";
const DATETIME_FORMAT: &str = "%Y%m%dT%H%M%S";
const UTC_DATETIME_FORMAT: &str = "%Y%m%dT%H%M%SZ";
const DAY_MS: i64 = 86_400_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
  InvalidCalendar,
  UnsupportedTimezone { tzid_hint: Option<String> },
  DuplicateUid,
  RecurrenceLimitExceeded,
  UnsupportedRecurrence,
}

impl fmt::Display for ParseError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::InvalidCalendar => write!(f, "The calendar file could not be parsed."),
      Self::UnsupportedTimezone { .. } => {
        write!(f, "The calendar uses a time zone that is not supported.")
      }
      Self::DuplicateUid => write!(f, "The calendar contains conflicting events."),
      Self::RecurrenceLimitExceeded => write!(f, "The calendar recurrence is too large."),
      Self::UnsupportedRecurrence => {
        write!(f, "The calendar uses a recurrence rule that is not supported.")
      }
    }
  }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedIcs {
  pub events: Vec<StoredCalendarEvent>,
  pub tombstones: Vec<String>,
  pub calendar_name: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
struct MomentSpec {
  raw: String,
  kind: OriginalDateTimeKind,
  timezone: Option<String>,
  offset_minutes: Option<i32>,
  instant_ms: i64,
  naive: NaiveDateTime,
}

#[derive(Clone, PartialEq, Eq)]
struct TimingSpec {
  start: MomentSpec,
  duration_ms: i64,
  all_day_days: i64,
}

#[derive(Clone, PartialEq, Eq)]
struct EventFields {
  title: String,
  description: Option<String>,
  location: Option<String>,
  url: Option<String>,
  status: EventStatus,
  transparency: Transparency,
  visibility: Visibility,
  source_updated_at: Option<i64>,
}

#[derive(Clone)]
struct SourceEvent {
  uid: String,
  is_exception: bool,
  recurrence_id: Option<MomentSpec>,
  timing: TimingSpec,
  fields: EventFields,
  sequence: Option<i64>,
  rrule: Option<String>,
  rdates: Vec<String>,
  exdates: Vec<String>,
  cancelled: bool,
}

struct Occurrence {
  uid: String,
  target_ms: i64,
  event: StoredCalendarEvent,
}

fn validate_tzid(tzid: &str) -> Result<(), ParseError> {
  Tz::from_str(tzid)
    .map(|_| ())
    .map_err(|_| ParseError::UnsupportedTimezone {
      tzid_hint: Some(tzid.to_string()),
    })
}

fn validate_calendar_timezones(calendar: &Calendar) -> Result<(), ParseError> {
  if let Some(tzid) = calendar.property_value("X-WR-TIMEZONE") {
    validate_tzid(tzid)?;
  }
  for component in &calendar.components {
    if let CalendarComponent::Other(other) = component {
      if other.component_kind().eq_ignore_ascii_case("VTIMEZONE") {
        match other.property_value("TZID") {
          Some(tzid) => validate_tzid(tzid)?,
          None => return Err(ParseError::UnsupportedTimezone { tzid_hint: None }),
        }
      }
    }
  }
  Ok(())
}

fn validate_event_timezones(event: &Event) -> Result<(), ParseError> {
  for property in event.properties().values() {
    if let Some(tzid) = property.params().get("TZID") {
      validate_tzid(tzid.value())?;
    }
  }
  Ok(())
}

fn naive_to_ms(naive: NaiveDateTime, tzid: Option<&str>) -> i64 {
  match tzid {
    Some(tzid) => match Tz::from_str(tzid) {
      Ok(tz) => match tz.from_local_datetime(&naive) {
        chrono::LocalResult::Single(value) | chrono::LocalResult::Ambiguous(value, _) => {
          value.timestamp_millis()
        }
        chrono::LocalResult::None => naive.and_utc().timestamp_millis(),
      },
      Err(_) => naive.and_utc().timestamp_millis(),
    },
    None => chrono::Local
      .from_local_datetime(&naive)
      .single()
      .unwrap_or_else(|| naive.and_utc().into())
      .timestamp_millis(),
  }
}

fn parse_moment(property: &Property, calendar_tz: Option<&str>) -> Result<MomentSpec, ParseError> {
  use icalendar::{CalendarDateTime, DatePerhapsTime};

  let raw = property.value().to_string();
  let tzid_param = property
    .params()
    .get("TZID")
    .map(|parameter| parameter.value());
  let parsed = DatePerhapsTime::from_property(property).ok_or(ParseError::InvalidCalendar)?;
  match parsed {
    DatePerhapsTime::Date(date) => {
      let naive = date
        .and_hms_opt(0, 0, 0)
        .ok_or(ParseError::InvalidCalendar)?;
      let timezone = tzid_param
        .or(calendar_tz)
        .map(str::to_string);
      Ok(MomentSpec {
        raw,
        kind: OriginalDateTimeKind::DateOnly,
        timezone,
        offset_minutes: None,
        instant_ms: naive_to_ms(naive, tzid_param.or(calendar_tz)),
        naive,
      })
    }
    DatePerhapsTime::DateTime(CalendarDateTime::Utc(value)) => {
      let naive = value.naive_utc();
      Ok(MomentSpec {
        raw,
        kind: OriginalDateTimeKind::Utc,
        timezone: Some("UTC".to_string()),
        offset_minutes: Some(0),
        instant_ms: value.timestamp_millis(),
        naive,
      })
    }
    DatePerhapsTime::DateTime(CalendarDateTime::Floating(naive)) => Ok(MomentSpec {
      raw,
      kind: OriginalDateTimeKind::Floating,
      timezone: None,
      offset_minutes: None,
      instant_ms: naive_to_ms(naive, None),
      naive,
    }),
    DatePerhapsTime::DateTime(CalendarDateTime::WithTimezone { date_time, tzid }) => {
      validate_tzid(&tzid)?;
      let tz = Tz::from_str(&tzid).map_err(|_| ParseError::InvalidCalendar)?;
      let (value, offset_minutes) = match tz.from_local_datetime(&date_time) {
        chrono::LocalResult::Single(value) => (
          value,
          value.offset().fix().local_minus_utc() / 60,
        ),
        chrono::LocalResult::Ambiguous(value, _) => (
          value,
          value.offset().fix().local_minus_utc() / 60,
        ),
        chrono::LocalResult::None => return Err(ParseError::InvalidCalendar),
      };
      Ok(MomentSpec {
        raw,
        kind: OriginalDateTimeKind::NamedTz,
        timezone: Some(tzid),
        offset_minutes: Some(offset_minutes),
        instant_ms: value.timestamp_millis(),
        naive: date_time,
      })
    }
  }
}

impl TimingSpec {
  fn from_properties(
    start_property: &Property,
    end_property: Option<&Property>,
    calendar_tz: Option<&str>,
  ) -> Result<Self, ParseError> {
    let start = parse_moment(start_property, calendar_tz)?;
    if start.kind == OriginalDateTimeKind::DateOnly {
      let start_date = start.naive.date();
      let end_date = match end_property {
        Some(property) => {
          let end = parse_moment(property, calendar_tz)?;
          if end.kind != OriginalDateTimeKind::DateOnly {
            return Err(ParseError::InvalidCalendar);
          }
          end.naive.date()
        }
        None => start_date
          .checked_add_signed(ChronoDuration::days(1))
          .ok_or(ParseError::InvalidCalendar)?,
      };
      let all_day_days = (end_date - start_date).num_days();
      if all_day_days <= 0 {
        return Err(ParseError::InvalidCalendar);
      }
      return Ok(Self {
        start,
        duration_ms: 0,
        all_day_days,
      });
    }

    let end_property = end_property.ok_or(ParseError::InvalidCalendar)?;
    let end = parse_moment(end_property, calendar_tz)?;
    if end.kind != start.kind {
      return Err(ParseError::InvalidCalendar);
    }
    let duration_ms = end.instant_ms - start.instant_ms;
    if duration_ms <= 0 {
      return Err(ParseError::InvalidCalendar);
    }
    Ok(Self {
      start,
      duration_ms,
      all_day_days: 0,
    })
  }

  fn original_timing(&self) -> Result<EventTiming, ParseError> {
    if self.start.kind == OriginalDateTimeKind::DateOnly {
      let start_date = self.start.naive.date();
      let end_date = start_date
        .checked_add_signed(ChronoDuration::days(self.all_day_days))
        .ok_or(ParseError::InvalidCalendar)?;
      return Ok(EventTiming::AllDay {
        start_date,
        end_date_exclusive: end_date,
        calendar_timezone: self.start.timezone.clone(),
      });
    }
    let start = EventMoment {
      instant_ms: self.start.instant_ms,
      original: OriginalDateTime {
        raw: self.start.raw.clone(),
        kind: self.start.kind,
        timezone: self.start.timezone.clone(),
        offset_minutes: self.start.offset_minutes,
      },
    };
    let end = end_moment(&start, &self.start, self.duration_ms);
    Ok(EventTiming::Timed { start, end })
  }

  fn occurrence_timing(
    &self,
    occurrence: &DateTime<RecurrenceTz>,
  ) -> Result<EventTiming, ParseError> {
    if self.start.kind == OriginalDateTimeKind::DateOnly {
      let start_date = occurrence.naive_local().date();
      let end_date = start_date
        .checked_add_signed(ChronoDuration::days(self.all_day_days))
        .ok_or(ParseError::InvalidCalendar)?;
      return Ok(EventTiming::AllDay {
        start_date,
        end_date_exclusive: end_date,
        calendar_timezone: self.start.timezone.clone(),
      });
    }
    let start = occurrence_moment(occurrence, &self.start);
    let end = end_moment(&start, &self.start, self.duration_ms);
    Ok(EventTiming::Timed { start, end })
  }
}

fn occurrence_moment(occurrence: &DateTime<RecurrenceTz>, spec: &MomentSpec) -> EventMoment {
  let instant_ms = occurrence.timestamp_millis();
  let (raw, offset_minutes) = match spec.kind {
    OriginalDateTimeKind::Utc => (
      occurrence.with_timezone(&Utc).format(UTC_DATETIME_FORMAT).to_string(),
      Some(0),
    ),
    OriginalDateTimeKind::NamedTz => {
      let tz = spec
        .timezone
        .as_deref()
        .and_then(|tzid| Tz::from_str(tzid).ok())
        .unwrap_or(Tz::UTC);
      let value = occurrence.with_timezone(&tz);
      (
        value.format(DATETIME_FORMAT).to_string(),
        Some(value.offset().fix().local_minus_utc() / 60),
      )
    }
    OriginalDateTimeKind::Floating => (
      occurrence.naive_local().format(DATETIME_FORMAT).to_string(),
      None,
    ),
    OriginalDateTimeKind::DateOnly => (
      occurrence.naive_local().format(DATE_FORMAT).to_string(),
      None,
    ),
  };
  EventMoment {
    instant_ms,
    original: OriginalDateTime {
      raw,
      kind: spec.kind,
      timezone: spec.timezone.clone(),
      offset_minutes,
    },
  }
}

fn end_moment(start: &EventMoment, spec: &MomentSpec, duration_ms: i64) -> EventMoment {
  let instant_ms = start.instant_ms.saturating_add(duration_ms);
  let (raw, offset_minutes) = match spec.kind {
    OriginalDateTimeKind::Utc => match DateTime::<Utc>::from_timestamp_millis(instant_ms) {
      Some(value) => (
        value.format(UTC_DATETIME_FORMAT).to_string(),
        Some(0),
      ),
      None => (start.original.raw.clone(), start.original.offset_minutes),
    },
    OriginalDateTimeKind::NamedTz => {
      let tz = spec
        .timezone
        .as_deref()
        .and_then(|tzid| Tz::from_str(tzid).ok())
        .unwrap_or(Tz::UTC);
      match DateTime::<Utc>::from_timestamp_millis(instant_ms).map(|value| value.with_timezone(&tz))
      {
        Some(value) => (
          value.format(DATETIME_FORMAT).to_string(),
          Some(value.offset().fix().local_minus_utc() / 60),
        ),
        None => (start.original.raw.clone(), start.original.offset_minutes),
      }
    }
    OriginalDateTimeKind::Floating => (
      (spec.naive + ChronoDuration::milliseconds(duration_ms))
        .format(DATETIME_FORMAT)
        .to_string(),
      None,
    ),
    OriginalDateTimeKind::DateOnly => (start.original.raw.clone(), start.original.offset_minutes),
  };
  EventMoment {
    instant_ms,
    original: OriginalDateTime {
      raw,
      kind: spec.kind,
      timezone: spec.timezone.clone(),
      offset_minutes,
    },
  }
}

fn timing_start_ms(timing: &EventTiming) -> i64 {
  match timing {
    EventTiming::Timed { start, .. } => start.instant_ms,
    EventTiming::AllDay {
      start_date,
      calendar_timezone,
      ..
    } => naive_to_ms(
      start_date.and_hms_opt(0, 0, 0).unwrap_or_default(),
      calendar_timezone.as_deref(),
    ),
  }
}

fn read_fields(event: &Event) -> EventFields {
  let source_updated_at = event
    .get_last_modified()
    .or_else(|| event.get_timestamp())
    .map(|value| value.timestamp_millis());
  let status = match event.property_value("STATUS") {
    Some("TENTATIVE") => EventStatus::Tentative,
    Some("CANCELLED") => EventStatus::Cancelled,
    _ => EventStatus::Confirmed,
  };
  let transparency = match event.property_value("TRANSP") {
    Some("TRANSPARENT") => Transparency::Transparent,
    _ => Transparency::Opaque,
  };
  let visibility = match event.property_value("CLASS") {
    Some("PUBLIC") => Visibility::Public,
    Some("CONFIDENTIAL") => Visibility::Confidential,
    _ => Visibility::Private,
  };
  EventFields {
    title: event.get_summary().unwrap_or("").to_string(),
    description: event.get_description().map(str::to_string),
    location: event.get_location().map(str::to_string),
    url: event.get_url().map(str::to_string),
    status,
    transparency,
    visibility,
    source_updated_at,
  }
}

fn parse_source_event(
  calendar_event: &CalendarEvent<'_>,
  calendar_tz: Option<&str>,
) -> Result<SourceEvent, ParseError> {
  let event = calendar_event.event();
  validate_event_timezones(event)?;
  let uid = event
    .get_uid()
    .filter(|uid| !uid.is_empty())
    .ok_or(ParseError::InvalidCalendar)?
    .to_string();
  let start_property = event
    .properties()
    .get("DTSTART")
    .ok_or(ParseError::InvalidCalendar)?;
  let end_property = event.properties().get("DTEND");
  let timing = TimingSpec::from_properties(start_property, end_property, calendar_tz)?;
  let recurrence_id = event
    .properties()
    .get("RECURRENCE-ID")
    .map(|property| parse_moment(property, calendar_tz))
    .transpose()?;
  let sequence = event.get_sequence().map(i64::from);
  let rrule = event.property_value("RRULE").map(str::to_string);
  let rdates = event
    .multi_properties()
    .get("RDATE")
    .map(|values| values.iter().map(|value| value.value().to_string()).collect())
    .unwrap_or_default();
  let exdates = event
    .multi_properties()
    .get("EXDATE")
    .map(|values| values.iter().map(|value| value.value().to_string()).collect())
    .unwrap_or_default();
  Ok(SourceEvent {
    uid,
    is_exception: event.properties().contains_key("RECURRENCE-ID"),
    recurrence_id,
    timing,
    fields: read_fields(event),
    sequence,
    rrule,
    rdates,
    exdates,
    cancelled: event.property_value("STATUS") == Some("CANCELLED"),
  })
}

fn map_recurrence_error(error: icalendar::RecurrenceError) -> ParseError {
  match error {
    icalendar::RecurrenceError::InvalidTimezone(tzid) => ParseError::UnsupportedTimezone {
      tzid_hint: Some(tzid),
    },
    icalendar::RecurrenceError::MissingDtStart
    | icalendar::RecurrenceError::InvalidDtStart => ParseError::InvalidCalendar,
    _ => ParseError::UnsupportedRecurrence,
  }
}

/// Whether an occurrence overlaps the import window. Timed occurrences must
/// start inside it; all-day occurrences may have started earlier as long as
/// they have not ended, so a same-day all-day event still imports at midday.
fn within_window(
  start_ms: i64,
  all_day_days: i64,
  window_start_ms: i64,
  window_end_ms: i64,
) -> bool {
  if all_day_days > 0 {
    let end_ms = start_ms.saturating_add(all_day_days.saturating_mul(DAY_MS));
    start_ms < window_end_ms && end_ms > window_start_ms
  } else {
    start_ms >= window_start_ms && start_ms < window_end_ms
  }
}

fn expand_occurrences(
  calendar_event: &CalendarEvent<'_>,
  window_start_ms: i64,
  window_end_ms: i64,
  all_day_days: i64,
) -> Result<Vec<DateTime<RecurrenceTz>>, ParseError> {
  let recurrence = calendar_event
    .get_recurrence()
    .map_err(map_recurrence_error)?;
  let tz = recurrence.get_dt_start().timezone();
  // A multi-day all-day event can have started before `now` and still be
  // running, so probe back by its length instead of dropping it.
  let probe_floor_ms =
    window_start_ms.saturating_sub(all_day_days.saturating_mul(DAY_MS));
  // rrule's DateTime<Tz> has no saturating_sub, so build the inclusive probe
  // from the already-saturating millisecond value before applying `.after`.
  let window_start_probe =
    DateTime::<Utc>::from_timestamp_millis(probe_floor_ms.saturating_sub(1))
      .ok_or(ParseError::InvalidCalendar)?
      .with_timezone(&tz);
  let window_end = DateTime::<Utc>::from_timestamp_millis(window_end_ms)
    .ok_or(ParseError::InvalidCalendar)?
    .with_timezone(&tz);
  let result = recurrence
    .after(window_start_probe)
    .before(window_end)
    .all(EXPANSION_PROBE_LIMIT);
  if result.limited {
    return Err(ParseError::RecurrenceLimitExceeded);
  }
  let mut dates: Vec<DateTime<RecurrenceTz>> = result
    .dates
    .into_iter()
    .filter(|date| {
      within_window(
        date.timestamp_millis(),
        all_day_days,
        window_start_ms,
        window_end_ms,
      )
    })
    .collect();
  if dates.len() > usize::from(MAX_OCCURRENCES_PER_SERIES) {
    return Err(ParseError::RecurrenceLimitExceeded);
  }
  dates.sort_unstable_by_key(|date| date.timestamp_millis());
  Ok(dates)
}

fn original_date_time(spec: &MomentSpec) -> OriginalDateTime {
  OriginalDateTime {
    raw: spec.raw.clone(),
    kind: spec.kind,
    timezone: spec.timezone.clone(),
    offset_minutes: spec.offset_minutes,
  }
}

fn series_id(uid: &str) -> String {
  format!("{PARSED_CALENDAR_ID}|{uid}")
}

fn tombstone_key(uid: &str, recurrence_id_raw: &str) -> String {
  format!("{}|{}", series_id(uid), recurrence_id_raw)
}

fn master_recurrence(uid: &str, source: &SourceEvent) -> RecurrenceIdentity {
  RecurrenceIdentity {
    series_id: Some(series_id(uid)),
    recurrence_id: None,
    is_exception: false,
    sequence: source.sequence,
    rrule: source.rrule.clone(),
    rdates: source.rdates.clone(),
    exdates: source.exdates.clone(),
  }
}

fn exception_recurrence(source: &SourceEvent) -> RecurrenceIdentity {
  RecurrenceIdentity {
    series_id: Some(series_id(&source.uid)),
    recurrence_id: source.recurrence_id.as_ref().map(original_date_time),
    is_exception: true,
    sequence: source.sequence,
    rrule: source.rrule.clone(),
    rdates: source.rdates.clone(),
    exdates: source.exdates.clone(),
  }
}

fn stored_event(
  id: String,
  fields: &EventFields,
  timing: EventTiming,
  recurrence: RecurrenceIdentity,
) -> StoredCalendarEvent {
  StoredCalendarEvent {
    id,
    account_id: "local".to_string(),
    calendar_id: PARSED_CALENDAR_ID.to_string(),
    provider: ProviderKind::Ics,
    source_id: PARSED_SOURCE_ID.to_string(),
    title: fields.title.clone(),
    description: fields.description.clone(),
    location: fields.location.clone(),
    url: fields.url.clone(),
    status: fields.status,
    transparency: fields.transparency,
    visibility: fields.visibility,
    timing,
    recurrence,
    meeting: crate::calendar::meetings::extract_meeting_url(
      fields.url.as_deref(),
      fields.location.as_deref(),
      fields.description.as_deref(),
    ),
    source_updated_at: fields.source_updated_at,
  }
}

fn same_exception(a: &SourceEvent, b: &SourceEvent) -> bool {
  a.uid == b.uid
    && a.recurrence_id == b.recurrence_id
    && a.timing == b.timing
    && a.fields == b.fields
    && a.sequence == b.sequence
    && a.rrule == b.rrule
    && a.rdates == b.rdates
    && a.exdates == b.exdates
    && a.cancelled == b.cancelled
}

pub fn parse_ics(
  bytes: &[u8],
  now_ms: i64,
  horizon_days: i64,
) -> Result<ParsedIcs, ParseError> {
  let text = std::str::from_utf8(bytes).map_err(|_| ParseError::InvalidCalendar)?;
  let mut calendar = text.parse::<Calendar>().map_err(|_| ParseError::InvalidCalendar)?;
  validate_calendar_timezones(&calendar)?;
  // Date-only values are otherwise anchored to the host machine's local zone,
  // which would make the import window depend on where Float happens to run.
  if calendar.property_value("X-WR-TIMEZONE").is_none() {
    calendar.append_property(Property::new("X-WR-TIMEZONE", "UTC"));
  }
  let calendar_tz = calendar.property_value("X-WR-TIMEZONE");
  let horizon_ms = horizon_days
    .checked_mul(86_400_000)
    .ok_or(ParseError::InvalidCalendar)?;
  let window_start_ms = now_ms;
  let window_end_ms = now_ms
    .checked_add(horizon_ms)
    .ok_or(ParseError::InvalidCalendar)?;

  let mut masters: BTreeMap<String, SourceEvent> = BTreeMap::new();
  let mut exceptions: BTreeMap<String, SourceEvent> = BTreeMap::new();
  for calendar_event in calendar.calendar_events() {
    let source = parse_source_event(&calendar_event, calendar_tz)?;
    if source.is_exception {
      let recurrence_id_raw = source
        .recurrence_id
        .as_ref()
        .ok_or(ParseError::InvalidCalendar)?
        .raw
        .clone();
      let key = format!("{}|{}", source.uid, recurrence_id_raw);
      if let Some(existing) = exceptions.get(&key) {
        if !same_exception(existing, &source) {
          return Err(ParseError::DuplicateUid);
        }
      } else {
        exceptions.insert(key, source);
      }
    } else if let Some(existing) = masters.get(&source.uid) {
      if existing.timing != source.timing || existing.sequence != source.sequence {
        return Err(ParseError::DuplicateUid);
      }
    } else {
      masters.insert(source.uid.clone(), source);
    }
  }

  let mut occurrences: Vec<Occurrence> = Vec::new();
  let mut tombstones: Vec<String> = Vec::new();

  for (uid, master) in &masters {
    if master.cancelled {
      let start_ms = master.timing.start.instant_ms;
      if within_window(
        start_ms,
        master.timing.all_day_days,
        window_start_ms,
        window_end_ms,
      ) {
        tombstones.push(tombstone_key(uid, &master.timing.start.raw));
      }
      continue;
    }
    let calendar_event = calendar
      .calendar_events()
      .find(|candidate| {
        candidate.get_uid() == Some(uid.as_str())
          && candidate.properties().get("RECURRENCE-ID").is_none()
      })
      .ok_or(ParseError::InvalidCalendar)?;
    let dates = expand_occurrences(
      &calendar_event,
      window_start_ms,
      window_end_ms,
      master.timing.all_day_days,
    )?;
    for date in dates {
      let timing = master.timing.occurrence_timing(&date)?;
      let event = stored_event(
        String::new(),
        &master.fields,
        timing,
        master_recurrence(uid, master),
      );
      occurrences.push(Occurrence {
        uid: uid.clone(),
        target_ms: date.timestamp_millis(),
        event,
      });
    }
  }

  for exception in exceptions.values() {
    let recurrence_id = exception
      .recurrence_id
      .as_ref()
      .ok_or(ParseError::InvalidCalendar)?;
    let target_ms = recurrence_id.instant_ms;
    let target_in_window = within_window(
      target_ms,
      exception.timing.all_day_days,
      window_start_ms,
      window_end_ms,
    );
    if exception.cancelled {
      if target_in_window {
        occurrences.retain(|occurrence| {
          occurrence.uid != exception.uid || occurrence.target_ms != target_ms
        });
        tombstones.push(tombstone_key(&exception.uid, &recurrence_id.raw));
      }
      continue;
    }
    // The replacement's actual DTSTART decides visibility. When it falls
    // outside the window, the in-window original occurrence is suppressed
    // instead of being restored or replaced by an out-of-window event.
    let actual_start = exception.timing.start.instant_ms;
    if !within_window(
      actual_start,
      exception.timing.all_day_days,
      window_start_ms,
      window_end_ms,
    ) {
      if target_in_window {
        occurrences.retain(|occurrence| {
          occurrence.uid != exception.uid || occurrence.target_ms != target_ms
        });
      }
      continue;
    }
    let timing = exception.timing.original_timing()?;
    let event = stored_event(
      String::new(),
      &exception.fields,
      timing,
      exception_recurrence(exception),
    );
    if target_in_window {
      if let Some(position) = occurrences.iter().position(|occurrence| {
        occurrence.uid == exception.uid && occurrence.target_ms == target_ms
      }) {
        occurrences[position] = Occurrence {
          uid: exception.uid.clone(),
          target_ms,
          event,
        };
        continue;
      }
    }
    // Either a normal replacement whose original was not expanded, or an
    // exception whose RECURRENCE-ID is out of window but whose new DTSTART
    // moved into it.
    occurrences.push(Occurrence {
      uid: exception.uid.clone(),
      target_ms,
      event,
    });
  }

  occurrences.sort_by(|a, b| {
    timing_start_ms(&a.event.timing)
      .cmp(&timing_start_ms(&b.event.timing))
      .then(a.uid.cmp(&b.uid))
      .then(a.target_ms.cmp(&b.target_ms))
  });
  let events = occurrences
    .into_iter()
    .enumerate()
    .map(|(index, occurrence)| StoredCalendarEvent {
      id: format!("{PARSED_SOURCE_ID}-event-{}", index + 1),
      ..occurrence.event
    })
    .collect();

  tombstones.sort();
  tombstones.dedup();

  Ok(ParsedIcs {
    events,
    tombstones,
    calendar_name: calendar.property_value("X-WR-CALNAME").map(str::to_string),
  })
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::calendar::engine::CalendarEngine;
  use crate::calendar::model::{
    CalendarAccountMeta, EventTiming, OriginalDateTimeKind, ProviderKind, StoredCalendarEvent,
  };
  use crate::calendar::store::CalendarCache;
  use chrono::{NaiveDate, Utc};
  use chrono_tz::Tz;
  use std::collections::BTreeMap;

  // The approved plan's decimal value (1_764_547_200_000) is 2025-12-01T00:00:00Z.
  // Fixtures and the boundary case require the stated date, 2026-12-01T00:00:00Z.
  const NOW_MS: i64 = 1_796_083_200_000; // 2026-12-01T00:00:00Z

  macro_rules! fixture {
    ($name:literal) => {
      include_bytes!(concat!("fixtures/", $name))
    };
  }

  fn utc_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    Utc.with_ymd_and_hms(year, month, day, hour, minute, 0)
      .unwrap()
      .timestamp_millis()
  }

  fn timed_start_ms(event: &StoredCalendarEvent) -> i64 {
    match &event.timing {
      EventTiming::Timed { start, .. } => start.instant_ms,
      EventTiming::AllDay { .. } => panic!("expected timed event"),
    }
  }

  fn starts(parsed: &ParsedIcs) -> Vec<i64> {
    let mut values: Vec<i64> = parsed.events.iter().map(timed_start_ms).collect();
    values.sort_unstable();
    values
  }

  fn parse_fixture(bytes: &[u8], horizon_days: i64) -> ParsedIcs {
    parse_ics(bytes, NOW_MS, horizon_days).unwrap()
  }

  fn snapshot_with_tz(parsed: ParsedIcs, tz_id: &str) -> crate::calendar::model::CalendarSnapshot {
    let cache = CalendarCache {
      cache_events: parsed.events,
      ..CalendarCache::default()
    };
    let account = CalendarAccountMeta {
      id: "local".to_string(),
      provider: ProviderKind::Local,
      name: "Local".to_string(),
      email: None,
      color: "#8e8e93".to_string(),
      visible: true,
      calendar_visibility: BTreeMap::new(),
      calendar_names: BTreeMap::new(),
      source_ref: None,
    };
    CalendarEngine::new(cache, vec![account], tz_id).snapshot(NOW_MS)
  }

  #[test]
  fn weekly_rule_expands_within_horizon() {
    let parsed = parse_fixture(fixture!("weekly.ics"), IMPORT_HORIZON_DAYS);
    assert_eq!(
      starts(&parsed),
      vec![
        utc_ms(2026, 12, 1, 9, 0),
        utc_ms(2026, 12, 8, 9, 0),
        utc_ms(2026, 12, 15, 9, 0),
        utc_ms(2026, 12, 22, 9, 0),
      ]
    );
  }

  #[test]
  fn monthly_rule_expands_within_horizon() {
    let parsed = parse_fixture(fixture!("monthly.ics"), IMPORT_HORIZON_DAYS);
    assert_eq!(
      starts(&parsed),
      vec![
        utc_ms(2026, 12, 1, 9, 0),
        utc_ms(2027, 1, 1, 9, 0),
        utc_ms(2027, 2, 1, 9, 0),
      ]
    );
  }

  #[test]
  fn weekly_rule_preserves_series_id() {
    let parsed = parse_fixture(fixture!("weekly.ics"), IMPORT_HORIZON_DAYS);
    assert_eq!(parsed.events.len(), 4);
    let series_id = parsed.events[0]
      .recurrence
      .series_id
      .as_deref()
      .expect("series id");
    assert!(series_id.contains("weekly-1"));
    assert!(parsed
      .events
      .iter()
      .all(|event| event.recurrence.series_id.as_deref() == Some(series_id)));
    assert!(parsed.events.iter().all(|event| !event.recurrence.is_exception));
  }

  #[test]
  fn rdate_adds_instance() {
    let parsed = parse_fixture(fixture!("rdate_exdate.ics"), IMPORT_HORIZON_DAYS);
    assert_eq!(
      starts(&parsed),
      vec![
        utc_ms(2026, 12, 1, 9, 0),
        utc_ms(2026, 12, 10, 9, 0),
        utc_ms(2026, 12, 15, 9, 0),
      ]
    );
  }

  #[test]
  fn exdate_removes_instance() {
    let parsed = parse_fixture(fixture!("rdate_exdate.ics"), IMPORT_HORIZON_DAYS);
    assert!(!starts(&parsed).contains(&utc_ms(2026, 12, 8, 9, 0)));
  }

  #[test]
  fn recurrence_id_exception_overrides_instance() {
    let parsed = parse_fixture(fixture!("recurrence_id.ics"), IMPORT_HORIZON_DAYS);
    assert_eq!(parsed.events.len(), 3);
    assert_eq!(
      parsed
        .events
        .iter()
        .filter(|event| event.recurrence.is_exception)
        .count(),
      1
    );
    let exception = parsed
      .events
      .iter()
      .find(|event| event.recurrence.is_exception)
      .unwrap();
    assert_eq!(
      exception
        .recurrence
        .recurrence_id
        .as_ref()
        .map(|value| value.raw.as_str()),
      Some("20261208T090000Z")
    );
    assert!(!starts(&parsed).contains(&utc_ms(2026, 12, 8, 9, 0)));
  }

  #[test]
  fn changed_start_and_end_replace_original_occurrence() {
    let parsed = parse_fixture(fixture!("recurrence_id.ics"), IMPORT_HORIZON_DAYS);
    let exception = parsed
      .events
      .iter()
      .find(|event| event.recurrence.is_exception)
      .unwrap();
    match &exception.timing {
      EventTiming::Timed { start, end } => {
        assert_eq!(start.instant_ms, utc_ms(2026, 12, 8, 14, 0));
        assert_eq!(end.instant_ms, utc_ms(2026, 12, 8, 15, 0));
      }
      EventTiming::AllDay { .. } => panic!("expected timed exception"),
    }
  }

  #[test]
  fn status_cancelled_standalone_produces_tombstone() {
    let parsed = parse_fixture(fixture!("cancelled.ics"), IMPORT_HORIZON_DAYS);
    assert!(parsed.events.is_empty());
    assert_eq!(parsed.tombstones.len(), 1);
  }

  #[test]
  fn status_cancelled_exception_suppresses_one_occurrence() {
    let ics = include_str!("fixtures/recurrence_id.ics")
      .replace("SUMMARY:Shifted", "STATUS:CANCELLED");
    let parsed = parse_fixture(ics.as_bytes(), IMPORT_HORIZON_DAYS);
    assert_eq!(parsed.events.len(), 2);
    assert!(!starts(&parsed).contains(&utc_ms(2026, 12, 8, 9, 0)));
    assert!(parsed.events.iter().all(|event| !event.recurrence.is_exception));
  }

  #[test]
  fn recurrence_id_outside_window_does_not_create_event() {
    let parsed = parse_fixture(fixture!("exception_outside_window.ics"), 1);
    assert!(!starts(&parsed).contains(&utc_ms(2026, 12, 3, 14, 0)));
    assert!(parsed.events.iter().all(|event| !event.recurrence.is_exception));
  }

  #[test]
  fn moved_exception_beyond_window_suppresses_original_occurrence() {
    let ics = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//Float//Tests//EN\r\n\
BEGIN:VEVENT\r\n\
UID:moved-out-1\r\n\
DTSTAMP:20261130T000000Z\r\n\
DTSTART:20261201T090000Z\r\n\
DTEND:20261201T100000Z\r\n\
RRULE:FREQ=DAILY;COUNT=3\r\n\
SUMMARY:Daily event\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:moved-out-1\r\n\
DTSTAMP:20261130T000000Z\r\n\
RECURRENCE-ID:20261201T090000Z\r\n\
DTSTART:20261210T140000Z\r\n\
DTEND:20261210T150000Z\r\n\
SUMMARY:Moved beyond horizon\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
    // Window is [2026-12-01T00:00Z, 2026-12-03T00:00Z). The replacement's
    // actual DTSTART is outside it, so the in-window original must disappear.
    let parsed = parse_fixture(ics.as_bytes(), 2);
    assert_eq!(starts(&parsed), vec![utc_ms(2026, 12, 2, 9, 0)]);
    assert!(parsed.events.iter().all(|event| !event.recurrence.is_exception));
    let window_end = NOW_MS + 2 * 86_400_000;
    assert!(starts(&parsed)
      .iter()
      .all(|start| *start >= NOW_MS && *start < window_end));
  }

  #[test]
  fn moved_exception_into_window_is_included() {
    let ics = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//Float//Tests//EN\r\n\
BEGIN:VEVENT\r\n\
UID:moved-in-1\r\n\
DTSTAMP:20261130T000000Z\r\n\
DTSTART:20261205T090000Z\r\n\
DTEND:20261205T100000Z\r\n\
RRULE:FREQ=DAILY;COUNT=2\r\n\
SUMMARY:Daily event\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:moved-in-1\r\n\
DTSTAMP:20261130T000000Z\r\n\
RECURRENCE-ID:20261205T090000Z\r\n\
DTSTART:20261201T140000Z\r\n\
DTEND:20261201T150000Z\r\n\
SUMMARY:Moved into horizon\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
    // The master has no occurrence in the one-day window; the exception's
    // RECURRENCE-ID is outside it but its actual DTSTART is inside it.
    let parsed = parse_fixture(ics.as_bytes(), 1);
    assert_eq!(parsed.events.len(), 1);
    let exception = &parsed.events[0];
    assert!(exception.recurrence.is_exception);
    assert_eq!(
      exception
        .recurrence
        .recurrence_id
        .as_ref()
        .map(|value| value.raw.as_str()),
      Some("20261205T090000Z")
    );
    assert_eq!(timed_start_ms(exception), utc_ms(2026, 12, 1, 14, 0));
  }

  #[test]
  fn rule_does_not_expand_past_365_day_horizon() {
    let parsed = parse_fixture(fixture!("daily_horizon.ics"), IMPORT_HORIZON_DAYS);
    let horizon_end = NOW_MS + IMPORT_HORIZON_DAYS * 86_400_000;
    assert_eq!(parsed.events.len(), 365);
    assert!(starts(&parsed).iter().all(|start| *start < horizon_end));
  }

  #[test]
  fn occurrence_at_window_end_is_excluded() {
    let parsed = parse_fixture(fixture!("boundary_end.ics"), IMPORT_HORIZON_DAYS);
    assert!(parsed.events.is_empty());
  }

  #[test]
  fn occurrence_limit_is_enforced() {
    assert!(matches!(
      parse_ics(fixture!("occurrence_limit.ics"), NOW_MS, IMPORT_HORIZON_DAYS),
      Err(ParseError::RecurrenceLimitExceeded)
    ));
  }

  #[test]
  fn duplicate_master_uid_is_controlled_error() {
    assert!(matches!(
      parse_ics(fixture!("duplicate_uid.ics"), NOW_MS, IMPORT_HORIZON_DAYS),
      Err(ParseError::DuplicateUid)
    ));
  }

  #[test]
  fn conflicting_exception_uid_is_controlled_error() {
    assert!(matches!(
      parse_ics(
        fixture!("duplicate_exception.ics"),
        NOW_MS,
        IMPORT_HORIZON_DAYS
      ),
      Err(ParseError::DuplicateUid)
    ));
  }

  #[test]
  fn europe_berlin_dst_keeps_wall_time() {
    let parsed = parse_fixture(fixture!("dst_europe_berlin.ics"), IMPORT_HORIZON_DAYS);
    assert_eq!(parsed.events.len(), 2);
    let mut instances: Vec<(&str, i64)> = parsed
      .events
      .iter()
      .map(|event| match &event.timing {
        EventTiming::Timed { start, .. } => {
          let original = &start.original;
          assert_eq!(original.kind, OriginalDateTimeKind::NamedTz);
          assert_eq!(original.timezone.as_deref(), Some("Europe/Berlin"));
          (original.raw.as_str(), start.instant_ms)
        }
        EventTiming::AllDay { .. } => panic!("expected timed event"),
      })
      .collect();
    instances.sort_by_key(|(_, instant)| *instant);
    assert_eq!(instances[0].0, "20270321T090000");
    assert_eq!(instances[1].0, "20270328T090000");
    // One weekly step crosses Berlin's spring-forward transition: the wall time
    // stays 09:00, so the UTC instant moves by seven days minus one hour.
    assert_eq!(instances[1].1 - instances[0].1, (7 * 24 - 1) * 60 * 60 * 1000);
  }

  #[test]
  fn named_tz_import_keeps_berlin_instant_in_other_display_zones() {
    let parsed = parse_fixture(fixture!("dst_europe_berlin.ics"), IMPORT_HORIZON_DAYS);
    let new_york = snapshot_with_tz(parsed.clone(), "America/New_York");
    let tokyo = snapshot_with_tz(parsed, "Asia/Tokyo");

    let expected_starts = vec![
      utc_ms(2027, 3, 21, 8, 0),
      utc_ms(2027, 3, 28, 7, 0),
    ];
    let new_york_starts: Vec<i64> = new_york
      .events
      .iter()
      .map(|event| event.starts_at)
      .collect();
    assert_eq!(new_york_starts, expected_starts);
    assert_eq!(new_york.events[0].time, "04:00 - 05:00");
    assert_eq!(new_york.events[1].time, "03:00 - 04:00");
    assert_eq!(
      new_york.events[0].timezone.as_deref(),
      Some("Europe/Berlin")
    );

    // A different viewer zone changes only the label, never the instant.
    let tokyo_starts: Vec<i64> = tokyo.events.iter().map(|event| event.starts_at).collect();
    assert_eq!(tokyo_starts, expected_starts);
    assert_eq!(tokyo.events[0].time, "17:00 - 18:00");
    assert_eq!(tokyo.events[1].time, "16:00 - 17:00");
  }

  #[test]
  fn utc_event_preserves_z_raw_value() {
    let parsed = parse_fixture(fixture!("timed.ics"), IMPORT_HORIZON_DAYS);
    match &parsed.events[0].timing {
      EventTiming::Timed { start, .. } => {
        assert_eq!(start.original.kind, OriginalDateTimeKind::Utc);
        assert!(start.original.raw.ends_with('Z'));
        assert_eq!(start.original.timezone.as_deref(), Some("UTC"));
      }
      EventTiming::AllDay { .. } => panic!("expected timed event"),
    }
  }

  #[test]
  fn floating_time_preserves_raw_value() {
    let parsed = parse_fixture(fixture!("floating.ics"), IMPORT_HORIZON_DAYS);
    match &parsed.events[0].timing {
      EventTiming::Timed { start, .. } => {
        assert_eq!(start.original.kind, OriginalDateTimeKind::Floating);
        assert!(!start.original.raw.contains('Z'));
        assert!(!start.original.raw.contains("TZID"));
        assert_eq!(start.original.timezone, None);
      }
      EventTiming::AllDay { .. } => panic!("expected timed event"),
    }
  }

  #[test]
  fn floating_time_recomputed_by_engine() {
    let parsed = parse_fixture(fixture!("floating.ics"), IMPORT_HORIZON_DAYS);
    let cache = CalendarCache {
      local_events: Vec::new(),
      cache_events: parsed.events,
      tombstones: BTreeMap::new(),
      sync_cursors: BTreeMap::new(),
      validators: BTreeMap::new(),
      next_local_id: 1,
      storage_errors: Vec::new(),
    };
    let account = CalendarAccountMeta {
      id: "local".to_string(),
      provider: ProviderKind::Local,
      name: "Local".to_string(),
      email: None,
      color: "#8e8e93".to_string(),
      visible: true,
      calendar_visibility: BTreeMap::new(),
      calendar_names: BTreeMap::new(),
      source_ref: None,
    };
    let engine = CalendarEngine::new(cache, vec![account], "America/New_York");
    let snapshot = engine.snapshot(NOW_MS);
    let expected = "America/New_York"
      .parse::<Tz>()
      .unwrap()
      .with_ymd_and_hms(2026, 12, 1, 9, 0, 0)
      .single()
      .unwrap()
      .timestamp_millis();
    assert_eq!(snapshot.events[0].starts_at, expected);
  }

  #[test]
  fn all_day_event_started_today_is_imported_at_midday() {
    let ics = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//Float//Tests//EN\r\n\
BEGIN:VEVENT\r\n\
UID:today-all-day-1\r\n\
DTSTAMP:20261204T000000Z\r\n\
DTSTART;VALUE=DATE:20261204\r\n\
DTEND;VALUE=DATE:20261205\r\n\
SUMMARY:Today all day\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
    let parsed = parse_ics(ics.as_bytes(), utc_ms(2026, 12, 4, 12, 0), IMPORT_HORIZON_DAYS).unwrap();
    assert_eq!(parsed.events.len(), 1);
    match &parsed.events[0].timing {
      EventTiming::AllDay { start_date, .. } => {
        assert_eq!(*start_date, NaiveDate::from_ymd_opt(2026, 12, 4).unwrap());
      }
      EventTiming::Timed { .. } => panic!("expected all-day event"),
    }
  }

  #[test]
  fn all_day_event_that_ended_before_now_is_still_skipped() {
    let ics = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//Float//Tests//EN\r\n\
BEGIN:VEVENT\r\n\
UID:yesterday-all-day-1\r\n\
DTSTAMP:20261204T000000Z\r\n\
DTSTART;VALUE=DATE:20261203\r\n\
DTEND;VALUE=DATE:20261204\r\n\
SUMMARY:Yesterday all day\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
    let parsed = parse_ics(ics.as_bytes(), utc_ms(2026, 12, 4, 12, 0), IMPORT_HORIZON_DAYS).unwrap();
    assert!(parsed.events.is_empty());
  }

  #[test]
  fn all_day_uses_exclusive_end_date() {
    let parsed = parse_fixture(fixture!("all_day.ics"), IMPORT_HORIZON_DAYS);
    match &parsed.events[0].timing {
      EventTiming::AllDay {
        start_date,
        end_date_exclusive,
        ..
      } => {
        assert_eq!(*start_date, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
        assert_eq!(*end_date_exclusive, NaiveDate::from_ymd_opt(2026, 12, 3).unwrap());
      }
      EventTiming::Timed { .. } => panic!("expected all-day event"),
    }
  }

  #[test]
  fn iana_vtimezone_definition_is_accepted() {
    let parsed = parse_fixture(fixture!("iana_vtimezone.ics"), IMPORT_HORIZON_DAYS);
    match &parsed.events[0].timing {
      EventTiming::Timed { start, .. } => {
        assert_eq!(start.original.timezone.as_deref(), Some("America/New_York"));
        assert_eq!(start.original.raw, "20261201T090000");
      }
      EventTiming::AllDay { .. } => panic!("expected timed event"),
    }
  }

  #[test]
  fn unsupported_custom_vtimezone_is_controlled_error() {
    match parse_ics(
      fixture!("unsupported_vtimezone.ics"),
      NOW_MS,
      IMPORT_HORIZON_DAYS,
    ) {
      Err(ParseError::UnsupportedTimezone {
        tzid_hint: Some(hint),
      }) => assert_eq!(hint, "Float/Custom"),
      other => panic!("expected unsupported timezone error, got {other:?}"),
    }
  }
}
