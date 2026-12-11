//! Application log: ring buffer (for the Logs view) + file (for support) + a
//! live `log://entry` event.
//!
//! Replaces the Python setup where the Logs tab re-read the whole log file every
//! 250 ms (U-3) and the log was truncated on every launch (L-1). The previous
//! session's file is kept as `multi-stager.log.1`.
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
    file: Mutex<Option<File>>,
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

/// Open the log file (rotating the previous session's) and attach the app handle.
pub fn init(app: AppHandle, log_path: &Path) {
    let l = logger();
    if let Some(dir) = log_path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if log_path.exists() {
        let _ = fs::rename(log_path, log_path.with_extension("log.1"));
    }
    *l.file.lock().unwrap() = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
        .ok();
    *l.path.lock().unwrap() = Some(log_path.to_path_buf());
    let _ = l.app.set(app);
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
    if let Some(f) = l.file.lock().unwrap().as_mut() {
        let _ = writeln!(
            f,
            "{} {:5} [{}] {}",
            now.format("%Y-%m-%d %H:%M:%S%.3f"),
            format!("{:?}", entry.level).to_uppercase(),
            entry.source,
            entry.message
        );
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
    if let Some(f) = l.file.lock().unwrap().as_mut() {
        let _ = f.set_len(0);
    }
    if let Some(app) = l.app.get() {
        let _ = app.emit(EVENT_CLEARED, ());
    }
}
