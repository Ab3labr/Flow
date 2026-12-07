use crate::calendar::ics::parse::{
    parse_ics, ParseError, ParsedIcs, IMPORT_HORIZON_DAYS, PARSED_CALENDAR_ID, PARSED_SOURCE_ID,
};
use crate::calendar::model::ProviderKind;
use crate::calendar::store::CalendarCache;
use std::fmt;
use std::io::Read;
use std::path::Path;

pub const MAX_ICS_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    InvalidExtension,
    TooLarge,
    Read,
    Parse(ParseError),
    Storage(String),
    Settings,
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidExtension => write!(f, "Only .ics files can be imported."),
            Self::TooLarge => write!(f, "That .ics file is too large."),
            Self::Read => write!(f, "That .ics file could not be read."),
            Self::Parse(ParseError::InvalidCalendar) => {
                write!(f, "That .ics file could not be read.")
            }
            Self::Parse(ParseError::UnsupportedTimezone { .. }) => {
                write!(f, "That .ics file uses an unsupported time zone.")
            }
            Self::Parse(ParseError::DuplicateUid) => {
                write!(f, "That .ics file contains conflicting duplicate events.")
            }
            Self::Parse(ParseError::RecurrenceLimitExceeded) => {
                write!(f, "That .ics file has too many recurring events.")
            }
            Self::Parse(ParseError::UnsupportedRecurrence) => {
                write!(f, "That .ics file uses an unsupported recurrence.")
            }
            Self::Storage(_) => write!(f, "Calendar storage could not complete the change."),
            Self::Settings => write!(f, "Calendar settings could not be saved."),
        }
    }
}

impl std::error::Error for ImportError {}

fn current_time_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn has_ics_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ics"))
}

/// Reads at most `MAX_ICS_BYTES + 1` bytes so a file that grows after its
/// metadata check is still rejected without being fully buffered.
pub fn read_bounded<R: Read>(reader: R, declared_len: u64) -> Result<Vec<u8>, ImportError> {
    if declared_len > MAX_ICS_BYTES {
        return Err(ImportError::TooLarge);
    }
    let mut bytes = Vec::new();
    reader
        .take(MAX_ICS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ImportError::Read)?;
    if bytes.len() as u64 > MAX_ICS_BYTES {
        return Err(ImportError::TooLarge);
    }
    Ok(bytes)
}

fn imported_calendar_number(calendar_id: &str) -> Option<u64> {
    let suffix = calendar_id.strip_prefix("ics-import-")?;
    if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    suffix.parse().ok()
}

/// Applies already-parsed `.ics` data to a cloned cache. The source path is
/// never accepted here, so it cannot be persisted.
pub fn import_parsed_ics(parsed: ParsedIcs, cache: &CalendarCache) -> CalendarCache {
    let number = cache.next_local_id;
    let calendar_id = format!("ics-import-{number}");
    let source_id = format!("file-import-{number}");
    let mut next = cache.clone();
    next.next_local_id = number.saturating_add(1);

    for (index, mut event) in parsed.events.into_iter().enumerate() {
        event.id = format!("{source_id}-event-{}", index + 1);
        event.account_id = "local".to_string();
        event.calendar_id = calendar_id.clone();
        event.provider = ProviderKind::Ics;
        event.source_id = source_id.clone();
        if let Some(series_id) = event.recurrence.series_id.as_mut() {
            *series_id = series_id
                .replace(PARSED_CALENDAR_ID, &calendar_id)
                .replace(PARSED_SOURCE_ID, &source_id);
        }
        next.cache_events.push(event);
    }

    for tombstone in parsed.tombstones {
        let key = tombstone
            .replace(PARSED_CALENDAR_ID, &calendar_id)
            .replace(PARSED_SOURCE_ID, &source_id);
        next.tombstones.insert(key, 0);
    }

    next
}

pub fn import_local_ics_file(
    path: &Path,
    bytes: &[u8],
    cache: &CalendarCache,
) -> Result<CalendarCache, ImportError> {
    import_local_ics_file_at(path, bytes, cache, current_time_ms())
}

/// Deterministic-time variant used by tests; the production entry point uses
/// the current clock.
pub fn import_local_ics_file_at(
    path: &Path,
    bytes: &[u8],
    cache: &CalendarCache,
    now_ms: i64,
) -> Result<CalendarCache, ImportError> {
    if !has_ics_extension(path) {
        return Err(ImportError::InvalidExtension);
    }
    if bytes.len() as u64 > MAX_ICS_BYTES {
        return Err(ImportError::TooLarge);
    }
    let parsed = parse_ics(bytes, now_ms, IMPORT_HORIZON_DAYS).map_err(ImportError::Parse)?;
    Ok(import_parsed_ics(parsed, cache))
}

pub fn remove_local_import(
    cache: &CalendarCache,
    calendar_id: &str,
) -> Result<CalendarCache, ImportError> {
    if imported_calendar_number(calendar_id).is_none() {
        return Err(ImportError::Storage(
            "Not an imported calendar.".to_string(),
        ));
    }
    let mut next = cache.clone();
    next.cache_events
        .retain(|event| event.calendar_id != calendar_id);
    let prefix = format!("{calendar_id}|");
    next.tombstones
        .retain(|key, _| !key.starts_with(&prefix));
    Ok(next)
}
