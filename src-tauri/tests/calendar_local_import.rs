use float_lib::calendar::engine::CalendarEngine;
use float_lib::calendar::ics::{
    import_local_ics_file, import_local_ics_file_at, import_parsed_ics, parse_ics, read_bounded,
    remove_local_import, ImportError, IMPORT_HORIZON_DAYS, MAX_ICS_BYTES,
};
use float_lib::calendar::model::{
    CalendarAccountMeta, EventMoment, EventStatus, EventTiming, OriginalDateTime,
    OriginalDateTimeKind, ProviderKind, RecurrenceIdentity, StoredCalendarEvent, Transparency,
    Visibility,
};
use float_lib::calendar::state::{
    apply_local_ics_pick_at, remove_local_ics_calendar, CalendarState, IcsPick,
};
use float_lib::calendar::store::{CalendarCache, CalendarStore};
use float_lib::calendar::transaction::TRANSACTION_FILE;
use float_lib::settings::AppSettings;
use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const NOW_MS: i64 = 1_796_083_200_000; // 2026-12-01T00:00:00Z
const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/calendar/ics/fixtures");

struct TestDir(PathBuf);

impl TestDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "float-import-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.file(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture(name: &str) -> Vec<u8> {
    fs::read(Path::new(FIXTURES).join(name)).unwrap()
}

fn empty_cache() -> CalendarCache {
    CalendarCache::default()
}

fn local_event(id: &str, start_ms: i64, end_ms: i64) -> StoredCalendarEvent {
    let moment = |instant_ms: i64| EventMoment {
        instant_ms,
        original: OriginalDateTime {
            raw: String::new(),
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
        title: "Existing local event".to_string(),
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

fn ics_for_event(uid: &str, title: &str, start_ms: i64, end_ms: i64) -> Vec<u8> {
    let stamp = |ms: i64| {
        chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms)
            .unwrap()
            .format("%Y%m%dT%H%M%SZ")
            .to_string()
    };
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Float//Tests//EN\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:{}\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:{title}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        stamp(start_ms),
        stamp(start_ms),
        stamp(end_ms),
    )
    .into_bytes()
}

fn now_wall_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn settings_value(dir: &TestDir) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(dir.file("settings.json")).unwrap()).unwrap()
}

fn local_names(dir: &TestDir) -> BTreeMap<String, String> {
    let value = settings_value(dir);
    let mut names = BTreeMap::new();
    for account in value["calendarAccounts"].as_array().unwrap() {
        if account["id"] == "local" {
            for (key, name) in account["calendarNames"].as_object().unwrap() {
                names.insert(key.clone(), name.as_str().unwrap().to_string());
            }
        }
    }
    names
}

fn import_fixture(cache: &CalendarCache, name: &str) -> CalendarCache {
    let parsed = parse_ics(&fixture(name), NOW_MS, IMPORT_HORIZON_DAYS).unwrap();
    import_parsed_ics(parsed, cache)
}

#[test]
fn rejects_non_ics_extension() {
    let dir = TestDir::new("ext-txt");
    let path = dir.write("notes.txt", &fixture("timed.ics"));
    let cache = empty_cache();
    let result = import_local_ics_file(&path, &fixture("timed.ics"), &cache);
    assert!(matches!(result, Err(ImportError::InvalidExtension)));
    assert_eq!(cache, empty_cache());
}

#[test]
fn rejects_missing_ics_extension() {
    let dir = TestDir::new("ext-missing");
    let path = dir.write("notes", &fixture("timed.ics"));
    let cache = empty_cache();
    let result = import_local_ics_file(&path, &fixture("timed.ics"), &cache);
    assert!(matches!(result, Err(ImportError::InvalidExtension)));
    assert_eq!(cache, empty_cache());
}

#[test]
fn rejects_oversized_file() {
    let dir = TestDir::new("oversized");
    let path = dir.file("big.ics");
    let bytes = vec![b'x'; (MAX_ICS_BYTES + 1) as usize];
    let cache = empty_cache();
    let result = import_local_ics_file(&path, &bytes, &cache);
    assert!(matches!(result, Err(ImportError::TooLarge)));
    assert_eq!(cache, empty_cache());
}

#[test]
fn oversized_file_growth_is_rejected_before_parse() {
    let bytes = vec![b'x'; (MAX_ICS_BYTES + 1) as usize];
    let result = read_bounded(Cursor::new(bytes), 0);
    assert!(matches!(result, Err(ImportError::TooLarge)));
}

#[test]
fn import_creates_unique_ics_import_calendar() {
    let cache = empty_cache();
    let next = import_fixture(&cache, "timed.ics");
    assert_eq!(next.next_local_id, 2);
    assert_eq!(next.cache_events.len(), 1);
    let event = &next.cache_events[0];
    assert_eq!(event.account_id, "local");
    assert_eq!(event.calendar_id, "ics-import-1");
    assert_eq!(event.source_id, "file-import-1");
    assert!(event.id.starts_with("file-import-1-event-"));
    assert_eq!(event.provider, ProviderKind::Ics);
}

#[test]
fn multiple_imports_do_not_overwrite_each_other() {
    let first = import_fixture(&empty_cache(), "timed.ics");
    let second = import_fixture(&first, "all_day.ics");
    assert_eq!(second.next_local_id, 3);
    assert_eq!(second.cache_events.len(), 2);
    let calendars: Vec<&str> = second
        .cache_events
        .iter()
        .map(|event| event.calendar_id.as_str())
        .collect();
    assert_eq!(calendars, vec!["ics-import-1", "ics-import-2"]);
    let sources: Vec<&str> = second
        .cache_events
        .iter()
        .map(|event| event.source_id.as_str())
        .collect();
    assert_eq!(sources, vec!["file-import-1", "file-import-2"]);
}

#[test]
fn remove_one_import_preserves_other_imports() {
    let first = import_fixture(&empty_cache(), "timed.ics");
    let second = import_fixture(&first, "all_day.ics");
    let removed = remove_local_import(&second, "ics-import-1").unwrap();
    assert_eq!(removed.next_local_id, second.next_local_id);
    assert_eq!(removed.cache_events.len(), 1);
    assert_eq!(removed.cache_events[0].calendar_id, "ics-import-2");
    assert!(remove_local_import(&second, "local").is_err());
}

#[test]
fn parse_error_preserves_previous_import() {
    let dir = TestDir::new("parse-preserves");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let good = dir.write(
        "good.ics",
        &ics_for_event(
            "good-1",
            "Good import",
            now_wall_ms() + 3_600_000,
            now_wall_ms() + 7_200_000,
        ),
    );
    apply_local_ics_pick_at(&mut state, IcsPick::File(good), now_wall_ms()).unwrap();
    let before = state.cache.clone();

    let bad = dir.write("bad.ics", b"not a calendar");
    let result = apply_local_ics_pick_at(&mut state, IcsPick::File(bad), now_wall_ms());
    assert!(result.is_err());
    assert_eq!(state.cache, before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn existing_local_events_are_preserved() {
    let mut cache = empty_cache();
    cache
        .local_events
        .push(local_event("local-event-1", NOW_MS + 60_000, NOW_MS + 120_000));
    let next = import_fixture(&cache, "timed.ics");
    assert_eq!(next.local_events, cache.local_events);
    assert_eq!(next.local_events.len(), 1);
    assert_eq!(next.cache_events.len(), 1);
}

#[test]
fn imported_calendar_metadata_is_persisted() {
    let dir = TestDir::new("metadata");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let path = dir.write(
        "one.ics",
        &ics_for_event(
            "meta-1",
            "Metadata import",
            now_wall_ms() + 3_600_000,
            now_wall_ms() + 7_200_000,
        ),
    );
    apply_local_ics_pick_at(&mut state, IcsPick::File(path), now_wall_ms()).unwrap();

    let names = local_names(&dir);
    assert_eq!(
        names.get("ics-import-1").map(String::as_str),
        Some("Imported calendar 1")
    );
    let value = settings_value(&dir);
    let visible = value["calendarAccounts"][0]["calendarVisibility"]["ics-import-1"]
        .as_bool()
        .unwrap();
    assert!(visible);
    assert_eq!(value["calendarAccounts"][0]["calendarNames"]["local"], "Local calendar");
}

#[test]
fn duplicate_uid_is_a_controlled_error() {
    let dir = TestDir::new("duplicate");
    let path = dir.write("duplicate.ics", &fixture("duplicate_uid.ics"));
    let cache = empty_cache();
    let result = import_local_ics_file_at(&path, &fixture("duplicate_uid.ics"), &cache, NOW_MS);
    assert!(matches!(
        result,
        Err(ImportError::Parse(
            float_lib::calendar::ics::ParseError::DuplicateUid
        ))
    ));
    assert_eq!(cache, empty_cache());
}

#[test]
fn importing_the_same_file_twice_creates_separate_calendars() {
    let dir = TestDir::new("duplicate-import");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let path = dir.write(
        "same.ics",
        &ics_for_event(
            "same-1",
            "Same file",
            now_wall_ms() + 3_600_000,
            now_wall_ms() + 7_200_000,
        ),
    );

    apply_local_ics_pick_at(&mut state, IcsPick::File(path.clone()), now_wall_ms()).unwrap();
    apply_local_ics_pick_at(&mut state, IcsPick::File(path), now_wall_ms()).unwrap();

    // Re-importing the same bytes is allowed and allocates a new calendar; it
    // is not silently merged into the earlier import.
    let names = local_names(&dir);
    assert_eq!(
        names.get("ics-import-1").map(String::as_str),
        Some("Imported calendar 1")
    );
    assert_eq!(
        names.get("ics-import-2").map(String::as_str),
        Some("Imported calendar 2")
    );
    assert_eq!(state.cache.cache_events.len(), 2);
    assert!(state
        .cache
        .cache_events
        .iter()
        .any(|event| event.id.starts_with("file-import-1-")));
    assert!(state
        .cache
        .cache_events
        .iter()
        .any(|event| event.id.starts_with("file-import-2-")));
    assert_eq!(state.cache.next_local_id, 3);
}

#[test]
fn settings_write_failure_rolls_back_cache_and_removes_journal() {
    let dir = TestDir::new("settings-fail");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let before_cache = state.cache.clone();
    let before_cache_bytes = fs::read(dir.file("cache.json")).ok();
    let before_settings = fs::read(dir.file("settings.json")).unwrap();
    state.set_settings_bytes_saver(Arc::new(|_bytes: &[u8]| {
        Err("Settings write failed.".to_string())
    }));
    let path = dir.write(
        "fail.ics",
        &ics_for_event(
            "fail-1",
            "Failure import",
            now_wall_ms() + 3_600_000,
            now_wall_ms() + 7_200_000,
        ),
    );

    let result = apply_local_ics_pick_at(&mut state, IcsPick::File(path), now_wall_ms());
    assert!(result.is_err());
    assert_eq!(state.cache, before_cache);
    assert_eq!(fs::read(dir.file("cache.json")).ok(), before_cache_bytes);
    assert_eq!(fs::read(dir.file("settings.json")).unwrap(), before_settings);
    assert!(!dir.file(TRANSACTION_FILE).exists());
    assert!(settings_value(&dir)["calendarAccounts"][0]["calendarNames"]
        .get("ics-import-1")
        .is_none());
}

#[test]
fn transaction_failure_leaves_old_snapshot_and_state_intact() {
    let dir = TestDir::new("txn-fail-state");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let before_snapshot = state.snapshot();
    let before_accounts = state.accounts.clone();
    state.set_settings_bytes_saver(Arc::new(|_bytes: &[u8]| {
        Err("Settings write failed.".to_string())
    }));
    let path = dir.write(
        "fail.ics",
        &ics_for_event(
            "fail-2",
            "Failure import",
            now_wall_ms() + 3_600_000,
            now_wall_ms() + 7_200_000,
        ),
    );

    let result = apply_local_ics_pick_at(&mut state, IcsPick::File(path), now_wall_ms());
    assert!(result.is_err());
    assert_eq!(state.snapshot(), before_snapshot);
    assert_eq!(state.accounts, before_accounts);
}

#[test]
fn successful_import_emits_changed_only_after_commit() {
    let dir = TestDir::new("publish-success");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let emitted = Arc::new(Mutex::new(Vec::<String>::new()));
    let records = emitted.clone();
    state.set_event_emitter(Arc::new(move |name: &str, _payload: serde_json::Value| {
        records.lock().unwrap().push(name.to_string());
    }));
    let path = dir.write(
        "publish.ics",
        &ics_for_event(
            "publish-1",
            "Published import",
            now_wall_ms() + 3_600_000,
            now_wall_ms() + 7_200_000,
        ),
    );

    let snap =
        apply_local_ics_pick_at(&mut state, IcsPick::File(path), now_wall_ms()).unwrap();

    let events = emitted.lock().unwrap().clone();
    assert_eq!(events.first().map(String::as_str), Some("calendar-changed"));
    assert_eq!(
        events
            .iter()
            .filter(|name| name.as_str() == "calendar-changed")
            .count(),
        1
    );
    assert!(snap
        .events
        .iter()
        .any(|event| event.title == "Published import"));
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn no_snapshot_is_published_before_commit() {
    let dir = TestDir::new("no-publish");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let emitted = Arc::new(Mutex::new(Vec::<String>::new()));
    let records = emitted.clone();
    state.set_event_emitter(Arc::new(move |name: &str, _payload: serde_json::Value| {
        records.lock().unwrap().push(name.to_string());
    }));
    state.set_settings_bytes_saver(Arc::new(|_bytes: &[u8]| {
        Err("Settings write failed.".to_string())
    }));
    let path = dir.write(
        "fail.ics",
        &ics_for_event(
            "fail-3",
            "Failure import",
            now_wall_ms() + 3_600_000,
            now_wall_ms() + 7_200_000,
        ),
    );

    let result = apply_local_ics_pick_at(&mut state, IcsPick::File(path), now_wall_ms());
    assert!(result.is_err());
    assert!(emitted.lock().unwrap().is_empty());
}

#[test]
fn cancelled_pick_leaves_cache_and_snapshot_unchanged() {
    let dir = TestDir::new("cancelled-pick");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let before_cache = state.cache.clone();
    let before_accounts = state.accounts.clone();
    let before_snapshot = state.snapshot();
    let saves = Arc::new(AtomicUsize::new(0));
    let counter = saves.clone();
    state.set_settings_bytes_saver(Arc::new(move |_bytes: &[u8]| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }));

    let snap = apply_local_ics_pick_at(&mut state, IcsPick::Cancelled, now_wall_ms()).unwrap();
    assert_eq!(snap, before_snapshot);
    assert_eq!(state.cache, before_cache);
    assert_eq!(state.accounts, before_accounts);
    assert_eq!(saves.load(Ordering::SeqCst), 0);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn import_survives_restart() {
    let dir = TestDir::new("restart");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let path = dir.write(
        "restart.ics",
        &ics_for_event(
            "restart-1",
            "Restart import",
            now_wall_ms() + 3_600_000,
            now_wall_ms() + 7_200_000,
        ),
    );
    apply_local_ics_pick_at(&mut state, IcsPick::File(path), now_wall_ms()).unwrap();
    drop(state);

    let reloaded = CalendarState::new(dir.path().to_path_buf()).unwrap();
    assert_eq!(reloaded.cache.cache_events.len(), 1);
    assert_eq!(reloaded.cache.cache_events[0].calendar_id, "ics-import-1");
    assert!(reloaded
        .snapshot()
        .accounts
        .iter()
        .flat_map(|account| account.calendars.iter())
        .any(|calendar| calendar.id == "ics-import-1"));
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn source_path_is_never_persisted() {
    let dir = TestDir::new("source-path");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let path = dir.write(
        "FLOAT_PRIVATE_PATH_TOKEN.ics",
        &ics_for_event(
            "path-1",
            "Path import",
            now_wall_ms() + 3_600_000,
            now_wall_ms() + 7_200_000,
        ),
    );
    apply_local_ics_pick_at(&mut state, IcsPick::File(path), now_wall_ms()).unwrap();

    for file in ["cache.json", "settings.json"] {
        let bytes = fs::read(dir.file(file)).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("FLOAT_PRIVATE_PATH_TOKEN"));
    }
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn chrono_tz_is_direct_and_pinned() {
    let manifest = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    assert!(manifest.contains("chrono-tz = \"=0.10.4\""));
}

#[test]
fn import_does_not_use_network_or_secret_store() {
    let manifest = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    for banned in ["reqwest", "url =", "keyring", "credential", "rrule2", "uuid"] {
        assert!(
            !manifest.lines().any(|line| line.trim_start().starts_with(banned)),
            "unexpected dependency line containing {banned}"
        );
    }
}

#[test]
fn cancelled_imported_event_is_not_shown() {
    let cache = import_fixture(&empty_cache(), "cancelled.ics");
    let accounts = vec![CalendarAccountMeta::local_default()];
    let engine = CalendarEngine::new(cache, accounts, "UTC");
    let snap = engine.snapshot(NOW_MS);
    assert!(snap.events.is_empty());
}

#[test]
fn removed_import_stops_showing_events() {
    let first = import_fixture(&empty_cache(), "timed.ics");
    let removed = remove_local_import(&first, "ics-import-1").unwrap();
    let engine = CalendarEngine::new(removed, vec![CalendarAccountMeta::local_default()], "UTC");
    assert!(engine.snapshot(NOW_MS).events.is_empty());
}

#[test]
fn remove_local_ics_calendar_publishes_only_after_commit() {
    let dir = TestDir::new("remove-state");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let path = dir.write(
        "remove.ics",
        &ics_for_event(
            "remove-1",
            "Removable",
            now_wall_ms() + 3_600_000,
            now_wall_ms() + 7_200_000,
        ),
    );
    apply_local_ics_pick_at(&mut state, IcsPick::File(path), now_wall_ms()).unwrap();

    let emitted = Arc::new(Mutex::new(Vec::<String>::new()));
    let records = emitted.clone();
    state.set_event_emitter(Arc::new(move |name: &str, _payload: serde_json::Value| {
        records.lock().unwrap().push(name.to_string());
    }));
    state.set_settings_bytes_saver(Arc::new(|_bytes: &[u8]| {
        Err("Settings write failed.".to_string())
    }));

    let result = remove_local_ics_calendar(&mut state, "ics-import-1");
    assert!(result.is_err());
    assert!(emitted.lock().unwrap().is_empty());
    assert_eq!(state.cache.cache_events.len(), 1);
    assert!(local_names(&dir).contains_key("ics-import-1"));
}

#[test]
fn successful_remove_updates_cache_and_metadata() {
    let dir = TestDir::new("remove-success");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let path = dir.write(
        "remove.ics",
        &ics_for_event(
            "remove-2",
            "Removable",
            now_wall_ms() + 3_600_000,
            now_wall_ms() + 7_200_000,
        ),
    );
    apply_local_ics_pick_at(&mut state, IcsPick::File(path), now_wall_ms()).unwrap();
    remove_local_ics_calendar(&mut state, "ics-import-1").unwrap();
    assert!(state.cache.cache_events.is_empty());
    assert!(!local_names(&dir).contains_key("ics-import-1"));
    assert!(state.snapshot().events.is_empty());
}

#[test]
fn settings_updates_cannot_interleave_with_imports() {
    let dir = TestDir::new("interleave");
    let dir_for_state = dir.path().to_path_buf();
    let mut state = CalendarState::new(dir_for_state.clone()).unwrap();

    let settings_dir = dir_for_state.clone();
    let settings_thread = std::thread::spawn(move || {
        for i in 0..200 {
            let mut incoming = AppSettings::default();
            incoming.notch.shortcut = format!("s-{i}");
            float_lib::settings::save_from_frontend_at(&settings_dir, incoming).unwrap();
            std::thread::yield_now();
        }
    });

    for i in 0..40 {
        let path = dir.write(
            &format!("interleave-{i}.ics"),
            &ics_for_event(
                &format!("interleave-{i}"),
                "Interleaved",
                now_wall_ms() + 3_600_000,
                now_wall_ms() + 7_200_000,
            ),
        );
        apply_local_ics_pick_at(&mut state, IcsPick::File(path), now_wall_ms()).unwrap();
        std::thread::yield_now();
    }

    settings_thread.join().unwrap();
    let value = settings_value(&dir);
    assert_eq!(value["notch"]["shortcut"], "s-199");
    let names = local_names(&dir);
    for i in 1..=40 {
        assert!(
            names.contains_key(&format!("ics-import-{i}")),
            "imported calendar {i} was lost"
        );
    }
    assert_eq!(state.cache.cache_events.len(), 40);
}

#[test]
fn surviving_committed_journal_cannot_overwrite_newer_settings() {
    let dir = TestDir::new("stale-committed");
    let mut account = CalendarAccountMeta::local_default();
    account
        .calendar_names
        .insert("ics-import-1".to_string(), "Imported calendar 1".to_string());
    account
        .calendar_visibility
        .insert("ics-import-1".to_string(), true);
    let mut after = AppSettings::default();
    after.calendar_accounts = vec![account];
    let settings_after = serde_json::to_string(&after).unwrap();
    let cache_after = CalendarStore::cache_file_json(&CalendarCache::default()).unwrap();
    let journal = float_lib::calendar::transaction::CalendarTransaction {
        version: 1,
        id: "stale".to_string(),
        stage: float_lib::calendar::transaction::TransactionStage::Committed,
        cache_before: None,
        cache_after,
        settings_before: None,
        settings_after,
    };
    fs::write(
        dir.file(TRANSACTION_FILE),
        serde_json::to_vec(&journal).unwrap(),
    )
    .unwrap();

    let mut incoming = AppSettings::default();
    incoming.notch.shortcut = "newer".to_string();
    float_lib::settings::save_from_frontend_at(dir.path(), incoming).unwrap();

    let value = settings_value(&dir);
    assert_eq!(value["notch"]["shortcut"], "newer");
    assert_eq!(
        value["calendarAccounts"][0]["calendarNames"]["ics-import-1"],
        "Imported calendar 1"
    );
    assert!(!dir.file(TRANSACTION_FILE).exists());
    assert_eq!(
        float_lib::calendar::transaction::recover(dir.path()),
        Ok(float_lib::calendar::transaction::RecoveryOutcome::None)
    );
    assert_eq!(settings_value(&dir)["notch"]["shortcut"], "newer");
}

#[test]
fn recovery_failure_is_surfaced_without_discarding_journal() {
    let dir = TestDir::new("recovery-failure");
    let cache_before = CalendarStore::cache_file_json(&CalendarCache::default()).unwrap();
    let cache_after = CalendarStore::cache_file_json(&CalendarCache {
        next_local_id: 9,
        ..CalendarCache::default()
    })
    .unwrap();
    let settings_before = serde_json::to_string(&AppSettings::default()).unwrap();
    let journal = float_lib::calendar::transaction::CalendarTransaction {
        version: 1,
        id: "recovery-failure".to_string(),
        stage: float_lib::calendar::transaction::TransactionStage::CacheWritten,
        cache_before: Some(cache_before),
        cache_after,
        settings_before: Some(settings_before),
        settings_after: serde_json::to_string(&AppSettings::default()).unwrap(),
    };
    fs::write(
        dir.file(TRANSACTION_FILE),
        serde_json::to_vec(&journal).unwrap(),
    )
    .unwrap();
    // Make the cache path impossible to replace so verified rollback fails.
    fs::create_dir(dir.file("cache.json")).unwrap();

    // Startup must surface a controlled generic error, not panic, and must
    // preserve the journal so a later recovery can finish.
    let error = match CalendarState::new(dir.path().to_path_buf()) {
        Ok(_) => panic!("recovery failure must be surfaced"),
        Err(error) => error,
    };
    assert!(!error.contains("cache.json"));
    assert!(!error.contains(&dir.path().display().to_string()));
    assert!(dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn exact_settings_bytes_are_restored_after_failed_commit() {
    let dir = TestDir::new("exact-bytes");
    let cache_before = CalendarStore::cache_file_json(&CalendarCache::default()).unwrap();
    fs::write(dir.file("cache.json"), &cache_before).unwrap();
    let settings_before = b"{ \"z\": 1,   \"calendarAccounts\": [] }";
    fs::write(dir.file("settings.json"), settings_before).unwrap();
    let cache_after = CalendarCache {
        next_local_id: 2,
        ..CalendarCache::default()
    };
    let write_dir = dir.path().to_path_buf();

    let result = float_lib::calendar::transaction::commit(
        dir.path(),
        &cache_after,
        br#"{"settingsVersion":2}"#,
        move |bytes| {
            fs::write(write_dir.join("settings.json"), bytes)
                .map_err(|_| "Settings write failed.".to_string())?;
            Err("Settings write failed.".to_string())
        },
    );

    assert!(result.is_err());
    assert_eq!(fs::read(dir.file("settings.json")).unwrap(), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn startup_recovery_precedes_settings_reads() {
    let dir = TestDir::new("startup-order");
    let mut old = AppSettings::default();
    old.notch.shortcut = "before".to_string();
    let settings_before = serde_json::to_string(&old).unwrap();
    let mut new = AppSettings::default();
    new.notch.shortcut = "after".to_string();
    let settings_after = serde_json::to_string(&new).unwrap();
    let cache_before = CalendarStore::cache_file_json(&CalendarCache::default()).unwrap();
    let cache_after = CalendarStore::cache_file_json(&CalendarCache {
        next_local_id: 5,
        ..CalendarCache::default()
    })
    .unwrap();
    fs::write(dir.file("cache.json"), &cache_after).unwrap();
    fs::write(dir.file("settings.json"), &settings_after).unwrap();
    let journal = float_lib::calendar::transaction::CalendarTransaction {
        version: 1,
        id: "startup-order".to_string(),
        stage: float_lib::calendar::transaction::TransactionStage::CacheWritten,
        cache_before: Some(cache_before),
        cache_after,
        settings_before: Some(settings_before),
        settings_after,
    };
    fs::write(
        dir.file(TRANSACTION_FILE),
        serde_json::to_vec(&journal).unwrap(),
    )
    .unwrap();

    let state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    assert_eq!(state.cache.next_local_id, 1);
    // Startup recovery finished before any settings read, so the file already
    // holds the before-image, not the pre-recovery after-bytes.
    assert_eq!(settings_value(&dir)["notch"]["shortcut"], "before");
    // A later settings consumer must see the rolled-back file, not the
    // pre-recovery after bytes.
    float_lib::settings::update_at(dir.path(), |settings| {
        settings.notch.shortcut = "consumer".to_string();
    })
    .unwrap();
    let value = settings_value(&dir);
    assert_eq!(value["notch"]["shortcut"], "consumer");
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

fn mark_provider_cache_corrupt(state: &mut CalendarState, code: &str) {
    state
        .cache
        .storage_errors
        .push(float_lib::calendar::model::CalendarRuntimeError {
            code: code.to_string(),
            message: "Float preserved damaged calendar data.".to_string(),
            file_name: "cache.json".to_string(),
            quarantine_file_name: None,
        });
}

#[test]
fn provider_cache_corruption_blocks_local_ics_import_without_writes() {
    let dir = TestDir::new("provider-cache-corrupt-import");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let source = dir.write("incoming.ics", &fixture("timed.ics"));
    let cache_path = dir.file("cache.json");
    let settings_path = dir.file("settings.json");
    let damaged_cache = b"damaged original cache bytes".to_vec();
    fs::write(&cache_path, &damaged_cache).unwrap();

    mark_provider_cache_corrupt(&mut state, "provider_cache_corrupt");
    let cache_with_error = state.cache.clone();
    let settings_before = fs::read(&settings_path).unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let event_sink = events.clone();
    state.set_event_emitter(Arc::new(move |name, _payload| {
        event_sink.lock().unwrap().push(name.to_string());
    }));

    let error = apply_local_ics_pick_at(&mut state, IcsPick::File(source), NOW_MS).unwrap_err();

    assert!(error.contains("cache.json"), "{error}");
    assert_eq!(fs::read(&cache_path).unwrap(), damaged_cache);
    assert_eq!(fs::read(&settings_path).unwrap(), settings_before);
    assert_eq!(state.cache, cache_with_error);
    assert!(!dir.file(TRANSACTION_FILE).exists());
    assert!(events.lock().unwrap().is_empty());
}

#[test]
fn provider_cache_corruption_blocks_local_ics_removal_without_writes() {
    let dir = TestDir::new("provider-cache-corrupt-remove");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let source = dir.write("incoming.ics", &fixture("timed.ics"));
    apply_local_ics_pick_at(&mut state, IcsPick::File(source), NOW_MS).unwrap();

    let cache_path = dir.file("cache.json");
    let settings_path = dir.file("settings.json");
    let damaged_cache = b"damaged original cache bytes".to_vec();
    fs::write(&cache_path, &damaged_cache).unwrap();
    mark_provider_cache_corrupt(&mut state, "provider_cache_corrupt");
    let cache_with_error = state.cache.clone();
    let settings_before = fs::read(&settings_path).unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let event_sink = events.clone();
    state.set_event_emitter(Arc::new(move |name, _payload| {
        event_sink.lock().unwrap().push(name.to_string());
    }));

    let error = remove_local_ics_calendar(&mut state, "ics-import-1").unwrap_err();

    assert!(error.contains("cache.json"), "{error}");
    assert_eq!(fs::read(&cache_path).unwrap(), damaged_cache);
    assert_eq!(fs::read(&settings_path).unwrap(), settings_before);
    assert_eq!(state.cache, cache_with_error);
    assert!(!dir.file(TRANSACTION_FILE).exists());
    assert!(events.lock().unwrap().is_empty());
}

#[test]
fn local_storage_corruption_alone_does_not_block_cache_import() {
    let dir = TestDir::new("local-storage-corrupt-only");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let source = dir.write("incoming.ics", &fixture("timed.ics"));
    mark_provider_cache_corrupt(&mut state, "local_storage_corrupt");

    apply_local_ics_pick_at(&mut state, IcsPick::File(source), NOW_MS).unwrap();
}

#[test]
fn imported_ics_meeting_links_are_detected_without_fetching() {
    let dir = TestDir::new("meeting-links");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let source = dir.write(
        "meeting.ics",
        b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Float//Tests//EN\r\nBEGIN:VEVENT\r\nUID:meeting\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20261201T100000Z\r\nDTEND:20261201T110000Z\r\nSUMMARY:Meeting\r\nURL:https://example.com/calendar\r\nLOCATION:https://meet.google.com/abc-defg-hij\r\nDESCRIPTION:https://zoom.us/j/123456789\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    );

    let snapshot = apply_local_ics_pick_at(&mut state, IcsPick::File(source), NOW_MS).unwrap();
    let event = snapshot
        .events
        .iter()
        .find(|event| event.title == "Meeting")
        .unwrap();
    assert_eq!(
        event.meeting_url.as_deref(),
        Some("https://meet.google.com/abc-defg-hij")
    );
    assert_eq!(
        event.meeting_provider,
        Some(float_lib::calendar::model::MeetingProvider::GoogleMeet)
    );
}

#[test]
fn imported_ics_unsafe_or_unrelated_links_do_not_create_meetings() {
    let dir = TestDir::new("meeting-links-unsafe");
    let mut state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let source = dir.write(
        "meeting.ics",
        b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Float//Tests//EN\r\nBEGIN:VEVENT\r\nUID:meeting\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20261201T100000Z\r\nDTEND:20261201T110000Z\r\nSUMMARY:Meeting\r\nURL:http://meet.google.com/insecure\r\nLOCATION:https://example.com/meeting\r\nDESCRIPTION:javascript:alert('https://zoom.us/j/123')\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
    );

    let snapshot = apply_local_ics_pick_at(&mut state, IcsPick::File(source), NOW_MS).unwrap();
    let event = snapshot
        .events
        .iter()
        .find(|event| event.title == "Meeting")
        .unwrap();
    assert_eq!(event.meeting_url, None);
    assert_eq!(event.meeting_provider, None);
}
