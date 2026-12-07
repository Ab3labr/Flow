use float_lib::calendar::state::CalendarState;
use float_lib::calendar::store::{CalendarCache, CalendarStore};
use float_lib::calendar::transaction::{
    CalendarTransaction, CalendarTransactionWriter, CalendarTransactionWriters, RecoveryOutcome,
    TRANSACTION_FILE, TransactionError, TransactionStage, commit, commit_with_writers, recover,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

struct TestDir(PathBuf);

impl TestDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("float-txn-{tag}-{}-{nanos}", std::process::id()));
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
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn cache(next_local_id: u64) -> CalendarCache {
    CalendarCache {
        next_local_id,
        ..CalendarCache::default()
    }
}

fn cache_json(next_local_id: u64) -> String {
    CalendarStore::cache_file_json(&cache(next_local_id)).unwrap()
}

fn settings_json(marker: &str) -> String {
    serde_json::json!({
        "settingsVersion": 2,
        "notesFolder": marker,
        "calendarAccounts": [{
            "id": "local",
            "provider": "local",
            "name": "Local",
            "email": null,
            "color": "#8e8e93",
            "visible": true,
            "calendarVisibility": { "local": true },
            "calendarNames": { "local": "Local calendar" },
            "sourceRef": null
        }]
    })
    .to_string()
}

fn journal(
    stage: TransactionStage,
    cache_before: Option<&str>,
    cache_after: &str,
    settings_before: Option<&str>,
    settings_after: &str,
) -> CalendarTransaction {
    CalendarTransaction {
        version: 1,
        id: "test-journal".to_string(),
        stage,
        cache_before: cache_before.map(str::to_string),
        cache_after: cache_after.to_string(),
        settings_before: settings_before.map(str::to_string),
        settings_after: settings_after.to_string(),
    }
}

fn write_journal(dir: &TestDir, journal: &CalendarTransaction) {
    fs::write(
        dir.file(TRANSACTION_FILE),
        serde_json::to_vec(journal).unwrap(),
    )
    .unwrap();
}

fn read_journal(dir: &TestDir) -> CalendarTransaction {
    serde_json::from_slice(&fs::read(dir.file(TRANSACTION_FILE)).unwrap()).unwrap()
}

fn write_file(dir: &TestDir, name: &str, bytes: &str) {
    fs::write(dir.file(name), bytes).unwrap();
}

fn read_file(dir: &TestDir, name: &str) -> String {
    fs::read_to_string(dir.file(name)).unwrap()
}

fn real_writer() -> CalendarTransactionWriter {
    Arc::new(|path: &Path, bytes: Option<&[u8]>| match bytes {
        Some(bytes) => CalendarStore::write_bytes(path, bytes)
            .map_err(|_| "Calendar write failed.".to_string()),
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err("Calendar delete failed.".to_string()),
        },
    })
}

fn quarantine_files(dir: &TestDir) -> Vec<String> {
    let prefix = format!("{TRANSACTION_FILE}.corrupt-");
    fs::read_dir(dir.path())
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with(&prefix))
        .collect()
}

#[test]
fn recovery_before_cache_write_rolls_back() {
    let dir = TestDir::new("prepared");
    let cache_before = cache_json(1);
    let cache_after = cache_json(2);
    let settings_before = settings_json("before");
    let settings_after = settings_json("after");
    write_file(&dir, "cache.json", &cache_before);
    write_file(&dir, "settings.json", &settings_before);
    write_journal(
        &dir,
        &journal(
            TransactionStage::Prepared,
            Some(&cache_before),
            &cache_after,
            Some(&settings_before),
            &settings_after,
        ),
    );

    assert_eq!(recover(dir.path()), Ok(RecoveryOutcome::RolledBack));
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn recovery_after_cache_write_rolls_back() {
    let dir = TestDir::new("cache-written");
    let cache_before = cache_json(1);
    let cache_after = cache_json(2);
    let settings_before = settings_json("before");
    let settings_after = settings_json("after");
    write_file(&dir, "cache.json", &cache_after);
    write_file(&dir, "settings.json", &settings_before);
    write_journal(
        &dir,
        &journal(
            TransactionStage::CacheWritten,
            Some(&cache_before),
            &cache_after,
            Some(&settings_before),
            &settings_after,
        ),
    );

    assert_eq!(recover(dir.path()), Ok(RecoveryOutcome::RolledBack));
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn recovery_after_settings_write_attempt_rolls_back() {
    let dir = TestDir::new("settings-attempted");
    let cache_before = cache_json(1);
    let cache_after = cache_json(2);
    let settings_before = settings_json("before");
    let settings_after = settings_json("after");
    write_file(&dir, "cache.json", &cache_after);
    write_file(&dir, "settings.json", &settings_after);
    write_journal(
        &dir,
        &journal(
            TransactionStage::CacheWritten,
            Some(&cache_before),
            &cache_after,
            Some(&settings_before),
            &settings_after,
        ),
    );

    assert_eq!(recover(dir.path()), Ok(RecoveryOutcome::RolledBack));
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn recovery_after_committed_journal_rolls_forward() {
    let dir = TestDir::new("committed");
    let cache_before = cache_json(1);
    let cache_after = cache_json(2);
    let settings_before = settings_json("before");
    let settings_after = settings_json("after");
    write_file(&dir, "cache.json", &cache_after);
    write_file(&dir, "settings.json", &settings_after);
    write_journal(
        &dir,
        &journal(
            TransactionStage::Committed,
            Some(&cache_before),
            &cache_after,
            Some(&settings_before),
            &settings_after,
        ),
    );

    assert_eq!(recover(dir.path()), Ok(RecoveryOutcome::RolledForward));
    assert_eq!(read_file(&dir, "cache.json"), cache_after);
    assert_eq!(read_file(&dir, "settings.json"), settings_after);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn settings_before_none_rollback_deletes_settings_json() {
    let dir = TestDir::new("settings-none");
    let cache_before = cache_json(1);
    let cache_after = cache(2);
    let settings_after = settings_json("after");
    write_file(&dir, "cache.json", &cache_before);
    let settings_path = dir.file("settings.json");
    let write_dir = dir.path().to_path_buf();

    let result = commit(
        dir.path(),
        &cache_after,
        settings_after.as_bytes(),
        move |bytes| {
            fs::write(write_dir.join("settings.json"), bytes)
                .map_err(|_| "Settings write failed.".to_string())?;
            Err("Settings write failed.".to_string())
        },
    );

    assert_eq!(result, Err(TransactionError::Io));
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert!(!settings_path.exists());
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn recovery_with_settings_before_none_deletes_settings_json() {
    let dir = TestDir::new("recovery-settings-none");
    let cache_before = cache_json(1);
    let cache_after = cache_json(2);
    let settings_after = settings_json("after");
    write_file(&dir, "cache.json", &cache_before);
    write_file(&dir, "settings.json", &settings_after);
    write_journal(
        &dir,
        &journal(
            TransactionStage::CacheWritten,
            Some(&cache_before),
            &cache_after,
            None,
            &settings_after,
        ),
    );

    assert_eq!(recover(dir.path()), Ok(RecoveryOutcome::RolledBack));
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert!(!dir.file("settings.json").exists());
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn recovery_runs_during_state_startup() {
    let dir = TestDir::new("state-startup");
    let cache_before = cache_json(7);
    let cache_after = cache_json(9);
    let settings_before = settings_json("before-startup");
    let settings_after = settings_json("after-startup");
    write_file(&dir, "cache.json", &cache_after);
    write_file(&dir, "settings.json", &settings_after);
    write_journal(
        &dir,
        &journal(
            TransactionStage::CacheWritten,
            Some(&cache_before),
            &cache_after,
            Some(&settings_before),
            &settings_after,
        ),
    );

    let state = CalendarState::new(dir.path().to_path_buf()).unwrap();

    assert_eq!(state.cache.next_local_id, 7);
    assert_eq!(state.accounts[0].id, "local");
    assert!(state.snapshot().storage_errors.is_empty());
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn corrupt_journal_is_quarantined_without_changing_files() {
    let dir = TestDir::new("corrupt");
    let cache_before = cache_json(3);
    let settings_before = settings_json("corrupt");
    write_file(&dir, "cache.json", &cache_before);
    write_file(&dir, "settings.json", &settings_before);
    let invalid = b"{not valid json";
    fs::write(dir.file(TRANSACTION_FILE), invalid).unwrap();

    assert_eq!(recover(dir.path()), Err(TransactionError::CorruptJournal));
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
    let quarantined = quarantine_files(&dir);
    assert_eq!(quarantined.len(), 1);
    assert_eq!(fs::read(dir.file(&quarantined[0])).unwrap(), invalid);

    // Startup treats this as recoverable: it loads the untouched files and
    // exposes one generic storage error instead of blocking.
    fs::write(dir.file(TRANSACTION_FILE), invalid).unwrap();
    let state = CalendarState::new(dir.path().to_path_buf()).unwrap();
    let snapshot = state.snapshot();
    assert_eq!(state.cache.next_local_id, 3);
    assert_eq!(
        snapshot
            .storage_errors
            .iter()
            .filter(|error| error.code == "calendar_transaction_corrupt")
            .count(),
        1
    );
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
    assert_eq!(quarantine_files(&dir).len(), 2);
}

#[test]
fn journal_is_deleted_after_successful_commit() {
    let dir = TestDir::new("success");
    let cache_before = cache_json(1);
    let cache_after = cache(2);
    let cache_after_json = cache_json(2);
    let settings_before = settings_json("before-success");
    let settings_after = settings_json("after-success");
    write_file(&dir, "cache.json", &cache_before);
    write_file(&dir, "settings.json", &settings_before);
    let write_dir = dir.path().to_path_buf();

    let result = commit(
        dir.path(),
        &cache_after,
        settings_after.as_bytes(),
        move |bytes| {
            CalendarStore::write_bytes(&write_dir.join("settings.json"), bytes)
                .map_err(|_| "Settings write failed.".to_string())
        },
    );

    assert_eq!(result, Ok(()));
    assert_eq!(read_file(&dir, "cache.json"), cache_after_json);
    assert_eq!(read_file(&dir, "settings.json"), settings_after);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn commit_accepts_a_borrowing_settings_writer() {
    let dir = TestDir::new("borrowed-writer");
    let cache_before = cache_json(1);
    let cache_after_json = cache_json(2);
    let settings_before = settings_json("before-borrowed");
    let settings_after = settings_json("after-borrowed");
    write_file(&dir, "cache.json", &cache_before);
    write_file(&dir, "settings.json", &settings_before);

    // Deliberately borrow `dir` instead of moving it: `commit` must not require
    // a `'static` settings closure.
    let result = commit(dir.path(), &cache(2), settings_after.as_bytes(), |bytes| {
        fs::write(dir.file("settings.json"), bytes)
            .map_err(|_| "Settings write failed.".to_string())
    });

    assert_eq!(result, Ok(()));
    assert_eq!(read_file(&dir, "cache.json"), cache_after_json);
    assert_eq!(read_file(&dir, "settings.json"), settings_after);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn cache_write_failure_leaves_settings_unchanged_and_removes_journal() {
    let dir = TestDir::new("cache-write-fails");
    let cache_before = cache_json(1);
    let settings_before = settings_json("before-cache-failure");
    let settings_after = settings_json("after-cache-failure");
    write_file(&dir, "cache.json", &cache_before);
    write_file(&dir, "settings.json", &settings_before);

    let observed = Arc::new(Mutex::new(None));
    let journal_path = dir.file(TRANSACTION_FILE);
    let observed_writer = observed.clone();
    let write_cache: CalendarTransactionWriter = Arc::new(move |_path, _bytes| {
        let journal: CalendarTransaction =
            serde_json::from_slice(&fs::read(&journal_path).unwrap()).unwrap();
        *observed_writer.lock().unwrap() = Some(journal.stage);
        Err("Cache write failed.".to_string())
    });
    let writers = CalendarTransactionWriters {
        write_cache,
        write_settings: real_writer(),
    };

    let result = commit_with_writers(dir.path(), &cache(2), settings_after.as_bytes(), &writers);

    assert_eq!(result, Err(TransactionError::Io));
    assert_eq!(
        *observed.lock().unwrap(),
        Some(TransactionStage::Prepared),
        "the journal must reach Prepared before cache.json is touched"
    );
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn settings_write_failure_rolls_back_cache_and_removes_journal() {
    let dir = TestDir::new("settings-write-fails");
    let cache_before = cache_json(1);
    let settings_before = settings_json("before-settings-failure");
    let settings_after = settings_json("after-settings-failure");
    write_file(&dir, "cache.json", &cache_before);
    write_file(&dir, "settings.json", &settings_before);
    let write_settings: CalendarTransactionWriter =
        Arc::new(|_path, _bytes| Err("Settings write failed.".to_string()));
    let writers = CalendarTransactionWriters {
        write_cache: real_writer(),
        write_settings,
    };

    let result = commit_with_writers(dir.path(), &cache(2), settings_after.as_bytes(), &writers);

    assert_eq!(result, Err(TransactionError::Io));
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn cache_rollback_failure_retains_recoverable_journal() {
    let dir = TestDir::new("cache-rollback-fails");
    let cache_before = cache_json(1);
    let cache_after_json = cache_json(2);
    let settings_before = settings_json("before-cache-rollback");
    let settings_after = settings_json("after-cache-rollback");
    write_file(&dir, "cache.json", &cache_before);
    write_file(&dir, "settings.json", &settings_before);

    let after_cache = cache_after_json.clone();
    let write_cache: CalendarTransactionWriter = Arc::new(move |path, bytes| match bytes {
        Some(bytes) if bytes == after_cache.as_bytes() => CalendarStore::write_bytes(path, bytes)
            .map_err(|_| "Cache forward write failed.".to_string()),
        _ => Err("Cache rollback failed.".to_string()),
    });
    let write_settings: CalendarTransactionWriter =
        Arc::new(|_path, _bytes| Err("Settings write failed.".to_string()));
    let writers = CalendarTransactionWriters {
        write_cache,
        write_settings,
    };

    let result = commit_with_writers(dir.path(), &cache(2), settings_after.as_bytes(), &writers);

    assert_eq!(result, Err(TransactionError::RecoveryRequired));
    assert!(dir.file(TRANSACTION_FILE).exists());
    assert_eq!(read_journal(&dir).stage, TransactionStage::CacheWritten);

    assert_eq!(recover(dir.path()), Ok(RecoveryOutcome::RolledBack));
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn settings_rollback_failure_retains_recoverable_journal() {
    let dir = TestDir::new("settings-rollback-fails");
    let cache_before = cache_json(1);
    let settings_before = settings_json("before-settings-rollback");
    let settings_after = settings_json("after-settings-rollback");
    write_file(&dir, "cache.json", &cache_before);
    write_file(&dir, "settings.json", &settings_before);

    let after_settings = settings_after.clone();
    let write_settings: CalendarTransactionWriter = Arc::new(move |path, bytes| match bytes {
        Some(bytes) if bytes == after_settings.as_bytes() => {
            CalendarStore::write_bytes(path, bytes)
                .map_err(|_| "Settings forward write failed.".to_string())?;
            Err("Settings write failed.".to_string())
        }
        _ => Err("Settings rollback failed.".to_string()),
    });
    let writers = CalendarTransactionWriters {
        write_cache: real_writer(),
        write_settings,
    };

    let result = commit_with_writers(dir.path(), &cache(2), settings_after.as_bytes(), &writers);

    assert_eq!(result, Err(TransactionError::RecoveryRequired));
    assert!(dir.file(TRANSACTION_FILE).exists());
    assert_eq!(read_journal(&dir).stage, TransactionStage::CacheWritten);
    // Cache rollback succeeded; the settings rollback failed and left the new
    // settings in place. The journal must remain until recovery verifies both.
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_after);

    assert_eq!(recover(dir.path()), Ok(RecoveryOutcome::RolledBack));
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}

#[test]
fn repeated_recovery_is_idempotent() {
    let dir = TestDir::new("repeat");
    let cache_before = cache_json(1);
    let cache_after = cache_json(2);
    let settings_before = settings_json("before-repeat");
    let settings_after = settings_json("after-repeat");
    write_file(&dir, "cache.json", &cache_after);
    write_file(&dir, "settings.json", &settings_after);
    write_journal(
        &dir,
        &journal(
            TransactionStage::CacheWritten,
            Some(&cache_before),
            &cache_after,
            Some(&settings_before),
            &settings_after,
        ),
    );

    assert_eq!(recover(dir.path()), Ok(RecoveryOutcome::RolledBack));
    assert_eq!(recover(dir.path()), Ok(RecoveryOutcome::None));
    assert_eq!(read_file(&dir, "cache.json"), cache_before);
    assert_eq!(read_file(&dir, "settings.json"), settings_before);
    assert!(!dir.file(TRANSACTION_FILE).exists());
}
