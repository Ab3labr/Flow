use crate::calendar::adapters::local::{CalendarError, LocalAdapter, LocalEventDraft};
use crate::calendar::engine::CalendarEngine;
use crate::calendar::model::{CalendarAccountMeta, CalendarSnapshot};
use crate::calendar::reminders::{ReminderCandidate, ReminderState};
use crate::calendar::store::{CalendarCache, CalendarStore};
use crate::settings::AppSettings;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

pub type CalendarEventEmitter = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;
pub type CalendarAccountsSaver =
    Arc<dyn Fn(&[CalendarAccountMeta]) -> Result<(), String> + Send + Sync>;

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
}


impl CalendarState {
    pub fn new(config_dir: PathBuf) -> Result<Self, String> {
        let cache = CalendarStore::load(&config_dir).map_err(|e| format!("{:?}", e))?;
        let accounts = load_accounts(&config_dir);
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

pub fn start_reminder_thread(handle: AppHandle, state: Arc<Mutex<CalendarState>>) {
    let _ = std::thread::Builder::new()
        .name("float-calendar-reminders".to_string())
        .spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(30));
            let now_ms = current_time_ms();
            let mut guard = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.rebuild_engine();
            let snap = guard.engine.snapshot(now_ms);
            let tz = guard.tz_id.clone();
            let candidates = guard.reminder_state.evaluate(now_ms, &tz, &snap.events);
            let first = candidates.into_iter().next();
            drop(guard);
            let _ = handle.emit("calendar-reminder", first);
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
    let path = config_dir.join("settings.json");
    let mut settings: AppSettings = fs::read_to_string(&path)
        .ok()
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default();
    settings.calendar_accounts = accounts.to_vec();
    let content = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    atomic_write(&path, &content)
}

fn atomic_write(path: &Path, content: &str) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| "Missing directory".to_string())?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("settings.json");
    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    let sequence = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), sequence));
    if let Err(error) = fs::write(&temp, content) {
        let _ = fs::remove_file(&temp);
        return Err(error.to_string());
    }
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(error.to_string());
    }
    Ok(())
}
