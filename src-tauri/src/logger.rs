//! Application log: ring buffer (for the Logs view) + file (for support) + a
//! live `log://entry` event.
//!
//! Replaces the Python setup where the Logs tab re-read the whole log file every
//! 250 ms (U-3) and the log was truncated on every launch (L-1).
//!
//! **Bounded on disk**: the file rotates on every launch *and* whenever it
//! reaches [`MAX_LOG_BYTES`] (an app left open for days, keystroke logging):
//! `multi-stager.log` → `.log.1` → `.log.2`, oldest dropped. At most
//! `(LOG_BACKUPS + 1) × MAX_LOG_BYTES` (15 MiB) is ever kept. In memory the
//! Logs view keeps the last [`CAPACITY`] entries.
//!
//! The buffer lives in Rust, so the Logs view can be closed and reopened (tab
//! switch) without losing anything: it re-reads [`recent`] on mount.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

const CAPACITY: usize = 5000;
/// Log file name inside the log folder.
pub const FILE_NAME: &str = "multi-stager.log";
/// Rotate the log file when it reaches this size.
pub const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
/// Rotated files kept (`.log.1` … `.log.N`).
pub const LOG_BACKUPS: usize = 2;
pub const EVENT_ENTRY: &str = "log://entry";
pub const EVENT_CLEARED: &str = "log://cleared";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Info,
    Warn,
    Error,
    /// Keyboard passthrough (P-22: keyboard input log).
    Input,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub seq: u64,
    pub time: String,
    pub level: Level,
    /// `app`, `stager`, `tracker` or a port name.
    pub source: String,
    pub message: String,
}

struct Logger {
    buffer: Mutex<VecDeque<LogEntry>>,
    /// Open file and the bytes written to it so far.
    file: Mutex<Option<(File, u64)>>,
    path: Mutex<Option<PathBuf>>,
    app: OnceLock<AppHandle>,
    seq: AtomicU64,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

fn logger() -> &'static Logger {
    LOGGER.get_or_init(|| Logger {
        buffer: Mutex::new(VecDeque::with_capacity(CAPACITY)),
        file: Mutex::new(None),
        path: Mutex::new(None),
        app: OnceLock::new(),
        seq: AtomicU64::new(1),
    })
}

/// Open the log file (rotating the previous session's) and attach the app
/// handle. Returns false if the file could not be opened.
pub fn init(app: AppHandle, log_path: &Path) -> bool {
    let l = logger();
    if let Some(dir) = log_path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    // Keep the previous session's log as `.log.1`.
    let file = rotate_and_open(log_path, LOG_BACKUPS);
    let opened = file.is_some();
    *l.file.lock().unwrap() = file;
    *l.path.lock().unwrap() = Some(log_path.to_path_buf());
    let _ = l.app.set(app);
    opened
}

/// Move logging to a new file (Settings → Log folder). The old file is closed;
/// on failure the current file is kept.
pub fn set_path(log_path: &Path) -> Result<(), String> {
    if let Some(dir) = log_path.parent() {
        fs::create_dir_all(dir)
            .map_err(|e| format!("Cannot create log folder {}: {e}", dir.display()))?;
    }
    let l = logger();
    let mut file = l.file.lock().unwrap();
    let opened = rotate_and_open(log_path, LOG_BACKUPS)
        .ok_or_else(|| format!("Cannot open log file {}", log_path.display()))?;
    *file = Some(opened);
    *l.path.lock().unwrap() = Some(log_path.to_path_buf());
    Ok(())
}

/// `path.N` for a rotated file (`multi-stager.log.1`).
fn backup(path: &Path, n: usize) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(format!(".{n}"));
    PathBuf::from(s)
}

/// Shift `.log` → `.log.1` → … → `.log.N` (dropping the oldest) and open a
/// fresh `.log`. Also used by the dev log ([`crate::devlog`]).
pub(crate) fn rotate_and_open(path: &Path, backups: usize) -> Option<(File, u64)> {
    if path.exists() {
        let _ = fs::remove_file(backup(path, backups));
        for n in (1..backups).rev() {
            let _ = fs::rename(backup(path, n), backup(path, n + 1));
        }
        let _ = fs::rename(path, backup(path, 1));
    }
    // Append mode so `clear` (set_len(0)) keeps writing from the start.
    let f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .ok()?;
    let len = f.metadata().map(|m| m.len()).unwrap_or(0); // >0 only if a rename failed
    Some((f, len))
}

pub fn log(level: Level, source: &str, message: impl Into<String>) {
    let l = logger();
    let now = chrono::Local::now();
    let entry = LogEntry {
        seq: l.seq.fetch_add(1, Ordering::Relaxed),
        time: now.format("%H:%M:%S%.3f").to_string(),
        level,
        source: source.to_string(),
        message: message.into(),
    };
    {
        let mut file = l.file.lock().unwrap();
        if file.as_ref().is_some_and(|(_, n)| *n >= MAX_LOG_BYTES)
            && let Some(path) = l.path.lock().unwrap().clone()
        {
            *file = None; // close before renaming (Windows)
            *file = rotate_and_open(&path, LOG_BACKUPS);
        }
        if let Some((f, n)) = file.as_mut() {
            let line = format!(
                "{} {:5} [{}] {}\n",
                now.format("%Y-%m-%d %H:%M:%S%.3f"),
                format!("{:?}", entry.level).to_uppercase(),
                entry.source,
                entry.message
            );
            if f.write_all(line.as_bytes()).is_ok() {
                *n += line.len() as u64;
            }
        }
    }
    {
        let mut b = l.buffer.lock().unwrap();
        if b.len() == CAPACITY {
            b.pop_front();
        }
        b.push_back(entry.clone());
    }
    if let Some(app) = l.app.get() {
        let _ = app.emit(EVENT_ENTRY, &entry);
    }
    crate::devlog::app_line(entry.level, &entry.source, &entry.message);
}

pub fn info(source: &str, message: impl Into<String>) {
    log(Level::Info, source, message)
}
pub fn warn(source: &str, message: impl Into<String>) {
    log(Level::Warn, source, message)
}
pub fn error(source: &str, message: impl Into<String>) {
    log(Level::Error, source, message)
}
pub fn input(source: &str, message: impl Into<String>) {
    log(Level::Input, source, message)
}

pub fn recent() -> Vec<LogEntry> {
    logger().buffer.lock().unwrap().iter().cloned().collect()
}

pub fn path() -> Option<PathBuf> {
    logger().path.lock().unwrap().clone()
}

/// Clear the in-memory buffer and truncate the file.
pub fn clear() {
    let l = logger();
    l.buffer.lock().unwrap().clear();
    if let Some((f, n)) = l.file.lock().unwrap().as_mut()
        && f.set_len(0).is_ok()
    {
        *n = 0;
    }
    if let Some(app) = l.app.get() {
        let _ = app.emit(EVENT_CLEARED, ());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_keeps_at_most_n_backups() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("multi-stager.log");
        for i in 0..5 {
            let (mut f, n) = rotate_and_open(&log, LOG_BACKUPS).unwrap();
            assert_eq!(n, 0);
            writeln!(f, "session {i}").unwrap();
        }
        let read = |p: PathBuf| fs::read_to_string(p).unwrap();
        assert_eq!(read(log.clone()), "session 4\n");
        assert_eq!(read(backup(&log, 1)), "session 3\n");
        assert_eq!(read(backup(&log, 2)), "session 2\n");
        assert!(!backup(&log, 3).exists());
    }
}
