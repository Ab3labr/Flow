use crate::calendar::adapters::local::{CalendarError, LocalAdapter, LocalEventDraft};
use crate::calendar::engine::CalendarEngine;
use crate::calendar::ics::{
    import_local_ics_file_at, read_bounded, remove_local_import, ImportError, MAX_ICS_BYTES,
};
use crate::calendar::model::{
    ensure_local_account, CalendarAccountMeta, CalendarRuntimeError, CalendarSnapshot,
    LOCAL_ACCOUNT_ID,
};
use crate::calendar::reminders::{ReminderCandidate, ReminderState};
use crate::calendar::store::{CalendarCache, CalendarStore};
use crate::calendar::transaction::{self, TransactionError, TRANSACTION_FILE};
use crate::settings::AppSettings;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri_plugin_dialog::{DialogExt, FilePath};

const TRANSACTION_CORRUPT_CODE: &str = "calendar_transaction_corrupt";
const TRANSACTION_CORRUPT_MESSAGE: &str =
    "Float preserved a damaged calendar change journal. Calendar changes were not applied.";
const PROVIDER_CACHE_CORRUPT_CODE: &str = "provider_cache_corrupt";

pub type CalendarEventEmitter = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;
pub type CalendarAccountsSaver =
    Arc<dyn Fn(&[CalendarAccountMeta]) -> Result<(), String> + Send + Sync>;
pub type CalendarSettingsBytesSaver =
    Arc<dyn Fn(&[u8]) -> Result<(), String> + Send + Sync>;

/// Result of the native picker. The path is used only for one bounded read and
/// is never persisted or logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IcsPick {
    Cancelled,
    File(PathBuf),
}

fn add_import_metadata(accounts: &mut Vec<CalendarAccountMeta>, calendar_id: &str, number: u64) {
    ensure_local_account(accounts);
    if let Some(local) = accounts.iter_mut().find(|account| account.id == LOCAL_ACCOUNT_ID) {
        local
            .calendar_names
            .insert(calendar_id.to_string(), format!("Imported calendar {number}"));
        local
            .calendar_visibility
            .insert(calendar_id.to_string(), true);
    }
}

fn remove_import_metadata(accounts: &mut [CalendarAccountMeta], calendar_id: &str) {
    for account in accounts.iter_mut() {
        if account.id == LOCAL_ACCOUNT_ID {
            account.calendar_names.remove(calendar_id);
            account.calendar_visibility.remove(calendar_id);
        }
    }
}

fn read_ics(path: &Path) -> Result<Vec<u8>, ImportError> {
    let metadata = fs::metadata(path).map_err(|_| ImportError::Read)?;
    if metadata.len() > MAX_ICS_BYTES {
        return Err(ImportError::TooLarge);
    }
    let file = fs::File::open(path).map_err(|_| ImportError::Read)?;
    read_bounded(file, metadata.len())
}

fn load_settings_for_update(config_dir: &Path) -> Result<AppSettings, String> {
    crate::settings::load_settings_at(config_dir)
        .map_err(|_| "Calendar settings could not be read.".to_string())
}

fn ensure_cache_writable(state: &CalendarState) -> Result<(), String> {
    if state
        .cache
        .storage_errors
        .iter()
        .any(|error| error.code == PROVIDER_CACHE_CORRUPT_CODE)
    {
        return Err(CalendarState::err_to_string(CalendarError::StorageUnavailable(
            "cache.json",
        )));
    }
    Ok(())
}

fn commit_config(
    config_dir: &Path,
    cache: &CalendarCache,
    settings_after: &[u8],
    saver: Option<&CalendarSettingsBytesSaver>,
) -> Result<(), String> {
    transaction::commit(config_dir, cache, settings_after, |bytes| match saver {
        Some(save) => save(bytes),
        None => crate::settings::write_bytes_at(config_dir, bytes),
    })
    .map_err(|error| error.to_string())
}

fn publish_state(
    state: &mut CalendarState,
    cache: CalendarCache,
    accounts: Vec<CalendarAccountMeta>,
    now_ms: i64,
) -> CalendarSnapshot {
    state.cache = cache;
    state.accounts = accounts;
    state.rebuild_engine();
    let snap = state.snapshot();
    state.record_changed(&snap);
    state.emit_changed(&snap);
    let candidates = state
        .reminder_state
        .evaluate(now_ms, &state.tz_id, &snap.events);
    state.emit_reminder(candidates.into_iter().next());
    snap
}

pub struct CalendarState {
    pub config_dir: PathBuf,
    pub tz_id: String,
    pub cache: CalendarCache,
    pub accounts: Vec<CalendarAccountMeta>,
    pub engine: CalendarEngine,
    pub reminder_state: ReminderState,
    pub last_changed_ids: Vec<String>,
    event_emitter: Option<CalendarEventEmitter>,
    accounts_saver: Option<CalendarAccountsSaver>,
    settings_bytes_saver: Option<CalendarSettingsBytesSaver>,
}


impl CalendarState {
    pub fn new(config_dir: PathBuf) -> Result<Self, String> {
        // Finish a crashed cache/settings transaction before either file is
        // read. A corrupt journal was quarantined and both data files were left
        // untouched, so state can continue with one visible storage error.
        let corrupt_journal = match transaction::recover(&config_dir) {
            Ok(_) => None,
            Err(TransactionError::CorruptJournal) => {
                Some(latest_transaction_quarantine(&config_dir))
            }
            Err(error) => return Err(error.to_string()),
        };
        let mut cache = CalendarStore::load(&config_dir).map_err(|e| format!("{:?}", e))?;
        if corrupt_journal.is_some() {
            cache.storage_errors.push(CalendarRuntimeError {
                code: TRANSACTION_CORRUPT_CODE.to_string(),
                message: TRANSACTION_CORRUPT_MESSAGE.to_string(),
                file_name: TRANSACTION_FILE.to_string(),
                quarantine_file_name: corrupt_journal.flatten(),
            });
        }
        let mut accounts = load_accounts(&config_dir);
        // Fresh installs and pre-seed settings get the built-in local account.
        if ensure_local_account(&mut accounts) {
            save_accounts(&config_dir, &accounts, None)?;
        }
        let mut state = Self {
            config_dir,
            tz_id: "UTC".to_string(),
            cache: cache.clone(),
            accounts: accounts.clone(),
            engine: CalendarEngine::new(cache, accounts, "UTC"),
            reminder_state: ReminderState::new(),
            last_changed_ids: Vec::new(),
            event_emitter: None,
            accounts_saver: None,
            settings_bytes_saver: None,
        };
        state.rebuild_engine();
        Ok(state)
    }

    pub fn snapshot(&self) -> CalendarSnapshot {
        let now_ms = current_time_ms();
        let mut snap = self.engine.snapshot(now_ms);
        if snap.storage_errors.is_empty() {
            snap.storage_errors = self.cache.storage_errors.clone();
        }
        snap
    }

    pub fn rebuild_engine(&mut self) {
        self.engine = CalendarEngine::new(self.cache.clone(), self.accounts.clone(), &self.tz_id);
    }

    pub fn set_event_emitter(&mut self, emitter: CalendarEventEmitter) {
        self.event_emitter = Some(emitter);
    }

    pub fn set_accounts_saver(&mut self, saver: CalendarAccountsSaver) {
        self.accounts_saver = Some(saver);
    }

    pub fn set_settings_bytes_saver(&mut self, saver: CalendarSettingsBytesSaver) {
        self.settings_bytes_saver = Some(saver);
    }

    pub fn settings_bytes_saver(&self) -> Option<&CalendarSettingsBytesSaver> {
        self.settings_bytes_saver.as_ref()
    }

    pub fn set_timezone(&mut self, tz_id: String) {
        if tz_id.trim().is_empty() {
            self.tz_id = "UTC".to_string();
        } else {
            self.tz_id = tz_id;
        }
    }

    fn err_to_string(error: CalendarError) -> String {
        match error {
            CalendarError::NotFound(message) => format!("Not found: {message}"),
            CalendarError::Invalid(message) => message,
            CalendarError::StorageUnavailable(file) => format!("Storage unavailable: {file}"),
            CalendarError::Io(message) => message,
        }
    }

    pub fn mutate_local<F>(&mut self, f: F) -> Result<CalendarSnapshot, String>
    where
        F: FnOnce(&mut LocalAdapter, &mut CalendarCache) -> Result<(), CalendarError>,
    {
        let mut working_cache = self.cache.clone();
        let mut adapter = LocalAdapter::new(self.config_dir.clone(), working_cache.clone());
        f(&mut adapter, &mut working_cache).map_err(Self::err_to_string)?;
        let new_cache = adapter.into_cache();
        self.cache = new_cache;
        self.rebuild_engine();
        let snap = self.snapshot();
        self.record_changed(&snap);
        self.emit_changed(&snap);
        let now_ms = current_time_ms();
        let tz = self.tz_id.clone();
        let candidates = self.reminder_state.evaluate(now_ms, &tz, &snap.events);
        self.emit_reminder(candidates.into_iter().next());
        Ok(snap)
    }

    pub fn set_account_visible(&mut self, id: &str, visible: bool) -> Result<CalendarSnapshot, String> {
        for account in &mut self.accounts {
            if account.id == id {
                account.visible = visible;
            }
        }
        save_accounts(&self.config_dir, &self.accounts, self.accounts_saver.as_ref())?;
        self.rebuild_engine();
        let snap = self.snapshot();
        self.record_changed(&snap);
        self.emit_changed(&snap);
        let now_ms = current_time_ms();
        let tz = self.tz_id.clone();
        let candidates = self.reminder_state.evaluate(now_ms, &tz, &snap.events);
        self.emit_reminder(candidates.into_iter().next());
        Ok(snap)
    }

    pub fn set_calendar_visible(
        &mut self,
        account_id: &str,
        calendar_id: &str,
        visible: bool,
    ) -> Result<CalendarSnapshot, String> {
        for account in &mut self.accounts {
            if account.id == account_id {
                account.calendar_visibility.insert(calendar_id.to_string(), visible);
            }
        }
        save_accounts(&self.config_dir, &self.accounts, self.accounts_saver.as_ref())?;
        self.rebuild_engine();
        let snap = self.snapshot();
        self.record_changed(&snap);
        self.emit_changed(&snap);
        let now_ms = current_time_ms();
        let tz = self.tz_id.clone();
        let candidates = self.reminder_state.evaluate(now_ms, &tz, &snap.events);
        self.emit_reminder(candidates.into_iter().next());
        Ok(snap)
    }

    pub fn open_url(url: &str) -> Result<(), String> {
        if !url.starts_with("https://") {
            return Err("Only https:// URLs are allowed".to_string());
        }
        #[cfg(windows)]
        {
            std::process::Command::new("explorer.exe")
                .arg(url)
                .spawn()
                .map_err(|error| error.to_string())?;
            Ok(())
        }
        #[cfg(not(windows))]
        {
            Err("Unsupported on this platform".to_string())
        }
    }

    pub fn record_changed(&mut self, snap: &CalendarSnapshot) {
        self.last_changed_ids = snap.events.iter().map(|event| event.id.clone()).collect();
    }

    pub fn emit_changed(&self, snap: &CalendarSnapshot) {
        if let Some(emit) = &self.event_emitter {
            if let Ok(payload) = serde_json::to_value(snap) {
                emit("calendar-changed", payload);
            }
        }
    }

    pub fn emit_reminder(&self, candidate: Option<ReminderCandidate>) {
        if let Some(emit) = &self.event_emitter {
            if let Ok(payload) = serde_json::to_value(candidate) {
                emit("calendar-reminder", payload);
            }
        }
    }

    /// One reminder-thread evaluation. Uses the injected emitter so the
    /// periodic path shares the same sink as command mutations.
    pub fn tick_reminders(&mut self, now_ms: i64) {
        self.rebuild_engine();
        let snap = self.engine.snapshot(now_ms);
        let tz = self.tz_id.clone();
        let candidates = self.reminder_state.evaluate(now_ms, &tz, &snap.events);
        self.emit_reminder(candidates.into_iter().next());
    }
}

/// Imports a user-picked `.ics` file. The settings save lock is held from the
/// settings read through the verified transaction commit, so a frontend save
/// cannot interleave and a stale `Committed` journal is finished first.
pub fn apply_local_ics_pick(
    state: &mut CalendarState,
    pick: IcsPick,
) -> Result<CalendarSnapshot, String> {
    apply_local_ics_pick_at(state, pick, current_time_ms())
}

/// Deterministic-time variant used by tests.
pub fn apply_local_ics_pick_at(
    state: &mut CalendarState,
    pick: IcsPick,
    now_ms: i64,
) -> Result<CalendarSnapshot, String> {
    let path = match pick {
        IcsPick::Cancelled => return Ok(state.snapshot()),
        IcsPick::File(path) => path,
    };

    let _guard = crate::settings::lock_settings();
    crate::settings::recover_for_write(&state.config_dir)?;
    ensure_cache_writable(state)?;

    let bytes = read_ics(&path).map_err(|error| error.to_string())?;
    let new_cache = import_local_ics_file_at(&path, &bytes, &state.cache, now_ms)
        .map_err(|error| error.to_string())?;

    let number = state.cache.next_local_id;
    let calendar_id = format!("ics-import-{number}");
    let mut accounts = state.accounts.clone();
    add_import_metadata(&mut accounts, &calendar_id, number);

    let mut settings = load_settings_for_update(&state.config_dir)?;
    settings.calendar_accounts = accounts.clone();
    let settings_after = crate::settings::serialize_settings(&settings)
        .map_err(|_| "Calendar settings could not be saved.".to_string())?;

    let saver = state.settings_bytes_saver.clone();
    commit_config(&state.config_dir, &new_cache, &settings_after, saver.as_ref())?;

    Ok(publish_state(state, new_cache, accounts, now_ms))
}

/// Removes one imported calendar. The built-in `local` calendar is rejected.
pub fn remove_local_ics_calendar(
    state: &mut CalendarState,
    calendar_id: &str,
) -> Result<CalendarSnapshot, String> {
    let _guard = crate::settings::lock_settings();
    crate::settings::recover_for_write(&state.config_dir)?;
    ensure_cache_writable(state)?;

    let new_cache =
        remove_local_import(&state.cache, calendar_id).map_err(|error| error.to_string())?;
    let mut accounts = state.accounts.clone();
    remove_import_metadata(&mut accounts, calendar_id);

    let mut settings = load_settings_for_update(&state.config_dir)?;
    settings.calendar_accounts = accounts.clone();
    let settings_after = crate::settings::serialize_settings(&settings)
        .map_err(|_| "Calendar settings could not be saved.".to_string())?;

    let saver = state.settings_bytes_saver.clone();
    commit_config(&state.config_dir, &new_cache, &settings_after, saver.as_ref())?;

    Ok(publish_state(state, new_cache, accounts, current_time_ms()))
}

/// Maps a native picker result without touching the filesystem. Only a real
/// local path is accepted; a URI result is rejected before any read.
fn map_picked_ics(picked: Option<FilePath>) -> Result<IcsPick, String> {
    match picked {
        None => Ok(IcsPick::Cancelled),
        Some(FilePath::Path(path)) => Ok(IcsPick::File(path)),
        Some(FilePath::Url(_)) => Err("Only local .ics files can be imported.".to_string()),
    }
}

/// Opens the native picker off the main thread, then runs the existing import
/// path. Cancellation returns the unchanged snapshot without writing.
#[tauri::command]
pub async fn calendar_import_local_ics(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<Mutex<CalendarState>>>,
) -> Result<CalendarSnapshot, String> {
    let _picker_guard = crate::window_mode::PickerActiveGuard::new();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("iCalendar", &["ics"])
            .blocking_pick_file()
    })
    .await;
    let picked = picked.map_err(|_| "The file picker could not be opened.".to_string())?;

    let pick = map_picked_ics(picked)?;
    let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    apply_local_ics_pick(&mut guard, pick)
}

#[tauri::command]
pub fn calendar_remove_local_import(
    state: tauri::State<'_, Arc<Mutex<CalendarState>>>,
    calendar_id: String,
) -> Result<CalendarSnapshot, String> {
    let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    remove_local_ics_calendar(&mut guard, &calendar_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_uri_result_is_rejected() {
        let uri = FilePath::Url("file:///C:/Users/test/private.ics".parse().unwrap());
        assert_eq!(
            map_picked_ics(Some(uri)),
            Err("Only local .ics files can be imported.".to_string())
        );
        assert_eq!(map_picked_ics(None), Ok(IcsPick::Cancelled));
        let path = PathBuf::from(r"C:\Users\test\calendar.ics");
        assert_eq!(
            map_picked_ics(Some(FilePath::Path(path.clone()))),
            Ok(IcsPick::File(path))
        );
    }
}

#[tauri::command]
pub fn calendar_get_state(
    state: tauri::State<'_, Arc<Mutex<CalendarState>>>,
    tz_id: String,
) -> Result<CalendarSnapshot, String> {
    let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.set_timezone(tz_id);
    guard.rebuild_engine();
    let snap = guard.snapshot();
    guard.record_changed(&snap);
    guard.emit_changed(&snap);
    Ok(snap)
}

#[tauri::command]
pub fn calendar_add_event(
    state: tauri::State<'_, Arc<Mutex<CalendarState>>>,
    input: LocalEventDraft,
) -> Result<CalendarSnapshot, String> {
    let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.mutate_local(|adapter, _cache| {
        adapter.create(input).map(|_| ())
    })
}

#[tauri::command]
pub fn calendar_update_event(
    state: tauri::State<'_, Arc<Mutex<CalendarState>>>,
    id: String,
    input: LocalEventDraft,
) -> Result<CalendarSnapshot, String> {
    let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.mutate_local(|adapter, _cache| {
        adapter.update(&id, input).map(|_| ())
    })
}

#[tauri::command]
pub fn calendar_delete_event(
    state: tauri::State<'_, Arc<Mutex<CalendarState>>>,
    id: String,
) -> Result<CalendarSnapshot, String> {
    let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.mutate_local(|adapter, _cache| {
        adapter.delete(&id).map(|_| ())
    })
}

#[tauri::command]
pub fn calendar_set_account_visible(
    state: tauri::State<'_, Arc<Mutex<CalendarState>>>,
    id: String,
    visible: bool,
) -> Result<CalendarSnapshot, String> {
    let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.set_account_visible(&id, visible)
}

#[tauri::command]
pub fn calendar_set_calendar_visible(
    state: tauri::State<'_, Arc<Mutex<CalendarState>>>,
    account_id: String,
    calendar_id: String,
    visible: bool,
) -> Result<CalendarSnapshot, String> {
    let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.set_calendar_visible(&account_id, &calendar_id, visible)
}

#[tauri::command]
pub fn calendar_refresh(
    state: tauri::State<'_, Arc<Mutex<CalendarState>>>,
) -> Result<CalendarSnapshot, String> {
    let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.rebuild_engine();
    let snap = guard.snapshot();
    guard.record_changed(&snap);
    guard.emit_changed(&snap);
    Ok(snap)
}

#[tauri::command]
pub fn calendar_open_url(url: String) -> Result<(), String> {
    CalendarState::open_url(&url)
}

#[tauri::command]
pub fn calendar_changes(
    state: tauri::State<'_, Arc<Mutex<CalendarState>>>,
) -> Result<Vec<String>, String> {
    let guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    Ok(guard.last_changed_ids.clone())
}

pub fn start_reminder_thread(state: Arc<Mutex<CalendarState>>) {
    let _ = std::thread::Builder::new()
        .name("float-calendar-reminders".to_string())
        .spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(30));
            let now_ms = current_time_ms();
            let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.tick_reminders(now_ms);
        });
}

fn current_time_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn load_accounts(config_dir: &Path) -> Vec<CalendarAccountMeta> {
    let path = config_dir.join("settings.json");
    let content = match fs::read_to_string(&path) {
        Ok(content) => content,
        Err(_) => return Vec::new(),
    };
    let settings: AppSettings = match serde_json::from_str(&content) {
        Ok(settings) => settings,
        Err(_) => return Vec::new(),
    };
    settings.calendar_accounts
}

fn save_accounts(
    config_dir: &Path,
    accounts: &[CalendarAccountMeta],
    accounts_saver: Option<&CalendarAccountsSaver>,
) -> Result<(), String> {
    if let Some(save) = accounts_saver {
        return save(accounts);
    }
    crate::settings::set_calendar_accounts_at(config_dir, accounts)
}

fn latest_transaction_quarantine(config_dir: &Path) -> Option<String> {
    let prefix = format!("{TRANSACTION_FILE}.corrupt-");
    fs::read_dir(config_dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with(&prefix))
        .max()
}
