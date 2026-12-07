use crate::calendar::store::{CalendarCache, CalendarStore};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const TRANSACTION_FILE: &str = ".calendar-txn.json";

const JOURNAL_VERSION: u32 = 1;
const CACHE_FILE: &str = "cache.json";
const SETTINGS_FILE: &str = "settings.json";

/// `Prepared` means no data file is trusted to be new. `CacheWritten` is the
/// pre-commit stage in which `cache.json` may be new and the settings write may
/// have been attempted; recovery always rolls it back. `Committed` is the only
/// roll-forward stage and is written only after the settings write succeeds.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum TransactionStage {
    Prepared,
    CacheWritten,
    Committed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CalendarTransaction {
    pub version: u32,
    pub id: String,
    pub stage: TransactionStage,
    pub cache_before: Option<String>,
    pub cache_after: String,
    pub settings_before: Option<String>,
    pub settings_after: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransactionError {
    Io,
    CorruptJournal,
    RecoveryRequired,
}

impl std::fmt::Display for TransactionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io => write!(f, "Calendar storage could not complete the change."),
            Self::CorruptJournal => {
                write!(f, "Float preserved a damaged calendar change journal.")
            }
            Self::RecoveryRequired => {
                write!(
                    f,
                    "Calendar changes need recovery. Restart Float to finish."
                )
            }
        }
    }
}

impl std::error::Error for TransactionError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryOutcome {
    None,
    RolledBack,
    RolledForward,
    Quarantined,
}

pub type CalendarTransactionWriter =
    Arc<dyn Fn(&Path, Option<&[u8]>) -> Result<(), String> + Send + Sync>;

/// Injected writer pair. `None` bytes mean delete the target file.
pub struct CalendarTransactionWriters {
    pub write_cache: CalendarTransactionWriter,
    pub write_settings: CalendarTransactionWriter,
}

fn journal_path(config_dir: &Path) -> PathBuf {
    config_dir.join(TRANSACTION_FILE)
}

fn cache_path(config_dir: &Path) -> PathBuf {
    config_dir.join(CACHE_FILE)
}

fn settings_path(config_dir: &Path) -> PathBuf {
    config_dir.join(SETTINGS_FILE)
}

fn remove_file_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Calendar delete failed.".to_string()),
    }
}

fn write_bytes_or_delete(path: &Path, bytes: Option<&[u8]>) -> Result<(), String> {
    match bytes {
        Some(bytes) => CalendarStore::write_bytes(path, bytes)
            .map_err(|_| "Calendar write failed.".to_string()),
        None => remove_file_if_exists(path),
    }
}

/// Borrowed writer pair used internally so `commit` can accept a closure that
/// borrows caller state without requiring it to be `'static`.
#[derive(Clone, Copy)]
struct WriterSet<'a> {
    cache: &'a dyn Fn(&Path, Option<&[u8]>) -> Result<(), String>,
    settings: &'a dyn Fn(&Path, Option<&[u8]>) -> Result<(), String>,
}

impl CalendarTransactionWriters {
    fn as_writer_set(&self) -> WriterSet<'_> {
        WriterSet {
            cache: self.write_cache.as_ref(),
            settings: self.write_settings.as_ref(),
        }
    }
}

type JournalWriter =
    Arc<dyn Fn(&Path, &CalendarTransaction) -> Result<(), TransactionError> + Send + Sync>;
type JournalRemover = Arc<dyn Fn(&Path) -> Result<(), TransactionError> + Send + Sync>;

/// Indirection over the journal's own persistence so tests can fail a specific
/// stage write or the final deletion without relying on real filesystem faults.
#[derive(Clone)]
struct JournalOps {
    write: JournalWriter,
    remove: JournalRemover,
}

impl JournalOps {
    fn real() -> Self {
        Self {
            write: Arc::new(|dir, journal| write_journal(dir, journal)),
            remove: Arc::new(|dir| remove_journal(dir)),
        }
    }
}

fn generate_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let sequence = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos}-{sequence}")
}

fn read_optional_string(path: &Path) -> Result<Option<String>, TransactionError> {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map(Some)
            .map_err(|_| TransactionError::Io),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(TransactionError::Io),
    }
}

fn write_journal(config_dir: &Path, journal: &CalendarTransaction) -> Result<(), TransactionError> {
    let bytes = serde_json::to_vec(journal).map_err(|_| TransactionError::Io)?;
    CalendarStore::write_bytes(&journal_path(config_dir), &bytes).map_err(|_| TransactionError::Io)
}

fn remove_journal(config_dir: &Path) -> Result<(), TransactionError> {
    match fs::remove_file(journal_path(config_dir)) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(TransactionError::Io),
    }
}

fn quarantine_journal(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    let quarantine_name = format!("{name}.corrupt-{nanos}");
    fs::rename(path, path.with_file_name(&quarantine_name)).ok()?;
    Some(quarantine_name)
}

fn verify(path: &Path, expected: Option<&str>) -> bool {
    match expected {
        None => match fs::metadata(path) {
            Ok(_) => false,
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        },
        Some(expected) => fs::read(path)
            .map(|bytes| bytes == expected.as_bytes())
            .unwrap_or(false),
    }
}

/// Restores both before-images, attempts both even when one fails, and never
/// deletes the journal. Success requires exact read-back verification.
fn rollback_to_before(
    config_dir: &Path,
    journal: &CalendarTransaction,
    writers: WriterSet<'_>,
) -> Result<(), TransactionError> {
    let cache_path = cache_path(config_dir);
    let settings_path = settings_path(config_dir);
    let write_cache = writers.cache;
    let write_settings = writers.settings;

    let _ = write_cache(
        &cache_path,
        journal.cache_before.as_deref().map(str::as_bytes),
    );
    let _ = write_settings(
        &settings_path,
        journal.settings_before.as_deref().map(str::as_bytes),
    );

    if verify(&cache_path, journal.cache_before.as_deref())
        && verify(&settings_path, journal.settings_before.as_deref())
    {
        Ok(())
    } else {
        Err(TransactionError::RecoveryRequired)
    }
}

/// Writes both after-images and verifies them by read-back. The journal is
/// retained by the caller until this succeeds.
fn roll_forward(
    config_dir: &Path,
    journal: &CalendarTransaction,
    writers: WriterSet<'_>,
) -> Result<(), TransactionError> {
    let cache_path = cache_path(config_dir);
    let settings_path = settings_path(config_dir);
    let write_cache = writers.cache;
    let write_settings = writers.settings;

    let _ = write_cache(&cache_path, Some(journal.cache_after.as_bytes()));
    let _ = write_settings(&settings_path, Some(journal.settings_after.as_bytes()));

    if verify(&cache_path, Some(&journal.cache_after))
        && verify(&settings_path, Some(&journal.settings_after))
    {
        Ok(())
    } else {
        Err(TransactionError::RecoveryRequired)
    }
}

fn fail_commit(
    config_dir: &Path,
    journal: &CalendarTransaction,
    writers: WriterSet<'_>,
    journals: &JournalOps,
) -> Result<(), TransactionError> {
    rollback_to_before(config_dir, journal, writers)?;
    // The journal is deleted only after both files verify as their before-image.
    (journals.remove)(config_dir).map_err(|_| TransactionError::RecoveryRequired)?;
    Err(TransactionError::Io)
}

/// Commits a `cache.json` + `settings.json` pair through an atomic journal.
///
/// `write_settings` receives the exact bytes and must replace the settings file
/// atomically. `None` before-images mean the file did not exist and must be
/// deleted during rollback.
pub fn commit<W>(
    config_dir: &Path,
    cache_after: &CalendarCache,
    settings_after: &[u8],
    write_settings: W,
) -> Result<(), TransactionError>
where
    W: Fn(&[u8]) -> Result<(), String>,
{
    let cache_writer = |path: &Path, bytes: Option<&[u8]>| write_bytes_or_delete(path, bytes);
    let settings_writer = |path: &Path, bytes: Option<&[u8]>| match bytes {
        Some(bytes) => write_settings(bytes),
        None => remove_file_if_exists(path),
    };
    commit_inner(
        config_dir,
        cache_after,
        settings_after,
        WriterSet {
            cache: &cache_writer,
            settings: &settings_writer,
        },
        &JournalOps::real(),
    )
}

/// Same protocol as [`commit`] with injectable cache/settings writers for
/// deterministic write and rollback failure tests.
pub fn commit_with_writers(
    config_dir: &Path,
    cache_after: &CalendarCache,
    settings_after: &[u8],
    writers: &CalendarTransactionWriters,
) -> Result<(), TransactionError> {
    commit_inner(
        config_dir,
        cache_after,
        settings_after,
        writers.as_writer_set(),
        &JournalOps::real(),
    )
}

fn commit_inner(
    config_dir: &Path,
    cache_after: &CalendarCache,
    settings_after: &[u8],
    writers: WriterSet<'_>,
    journals: &JournalOps,
) -> Result<(), TransactionError> {
    // Never start a new transaction on top of an unfinished one.
    recover(config_dir)?;

    let cache_path = cache_path(config_dir);
    let settings_path = settings_path(config_dir);
    let cache_before = read_optional_string(&cache_path)?;
    let settings_before = read_optional_string(&settings_path)?;
    let cache_after_json =
        CalendarStore::cache_file_json(cache_after).map_err(|_| TransactionError::Io)?;
    let settings_after_json = std::str::from_utf8(settings_after)
        .map_err(|_| TransactionError::Io)?
        .to_string();

    let journal = CalendarTransaction {
        version: JOURNAL_VERSION,
        id: generate_id(),
        stage: TransactionStage::Prepared,
        cache_before,
        cache_after: cache_after_json.clone(),
        settings_before,
        settings_after: settings_after_json,
    };
    write_journal(config_dir, &journal)?;

    let write_cache = writers.cache;
    if write_cache(&cache_path, Some(cache_after_json.as_bytes())).is_err() {
        return fail_commit(config_dir, &journal, writers, journals);
    }

    let mut cache_written = journal.clone();
    cache_written.stage = TransactionStage::CacheWritten;
    if (journals.write)(config_dir, &cache_written).is_err() {
        // The previous Prepared journal is still the valid on-disk stage.
        return fail_commit(config_dir, &journal, writers, journals);
    }

    let write_settings = writers.settings;
    if write_settings(
        &settings_path,
        Some(cache_written.settings_after.as_bytes()),
    )
    .is_err()
    {
        return fail_commit(config_dir, &cache_written, writers, journals);
    }

    // A writer may report success without producing the expected bytes. Do not
    // mark the journal Committed until both files verify exactly.
    if !verify(&cache_path, Some(&cache_after_json))
        || !verify(&settings_path, Some(&cache_written.settings_after))
    {
        return fail_commit(config_dir, &cache_written, writers, journals);
    }

    let committed = CalendarTransaction {
        stage: TransactionStage::Committed,
        ..cache_written.clone()
    };
    if (journals.write)(config_dir, &committed).is_err() {
        // Settings may be new, but the on-disk journal still says CacheWritten,
        // so recovery would roll back. Roll back now as well.
        return fail_commit(config_dir, &cache_written, writers, journals);
    }

    // Once the Committed journal exists the change is final. A failed deletion
    // is safe: startup recovery will roll forward and remove the journal.
    let _ = (journals.remove)(config_dir);
    Ok(())
}

/// Finishes or rolls back an interrupted transaction before state load.
///
/// `CorruptJournal` means the journal was quarantined and both data files were
/// left untouched, so callers may continue with the untouched state.
pub fn recover(config_dir: &Path) -> Result<RecoveryOutcome, TransactionError> {
    let path = journal_path(config_dir);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(RecoveryOutcome::None);
        }
        Err(_) => return Err(TransactionError::Io),
    };

    let journal = match serde_json::from_slice::<CalendarTransaction>(&bytes) {
        Ok(journal) if journal.version == JOURNAL_VERSION => journal,
        _ => {
            let _ = quarantine_journal(&path);
            return Err(TransactionError::CorruptJournal);
        }
    };

    let cache_writer = write_bytes_or_delete;
    let settings_writer = write_bytes_or_delete;
    let writers = WriterSet {
        cache: &cache_writer,
        settings: &settings_writer,
    };

    match journal.stage {
        TransactionStage::Prepared | TransactionStage::CacheWritten => {
            rollback_to_before(config_dir, &journal, writers)?;
            remove_journal(config_dir).map_err(|_| TransactionError::RecoveryRequired)?;
            Ok(RecoveryOutcome::RolledBack)
        }
        TransactionStage::Committed => {
            roll_forward(config_dir, &journal, writers)?;
            remove_journal(config_dir).map_err(|_| TransactionError::RecoveryRequired)?;
            Ok(RecoveryOutcome::RolledForward)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(tag: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "float-txn-unit-{tag}-{}-{nanos}",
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

    /// A failed `Prepared` -> `CacheWritten` or `CacheWritten` -> `Committed`
    /// journal write must roll both data files back and leave no journal.
    #[test]
    fn stage_advance_write_failure_rolls_back_and_removes_journal() {
        for failing_stage in [TransactionStage::CacheWritten, TransactionStage::Committed] {
            let dir = TestDir::new(&format!("stage-{failing_stage:?}"));
            let before_cache = cache(1);
            let before_cache_json = CalendarStore::cache_file_json(&before_cache).unwrap();
            let before_settings = b"{\"settingsVersion\":2,\"notesFolder\":\"before\"}";
            fs::write(dir.file(CACHE_FILE), &before_cache_json).unwrap();
            fs::write(dir.file(SETTINGS_FILE), before_settings).unwrap();

            let after_cache = cache(9);
            let after_settings = br#"{"settingsVersion":2,"notesFolder":"after"}"#;
            let writer = |path: &Path, bytes: Option<&[u8]>| write_bytes_or_delete(path, bytes);
            let writers = WriterSet {
                cache: &writer,
                settings: &writer,
            };
            let journals = JournalOps {
                write: Arc::new(move |dir: &Path, journal: &CalendarTransaction| {
                    if journal.stage == failing_stage {
                        Err(TransactionError::Io)
                    } else {
                        write_journal(dir, journal)
                    }
                }),
                remove: Arc::new(remove_journal),
            };

            let result = commit_inner(
                dir.path(),
                &after_cache,
                after_settings,
                writers,
                &journals,
            );
            assert_eq!(result, Err(TransactionError::Io));
            assert_eq!(
                fs::read(dir.file(CACHE_FILE)).unwrap(),
                before_cache_json.as_bytes()
            );
            assert_eq!(fs::read(dir.file(SETTINGS_FILE)).unwrap(), before_settings);
            assert!(!dir.file(TRANSACTION_FILE).exists());
            assert_eq!(recover(dir.path()), Ok(RecoveryOutcome::None));
        }
    }

    /// A durable `Committed` journal whose deletion fails is still a success;
    /// startup recovery rolls it forward and removes it.
    #[test]
    fn committed_journal_deletion_failure_recovers_later() {
        let dir = TestDir::new("delete-fail");
        let before_cache_json = CalendarStore::cache_file_json(&cache(1)).unwrap();
        fs::write(dir.file(CACHE_FILE), &before_cache_json).unwrap();
        let after_cache = cache(7);
        let after_cache_json = CalendarStore::cache_file_json(&after_cache).unwrap();
        let after_settings = br#"{"settingsVersion":2,"notesFolder":"after"}"#;

        let writer = |path: &Path, bytes: Option<&[u8]>| write_bytes_or_delete(path, bytes);
        let writers = WriterSet {
            cache: &writer,
            settings: &writer,
        };
        let journals = JournalOps {
            write: Arc::new(|dir: &Path, journal: &CalendarTransaction| {
                write_journal(dir, journal)
            }),
            remove: Arc::new(|_dir: &Path| Err(TransactionError::Io)),
        };

        let result = commit_inner(dir.path(), &after_cache, after_settings, writers, &journals);
        assert_eq!(result, Ok(()));
        assert_eq!(
            fs::read(dir.file(CACHE_FILE)).unwrap(),
            after_cache_json.as_bytes()
        );
        assert_eq!(fs::read(dir.file(SETTINGS_FILE)).unwrap(), after_settings);

        let journal: CalendarTransaction =
            serde_json::from_slice(&fs::read(dir.file(TRANSACTION_FILE)).unwrap()).unwrap();
        assert_eq!(journal.stage, TransactionStage::Committed);

        assert_eq!(
            recover(dir.path()),
            Ok(RecoveryOutcome::RolledForward)
        );
        assert!(!dir.file(TRANSACTION_FILE).exists());
        assert_eq!(
            fs::read(dir.file(CACHE_FILE)).unwrap(),
            after_cache_json.as_bytes()
        );
        assert_eq!(fs::read(dir.file(SETTINGS_FILE)).unwrap(), after_settings);
    }
}
