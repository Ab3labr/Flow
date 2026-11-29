use float_lib::calendar::adapters::local::LocalEventDraft;
use float_lib::calendar::model::{
    EventMoment, EventStatus, EventTiming, OriginalDateTime, OriginalDateTimeKind, ProviderKind,
    RecurrenceIdentity, StoredCalendarEvent, Transparency, Visibility,
};
use float_lib::calendar::reminders::ReminderState;
use float_lib::calendar::state::CalendarState;
use float_lib::calendar::store::CalendarStore;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "float-cmd-{tag}-{}-{nanos}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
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

fn utc_ms(day: u32, hour: u32, minute: u32) -> i64 {
    use chrono::NaiveDate;
    NaiveDate::from_ymd_opt(2026, 11, day)
        .unwrap()
        .and_hms_opt(hour, minute, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis()
}

#[test]
fn phase6a_create_edit_delete_persists() {
    let dir = temp_dir("crud");
    let mut state = CalendarState::new(dir.clone()).unwrap();

    let created = state
        .mutate_local(|adapter, _| adapter.create(draft("Design review", 1_764_000_000_000)).map(|_| ()))
        .unwrap();
    assert_eq!(created.events.len(), 1);
    let id = created.events[0].id.clone();
    assert_eq!(id, "local-event-1");
    assert_eq!(created.events[0].title, "Design review");

    // Reload after create.
    let reloaded = CalendarState::new(dir.clone()).unwrap();
    assert_eq!(reloaded.snapshot().events.len(), 1);
    assert_eq!(reloaded.snapshot().events[0].id, id);

    // Edit.
    state
        .mutate_local(|adapter, _| {
            adapter
                .update(
                    &id,
                    LocalEventDraft {
                        title: "Updated review".to_string(),
                        ..draft("unused", 1_764_000_000_000)
                    },
                )
                .map(|_| ())
        })
        .unwrap();
    let edited = CalendarState::new(dir.clone()).unwrap();
    assert_eq!(edited.snapshot().events[0].title, "Updated review");

    // Delete.
    state
        .mutate_local(|adapter, _| adapter.delete(&id).map(|_| ()))
        .unwrap();
    let final_state = CalendarState::new(dir.clone()).unwrap();
    assert!(final_state.snapshot().events.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn phase6a_mutation_emits_changed_and_reminder_to_event_sink() {
    let dir = temp_dir("emit");
    let mut state = CalendarState::new(dir.clone()).unwrap();

    let captured = Arc::new(Mutex::new(Vec::<(String, serde_json::Value)>::new()));
    let events = captured.clone();
    state.set_event_emitter(Arc::new(move |name: &str, payload: serde_json::Value| {
        events.lock().unwrap().push((name.to_string(), payload));
    }));

    let start = now_ms() + 120_000;
    state
        .mutate_local(|adapter, _| adapter.create(draft("Standup", start)).map(|_| ()))
        .unwrap();

    let captured = captured.lock().unwrap();
    let changed = captured
        .iter()
        .find(|(name, _)| name == "calendar-changed")
        .expect("calendar-changed event was not emitted");
    assert_eq!(changed.1["events"][0]["title"], "Standup");

    let reminder = captured
        .iter()
        .find(|(name, _)| name == "calendar-reminder")
        .expect("calendar-reminder event was not emitted");
    assert_eq!(reminder.1["eventId"], "local-event-1");
    assert_eq!(reminder.1["activityId"], "meeting");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn phase6a_restart_recovery() {
    let dir = temp_dir("restart");
    let mut state = CalendarState::new(dir.clone()).unwrap();
    state
        .mutate_local(|adapter, _| adapter.create(draft("A", 1_764_000_000_000)).map(|_| ()))
        .unwrap();
    state
        .mutate_local(|adapter, _| adapter.create(draft("B", 1_764_003_600_000)).map(|_| ()))
        .unwrap();
    drop(state);

    let reloaded = CalendarState::new(dir.clone()).unwrap();
    let snap = reloaded.snapshot();
    assert_eq!(snap.events.len(), 2);
    assert_eq!(reloaded.cache.local_events.len(), 2);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn phase6a_sorting_is_deterministic() {
    let dir = temp_dir("sort");
    let mut state = CalendarState::new(dir.clone()).unwrap();
    let base = 1_764_000_000_000_i64;
    // Insert in reverse id order but same start time.
    state
        .mutate_local(|adapter, _| adapter.create(draft("Zeta", base)).map(|_| ()))
        .unwrap();
    state
        .mutate_local(|adapter, _| adapter.create(draft("Alpha", base)).map(|_| ()))
        .unwrap();

    let snap = state.snapshot();
    let ids: Vec<&str> = snap.events.iter().map(|e| e.id.as_str()).collect();
    // ids are local-event-1, local-event-2; sorting by starts_at then id.
    assert_eq!(ids, vec!["local-event-1", "local-event-2"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn phase6a_next_event_selection_is_correct() {
    let dir = temp_dir("next");
    let mut state = CalendarState::new(dir.clone()).unwrap();
    let past = now_ms() - 3_600_000;
    let future = now_ms() + 3_600_000;
    state
        .mutate_local(|adapter, _| adapter.create(draft("Past", past)).map(|_| ()))
        .unwrap();
    state
        .mutate_local(|adapter, _| adapter.create(draft("Future", future)).map(|_| ()))
        .unwrap();

    let snap = state.snapshot();
    let next = snap.next_event.unwrap();
    assert_eq!(next.title, "Future");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn phase6a_reminder_fires_once_and_clears_after_start() {
    let dir = temp_dir("reminder");
    let mut state = CalendarState::new(dir.clone()).unwrap();
    let start = now_ms() + 120_000;
    state
        .mutate_local(|adapter, _| adapter.create(draft("Standup", start)).map(|_| ()))
        .unwrap();

    let events = state.snapshot().events.clone();
    assert_eq!(events.len(), 1);

    // A fresh ReminderState fires once within the five-minute window.
    let mut fresh = ReminderState::new();
    let now = now_ms();
    let cands = fresh.evaluate(now, "UTC", &events);
    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].event_id, events[0].id);
    assert_eq!(cands[0].activity_id, "meeting");

    // In-memory dedup: second evaluation is empty.
    assert!(state.reminder_state.evaluate(now, "UTC", &events).is_empty());

    // After the event has started, no reminder fires.
    let mut after = ReminderState::new();
    let late = after.evaluate(start + 1, "UTC", &events);
    assert!(late.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn phase6a_snapshot_contains_only_view_fields() {
    let dir = temp_dir("viewfields");
    let mut state = CalendarState::new(dir.clone()).unwrap();
    state
        .mutate_local(|adapter, _| adapter.create(draft("Design review", 1_764_000_000_000)).map(|_| ()))
        .unwrap();

    let snap = state.snapshot();
    let json = serde_json::to_string(&snap).unwrap();
    // View-only: no canonical stored-only fields.
    assert!(!json.contains("\"transparency\""));
    assert!(!json.contains("\"visibility\""));
    assert!(!json.contains("\"sourceId\""));
    assert!(!json.contains("\"provider\""));
    assert!(!json.contains("\"timing\""));
    // But view fields present.
    assert!(json.contains("\"startsAt\""));
    assert!(json.contains("\"isEditable\""));
    assert!(json.contains("\"storageErrors\""));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn phase6a_corrupt_local_storage_is_exposed_and_blocks_only_local_writes() {
    let dir = temp_dir("corrupt-local");
    fs::write(dir.join("local.json"), br#"{"events":[{"id":"local-event-1","provider":"local"}]}"#).unwrap();

    let mut state = CalendarState::new(dir.clone()).unwrap();
    let snap = state.snapshot();
    assert!(snap
        .storage_errors
        .iter()
        .any(|e| e.code == "local_storage_corrupt"));

    // Local writes are blocked.
    let result = state.mutate_local(|adapter, _| {
        adapter
            .create(draft("Blocked", 1_764_000_000_000))
            .map(|_| ())
    });
    assert!(result.is_err());

    // Cache writes still succeed.
    assert!(CalendarStore::save_cache(&dir, &state.cache).is_ok());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn phase6a_corrupt_provider_cache_is_exposed_and_blocks_only_cache_writes() {
    let dir = temp_dir("corrupt-cache");
    fs::write(dir.join("cache.json"), br#"{"cacheEvents":[{"id":"google-1","provider":"ics"}],"nextLocalId":3}"#).unwrap();

    let mut state = CalendarState::new(dir.clone()).unwrap();
    let snap = state.snapshot();
    assert!(snap
        .storage_errors
        .iter()
        .any(|e| e.code == "provider_cache_corrupt"));

    // Cache writes blocked: create (needs counter) fails.
    let result = state.mutate_local(|adapter, _| {
        adapter
            .create(draft("Blocked", 1_764_000_000_000))
            .map(|_| ())
    });
    assert!(result.is_err());

    // Local writes still succeed.
    assert!(CalendarStore::save_local(&dir, &state.cache).is_ok());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn phase6a_timezone_change_recomputes_floating_event() {
    let dir = temp_dir("tz");
    let mut state = CalendarState::new(dir.clone()).unwrap();

    // Seed a floating event directly into the cache (raw authoritative).
    let event = StoredCalendarEvent {
        id: "local-event-1".to_string(),
        account_id: "local".to_string(),
        calendar_id: "local".to_string(),
        provider: ProviderKind::Local,
        source_id: "local-event-1".to_string(),
        title: "Floating".to_string(),
        description: None,
        location: None,
        url: None,
        status: EventStatus::Confirmed,
        transparency: Transparency::Opaque,
        visibility: Visibility::Public,
        timing: EventTiming::Timed {
            start: EventMoment {
                instant_ms: 0,
                original: OriginalDateTime {
                    raw: "20261125T090000".to_string(),
                    kind: OriginalDateTimeKind::Floating,
                    timezone: None,
                    offset_minutes: None,
                },
            },
            end: EventMoment {
                instant_ms: 0,
                original: OriginalDateTime {
                    raw: "20261125T100000".to_string(),
                    kind: OriginalDateTimeKind::Floating,
                    timezone: None,
                    offset_minutes: None,
                },
            },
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
    };
    state.cache.local_events.push(event);
    state.rebuild_engine();

    // UTC baseline.
    let utc_snap = state.snapshot();
    assert_eq!(utc_snap.events[0].starts_at, utc_ms(25, 9, 0));

    // Switch to New York and rebuild.
    state.set_timezone("America/New_York".to_string());
    state.rebuild_engine();
    let ny_snap = state.snapshot();
    assert_eq!(ny_snap.events[0].starts_at, utc_ms(25, 14, 0));
    assert_eq!(ny_snap.events[0].ends_at, utc_ms(25, 15, 0));

    // Stored raw values unchanged.
    match &state.cache.local_events[0].timing {
        EventTiming::Timed { start, .. } => {
            assert_eq!(start.instant_ms, 0);
            assert_eq!(start.original.raw, "20261125T090000");
        }
        _ => panic!("expected timed"),
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn phase6a_open_url_rejects_non_https() {
    assert!(CalendarState::open_url("http://example.com").is_err());
    assert!(CalendarState::open_url("ftp://example.com").is_err());
    assert!(CalendarState::open_url("example.com").is_err());

    // Validated https launches (on Windows).
    #[cfg(windows)]
    assert!(CalendarState::open_url("https://example.com").is_ok());

    // Command-level validation too.
    assert!(float_lib::calendar::state::calendar_open_url("http://example.com".to_string()).is_err());
}


