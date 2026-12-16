//! Records backup to a network folder (docs/plans/records-backup.md).
//!
//! The record CSVs (tracker and DVR results, with their archives) are copied
//! to a network share **in batches**: about a minute after launch, then every
//! 4 hours, or from **Back up now**. Never after each record and never at
//! close. Local files stay the source of truth; staging never waits on the
//! network.
//!
//! Each PC backs up into its own `bench-{n}` folder holding exactly three
//! files: `tracker_records.csv`, `dvr_records.csv` (the latest copies, plain
//! CSV) and `records-backup.zip` (the live CSVs as they were at the previous
//! backup, the archive files, and `backup-info.json`).
//!
//! * `backup-settings.json` (records folder, so per PC): enabled, network
//!   path, bench number.
//! * `backup-state.json` (data folder): file stamps, row counts and the time
//!   of the last successful run.
//! * `<data folder>/backup-staging/`: `current/` (this run's snapshot),
//!   `last/` (the snapshot the previous successful run uploaded) and the zip.
//!
//! A run is written against the small [`Dest`] trait so tests can use a share
//! that fails, is slow or disappears halfway.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::events;
use crate::logger;
use crate::state::AppState;

/// Bench number and network path, in the records folder (per PC).
pub const SETTINGS_FILE: &str = "backup-settings.json";
/// Stamps of the last successful run, in the data folder.
pub const STATE_FILE: &str = "backup-state.json";
/// The safety-net zip in each bench folder.
pub const ZIP_FILE: &str = "records-backup.zip";
/// Inside the zip: who made it and when.
pub const INFO_FILE: &str = "backup-info.json";
/// Folder in the zip holding the live CSVs as they were at the previous backup.
const PREVIOUS_DIR: &str = "previous";
const STAGING_DIR: &str = "backup-staging";

const MINUTE_MS: i64 = 60 * 1000;
/// Time between successful backups.
pub const INTERVAL_MS: i64 = 4 * 60 * MINUTE_MS;
/// Retry delays after 1, 2, 3 and 4+ failures.
const BACKOFF_MIN: [i64; 4] = [5, 10, 20, 30];
/// First scheduler check after launch, then how often it checks.
const LAUNCH_DELAY: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_secs(60);
/// A run taking longer than this is abandoned.
const RUN_LIMIT: Duration = Duration::from_secs(120);
/// Limit for the quick share checks (Test, bench owner).
const CHECK_LIMIT: Duration = Duration::from_secs(30);
/// A repeated identical failure is logged again after this long.
const LOG_REPEAT_MS: i64 = 60 * MINUTE_MS;
/// Highest bench number accepted.
pub const MAX_BENCH: u32 = 999;

/// The live record CSVs, in upload order (after the zip).
const LIVE: [&str; 2] = [crate::dvr::RESULTS_FILE, crate::tracker::FILE_NAME];

fn now_ms() -> i64 {
    chrono::Local::now().timestamp_millis()
}

/// `tracker_records.1.csv`, `.2.csv`, `dvr_records.1.csv`, `.2.csv`.
fn archive_names() -> Vec<String> {
    LIVE.iter()
        .flat_map(|live| {
            (1..=crate::tracker::ARCHIVES).map(move |i| {
                crate::tracker::archive_path(Path::new(live), i)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
        })
        .collect()
}

/// Every record file a backup covers: the live CSVs and their archives.
fn record_names() -> Vec<String> {
    let mut v: Vec<String> = LIVE.iter().map(|s| s.to_string()).collect();
    v.extend(archive_names());
    v
}

/// `tracker_records.csv` → `tracker_records.1.csv`.
fn first_archive(live: &str) -> String {
    crate::tracker::archive_path(Path::new(live), 1)
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

pub fn bench_name(n: u32) -> String {
    format!("bench-{n}")
}

/// `bench-12` → 12 (any case).
fn parse_bench(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let n: u32 = lower.strip_prefix("bench-")?.parse().ok()?;
    (n >= 1).then_some(n)
}

/// Write-then-rename, so a crash never leaves a half-written file.
fn save_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text).map_err(|e| format!("Cannot write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

// ---- backup-settings.json --------------------------------------------------------------

/// Backup settings, kept per PC in the records folder (not per user).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupSettings {
    pub enabled: bool,
    pub network_path: Option<String>,
    /// `None` until the first successful contact with the network folder.
    pub bench: Option<u32>,
}

impl BackupSettings {
    /// A missing or unreadable file means "backups not set up".
    pub fn load(records_dir: &Path) -> Self {
        fs::read_to_string(records_dir.join(SETTINGS_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, records_dir: &Path) -> Result<(), String> {
        save_json(&records_dir.join(SETTINGS_FILE), self)
    }

    /// The network path, if set.
    pub fn path(&self) -> Option<PathBuf> {
        self.network_path
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(PathBuf::from)
    }

    /// When the records folder moves, take the settings along (so the PC
    /// keeps its bench), unless the new folder already has its own.
    pub fn copy_to(from: &Path, to: &Path) {
        let (src, dest) = (from.join(SETTINGS_FILE), to.join(SETTINGS_FILE));
        if from == to || !src.is_file() || dest.exists() {
            return;
        }
        match fs::copy(&src, &dest) {
            Ok(_) => logger::info("backup", format!("Copied {} to {}", src.display(), dest.display())),
            Err(e) => logger::warn(
                "backup",
                format!("Could not copy {} to {}: {e}", src.display(), dest.display()),
            ),
        }
    }
}

// ---- backup-state.json -----------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStamp {
    pub size: u64,
    /// Modified time, ms since the epoch.
    pub modified: i64,
}

/// What the last successful run uploaded (data folder).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupState {
    pub last_success: Option<i64>,
    /// Stamps of the local record files at that run.
    pub files: HashMap<String, FileStamp>,
    /// Data rows in each live CSV at that run (for the shrink guard).
    pub rows: HashMap<String, usize>,
}

impl BackupState {
    pub fn load(data_dir: &Path) -> Self {
        fs::read_to_string(data_dir.join(STATE_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        save_json(&data_dir.join(STATE_FILE), self)
    }
}

/// Size and modified time of each record file that exists.
pub fn stamps(records_dir: &Path) -> HashMap<String, FileStamp> {
    record_names()
        .into_iter()
        .filter_map(|name| {
            let m = fs::metadata(records_dir.join(&name)).ok()?;
            if !m.is_file() {
                return None;
            }
            let modified = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            Some((name, FileStamp { size: m.len(), modified }))
        })
        .collect()
}

/// Data rows of a CSV (header not counted; 0 if missing or unreadable).
fn count_rows(path: &Path) -> usize {
    let Ok(mut rdr) = csv::ReaderBuilder::new()
        .has_headers(true)
        .flexible(true)
        .from_path(path)
    else {
        return 0;
    };
    let mut rec = csv::ByteRecord::new();
    let mut n = 0;
    while rdr.read_byte_record(&mut rec).unwrap_or(false) {
        n += 1;
    }
    n
}

// ---- the share -------------------------------------------------------------------------

/// File operations on the network folder (a fake in tests).
pub trait Dest {
    /// Fails if `dir` is not a reachable folder.
    fn check(&self, dir: &Path) -> io::Result<()>;
    fn list_dirs(&self, dir: &Path) -> io::Result<Vec<String>>;
    /// Fails with `AlreadyExists` if the folder is there (never `create_dir_all`).
    fn create_dir(&self, dir: &Path) -> io::Result<()>;
    fn exists(&self, path: &Path) -> io::Result<bool>;
    fn copy(&self, from: &Path, to: &Path) -> io::Result<u64>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn len(&self, path: &Path) -> io::Result<u64>;
    fn write(&self, path: &Path, data: &[u8]) -> io::Result<()>;
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;
    fn remove(&self, path: &Path) -> io::Result<()>;
}

/// The real file system.
pub struct FsDest;

impl Dest for FsDest {
    fn check(&self, dir: &Path) -> io::Result<()> {
        if fs::metadata(dir)?.is_dir() {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::NotADirectory, "not a folder"))
        }
    }
    fn list_dirs(&self, dir: &Path) -> io::Result<Vec<String>> {
        Ok(fs::read_dir(dir)?
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| e.file_name().into_string().ok())
            .collect())
    }
    fn create_dir(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir(dir)
    }
    fn exists(&self, path: &Path) -> io::Result<bool> {
        path.try_exists()
    }
    fn copy(&self, from: &Path, to: &Path) -> io::Result<u64> {
        fs::copy(from, to)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }
    fn len(&self, path: &Path) -> io::Result<u64> {
        Ok(fs::metadata(path)?.len())
    }
    fn write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
        fs::write(path, data)
    }
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }
    fn remove(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }
}

/// Copies the local record files into a folder, each under its own lock.
pub trait Source {
    fn snapshot(&self, to: &Path) -> Result<(), String>;
}

/// The app's records: the tracker's and the DVR results' locks are held only
/// while their files are copied (milliseconds), never across network I/O.
struct AppSource<'a>(&'a AppHandle);

impl Source for AppSource<'_> {
    fn snapshot(&self, to: &Path) -> Result<(), String> {
        let st = self.0.state::<AppState>();
        st.tracker.snapshot_to(to)?;
        st.dvr.snapshot_results_to(self.0, to)
    }
}

/// Who is backing up (goes into `backup-info.json`).
#[derive(Debug, Clone)]
pub struct Meta {
    pub computer: String,
    pub user: String,
    pub version: String,
}

impl Meta {
    fn here(version: String) -> Self {
        Self { computer: computer_name(), user: user_name(), version }
    }
}

pub fn computer_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "unknown".into())
}

fn user_name() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "unknown".into())
}

/// Describe a share error so someone can act on it.
fn share_error(what: &str, e: &io::Error) -> String {
    match (e.kind(), e.raw_os_error()) {
        (_, Some(32)) | (_, Some(33)) => {
            format!("{what}: the file is in use on the network folder (open in Excel?)")
        }
        (io::ErrorKind::PermissionDenied, _) => format!("{what}: access denied ({e})"),
        (io::ErrorKind::StorageFull, _) | (_, Some(112)) => {
            format!("{what}: the network folder is full ({e})")
        }
        _ => format!("{what}: {e}"),
    }
}

/// Lowest free `bench-{n}` in `root`, created with `create_dir` so two PCs
/// setting up at once can't both claim the same number: the loser moves on.
pub fn assign_bench(dest: &dyn Dest, root: &Path) -> Result<u32, String> {
    let taken: HashSet<u32> = dest
        .list_dirs(root)
        .map_err(|e| share_error("Cannot list the network folder", &e))?
        .iter()
        .filter_map(|n| parse_bench(n))
        .collect();
    for n in (1..=MAX_BENCH).filter(|n| !taken.contains(n)) {
        match dest.create_dir(&root.join(bench_name(n))) {
            Ok(()) => return Ok(n),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(share_error(&format!("Cannot create {}", bench_name(n)), &e)),
        }
    }
    Err("No free bench number in the network folder".into())
}

/// Copy to `<name>.tmp`, check the size, then rename over `<name>`: the share
/// only ever has complete files.
fn upload(dest: &dyn Dest, local: &Path, bench: &Path, name: &str) -> Result<u64, String> {
    let len = fs::metadata(local).map_err(|e| format!("{}: {e}", local.display()))?.len();
    let tmp = bench.join(format!("{name}.tmp"));
    dest.copy(local, &tmp)
        .map_err(|e| share_error(&format!("Cannot copy {name}"), &e))?;
    let got = dest.len(&tmp).map_err(|e| share_error(&format!("Cannot check {name}"), &e))?;
    if got != len {
        return Err(format!("{name}: copied {got} of {len} bytes"));
    }
    dest.rename(&tmp, &bench.join(name))
        .map_err(|e| share_error(&format!("Cannot replace {name}"), &e))?;
    Ok(len)
}

/// A zip entry's time from a file's modified time.
fn zip_time(path: &Path) -> zip::DateTime {
    use chrono::{Datelike, Timelike};
    let t: chrono::DateTime<chrono::Local> = fs::metadata(path)
        .and_then(|m| m.modified())
        .map(Into::into)
        .unwrap_or_else(|_| chrono::Local::now());
    zip::DateTime::from_date_and_time(
        t.year().clamp(1980, 2107) as u16,
        t.month() as u8,
        t.day() as u8,
        t.hour() as u8,
        t.minute() as u8,
        t.second() as u8,
    )
    .unwrap_or_default()
}

/// `records-backup.zip`: the live CSVs from `last/` (the previous backup)
/// under `previous/`, the archives from `current/`, and `backup-info.json`.
/// Returns the names written.
fn build_zip(
    path: &Path,
    last: &Path,
    current: &Path,
    meta: &Meta,
    previous_backup: Option<i64>,
) -> Result<Vec<String>, String> {
    let err = |e: &dyn std::fmt::Display| format!("Cannot build {ZIP_FILE}: {e}");
    let mut files: Vec<(PathBuf, String)> = LIVE
        .iter()
        .map(|n| (last.join(n), format!("{PREVIOUS_DIR}/{n}")))
        .chain(archive_names().into_iter().map(|n| (current.join(&n), n)))
        .filter(|(p, _)| p.is_file())
        .collect();
    files.sort_by(|a, b| a.1.cmp(&b.1));

    let rows: serde_json::Map<String, serde_json::Value> = files
        .iter()
        .map(|(p, n)| (n.clone(), count_rows(p).into()))
        .collect();
    let fmt = |ms: i64| {
        chrono::DateTime::from_timestamp_millis(ms)
            .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
    };
    let info = serde_json::json!({
        "computer": meta.computer,
        "user": meta.user,
        "appVersion": meta.version,
        "created": fmt(now_ms()),
        "previousBackup": previous_backup.and_then(fmt),
        "rows": rows,
    });

    let file = fs::File::create(path).map_err(|e| err(&e))?;
    let mut zw = zip::ZipWriter::new(BufWriter::new(file));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut names = Vec::new();
    for (src, name) in &files {
        zw.start_file(name.as_str(), opts.last_modified_time(zip_time(src)))
            .map_err(|e| err(&e))?;
        let mut f = fs::File::open(src).map_err(|e| err(&e))?;
        io::copy(&mut f, &mut zw).map_err(|e| err(&e))?;
        names.push(name.clone());
    }
    zw.start_file(INFO_FILE, opts.last_modified_time(zip_time(path)))
        .map_err(|e| err(&e))?;
    zw.write_all(serde_json::to_string_pretty(&info).unwrap().as_bytes())
        .map_err(|e| err(&e))?;
    names.push(INFO_FILE.into());
    zw.finish()
        .map_err(|e| err(&e))?
        .flush()
        .map_err(|e| err(&e))?;
    Ok(names)
}

/// Re-open the zip and read every entry (checks each CRC).
fn verify_zip(path: &Path, expected: &[String]) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| format!("{ZIP_FILE} failed its check: {e}");
    let mut z = zip::ZipArchive::new(fs::File::open(path).map_err(|e| err(&e))?)
        .map_err(|e| err(&e))?;
    if z.len() != expected.len() {
        return Err(err(&format!("{} entries, expected {}", z.len(), expected.len())));
    }
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| err(&e))?;
        io::copy(&mut f, &mut io::sink()).map_err(|e| err(&e))?;
    }
    Ok(())
}

/// The names of the zip's entries (tests, restore).
#[cfg(test)]
fn zip_names(path: &Path) -> Vec<String> {
    let z = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    let mut v: Vec<String> = z.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).collect();
    v.sort();
    v
}

/// The computer name in a bench folder's `records-backup.zip`, if any.
fn bench_owner(dest: &dyn Dest, bench: &Path) -> Result<Option<String>, String> {
    let zip_path = bench.join(ZIP_FILE);
    match dest.exists(&zip_path) {
        Ok(false) => return Ok(None),
        Ok(true) => {}
        Err(e) => return Err(share_error("Cannot read the network folder", &e)),
    }
    let bytes = dest
        .read(&zip_path)
        .map_err(|e| share_error(&format!("Cannot read {ZIP_FILE}"), &e))?;
    let Ok(mut z) = zip::ZipArchive::new(io::Cursor::new(bytes)) else {
        return Ok(None);
    };
    let Ok(mut f) = z.by_name(INFO_FILE) else {
        return Ok(None);
    };
    let mut text = String::new();
    if f.read_to_string(&mut text).is_err() {
        return Ok(None);
    }
    Ok(serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v.get("computer")?.as_str().map(String::from)))
}

// ---- one run ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing changed and the three files are on the share: nothing written.
    Unchanged { bench: u32 },
    Uploaded {
        bench: u32,
        bytes: u64,
        /// Records got smaller: the zip on the share was left as it was.
        kept_zip: bool,
    },
}

impl Outcome {
    pub fn message(&self) -> String {
        match self {
            Outcome::Unchanged { bench } => format!("No changes; {} is up to date", bench_name(*bench)),
            Outcome::Uploaded { bench, bytes, kept_zip: false } => {
                format!("Backed up to {} ({})", bench_name(*bench), size_text(*bytes))
            }
            Outcome::Uploaded { bench, bytes, kept_zip: true } => format!(
                "Backed up to {} ({}). Records got smaller; backup zip kept",
                bench_name(*bench),
                size_text(*bytes)
            ),
        }
    }
}

fn size_text(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.0} KB", (bytes as f64 / 1024.0).ceil())
    }
}

/// One backup run (plan §2.5). `settings` gets the bench number when one is
/// assigned (saved to `records_dir` straight away). `abandoned` stops the
/// run before it records success.
pub fn run_once(
    records_dir: &Path,
    data_dir: &Path,
    settings: &mut BackupSettings,
    dest: &dyn Dest,
    src: &dyn Source,
    meta: &Meta,
    abandoned: &AtomicBool,
) -> Result<Outcome, String> {
    let root = settings.path().ok_or("No network folder set")?;
    let unreachable =
        |e: io::Error| share_error(&format!("Network folder not reachable ({})", root.display()), &e);
    let mut state = BackupState::load(data_dir);

    // 1. Change check: a quiet bench writes nothing.
    let local = stamps(records_dir);
    if local == state.files
        && state.last_success.is_some()
        && let Some(n) = settings.bench
    {
        dest.check(&root).map_err(unreachable)?;
        let bench = root.join(bench_name(n));
        let mut all = true;
        for name in [ZIP_FILE, LIVE[0], LIVE[1]] {
            all &= dest.exists(&bench.join(name)).map_err(unreachable)?;
        }
        if all {
            state.last_success = Some(now_ms());
            state.save(data_dir)?;
            return Ok(Outcome::Unchanged { bench: n });
        }
    }

    // 2. Snapshot locally, each file under its own lock.
    let staging = data_dir.join(STAGING_DIR);
    let (current, last) = (staging.join("current"), staging.join("last"));
    if current.exists() {
        fs::remove_dir_all(&current).map_err(|e| format!("Cannot clear {}: {e}", current.display()))?;
    }
    fs::create_dir_all(&current).map_err(|e| format!("Cannot create {}: {e}", current.display()))?;
    src.snapshot(&current)?;
    // A record type never used yet still gets its (header-only) CSV.
    for (name, header) in [
        (crate::tracker::FILE_NAME, &crate::tracker::HEADER[..]),
        (crate::dvr::RESULTS_FILE, &crate::dvr::RESULTS_HEADER[..]),
    ] {
        let p = current.join(name);
        if !p.is_file() {
            crate::tracker::write_csv(&p, header, &[])?;
        }
    }
    let rows: HashMap<String, usize> =
        LIVE.iter().map(|n| (n.to_string(), count_rows(&current.join(n)))).collect();

    // §2.6: fewer rows with no archiving in between (e.g. Database → Clear):
    // keep the zip, which holds the larger copy.
    let shrunk = LIVE.iter().any(|n| {
        let a1 = first_archive(n);
        state.rows.get(*n).is_some_and(|&prev| rows[*n] < prev)
            && local.get(&a1) == state.files.get(&a1)
    });

    // 3. Build the zip locally and check it.
    let zip_path = staging.join(ZIP_FILE);
    if !shrunk {
        let names = build_zip(&zip_path, &last, &current, meta, state.last_success)?;
        verify_zip(&zip_path, &names)?;
    }

    // 4. Reachability (one short call on a dead share), then the bench folder.
    dest.check(&root).map_err(unreachable)?;
    let n = match settings.bench {
        Some(n) => n,
        None => {
            let n = assign_bench(dest, &root)?;
            settings.bench = Some(n);
            settings.save(records_dir)?;
            logger::info("backup", format!("This PC backs up to {}", bench_name(n)));
            n
        }
    };
    let bench = root.join(bench_name(n));
    if !dest.exists(&bench).map_err(unreachable)? {
        match dest.create_dir(&bench) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(share_error(&format!("Cannot create {}", bench_name(n)), &e)),
        }
    }

    // 5. Upload: the zip (older data) first, then the CSVs.
    let mut bytes = 0;
    if !shrunk {
        bytes += upload(dest, &zip_path, &bench, ZIP_FILE)?;
    }
    for name in LIVE {
        bytes += upload(dest, &current.join(name), &bench, name)?;
    }
    if abandoned.load(Ordering::SeqCst) {
        return Err("abandoned".into());
    }

    // 6. Record success. `last/` only moves on after a full, non-shrunk run.
    if !shrunk {
        if last.exists() {
            fs::remove_dir_all(&last).map_err(|e| format!("Cannot clear {}: {e}", last.display()))?;
        }
        fs::rename(&current, &last).map_err(|e| format!("Cannot keep this backup's copy: {e}"))?;
    }
    state.files = local;
    state.rows = rows;
    state.last_success = Some(now_ms());
    state.save(data_dir)?;
    Ok(Outcome::Uploaded { bench: n, bytes, kept_zip: shrunk })
}

// ---- schedule --------------------------------------------------------------------------

/// Delay before retrying after `failures` failed runs in a row.
pub fn backoff_ms(failures: u32) -> i64 {
    let i = (failures.max(1) as usize - 1).min(BACKOFF_MIN.len() - 1);
    BACKOFF_MIN[i] * MINUTE_MS
}

/// Whether a scheduled run is due (plan §2.7). `launch`: first check since
/// the app started (or backups were turned on); `changed`: the local files
/// differ from the last successful run.
pub fn is_due(
    now: i64,
    failures: u32,
    last_attempt: Option<i64>,
    last_success: Option<i64>,
    launch: bool,
    changed: bool,
) -> bool {
    if failures > 0 {
        return last_attempt.is_none_or(|t| now >= t + backoff_ms(failures));
    }
    match last_success {
        None => true,
        Some(t) => now - t >= INTERVAL_MS || (launch && changed),
    }
}

// ---- in the app ------------------------------------------------------------------------

/// Everything the Files tab and the status bar show (`state://backup`).
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatus {
    pub enabled: bool,
    pub network_path: Option<String>,
    pub bench: Option<u32>,
    pub last_success: Option<i64>,
    pub last_attempt: Option<i64>,
    pub last_error: Option<String>,
    /// What the last successful run did ("Backed up to bench-3 (2.1 MB)").
    pub last_message: Option<String>,
    pub next_run: Option<i64>,
    pub running: bool,
    pub consecutive_failures: u32,
    /// The records folder itself is on a network drive (Settings warns).
    pub records_on_network: bool,
}

#[derive(Default)]
struct Runtime {
    last_attempt: Option<i64>,
    last_error: Option<String>,
    last_message: Option<String>,
    failures: u32,
    /// The launch check has been made (reset when backups are turned on).
    launched: bool,
    /// Last failure written to the log, and when.
    logged: Option<(String, i64)>,
}

#[derive(Default)]
pub struct Backup {
    rt: Mutex<Runtime>,
    /// A run is in progress (stays set while an abandoned run finishes).
    running: Arc<AtomicBool>,
    stop: AtomicBool,
}

/// Run `f` on its own thread, giving up after `limit` (a hung SMB call
/// can't be cancelled: its thread finishes on its own).
fn with_timeout<T: Send + 'static>(
    limit: Duration,
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(limit).unwrap_or_else(|_| {
        Err(format!(
            "The network folder did not answer within {} seconds",
            limit.as_secs()
        ))
    })
}

impl Backup {
    pub fn settings(st: &AppState) -> BackupSettings {
        BackupSettings::load(&st.records_dir())
    }

    pub fn status(&self, st: &AppState) -> BackupStatus {
        let s = Self::settings(st);
        let records_dir = st.records_dir();
        let state = BackupState::load(&st.data_dir);
        let rt = self.rt.lock().unwrap();
        let active = s.enabled && s.path().is_some();
        let now = now_ms();
        let next_run = active.then(|| {
            if rt.failures > 0 {
                rt.last_attempt.map_or(now, |t| t + backoff_ms(rt.failures))
            } else {
                match state.last_success {
                    None => now,
                    Some(t) if !rt.launched && stamps(&records_dir) != state.files => {
                        now.min(t + INTERVAL_MS)
                    }
                    Some(t) => t + INTERVAL_MS,
                }
            }
        });
        BackupStatus {
            enabled: s.enabled,
            network_path: s.network_path.clone(),
            bench: s.bench,
            last_success: state.last_success,
            last_attempt: rt.last_attempt,
            last_error: rt.last_error.clone(),
            last_message: rt.last_message.clone(),
            next_run,
            running: self.running.load(Ordering::SeqCst),
            consecutive_failures: rt.failures,
            records_on_network: is_network_path(&records_dir),
        }
    }

    pub fn emit(&self, app: &AppHandle) {
        let st = app.state::<AppState>();
        let _ = app.emit(events::BACKUP, self.status(&st));
    }

    /// Change the settings file; clears failures so the schedule starts afresh.
    pub fn update(
        &self,
        app: &AppHandle,
        f: impl FnOnce(&mut BackupSettings) -> Result<(), String>,
    ) -> Result<(), String> {
        let st = app.state::<AppState>();
        let dir = st.records_dir();
        let mut s = BackupSettings::load(&dir);
        f(&mut s)?;
        s.save(&dir)?;
        {
            let mut rt = self.rt.lock().unwrap();
            rt.failures = 0;
            rt.last_error = None;
            rt.logged = None;
            rt.launched = false;
        }
        self.emit(app);
        Ok(())
    }

    pub fn set_enabled(&self, app: &AppHandle, on: bool) -> Result<(), String> {
        self.update(app, |s| {
            s.enabled = on;
            Ok(())
        })?;
        logger::info("backup", if on { "Backups turned on" } else { "Backups turned off" });
        Ok(())
    }

    /// A new network path (or none). Clears the bench number, so one is
    /// assigned afresh there.
    pub fn set_path(&self, app: &AppHandle, path: Option<String>) -> Result<(), String> {
        let path = path.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
        self.update(app, |s| {
            s.network_path = path.clone();
            s.bench = None;
            Ok(())
        })?;
        logger::info(
            "backup",
            match &path {
                Some(p) => format!("Network folder set to {p}"),
                None => "Network folder cleared".into(),
            },
        );
        Ok(())
    }

    /// Use `bench-{n}`. Unless `force`, returns a warning (and changes
    /// nothing) when that folder holds another PC's backup.
    pub fn set_bench(&self, app: &AppHandle, n: u32, force: bool) -> Result<Option<String>, String> {
        if !(1..=MAX_BENCH).contains(&n) {
            return Err(format!("Bench number must be 1–{MAX_BENCH}."));
        }
        let st = app.state::<AppState>();
        let root = Self::settings(&st).path().ok_or("Choose a network folder first.")?;
        if !force {
            let bench = root.join(bench_name(n));
            let owner = with_timeout(CHECK_LIMIT, move || bench_owner(&FsDest, &bench))?;
            let here = computer_name();
            if let Some(o) = owner.filter(|o| !o.eq_ignore_ascii_case(&here)) {
                return Ok(Some(format!(
                    "{} already holds a backup from {o}. This PC's backups will replace it.",
                    bench_name(n)
                )));
            }
        }
        self.update(app, |s| {
            s.bench = Some(n);
            Ok(())
        })?;
        logger::info("backup", format!("This PC now backs up to {}", bench_name(n)));
        Ok(None)
    }

    /// Reachable and writable? Writes and deletes a test file in the network
    /// folder (not in a bench folder).
    pub fn test(&self, app: &AppHandle) -> Result<String, String> {
        let st = app.state::<AppState>();
        let root = Self::settings(&st).path().ok_or("Choose a network folder first.")?;
        let shown = root.display().to_string();
        with_timeout(CHECK_LIMIT, move || {
            let d = FsDest;
            d.check(&root)
                .map_err(|e| share_error(&format!("Network folder not reachable ({shown})"), &e))?;
            let probe = root.join(format!(".multi-stager-test-{}.tmp", computer_name()));
            let data = b"Multi-Stager backup test";
            d.write(&probe, data)
                .map_err(|e| share_error("Cannot write to the network folder", &e))?;
            let len = d.len(&probe);
            let _ = d.remove(&probe);
            match len {
                Ok(l) if l == data.len() as u64 => Ok(format!("{shown} is reachable and writable.")),
                Ok(l) => Err(format!("Test file came back with {l} bytes")),
                Err(e) => Err(share_error("Cannot read back the test file", &e)),
            }
        })
    }

    /// Start a run now (Back up now, or the scheduler). The result arrives
    /// as `state://backup`.
    pub fn start(&self, app: &AppHandle) -> Result<(), String> {
        let st = app.state::<AppState>();
        let s = Self::settings(&st);
        if !s.enabled {
            return Err("Turn on backups first.".into());
        }
        if s.path().is_none() {
            return Err("Choose a network folder first.".into());
        }
        if self.running.swap(true, Ordering::SeqCst) {
            return Err("A backup is already running.".into());
        }
        self.rt.lock().unwrap().last_attempt = Some(now_ms());
        self.emit(app);

        let app = app.clone();
        std::thread::spawn(move || {
            let st = app.state::<AppState>();
            let running = st.backup.running.clone();
            let abandoned = Arc::new(AtomicBool::new(false));
            let (tx, rx) = mpsc::channel();
            {
                let (app, abandoned, running) = (app.clone(), abandoned.clone(), running.clone());
                std::thread::spawn(move || {
                    let r = run_in_app(&app, &abandoned);
                    // Abandoned (or nobody listening): finish quietly.
                    if tx.send(r).is_err() || abandoned.load(Ordering::SeqCst) {
                        running.store(false, Ordering::SeqCst);
                        app.state::<AppState>().backup.emit(&app);
                    }
                });
            }
            let result = match rx.recv_timeout(RUN_LIMIT) {
                Ok(r) => Some(r),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    abandoned.store(true, Ordering::SeqCst);
                    match rx.try_recv() {
                        Ok(r) => Some(r),
                        Err(_) => {
                            // Keeps `running` set until the stuck thread ends.
                            st.backup.finish(
                                &app,
                                Err("Backup took more than 2 minutes and was abandoned \
                                     (network folder slow or not answering)"
                                    .into()),
                            );
                            None
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    Some(Err("Backup stopped unexpectedly".into()))
                }
            };
            if let Some(r) = result {
                running.store(false, Ordering::SeqCst);
                st.backup.finish(&app, r);
            }
        });
        Ok(())
    }

    /// Record a run's result, log it (repeated failures throttled), emit.
    fn finish(&self, app: &AppHandle, result: Result<Outcome, String>) {
        let now = now_ms();
        {
            let mut rt = self.rt.lock().unwrap();
            match &result {
                Ok(o) => {
                    let msg = o.message();
                    if rt.failures > 0 {
                        logger::info("backup", format!("{msg} (working again)"));
                    } else {
                        logger::info("backup", msg.clone());
                    }
                    rt.failures = 0;
                    rt.last_error = None;
                    rt.logged = None;
                    rt.last_message = Some(msg);
                }
                Err(e) => {
                    rt.failures += 1;
                    rt.last_error = Some(e.clone());
                    match &rt.logged {
                        Some((last, at)) if last == e => {
                            if now - at >= LOG_REPEAT_MS {
                                logger::warn(
                                    "backup",
                                    format!("Backup still failing ({} attempts): {e}", rt.failures),
                                );
                                rt.logged = Some((e.clone(), now));
                            }
                        }
                        _ => {
                            logger::warn("backup", format!("Backup failed: {e}"));
                            rt.logged = Some((e.clone(), now));
                        }
                    }
                }
            }
        }
        self.emit(app);
    }

    /// Scheduler check: start a run if one is due.
    fn tick(&self, app: &AppHandle) {
        let st = app.state::<AppState>();
        let s = Self::settings(&st);
        if !s.enabled || s.path().is_none() || self.running.load(Ordering::SeqCst) {
            return;
        }
        let state = BackupState::load(&st.data_dir);
        let due = {
            let mut rt = self.rt.lock().unwrap();
            let launch = !rt.launched;
            rt.launched = true;
            let changed = launch && stamps(&st.records_dir()) != state.files;
            is_due(now_ms(), rt.failures, rt.last_attempt, state.last_success, launch, changed)
        };
        if due {
            let _ = self.start(app);
        }
    }

    /// App exit: no new runs. A run in progress is not waited for.
    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn run_in_app(app: &AppHandle, abandoned: &AtomicBool) -> Result<Outcome, String> {
    let st = app.state::<AppState>();
    let records_dir = st.records_dir();
    let mut settings = BackupSettings::load(&records_dir);
    let meta = Meta::here(app.package_info().version.to_string());
    run_once(
        &records_dir,
        &st.data_dir,
        &mut settings,
        &FsDest,
        &AppSource(app),
        &meta,
        abandoned,
    )
}

/// One background thread: first check a minute after launch, then every
/// minute (plan §2.7).
pub fn start_scheduler(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(LAUNCH_DELAY);
        loop {
            let st = app.state::<AppState>();
            if st.backup.stop.load(Ordering::SeqCst) {
                return;
            }
            st.backup.tick(&app);
            std::thread::sleep(TICK);
        }
    });
}

/// A UNC path or a network drive letter (plan §3.4).
#[cfg(windows)]
pub fn is_network_path(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let s = path.to_string_lossy();
    if s.starts_with(r"\\?\UNC\") {
        return true;
    }
    if s.starts_with(r"\\") && !s.starts_with(r"\\?\") && !s.starts_with(r"\\.\") {
        return true;
    }
    let b = s.trim_start_matches(r"\\?\").as_bytes();
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        let root = format!("{}:\\", b[0] as char);
        let wide: Vec<u16> = std::ffi::OsStr::new(&root).encode_wide().chain(Some(0)).collect();
        // DRIVE_REMOTE = 4.
        return unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr()) } == 4;
    }
    false
}

#[cfg(not(windows))]
pub fn is_network_path(_path: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    const TRACKER: &str = crate::tracker::FILE_NAME;
    const DVR: &str = crate::dvr::RESULTS_FILE;

    /// The real file system with faults switched on by the test.
    #[derive(Default)]
    struct FakeDest {
        unreachable: AtomicBool,
        denied: AtomicBool,
        /// Copies allowed before every later copy fails (`None` = no limit).
        copies_left: Mutex<Option<usize>>,
        copies: AtomicUsize,
        /// Folders that appear (another PC) between `list_dirs` and `create_dir`.
        appear: Mutex<Vec<PathBuf>>,
    }

    impl FakeDest {
        fn gate(&self) -> io::Result<()> {
            if self.unreachable.load(Ordering::SeqCst) {
                return Err(io::Error::new(io::ErrorKind::NotFound, "network path was not found"));
            }
            Ok(())
        }
        fn write_gate(&self) -> io::Result<()> {
            self.gate()?;
            if self.denied.load(Ordering::SeqCst) {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Access is denied."));
            }
            Ok(())
        }
    }

    impl Dest for FakeDest {
        fn check(&self, dir: &Path) -> io::Result<()> {
            self.gate()?;
            FsDest.check(dir)
        }
        fn list_dirs(&self, dir: &Path) -> io::Result<Vec<String>> {
            self.gate()?;
            let v = FsDest.list_dirs(dir)?;
            for d in self.appear.lock().unwrap().drain(..) {
                fs::create_dir(d)?;
            }
            Ok(v)
        }
        fn create_dir(&self, dir: &Path) -> io::Result<()> {
            self.write_gate()?;
            FsDest.create_dir(dir)
        }
        fn exists(&self, path: &Path) -> io::Result<bool> {
            self.gate()?;
            FsDest.exists(path)
        }
        fn copy(&self, from: &Path, to: &Path) -> io::Result<u64> {
            self.write_gate()?;
            let mut left = self.copies_left.lock().unwrap();
            if let Some(n) = left.as_mut() {
                if *n == 0 {
                    // Leave a partial temp file, like a cable pulled mid-copy.
                    fs::write(to, b"partial")?;
                    return Err(io::Error::new(io::ErrorKind::BrokenPipe, "network name no longer available"));
                }
                *n -= 1;
            }
            self.copies.fetch_add(1, Ordering::SeqCst);
            FsDest.copy(from, to)
        }
        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            self.write_gate()?;
            FsDest.rename(from, to)
        }
        fn len(&self, path: &Path) -> io::Result<u64> {
            self.gate()?;
            FsDest.len(path)
        }
        fn write(&self, path: &Path, data: &[u8]) -> io::Result<()> {
            self.write_gate()?;
            FsDest.write(path, data)
        }
        fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
            self.gate()?;
            FsDest.read(path)
        }
        fn remove(&self, path: &Path) -> io::Result<()> {
            self.write_gate()?;
            FsDest.remove(path)
        }
    }

    /// Copies record files from a plain folder (no locks needed in tests).
    struct FolderSource(PathBuf);

    impl Source for FolderSource {
        fn snapshot(&self, to: &Path) -> Result<(), String> {
            for name in record_names() {
                let p = self.0.join(&name);
                if p.is_file() {
                    fs::copy(&p, to.join(&name)).map_err(|e| e.to_string())?;
                }
            }
            Ok(())
        }
    }

    struct Bench {
        _tmp: tempfile::TempDir,
        records: PathBuf,
        data: PathBuf,
        share: PathBuf,
        settings: BackupSettings,
        dest: FakeDest,
    }

    impl Bench {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let (records, data, share) =
                (tmp.path().join("records"), tmp.path().join("data"), tmp.path().join("share"));
            for d in [&records, &data, &share] {
                fs::create_dir_all(d).unwrap();
            }
            let settings = BackupSettings {
                enabled: true,
                network_path: Some(share.to_string_lossy().into_owned()),
                bench: None,
            };
            settings.save(&records).unwrap();
            Self { _tmp: tmp, records, data, share, settings, dest: FakeDest::default() }
        }

        /// Write `n` data rows to a record file (header + rows).
        fn rows(&self, name: &str, n: usize, tag: &str) {
            let mut text = String::from("Date Time,IMEI\r\n");
            for i in 0..n {
                text.push_str(&format!("{tag},{i:015}\r\n"));
            }
            fs::write(self.records.join(name), text).unwrap();
            // Make sure the modified time moves even on coarse clocks.
            std::thread::sleep(Duration::from_millis(15));
        }

        fn run(&mut self) -> Result<Outcome, String> {
            let meta = Meta { computer: "PC-TEST".into(), user: "tester".into(), version: "0".into() };
            run_once(
                &self.records,
                &self.data,
                &mut self.settings,
                &self.dest,
                &FolderSource(self.records.clone()),
                &meta,
                &AtomicBool::new(false),
            )
        }

        fn bench_dir(&self) -> PathBuf {
            self.share.join(bench_name(self.settings.bench.unwrap()))
        }

        fn share_files(&self) -> Vec<String> {
            let mut v: Vec<String> = fs::read_dir(self.bench_dir())
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            v.sort();
            v
        }

        fn share_rows(&self, name: &str) -> usize {
            count_rows(&self.bench_dir().join(name))
        }

        /// Rows of an entry in the zip on the share.
        fn zip_rows(&self, entry: &str) -> Option<usize> {
            let mut z = zip::ZipArchive::new(fs::File::open(self.bench_dir().join(ZIP_FILE)).unwrap()).unwrap();
            let mut f = z.by_name(entry).ok()?;
            let mut s = String::new();
            f.read_to_string(&mut s).unwrap();
            Some(s.lines().count() - 1)
        }

        fn zip_names(&self) -> Vec<String> {
            zip_names(&self.bench_dir().join(ZIP_FILE))
        }

        fn has_last(&self) -> bool {
            self.data.join(STAGING_DIR).join("last").join(TRACKER).is_file()
        }
    }

    fn three() -> Vec<String> {
        let mut v = vec![DVR.to_string(), ZIP_FILE.to_string(), TRACKER.to_string()];
        v.sort();
        v
    }

    #[test]
    fn first_run_uploads_three_files_and_assigns_bench_1() {
        let mut b = Bench::new();
        b.rows(TRACKER, 5, "a");
        let out = b.run().unwrap();
        assert!(matches!(out, Outcome::Uploaded { bench: 1, kept_zip: false, .. }));
        assert_eq!(BackupSettings::load(&b.records).bench, Some(1), "saved straight away");
        assert_eq!(b.share_files(), three());
        assert_eq!(b.share_rows(TRACKER), 5);
        // DVR never used: header-only CSV.
        assert_eq!(b.share_rows(DVR), 0);
        // No previous copy and no archives yet: only the info file.
        assert_eq!(b.zip_names(), vec![INFO_FILE.to_string()]);
        assert!(b.has_last());
    }

    #[test]
    fn nothing_changed_writes_nothing() {
        let mut b = Bench::new();
        b.rows(TRACKER, 5, "a");
        b.run().unwrap();
        let copies = b.dest.copies.load(Ordering::SeqCst);
        assert_eq!(b.run().unwrap(), Outcome::Unchanged { bench: 1 });
        assert_eq!(b.dest.copies.load(Ordering::SeqCst), copies);

        // A file deleted on the share: uploaded again even though nothing changed.
        fs::remove_file(b.bench_dir().join(DVR)).unwrap();
        assert!(matches!(b.run().unwrap(), Outcome::Uploaded { .. }));
        assert_eq!(b.share_files(), three());
    }

    #[test]
    fn changed_file_moves_previous_copy_into_zip() {
        let mut b = Bench::new();
        b.rows(TRACKER, 5, "a");
        b.run().unwrap();
        b.rows(TRACKER, 8, "b");
        b.run().unwrap();
        assert_eq!(b.share_rows(TRACKER), 8);
        assert_eq!(b.zip_rows(&format!("previous/{TRACKER}")), Some(5));
        assert_eq!(b.zip_rows(&format!("previous/{DVR}")), Some(0));
        assert_eq!(b.share_files(), three());
    }

    #[test]
    fn new_archive_lands_in_the_zip_not_as_an_extra_file() {
        let mut b = Bench::new();
        b.rows(TRACKER, 10, "a");
        b.run().unwrap();
        // Archiving: oldest rows to .1, fewer rows in the live file.
        b.rows("tracker_records.1.csv", 6, "a");
        b.rows(TRACKER, 4, "a");
        let out = b.run().unwrap();
        assert!(matches!(out, Outcome::Uploaded { kept_zip: false, .. }), "not a shrink: .1 changed");
        assert_eq!(b.share_files(), three());
        assert_eq!(b.zip_rows("tracker_records.1.csv"), Some(6));
        assert_eq!(b.zip_rows(&format!("previous/{TRACKER}")), Some(10));
    }

    #[test]
    fn rotated_archives_keep_at_most_four_in_the_zip() {
        let mut b = Bench::new();
        for n in ["tracker_records.1.csv", "tracker_records.2.csv", "dvr_records.1.csv", "dvr_records.2.csv"] {
            b.rows(n, 3, "old");
        }
        b.rows(TRACKER, 10, "a");
        b.rows(DVR, 10, "a");
        b.run().unwrap();
        // Rotation: .1 → .2 (old .2 deleted), new .1, live file shrinks.
        b.rows("tracker_records.2.csv", 3, "mid");
        b.rows("tracker_records.1.csv", 7, "new");
        b.rows(TRACKER, 2, "a");
        assert!(matches!(b.run().unwrap(), Outcome::Uploaded { kept_zip: false, .. }));
        let names = b.zip_names();
        assert_eq!(names.iter().filter(|n| !n.starts_with("previous/") && n.ends_with(".csv")).count(), 4);
        assert_eq!(b.zip_rows("tracker_records.1.csv"), Some(7));
        assert_eq!(b.share_files(), three());
    }

    #[test]
    fn records_shrinking_keeps_the_zip() {
        let mut b = Bench::new();
        b.rows(TRACKER, 5, "a");
        b.run().unwrap();
        b.rows(TRACKER, 9, "a");
        b.run().unwrap(); // zip: previous = 5 rows
        let zip_before = fs::read(b.bench_dir().join(ZIP_FILE)).unwrap();
        // Database → Clear: no archiving in between.
        b.rows(TRACKER, 0, "a");
        let out = b.run().unwrap();
        assert!(matches!(out, Outcome::Uploaded { kept_zip: true, .. }));
        assert!(out.message().contains("Records got smaller; backup zip kept"));
        assert_eq!(b.share_rows(TRACKER), 0, "the new CSVs are still uploaded");
        assert_eq!(fs::read(b.bench_dir().join(ZIP_FILE)).unwrap(), zip_before, "zip untouched");
        // last/ still has the larger copy, so the next zip holds it.
        assert_eq!(count_rows(&b.data.join(STAGING_DIR).join("last").join(TRACKER)), 9);
        b.rows(TRACKER, 1, "a");
        assert!(matches!(b.run().unwrap(), Outcome::Uploaded { kept_zip: false, .. }));
        assert_eq!(b.zip_rows(&format!("previous/{TRACKER}")), Some(9));
    }

    #[test]
    fn share_missing_fails_and_nothing_moves_on() {
        let mut b = Bench::new();
        b.rows(TRACKER, 5, "a");
        b.dest.unreachable.store(true, Ordering::SeqCst);
        let e = b.run().unwrap_err();
        assert!(e.contains("not reachable"), "{e}");
        assert!(!b.has_last());
        assert_eq!(BackupSettings::load(&b.records).bench, None, "no bench without contact");
        assert!(BackupState::load(&b.data).last_success.is_none());
        // Share back: the next run brings it up to date.
        b.dest.unreachable.store(false, Ordering::SeqCst);
        b.run().unwrap();
        assert_eq!(b.share_rows(TRACKER), 5);
    }

    #[test]
    fn share_failing_halfway_leaves_no_broken_files() {
        let mut b = Bench::new();
        b.rows(TRACKER, 5, "a");
        b.run().unwrap();
        b.rows(TRACKER, 7, "b");
        // Zip and DVR copy, then the cable is pulled.
        *b.dest.copies_left.lock().unwrap() = Some(2);
        let e = b.run().unwrap_err();
        assert!(e.contains(TRACKER), "{e}");
        // The tracker on the share is the previous complete one.
        assert_eq!(b.share_rows(TRACKER), 5);
        assert_eq!(count_rows(&b.data.join(STAGING_DIR).join("last").join(TRACKER)), 5, "last/ not moved on");
        // The next run redoes everything and overwrites the .tmp.
        *b.dest.copies_left.lock().unwrap() = None;
        b.run().unwrap();
        assert_eq!(b.share_rows(TRACKER), 7);
        assert_eq!(b.share_files(), three());
    }

    #[test]
    fn access_denied_is_reported() {
        let mut b = Bench::new();
        b.rows(TRACKER, 1, "a");
        b.dest.denied.store(true, Ordering::SeqCst);
        let e = b.run().unwrap_err();
        assert!(e.contains("access denied"), "{e}");
    }

    #[test]
    fn bench_numbers_fill_gaps() {
        let b = Bench::new();
        fs::create_dir(b.share.join("bench-1")).unwrap();
        fs::create_dir(b.share.join("BENCH-3")).unwrap();
        fs::create_dir(b.share.join("bench-x")).unwrap();
        assert_eq!(assign_bench(&b.dest, &b.share).unwrap(), 2);
        assert!(b.share.join("bench-2").is_dir());
        assert_eq!(assign_bench(&b.dest, &b.share).unwrap(), 4);
    }

    #[test]
    fn bench_race_takes_the_next_number() {
        let b = Bench::new();
        fs::create_dir(b.share.join("bench-1")).unwrap();
        // Another PC creates bench-2 after we listed the folder.
        b.dest.appear.lock().unwrap().push(b.share.join("bench-2"));
        assert_eq!(assign_bench(&b.dest, &b.share).unwrap(), 3);
    }

    #[test]
    fn missing_bench_folder_is_created_again_with_the_same_number() {
        let mut b = Bench::new();
        b.settings.bench = Some(7);
        b.rows(TRACKER, 2, "a");
        b.run().unwrap();
        assert!(b.share.join("bench-7").is_dir());
        fs::remove_dir_all(b.share.join("bench-7")).unwrap();
        b.rows(TRACKER, 3, "a");
        b.run().unwrap();
        assert_eq!(b.share_files(), three());
        assert_eq!(b.settings.bench, Some(7));
    }

    #[test]
    fn settings_follow_the_records_folder() {
        let a = tempfile::tempdir().unwrap();
        let c = tempfile::tempdir().unwrap();
        let s = BackupSettings { enabled: true, network_path: Some(r"\\srv\share".into()), bench: Some(3) };
        s.save(a.path()).unwrap();
        BackupSettings::copy_to(a.path(), c.path());
        assert_eq!(BackupSettings::load(c.path()), s);
        // Never overwrites the new folder's own settings.
        let other = BackupSettings { bench: Some(9), ..s.clone() };
        other.save(c.path()).unwrap();
        BackupSettings::copy_to(a.path(), c.path());
        assert_eq!(BackupSettings::load(c.path()).bench, Some(9));
        // Missing file = not set up.
        assert_eq!(BackupSettings::load(Path::new("/nonexistent")), BackupSettings::default());
    }

    #[test]
    fn bench_owner_is_read_from_the_zip() {
        let mut b = Bench::new();
        b.rows(TRACKER, 1, "a");
        b.run().unwrap();
        assert_eq!(bench_owner(&b.dest, &b.bench_dir()).unwrap().as_deref(), Some("PC-TEST"));
        assert_eq!(bench_owner(&b.dest, &b.share.join("bench-9")).unwrap(), None);
    }

    #[test]
    fn schedule_and_backoff() {
        let h = 60 * MINUTE_MS;
        let t0 = 1_000_000_000_000;
        // Never backed up: due.
        assert!(is_due(t0, 0, None, None, true, false));
        // Launch: only if something changed or the last success is old.
        assert!(!is_due(t0, 0, None, Some(t0 - h), true, false));
        assert!(is_due(t0, 0, None, Some(t0 - h), true, true));
        assert!(!is_due(t0, 0, None, Some(t0 - h), false, true), "after launch: every 4 h");
        assert!(is_due(t0, 0, None, Some(t0 - 4 * h), false, false));
        // Backoff: 5, 10, 20, then every 30 minutes.
        assert_eq!(
            (1..=6).map(|f| backoff_ms(f) / MINUTE_MS).collect::<Vec<_>>(),
            vec![5, 10, 20, 30, 30, 30]
        );
        assert!(!is_due(t0, 2, Some(t0 - 9 * MINUTE_MS), Some(t0 - 5 * h), false, true));
        assert!(is_due(t0, 2, Some(t0 - 10 * MINUTE_MS), None, false, false));
    }
}
