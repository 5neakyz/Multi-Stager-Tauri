//! Tracker CSV (doc 02 §11) — one row per IMEI, upgraded as the unit connects.
//!
//! Header and formats are byte-compatible with the Python app (open question 2:
//! other tools may read the file). Upsert rules, ported from
//! `Beryllium._record_tracker_state`:
//!
//! 1. No row for this IMEI → append.
//! 2. Row exists → overwrite it only if any of: Server Connection or GPRS went
//!    from not-`Connected` to `Connected`; GPS went from not-`TRUE` to `TRUE`;
//!    ICCID changed; Firmware or Personality file name changed; (new) FW
//!    Version, BT Name or Stage Result changed to a known value. Num Sats
//!    never triggers a rewrite: it is the count when the row was written.
//!    An overwrite keeps the old FW Version, BT Name and Stage Result / Time
//!    To Pass where the new row has none (`N/A`).
//! 3. Duplicate rows for the same IMEI are collapsed to the latest.
//!
//! The first nine columns are the Python app's, unchanged; the five after
//! them (FW Version … Time To Pass) are new, added at the end so tools that
//! read the old columns keep working. Rows written by older versions simply
//! have fewer columns (shown empty) until they are next rewritten.
//!
//! Fix S-5: the Firmware/Personality columns come from what was pushed to
//! *that device* in a successful run (passed in by the caller), not a global set.
//!
//! **Bounded size**: every update reads and rewrites the whole file, and the
//! Tracker view shows every row, so the live file must not grow forever. When
//! it passes [`MAX_ROWS`] the oldest rows are moved to `<name>.1.csv` beside
//! it, same header, leaving [`KEEP_ROWS`]. Like the log files, only two
//! archives are kept: when `.1` is full it becomes `.2` and the old `.2` is
//! deleted (see [`archive_oldest_with`]). A unit whose row was archived gets a
//! new row if it is seen again.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

use crate::parsing::fields::ScreenFields;

pub const HEADER: [&str; 14] = [
    "Date Time",
    "IMEI",
    "ICCID",
    "Firmware",
    "Personality",
    "Server IP",
    "Server Connection",
    "GPRS",
    "GPS",
    "FW Version",
    "BT Name",
    "Num Sats",
    "Stage Result",
    "Time To Pass",
];
const COL_FW_VERSION: usize = 9;
const COL_BT_NAME: usize = 10;
const COL_STAGE_RESULT: usize = 12;
const COL_TIME_TO_PASS: usize = 13;
/// Column index of Num Sats (ignored when deciding if a screen is new).
pub const COL_NUM_SATS: usize = 11;

pub const NA: &str = "N/A";
/// Default file name of the live tracker CSV.
pub const FILE_NAME: &str = "tracker_records.csv";
/// Its name before 1.7 (renamed so it isn't mistaken for a log file).
pub const OLD_FILE_NAME: &str = "tracker_log.csv";
/// Archive the oldest rows once the live file has more than this many.
/// About 50,000 rows ≈ 10 MB (~190 bytes a row).
pub const MAX_ROWS: usize = 50_000;
/// Rows left in the live file after archiving (headroom so archiving is rare).
pub const KEEP_ROWS: usize = 40_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerRow {
    pub date_time: String,
    pub imei: String,
    pub iccid: String,
    pub firmware: String,
    pub personality: String,
    pub server_ip: String,
    pub server_connection: String,
    pub gprs: String,
    pub gps: String,
    /// Firmware version read from the unit's screen.
    pub fw_version: String,
    pub bt_name: String,
    pub num_sats: String,
    /// `Passed`, `Staged`, `Failed`, `Cancelled` or `N/A`.
    pub stage_result: String,
    /// Seconds from the start of staging to all checks green.
    pub time_to_pass: String,
}

impl TrackerRow {
    fn from_record(r: &[String]) -> Self {
        let g = |i: usize| r.get(i).cloned().unwrap_or_default();
        Self {
            date_time: g(0),
            imei: g(1),
            iccid: g(2),
            firmware: g(3),
            personality: g(4),
            server_ip: g(5),
            server_connection: g(6),
            gprs: g(7),
            gps: g(8),
            fw_version: g(9),
            bt_name: g(10),
            num_sats: g(11),
            stage_result: g(12),
            time_to_pass: g(13),
        }
    }
}

/// What staging did to the unit, for the Stage Result / Time To Pass columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageInfo {
    pub result: String,
    pub time_to_pass_secs: Option<u64>,
}

/// Build a CSV record (without timestamp decisions) from parsed screen fields.
/// Returns `None` when the screen has no IMEI.
pub fn record_for(
    fields: &ScreenFields,
    firmware: Option<&str>,
    personality: Option<&str>,
    stage: Option<&StageInfo>,
    date_time: String,
) -> Option<Vec<String>> {
    let imei = fields.imei.clone()?;
    let v = |o: &Option<String>| o.clone().unwrap_or_else(|| NA.to_string());
    Some(vec![
        date_time,
        imei,
        v(&fields.iccid),
        firmware.unwrap_or(NA).to_string(),
        personality.unwrap_or(NA).to_string(),
        v(&fields.server_ip),
        v(&fields.server_connection),
        v(&fields.gprs),
        v(&fields.gps),
        v(&fields.fw_version),
        v(&fields.bt_name),
        v(&fields.num_sats),
        stage.map_or_else(|| NA.to_string(), |s| s.result.clone()),
        stage
            .and_then(|s| s.time_to_pass_secs)
            .map_or_else(|| NA.to_string(), |t| t.to_string()),
    ])
}

/// `row[c]` is a real value (not `N/A`, not missing).
fn known(row: &[String], c: usize) -> bool {
    row.get(c).is_some_and(|v| !v.trim().is_empty() && v.trim() != NA)
}

/// Apply the upsert rules to `rows` (data rows only, no header).
/// Returns true if the file needs rewriting.
pub fn upsert(rows: &mut Vec<Vec<String>>, row: Vec<String>) -> bool {
    let imei = &row[1];
    let matching: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.len() > 1 && &r[1] == imei)
        .map(|(i, _)| i)
        .collect();

    let Some(&current) = matching.last() else {
        rows.push(row);
        return true;
    };

    let prev = &rows[current];
    let col = |r: &Vec<String>, c: usize| r.get(c).map(|s| s.trim().to_string());
    let became_connected = [6usize, 7].iter().any(|&c| {
        prev.len() > c
            && col(prev, c).unwrap().to_lowercase() != "connected"
            && row[c].trim().to_lowercase() == "connected"
    });
    let became_true = prev.len() > 8
        && col(prev, 8).unwrap().to_uppercase() != "TRUE"
        && row[8].trim().to_uppercase() == "TRUE";
    let sim_changed = prev.len() > 2 && prev[2] != row[2];
    let files_changed = prev.len() > 4 && prev[3..5] != row[3..5];
    let learned = |c: usize| known(&row, c) && prev.get(c) != row.get(c);
    let unit_changed = learned(COL_FW_VERSION) || learned(COL_BT_NAME);
    let stage_changed = learned(COL_STAGE_RESULT) || learned(COL_TIME_TO_PASS);

    let mut write = false;
    if became_connected || became_true || sim_changed || files_changed || unit_changed || stage_changed
    {
        let mut row = row;
        // Keep what the old row knew and this screen doesn't.
        for c in [COL_FW_VERSION, COL_BT_NAME] {
            if !known(&row, c) && known(prev, c) {
                row[c] = prev[c].clone();
            }
        }
        if !known(&row, COL_STAGE_RESULT) && known(prev, COL_STAGE_RESULT) {
            row[COL_STAGE_RESULT] = prev[COL_STAGE_RESULT].clone();
            row[COL_TIME_TO_PASS] = prev.get(COL_TIME_TO_PASS).cloned().unwrap_or_default();
        }
        rows[current] = row;
        write = true;
    }
    if matching.len() > 1 {
        let drop: Vec<usize> = matching[..matching.len() - 1].to_vec();
        let mut i = 0;
        rows.retain(|_| {
            let keep = !drop.contains(&i);
            i += 1;
            keep
        });
        write = true;
    }
    write
}

/// The CSV file. All access is serialised through one mutex.
pub struct Tracker {
    path: Mutex<PathBuf>,
}

impl Tracker {
    pub fn new(path: PathBuf) -> Self {
        let t = Self {
            path: Mutex::new(path),
        };
        let _ = t.ensure();
        t
    }

    pub fn path(&self) -> PathBuf {
        self.path.lock().unwrap().clone()
    }

    pub fn set_path(&self, path: PathBuf) -> Result<(), String> {
        *self.path.lock().unwrap() = path;
        self.ensure()
    }

    fn ensure_at(path: &Path) -> Result<(), String> {
        let ok = fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false);
        if ok {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        write_records(path, &[])
    }

    pub fn ensure(&self) -> Result<(), String> {
        let path = self.path.lock().unwrap();
        Self::ensure_at(&path)
    }

    /// Upsert one record. Returns true if the file changed.
    pub fn record(&self, row: Vec<String>) -> Result<bool, String> {
        let path = self.path.lock().unwrap();
        Self::ensure_at(&path)?;
        let mut rows = read_records(&path)?;
        let changed = upsert(&mut rows, row);
        if changed {
            if rows.len() > MAX_ROWS {
                archive_oldest(&path, &mut rows, KEEP_ROWS)?;
            }
            write_records(&path, &rows)?;
        }
        Ok(changed)
    }

    pub fn rows(&self) -> Vec<TrackerRow> {
        let path = self.path.lock().unwrap();
        read_records(&path)
            .unwrap_or_default()
            .iter()
            .map(|r| TrackerRow::from_record(r))
            .collect()
    }

    pub fn clear(&self) -> Result<(), String> {
        let path = self.path.lock().unwrap();
        write_records(&path, &[])
    }

    /// Copy the live file and its archives into `dir` (records backup),
    /// holding the lock only for the copy.
    pub fn snapshot_to(&self, dir: &Path) -> Result<(), String> {
        let path = self.path.lock().unwrap();
        snapshot_csv(&path, dir)
    }

    pub fn export(&self, dest: &Path) -> Result<(), String> {
        let path = self.path.lock().unwrap();
        fs::copy(&*path, dest)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

/// Move a record CSV (`file_name`) and its archive files from `from` to
/// `to` (the records folder). Skipped when `to` already has the file, so
/// nothing is ever overwritten, and when the folders are the same.
pub fn migrate_csv(from: &Path, to: &Path, file_name: &str, source: &str) {
    let old = from.join(file_name);
    let new = to.join(file_name);
    if from == to || !old.is_file() || new.exists() || fs::create_dir_all(to).is_err() {
        return;
    }
    let stem = file_name.trim_end_matches(".csv");
    let mut files = vec![old];
    if let Ok(rd) = fs::read_dir(from) {
        files.extend(rd.flatten().map(|e| e.path()).filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| {
                    // `.1.csv`, `.2.csv`, and the `_archive_<stamp>.csv`
                    // files written before 1.7.
                    (n.starts_with(&format!("{stem}_archive_")) && n.ends_with(".csv"))
                        || (1..=ARCHIVES).any(|i| n == format!("{stem}.{i}.csv"))
                })
        }));
    }
    for src in files {
        let Some(name) = src.file_name() else { continue };
        let dest = to.join(name);
        if dest.exists() {
            continue;
        }
        // rename fails across drives: fall back to copy + delete.
        let moved = fs::rename(&src, &dest).is_ok()
            || (fs::copy(&src, &dest).is_ok() && fs::remove_file(&src).is_ok());
        if moved {
            crate::logger::info(source, format!("Moved {} to {}", src.display(), dest.display()));
        } else {
            crate::logger::warn(
                source,
                format!("Could not move {} to {}", src.display(), dest.display()),
            );
        }
    }
}

/// Rename a record CSV in `dir` from `old_name` to `new_name`, with its
/// archives (`.1.csv`, `.2.csv` and pre-1.7 `_archive_<stamp>.csv`). Skipped
/// when `new_name` already exists, so nothing is ever overwritten.
pub fn rename_csv(dir: &Path, old_name: &str, new_name: &str, source: &str) {
    let old = dir.join(old_name);
    if !old.is_file() || dir.join(new_name).exists() {
        return;
    }
    let old_stem = old_name.trim_end_matches(".csv");
    let new_stem = new_name.trim_end_matches(".csv");
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut moves: Vec<(PathBuf, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let rest = name.strip_prefix(old_stem)?;
            let ours = rest == ".csv"
                || (rest.starts_with("_archive_") && rest.ends_with(".csv"))
                || (1..=ARCHIVES).any(|i| rest == format!(".{i}.csv"));
            ours.then(|| (e.path(), dir.join(format!("{new_stem}{rest}"))))
        })
        .collect();
    // Live file last: if anything fails, the next start tries again.
    moves.sort_by_key(|(from, _)| from == &old);
    for (from, to) in moves {
        if to.exists() {
            continue;
        }
        match fs::rename(&from, &to) {
            Ok(()) => crate::logger::info(
                source,
                format!("Renamed {} to {}", from.display(), to.display()),
            ),
            Err(e) => crate::logger::warn(
                source,
                format!("Could not rename {} to {}: {e}", from.display(), to.display()),
            ),
        }
    }
}

/// Copy a record CSV and its archives (those that exist) into `dir`, under
/// their own names. The caller holds the file's lock.
pub(crate) fn snapshot_csv(path: &Path, dir: &Path) -> Result<(), String> {
    let files = std::iter::once(path.to_path_buf())
        .chain((1..=ARCHIVES).map(|i| archive_path(path, i)));
    for src in files.filter(|p| p.is_file()) {
        let name = src.file_name().ok_or("bad record file name")?;
        fs::copy(&src, dir.join(name))
            .map_err(|e| format!("Cannot copy {} for the backup: {e}", src.display()))?;
    }
    Ok(())
}

/// Archive files kept beside a record CSV, like the `.log.1` / `.log.2`
/// rotation of the log files.
pub const ARCHIVES: usize = 2;

/// `tracker_records.csv` → `tracker_records.1.csv` (`n` = 1) or `.2.csv`.
pub fn archive_path(path: &Path, n: usize) -> PathBuf {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("tracker_records");
    path.with_file_name(format!("{stem}.{n}.csv"))
}

/// Move all but the newest `keep` rows into the archive.
fn archive_oldest(path: &Path, rows: &mut Vec<Vec<String>>, keep: usize) -> Result<(), String> {
    archive_oldest_with(path, &HEADER, rows, keep, MAX_ROWS, "tracker")
}

/// [`archive_oldest`] for any CSV with `header` (also used by the DVR results).
///
/// The oldest rows are added to the end of `<name>.1.csv`. When that would
/// take it past `max` rows, the archives rotate first: `<name>.2.csv` is
/// deleted, `.1` becomes `.2`, and the rows start a new `.1`. So there are
/// never more than the live file and [`ARCHIVES`] archives, each up to `max`
/// rows.
pub(crate) fn archive_oldest_with(
    path: &Path,
    header: &[&str],
    rows: &mut Vec<Vec<String>>,
    keep: usize,
    max: usize,
    source: &str,
) -> Result<(), String> {
    let n = rows.len().saturating_sub(keep);
    if n == 0 {
        return Ok(());
    }
    let first = archive_path(path, 1);
    let mut archived = if first.is_file() { read_records(&first)? } else { Vec::new() };
    if !archived.is_empty() && archived.len() + n > max {
        rotate_archives(path)?;
        archived.clear();
    }
    archived.extend_from_slice(&rows[..n]);
    // Write the archive first (via a temp file, so a failure can't truncate
    // it): if that fails the live file is left untouched.
    let tmp = first.with_extension("csv.tmp");
    write_csv(&tmp, header, &archived)?;
    fs::rename(&tmp, &first).map_err(|e| e.to_string())?;
    rows.drain(..n);
    crate::logger::info(
        source,
        format!("{n} oldest rows archived to {}", first.display()),
    );
    Ok(())
}

/// `.1` → `.2` → … → deleted past [`ARCHIVES`].
fn rotate_archives(path: &Path) -> Result<(), String> {
    let last = archive_path(path, ARCHIVES);
    if last.exists() {
        fs::remove_file(&last).map_err(|e| format!("Cannot remove {}: {e}", last.display()))?;
    }
    for i in (1..ARCHIVES).rev() {
        let from = archive_path(path, i);
        if from.exists() {
            fs::rename(&from, archive_path(path, i + 1)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Data rows (header skipped).
pub(crate) fn read_records(path: &Path) -> Result<Vec<Vec<String>>, String> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_path(path)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (i, rec) in rdr.records().enumerate() {
        let rec = rec.map_err(|e| e.to_string())?;
        if i == 0 {
            continue; // header
        }
        out.push(rec.iter().map(|s| s.to_string()).collect());
    }
    Ok(out)
}

/// Header + rows, CRLF line endings like Python's `csv.writer`.
fn write_records(path: &Path, rows: &[Vec<String>]) -> Result<(), String> {
    write_csv(path, &HEADER, rows)
}

/// [`write_records`] for any CSV with `header`.
pub(crate) fn write_csv(path: &Path, header: &[&str], rows: &[Vec<String>]) -> Result<(), String> {
    let mut w = csv::WriterBuilder::new()
        .flexible(true)
        .terminator(csv::Terminator::CRLF)
        .from_path(path)
        .map_err(|e| e.to_string())?;
    w.write_record(header).map_err(|e| e.to_string())?;
    for r in rows {
        w.write_record(r).map_err(|e| e.to_string())?;
    }
    w.flush().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    //! Ports of `Multi-ML-1.0/tests/test_tracker_log.py`.
    use super::*;
    use crate::parsing::fields;

    fn screen(iccid: &str, conn: &str, gprs: &str, gps: &str, ip: &str) -> String {
        format!(
            "Production Test Screen\nIMEI: 123456789012345\nICCID: {iccid}\n\
SRVR: {ip} {conn}\nGPRS: {gprs}\nGPS Fix: {gps}\n"
        )
    }

    fn row(text: &str, firm: &str, pers: &str) -> Vec<String> {
        record_for(
            &fields::parse(text),
            Some(firm),
            Some(pers),
            None,
            "2026-12-11 10:00:00".into(),
        )
        .unwrap()
    }

    fn tracker() -> (tempfile::TempDir, Tracker) {
        let dir = tempfile::tempdir().unwrap();
        let t = Tracker::new(dir.path().join("tracker.csv"));
        (dir, t)
    }

    fn raw(t: &Tracker) -> Vec<Vec<String>> {
        let mut v = vec![HEADER.iter().map(|s| s.to_string()).collect()];
        v.extend(read_records(&t.path()).unwrap());
        v
    }

    #[test]
    fn same_imei_is_not_added_again_for_nonqualifying_changes() {
        let (_d, t) = tracker();
        t.record(row(
            &screen(
                "123456789012345678",
                "Not Connected",
                "Trying",
                "FALSE",
                "192.0.2.1",
            ),
            "firmware-v1.bin",
            "personality-v1.cfg",
        ))
        .unwrap();
        let original = raw(&t);
        t.record(row(
            &screen(
                "123456789012345678",
                "Not Connected",
                "Disabled",
                "FALSE",
                "192.0.2.2",
            ),
            "firmware-v1.bin",
            "personality-v1.cfg",
        ))
        .unwrap();
        assert_eq!(raw(&t), original);
        assert_eq!(original.len(), 2);
    }

    #[test]
    fn success_transition_updates_the_existing_imei_row() {
        let (_d, t) = tracker();
        t.record(row(
            &screen(
                "123456789012345678",
                "Not Connected",
                "Trying",
                "FALSE",
                "192.0.2.1",
            ),
            "f",
            "p",
        ))
        .unwrap();
        t.record(row(
            &screen(
                "123456789012345678",
                "Connected",
                "Connected",
                "TRUE",
                "192.0.2.1",
            ),
            "f",
            "p",
        ))
        .unwrap();
        let rows = raw(&t);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][6..9], ["Connected", "Connected", "TRUE"]);
    }

    #[test]
    fn sim_change_updates_the_existing_imei_row() {
        let (_d, t) = tracker();
        t.record(row(
            &screen(
                "123456789012345678",
                "Not Connected",
                "Trying",
                "FALSE",
                "192.0.2.1",
            ),
            "f",
            "p",
        ))
        .unwrap();
        t.record(row(
            &screen(
                "123456789012345679",
                "Not Connected",
                "Trying",
                "FALSE",
                "192.0.2.1",
            ),
            "f",
            "p",
        ))
        .unwrap();
        let rows = raw(&t);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][2], "123456789012345679");
    }

    #[test]
    fn file_change_updates_the_existing_imei_row() {
        let (_d, t) = tracker();
        let s = screen(
            "123456789012345678",
            "Not Connected",
            "Trying",
            "FALSE",
            "192.0.2.1",
        );
        t.record(row(&s, "firmware-v1.bin", "p")).unwrap();
        t.record(row(&s, "firmware-v2.bin", "p")).unwrap();
        let rows = raw(&t);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1][3], "firmware-v2.bin");
    }

    #[test]
    fn duplicate_rows_collapse_to_latest() {
        let mut rows = vec![
            vec!["t1".into(), "111".into(), "a".into()],
            vec!["t2".into(), "222".into(), "b".into()],
            vec!["t3".into(), "111".into(), "c".into()],
        ];
        let new = vec!["t4", "111", "c", "N/A", "N/A", "N/A", "N/A", "N/A", "N/A"]
            .into_iter()
            .map(String::from)
            .collect();
        assert!(upsert(&mut rows, new));
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][1], "222");
        assert_eq!(
            rows[1][0], "t3",
            "latest kept, not overwritten (no qualifying change)"
        );
    }

    #[test]
    fn oldest_rows_are_archived_past_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mk = |i: usize| {
            let mut r = vec![NA.to_string(); 9];
            r[1] = format!("{i:015}");
            r
        };
        let imeis = |p: &Path| -> Vec<String> {
            read_records(p).unwrap().into_iter().map(|r| r[1].clone()).collect()
        };
        let one = archive_path(&path, 1);
        let two = archive_path(&path, 2);
        assert_eq!(one.file_name().unwrap(), "tracker_records.1.csv");

        // 10 rows, keep 4: the 6 oldest go to .1.
        let mut rows: Vec<Vec<String>> = (0..10).map(mk).collect();
        archive_oldest_with(&path, &HEADER, &mut rows, 4, 10, "t").unwrap();
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0][1], format!("{:015}", 6)); // newest kept
        assert_eq!(imeis(&one).len(), 6);
        assert!(!two.exists());

        // 3 more fit in .1 (6 + 3 <= 10): appended, oldest first.
        let mut rows: Vec<Vec<String>> = (10..14).map(mk).collect();
        archive_oldest_with(&path, &HEADER, &mut rows, 1, 10, "t").unwrap();
        let a = imeis(&one);
        assert_eq!(a.len(), 9);
        assert_eq!(a[6], format!("{:015}", 10));

        // 2 more would pass 10: .1 becomes .2, a new .1 holds the 2.
        let mut rows: Vec<Vec<String>> = (20..23).map(mk).collect();
        archive_oldest_with(&path, &HEADER, &mut rows, 1, 10, "t").unwrap();
        assert_eq!(imeis(&two).len(), 9);
        assert_eq!(imeis(&one), vec![format!("{:015}", 20), format!("{:015}", 21)]);

        // Fill .1 and rotate again: the old .2 is deleted, never a .3.
        let mut rows: Vec<Vec<String>> = (30..40).map(mk).collect();
        archive_oldest_with(&path, &HEADER, &mut rows, 1, 10, "t").unwrap();
        assert_eq!(imeis(&two)[0], format!("{:015}", 20));
        assert_eq!(imeis(&one).len(), 9);
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names.len(), 2, "only .1 and .2 (live file not written here): {names:?}");
    }

    #[test]
    fn header_keeps_the_python_columns_first() {
        let (_d, t) = tracker();
        let text = fs::read_to_string(t.path()).unwrap();
        // The Python app's nine columns first, unchanged; the new ones after.
        assert_eq!(
            text,
            "Date Time,IMEI,ICCID,Firmware,Personality,Server IP,Server Connection,GPRS,GPS,\
             FW Version,BT Name,Num Sats,Stage Result,Time To Pass\r\n"
        );
    }

    #[test]
    fn screens_without_imei_are_ignored() {
        assert!(record_for(&fields::parse("Main Menu"), None, None, None, "x".into()).is_none());
    }

    #[test]
    fn migrate_moves_live_file_and_archives_without_overwriting() {
        let from = tempfile::tempdir().unwrap();
        let to = tempfile::tempdir().unwrap();
        fs::write(from.path().join(FILE_NAME), "old").unwrap();
        fs::write(from.path().join("tracker_records_archive_20260101-000000.csv"), "a").unwrap();
        fs::write(from.path().join("tracker_records.1.csv"), "b").unwrap();
        fs::write(from.path().join("settings.json"), "{}").unwrap();
        migrate_csv(from.path(), to.path(), FILE_NAME, "tracker");
        assert_eq!(fs::read_to_string(to.path().join(FILE_NAME)).unwrap(), "old");
        assert!(to.path().join("tracker_records_archive_20260101-000000.csv").exists());
        assert!(to.path().join("tracker_records.1.csv").exists());
        assert!(!from.path().join(FILE_NAME).exists());
        assert!(from.path().join("settings.json").exists());

        // A tracker already in the new folder is never overwritten.
        fs::write(from.path().join(FILE_NAME), "older").unwrap();
        migrate_csv(from.path(), to.path(), FILE_NAME, "tracker");
        assert_eq!(fs::read_to_string(to.path().join(FILE_NAME)).unwrap(), "old");
        assert!(from.path().join(FILE_NAME).exists());
    }

    #[test]
    fn old_names_are_renamed_with_their_archives() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        for n in ["tracker_log.csv", "tracker_log.1.csv", "tracker_log.2.csv",
                  "tracker_log_archive_20260101-000000.csv", "tracker_logbook.csv"] {
            fs::write(d.join(n), n).unwrap();
        }
        rename_csv(d, OLD_FILE_NAME, FILE_NAME, "t");
        assert_eq!(fs::read_to_string(d.join(FILE_NAME)).unwrap(), "tracker_log.csv");
        assert_eq!(fs::read_to_string(d.join("tracker_records.2.csv")).unwrap(), "tracker_log.2.csv");
        assert!(d.join("tracker_records.1.csv").exists());
        assert!(d.join("tracker_records_archive_20260101-000000.csv").exists());
        assert!(!d.join(OLD_FILE_NAME).exists());
        assert!(d.join("tracker_logbook.csv").exists(), "other files untouched");

        // Never overwrites: with both names present, nothing moves.
        fs::write(d.join(OLD_FILE_NAME), "old").unwrap();
        rename_csv(d, OLD_FILE_NAME, FILE_NAME, "t");
        assert_eq!(fs::read_to_string(d.join(OLD_FILE_NAME)).unwrap(), "old");
        assert_eq!(fs::read_to_string(d.join(FILE_NAME)).unwrap(), "tracker_log.csv");
    }

    fn staged(result: &str, secs: Option<u64>) -> StageInfo {
        StageInfo { result: result.into(), time_to_pass_secs: secs }
    }

    #[test]
    fn new_columns_are_written() {
        let text = format!(
            "{}Ver : 24.5.2.1\nBT name : SG14-012345\nNum Sats :17\n",
            screen("123456789012345678", "Connected", "Connected", "TRUE", "192.0.2.1")
        );
        let r = record_for(&fields::parse(&text), None, None, Some(&staged("Passed", Some(312))), "t".into())
            .unwrap();
        assert_eq!(r.len(), HEADER.len());
        assert_eq!(&r[9..], ["24.5.2.1", "SG14-012345", "17", "Passed", "312"]);
        let none = record_for(&fields::parse(&text), None, None, None, "t".into()).unwrap();
        assert_eq!(&none[12..], ["N/A", "N/A"]);
    }

    #[test]
    fn stage_result_rewrites_the_row_and_survives_later_screens() {
        let text = screen("123456789012345678", "Not Connected", "Trying", "FALSE", "192.0.2.1");
        let f = fields::parse(&text);
        let mut rows = Vec::new();
        let rec = |stage: Option<&StageInfo>| record_for(&f, None, None, stage, "t".into()).unwrap();
        assert!(upsert(&mut rows, rec(Some(&staged("Staged", None)))));
        // Same screen, now passed: rewritten.
        assert!(upsert(&mut rows, rec(Some(&staged("Passed", Some(95))))));
        assert_eq!(&rows[0][12..], ["Passed", "95"]);
        // A screen with no stage info changes nothing...
        assert!(!upsert(&mut rows, rec(None)));
        // ...and when another column rewrites the row, the result is kept.
        let mut sats = f.clone();
        sats.gps = Some("TRUE".into());
        sats.num_sats = Some("9".into());
        assert!(upsert(&mut rows, record_for(&sats, None, None, None, "t2".into()).unwrap()));
        assert_eq!(&rows[0][11..], ["9", "Passed", "95"]);
    }

    #[test]
    fn num_sats_alone_does_not_rewrite() {
        let mut f = fields::parse(&screen("123456789012345678", "Connected", "Connected", "TRUE", "192.0.2.1"));
        let mut rows = Vec::new();
        f.num_sats = Some("3".into());
        assert!(upsert(&mut rows, record_for(&f, None, None, None, "t".into()).unwrap()));
        f.num_sats = Some("12".into());
        assert!(!upsert(&mut rows, record_for(&f, None, None, None, "t".into()).unwrap()));
    }

    #[test]
    fn old_nine_column_rows_are_read() {
        let r = TrackerRow::from_record(&["t".into(), "1".into()]);
        assert_eq!((r.stage_result.as_str(), r.fw_version.as_str()), ("", ""));
    }
}
