//! Application log: ring buffer (for the Logs view) + file (for support) + a
//! live `log://entry` event.
//!
//! Replaces the Python setup where the Logs tab re-read the whole log file every
//! 250 ms (U-3) and the log was truncated on every launch (L-1).
//!
//! Also home of [`RotatingFile`], the one rotation rule every `.log` file in
//! the app follows (main log, dev log, DVR monitor log, power-state log):
//!
//! * a **new file at the first write of each launch**: the previous launch's
//!   file becomes `.log.1`;
//! * a **new file when it reaches [`MAX_LOG_BYTES`]** (10 MiB);
//! * **three files at most**: `name.log`, `name.log.1`, `name.log.2`; the
//!   oldest is deleted. So a log type never takes more than 30 MiB.
//!
//! In memory the Logs view keeps the last [`CAPACITY`] entries. The buffer
//! lives in Rust, so the Logs view can be closed and reopened (tab switch)
//! without losing anything: it re-reads [`recent`] on mount.

use std::collections::{HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

const CAPACITY: usize = 5000;
/// Log file name inside the log folder.
pub const FILE_NAME: &str = "multi-stager.log";
/// Every log file rotates when it reaches this size.
pub const MAX_LOG_BYTES: u64 = 10 * 1024 * 1024;
/// Rotated files kept per log (`.log.1`, `.log.2`): three files in all.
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

// ---- rotation (shared by every .log file) ------------------------------------------------

/// Paths already given a fresh file this launch.
static ROTATED: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(|| Mutex::new(HashSet::new()));

/// A `.log` file that follows the app's rotation rule (see the module docs).
/// Opened lazily: nothing is created or rotated until the first write.
#[derive(Debug, Default)]
pub(crate) struct RotatingFile {
    path: Option<PathBuf>,
    /// Open file and its size so far.
    file: Option<(File, u64)>,
}

impl RotatingFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path: Some(path), file: None }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Write to `path` from now on (closes the current file).
    pub fn set_path(&mut self, path: PathBuf) {
        if self.path.as_deref() != Some(path.as_path()) {
            self.file = None;
            self.path = Some(path);
        }
    }

    /// Close the file; the next write opens it again (appending).
    pub fn close(&mut self) {
        self.file = None;
    }

    /// Open the file now if it isn't open: rotated if this is the first
    /// time this launch, otherwise appended to.
    pub fn open(&mut self) -> Result<(), String> {
        if self.file.is_some() {
            return Ok(());
        }
        let path = self.path.clone().ok_or("no log path")?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)
                .map_err(|e| format!("Cannot create log folder {}: {e}", dir.display()))?;
        }
        let first = ROTATED.lock().unwrap().insert(path.clone());
        let opened = if first {
            rotate_and_open(&path, LOG_BACKUPS)
        } else {
            open_append(&path)
        };
        self.file = Some(opened.ok_or_else(|| format!("Cannot open log file {}", path.display()))?);
        Ok(())
    }

    /// Append `text`, rotating first if the file is full.
    pub fn write(&mut self, text: &str) -> Result<(), String> {
        if self.file.as_ref().is_some_and(|(_, n)| *n >= MAX_LOG_BYTES)
            && let Some(path) = self.path.clone()
        {
            self.file = None; // close before renaming (Windows)
            self.file = rotate_and_open(&path, LOG_BACKUPS);
        }
        self.open()?;
        let (f, n) = self.file.as_mut().expect("opened above");
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        *n += text.len() as u64;
        Ok(())
    }

    /// Empty the current file (rotated files are kept).
    pub fn truncate(&mut self) {
        if let Some((f, n)) = self.file.as_mut()
            && f.set_len(0).is_ok()
        {
            *n = 0;
        }
    }
}

/// `path.N` for a rotated file (`multi-stager.log.1`).
pub(crate) fn backup(path: &Path, n: usize) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(format!(".{n}"));
    PathBuf::from(s)
}

/// One file of a log (Logs view file picker): `name.log`, `.log.1` or `.log.2`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogFile {
    /// File name, e.g. `multi-stager.log.1`.
    pub name: String,
    pub path: String,
    pub size: u64,
    /// Unix ms of the last write.
    pub modified: i64,
    /// `0` = `name.log`, `1` = `.log.1`, `2` = `.log.2`.
    pub index: usize,
    /// Still being written (the view re-reads it).
    pub live: bool,
}

/// The files of the log at `path` that exist, newest first. `live` marks
/// `name.log` as still being written.
pub fn log_files(path: &Path, live: bool) -> Vec<LogFile> {
    (0..=LOG_BACKUPS)
        .filter_map(|index| {
            let p = if index == 0 { path.to_path_buf() } else { backup(path, index) };
            let meta = fs::metadata(&p).ok().filter(|m| m.is_file())?;
            let modified = meta
                .modified()
                .ok()
                .map(|t| chrono::DateTime::<chrono::Local>::from(t).timestamp_millis())
                .unwrap_or(0);
            Some(LogFile {
                name: p.file_name()?.to_string_lossy().into_owned(),
                path: p.to_string_lossy().into_owned(),
                size: meta.len(),
                modified,
                index,
                live: live && index == 0,
            })
        })
        .collect()
}

/// Larger log files are shown from their end.
pub const READ_MAX: u64 = 2 * 1024 * 1024;

/// The text of a log file, or its last [`READ_MAX`] bytes (from a whole line).
pub fn read_tail(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let len = bytes.len() as u64;
    if len <= READ_MAX {
        return Ok(String::from_utf8_lossy(&bytes).into_owned());
    }
    let tail = String::from_utf8_lossy(&bytes[(len - READ_MAX) as usize..]).into_owned();
    let text = tail.split_once('\n').map(|(_, rest)| rest).unwrap_or(&tail);
    Ok(format!(
        "(showing the last {} MiB of {:.1} MiB)\n{text}",
        READ_MAX / 1024 / 1024,
        len as f64 / 1024.0 / 1024.0
    ))
}

/// Shift `.log` → `.log.1` → … → `.log.N` (dropping the oldest) and open a
/// fresh `.log`.
fn rotate_and_open(path: &Path, backups: usize) -> Option<(File, u64)> {
    if path.exists() {
        let _ = fs::remove_file(backup(path, backups));
        for n in (1..backups).rev() {
            let _ = fs::rename(backup(path, n), backup(path, n + 1));
        }
        let _ = fs::rename(path, backup(path, 1));
    }
    open_append(path) // len > 0 only if a rename failed
}

/// Append mode, so `truncate` (set_len(0)) keeps writing from the start.
fn open_append(path: &Path) -> Option<(File, u64)> {
    let f = OpenOptions::new().create(true).append(true).open(path).ok()?;
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    Some((f, len))
}

// ---- the main log ---------------------------------------------------------------------------

struct Logger {
    buffer: Mutex<VecDeque<LogEntry>>,
    file: Mutex<RotatingFile>,
    app: OnceLock<AppHandle>,
    seq: AtomicU64,
}

static LOGGER: OnceLock<Logger> = OnceLock::new();

fn logger() -> &'static Logger {
    LOGGER.get_or_init(|| Logger {
        buffer: Mutex::new(VecDeque::with_capacity(CAPACITY)),
        file: Mutex::new(RotatingFile::default()),
        app: OnceLock::new(),
        seq: AtomicU64::new(1),
    })
}

/// Open the log file (rotating the previous launch's) and attach the app
/// handle. Returns false if the file could not be opened.
pub fn init(app: AppHandle, log_path: &Path) -> bool {
    let l = logger();
    let mut file = RotatingFile::new(log_path.to_path_buf());
    let opened = file.open().is_ok();
    *l.file.lock().unwrap() = file;
    let _ = l.app.set(app);
    opened
}

/// Move logging to a new file (Settings → Log folder). The old file is closed;
/// on failure the current file is kept.
pub fn set_path(log_path: &Path) -> Result<(), String> {
    let mut next = RotatingFile::new(log_path.to_path_buf());
    next.open()?;
    *logger().file.lock().unwrap() = next;
    Ok(())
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
    let line = format!(
        "{} {:5} [{}] {}\n",
        now.format("%Y-%m-%d %H:%M:%S%.3f"),
        format!("{:?}", entry.level).to_uppercase(),
        entry.source,
        entry.message
    );
    let _ = l.file.lock().unwrap().write(&line);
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
    logger().file.lock().unwrap().path().map(Path::to_path_buf)
}

/// The folder the log files are written to.
pub fn dir() -> Option<PathBuf> {
    path().and_then(|p| p.parent().map(Path::to_path_buf))
}

/// Clear the in-memory buffer and truncate the file.
pub fn clear() {
    let l = logger();
    l.buffer.lock().unwrap().clear();
    l.file.lock().unwrap().truncate();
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
        let files = log_files(&log, true);
        assert_eq!(files.iter().map(|f| f.index).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(files.iter().map(|f| f.live).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(files[1].name, "multi-stager.log.1");
        assert_eq!(read_tail(&backup(&log, 2)).unwrap(), "session 2\n");
    }

    #[test]
    fn rotating_file_rotates_once_per_launch() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("x.log");
        fs::write(&log, "last launch\n").unwrap();
        let mut a = RotatingFile::new(log.clone());
        a.write("one\n").unwrap();
        a.close();
        // Opened again in the same launch (e.g. a second dev log recording): appended.
        let mut b = RotatingFile::new(log.clone());
        b.write("two\n").unwrap();
        assert_eq!(fs::read_to_string(&log).unwrap(), "one\ntwo\n");
        assert_eq!(fs::read_to_string(backup(&log, 1)).unwrap(), "last launch\n");
    }

    #[test]
    fn rotating_file_rotates_when_full() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("big.log");
        let mut f = RotatingFile::new(log.clone());
        let chunk = "x".repeat(1024 * 1024);
        for _ in 0..12 {
            f.write(&chunk).unwrap();
        }
        assert!(backup(&log, 1).is_file());
        assert!(fs::metadata(backup(&log, 1)).unwrap().len() >= MAX_LOG_BYTES);
        assert!(fs::metadata(&log).unwrap().len() < MAX_LOG_BYTES);
    }
}
