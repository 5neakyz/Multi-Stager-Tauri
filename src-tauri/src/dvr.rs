//! DVR monitor (Settings → Dev → Enable DVR monitor): parks a unit on its
//! **DVR Commissioning** screen (`ESC 9 e o`) and records what the unit
//! reports about its DVR over time. Plan: `docs/plans/dvr-monitor.md`.
//!
//! * The actor parses every complete DVR frame ([`crate::parsing::dvr`]) and
//!   reports it through `DeviceEvents::dvr_screen` → [`DvrMonitor::on_snapshot`].
//! * One thread per monitored port ([`run_loop`]) opens the screen once and
//!   then just listens: the screen redraws itself every second. It only sends
//!   keys again when frames stop for [`DVR_REENTER`] with the power ON, always
//!   `ESC` + a confirmed `Main Menu` first, never a bare key (single keys on
//!   the DVR screen are live DVR commands).
//! * Changes (ignoring the `Last Server Connection` counter) go to the view and
//!   to `<log folder>/dvr-monitor.log`, one file shared by every port and
//!   session (each line names its port; each session starts with a header).
//!   It rotates like every log ([`logger::RotatingFile`]).
//! * Each power-on (and the start of monitoring) opens a pass window of
//!   [`DVR_PASS_WINDOW`]. This is the **production** check
//!   (`docs/plans/dvr-production-test.md`): it passes when one frame shows
//!   `Connected`, a storage capacity (`1000GB`, `4000GB`) and no storage or
//!   hardware fault ([`BLOCKING_FAULTS`]). Cameras are shown but not judged:
//!   they are tested in service.
//! * Each PASS is recorded in `<records folder>/dvr_records.csv`, one row per DVR
//!   MAC (the DVR is the unit under test; the tracker is the bench's fixture).
//! * The keys are locked while monitoring (single keys on the DVR screen are
//!   live DVR commands). The operator can unlock them to commission or
//!   decommission; while unlocked the monitor sends no keys of its own.
//!
//! The word "tracker" is never used here: in this app it means the staging record.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::device::{DeviceHandle, DeviceState};
use crate::events;
use crate::logger::{self, RotatingFile};
use crate::parsing::dvr::{self as parse, DvrSnapshot, FaultInfo};
use crate::protocol::commands::{self, CommandId};
use crate::protocol::timing::*;
use crate::state::AppState;

/// The DVR monitor log, in the log folder.
pub const LOG_FILE: &str = "dvr-monitor.log";
/// Sub-folder of the log folder that held the per-session logs and the
/// results CSV up to v1.6 (the CSV is moved to the records folder at start-up).
pub const OLD_DIR_NAME: &str = "dvr";
/// The results CSV (one row per passed DVR), in the records folder.
pub const RESULTS_FILE: &str = "dvr_records.csv";
/// Its name before 1.7 (renamed so it isn't mistaken for a log file).
pub const OLD_RESULTS_FILE: &str = "dvr_log.csv";
/// Archive the oldest result rows past this many, leaving `RESULTS_KEEP`.
/// About 60,000 rows ≈ 10 MB (~170 bytes a row).
const RESULTS_MAX: usize = 60_000;
const RESULTS_KEEP: usize = 48_000;
/// Fault codes that fail the production check: hardware (10 Ethernet short,
/// 254 no external power) and storage (41 corrupt, 240 absent/faulty).
/// Camera (20, 21, 40, 100, 200) and host (110–112) faults don't.
pub const BLOCKING_FAULTS: [u32; 4] = [10, 41, 240, 254];
/// Change lines kept per port for the view.
const CHANGE_LIMIT: usize = 500;
/// How often the monitoring loop looks at its port.
const LOOP_POLL: Duration = Duration::from_millis(200);
const ESC: u8 = 0x1B;

// ---- views (state://dvr, dvr://change) -----------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DvrPhase {
    Idle,
    Entering,
    Watching,
    Paused,
    Error,
}

/// The pass check of one power-on (or of the start of monitoring).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckView {
    /// `cycle 4`, `power on`, `monitoring start`.
    pub label: String,
    /// `None` while the window is open.
    pub passed: Option<bool>,
    /// `after 41 s` / the failure reason.
    pub text: String,
    /// Unix ms when the window closes.
    pub ends_at: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrView {
    pub port: String,
    pub monitoring: bool,
    /// Capture once: stops after the first snapshot.
    pub once: bool,
    pub phase: DvrPhase,
    pub message: String,
    pub error: bool,
    pub imei: Option<String>,
    pub snapshot: Option<DvrSnapshot>,
    /// What the snapshot's fault code means.
    pub fault: Option<FaultInfo>,
    /// Unix ms of the last snapshot.
    pub last_at: Option<i64>,
    /// Unix ms of the first snapshot that passed the checks this power-on.
    pub first_ok_at: Option<i64>,
    /// The log being written (`dvr-monitor.log`) while monitoring.
    pub file: Option<String>,
    /// Typed keys reach the unit while monitoring (the operator unlocked them).
    pub unlocked: bool,
    /// Bench power: `None` = not known (no power cycle seen).
    pub power: Option<bool>,
    pub cycle: Option<u32>,
    pub check: Option<CheckView>,
    /// The DVR or its screen has been silent for over 5 min with the power ON.
    pub gap_alarm: bool,
    /// After this long without a frame the view shows the time in amber.
    pub stale_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Info,
    Change,
    Power,
    Gap,
    Pass,
    Fail,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrChange {
    pub seq: u64,
    pub port: String,
    /// `14:27:38`.
    pub time: String,
    pub kind: ChangeKind,
    pub lines: Vec<String>,
}

// ---- change detection ---------------------------------------------------------------------

fn row(label: &str, text: impl AsRef<str>) -> String {
    format!("{label:<14} {}", text.as_ref())
}

fn opt(v: &Option<String>) -> &str {
    v.as_deref().unwrap_or("(blank)")
}

fn battery_text(s: &DvrSnapshot) -> String {
    match &s.battery {
        Some(b) => {
            let mut t = format!("0x{}", b.code);
            if let Some(mv) = b.mv {
                t.push_str(&format!(" {mv}mV"));
            }
            if let Some(state) = &b.state {
                t.push_str(&format!(" ({state})"));
            }
            t
        }
        None => "(none)".into(),
    }
}

fn camera_text(c: &parse::DvrCamera) -> String {
    if !c.detected {
        return "not detected".into();
    }
    format!(
        "STATUS {} ERR {}{}",
        c.status.as_deref().unwrap_or("?"),
        c.err.as_deref().unwrap_or("?"),
        if c.ok() {
            " (OK)"
        } else if c.pending() {
            " (pending)"
        } else {
            " (fault)"
        }
    )
}

/// One-line summary for the first snapshot.
pub fn summary(s: &DvrSnapshot) -> String {
    let fault = s
        .fault_code()
        .map(parse::describe_fault)
        .unwrap_or_else(|| "?".into());
    if !s.connected() {
        return format!("No DVR connected · fault {fault}");
    }
    format!(
        "Connected · storage {} · {}/{} cameras OK · fault {fault} · F/W {}",
        opt(&s.storage),
        s.ok_count(),
        s.detected_count(),
        opt(&s.fw_version)
    )
}

/// Field-by-field differences, ignoring `last_server_secs`. One line each.
pub fn diff(old: &DvrSnapshot, new: &DvrSnapshot) -> Vec<String> {
    let mut out = Vec::new();
    let mut simple = |label: &str, a: &Option<String>, b: &Option<String>| {
        if a != b {
            out.push(row(label, format!("{} → {}", opt(a), opt(b))));
        }
    };
    simple("DVR MAC", &old.mac, &new.mac);
    simple("F/W Version", &old.fw_version, &new.fw_version);
    simple("Analog hub", &old.analog_hub, &new.analog_hub);
    simple("Storage", &old.storage, &new.storage);
    simple("Vehicle ID", &old.vehicle_id, &new.vehicle_id);
    if old.dvr_type != new.dvr_type {
        let t = |v: &Option<(u32, String)>| match v {
            Some((n, l)) => format!("{n} ({l})"),
            None => "(none)".into(),
        };
        out.push(row("DVR Type", format!("{} → {}", t(&old.dvr_type), t(&new.dvr_type))));
    }

    // Status: flags added / removed, else the code.
    let flags = |s: &DvrSnapshot| s.status.as_ref().map(|x| x.flags.clone()).unwrap_or_default();
    let (fa, fb) = (flags(old), flags(new));
    let mut parts: Vec<String> = fb
        .iter()
        .filter(|f| !fa.contains(f))
        .map(|f| format!("+ {f}"))
        .collect();
    parts.extend(fa.iter().filter(|f| !fb.contains(f)).map(|f| format!("- {f}")));
    let code = |s: &DvrSnapshot| s.status.as_ref().map(|x| x.code.clone());
    if code(old) != code(new) {
        parts.push(format!(
            "code 0x{} → 0x{}",
            code(old).unwrap_or_default(),
            code(new).unwrap_or_default()
        ));
    }
    if !parts.is_empty() {
        out.push(row("DVR Status", parts.join(", ")));
    }

    if old.battery != new.battery {
        out.push(row("Battery", format!("{} → {}", battery_text(old), battery_text(new))));
    }

    if old.fault_code() != new.fault_code() {
        let a = old.fault_code().map(|c| c.to_string()).unwrap_or("?".into());
        let text = match new.fault_code() {
            None => format!("{a} → ? (no fault line)"),
            Some(b) => {
                let info = parse::fault_info(b);
                let what = if info.name.is_empty() || info.name == "unknown" {
                    info.meaning
                } else {
                    format!("{}: {}", info.name, info.meaning)
                };
                // Only the highest code is shown: a lower one appearing as a
                // higher clears was there all along.
                if old.fault_code().is_some_and(|o| o > b) && b != 0 {
                    format!("{a} → {b}, now showing {b} ({what})")
                } else {
                    format!("{a} → {b} ({what})")
                }
            }
        };
        out.push(row("Fault Code", text));
    }

    for (i, nc) in new.cameras.iter().enumerate() {
        let label = format!("Camera {}", nc.pos);
        let Some(oc) = old.cameras.get(i).filter(|o| o.pos == nc.pos) else {
            out.push(row(&label, camera_text(nc)));
            continue;
        };
        if oc == nc {
            continue;
        }
        let text = match (oc.detected, nc.detected) {
            (false, true) => format!(
                "detected, {} (UID {})",
                camera_text(nc),
                opt(&nc.uid)
            ),
            (true, false) => format!("not detected (was {})", camera_text(oc)),
            (false, false) => continue,
            (true, true) => {
                let mut p = Vec::new();
                if oc.uid != nc.uid {
                    p.push(format!("UID {} → {}", opt(&oc.uid), opt(&nc.uid)));
                }
                if oc.status != nc.status {
                    p.push(format!("STATUS {} → {}", opt(&oc.status), opt(&nc.status)));
                }
                if oc.err != nc.err {
                    p.push(format!("ERR {} → {}", opt(&oc.err), opt(&nc.err)));
                }
                if oc.model != nc.model {
                    p.push(format!("model {} → {}", opt(&oc.model), opt(&nc.model)));
                }
                let mut t = p.join(", ");
                if oc.ok() != nc.ok() {
                    t.push_str(if nc.ok() { " (now OK)" } else { " (now fault)" });
                }
                t
            }
        };
        out.push(row(&label, text));
    }
    out
}

/// Why a snapshot doesn't pass the production check (`None` = it passes):
/// `Connected`, a storage capacity, and no [`BLOCKING_FAULTS`]. Cameras are
/// not judged.
pub fn fail_reason(s: &DvrSnapshot) -> Option<String> {
    if !s.connected() {
        return Some("DVR not connected".into());
    }
    if let Some(code) = s.fault_code()
        && BLOCKING_FAULTS.contains(&code)
    {
        return Some(format!("fault {code} {}", parse::fault_info(code).meaning));
    }
    if s.storage_gb().is_none() {
        return Some(format!("storage not reported ({})", s.storage.as_deref().unwrap_or("no Storage line")));
    }
    None
}

// ---- results CSV (one row per passed DVR) ---------------------------------------------

pub const RESULTS_HEADER: [&str; 15] = [
    "Date Time",
    "DVR MAC",
    "IMEI",
    "DVR Type",
    "DVR F/W",
    "Storage",
    "Analog Hub",
    "Battery",
    "Fault Code",
    "Cameras OK",
    "Supply V",
    "Supply A",
    "Time To Pass",
    "Check",
    "Port",
];
const COL_MAC: usize = 1;
/// A new pass for a known MAC replaces its row only if one of these changed
/// (IMEI, type, F/W, storage), so a soak doesn't rewrite it every cycle.
const RESULT_KEY_COLS: [usize; 4] = [2, 3, 4, 5];

/// What a PASS records besides the snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct PassInfo {
    /// `monitoring start`, `cycle 4`.
    pub label: String,
    pub secs: u64,
}

pub fn result_row(
    date_time: &str,
    port: &str,
    imei: Option<&str>,
    s: &DvrSnapshot,
    pass: &PassInfo,
    supply: Option<&crate::power::Reading>,
) -> Vec<String> {
    let o = |x: &Option<String>| x.clone().unwrap_or_default();
    vec![
        date_time.to_string(),
        o(&s.mac),
        imei.unwrap_or("").to_string(),
        s.dvr_type
            .as_ref()
            .map(|(n, l)| format!("{n} ({l})"))
            .unwrap_or_default(),
        o(&s.fw_version),
        o(&s.storage),
        o(&s.analog_hub),
        s.battery
            .as_ref()
            .map(|b| {
                let mv = b.mv.map(|m| format!("{m}mV")).unwrap_or_default();
                format!("{mv} {}", b.state.as_deref().unwrap_or("")).trim().to_string()
            })
            .unwrap_or_default(),
        s.fault_code().map(parse::describe_fault).unwrap_or_default(),
        format!("{}/{}", s.ok_count(), s.detected_count()),
        supply.map(|r| r.volts()).unwrap_or_default(),
        supply.map(|r| r.amps()).unwrap_or_default(),
        pass.secs.to_string(),
        pass.label.clone(),
        port.to_string(),
    ]
}

/// Upsert by DVR MAC (rules above), collapsing duplicates to the latest.
/// Returns true if the file needs rewriting.
pub fn upsert_result(rows: &mut Vec<Vec<String>>, row: Vec<String>) -> bool {
    let mac = row[COL_MAC].clone();
    let matching: Vec<usize> = if mac.is_empty() {
        Vec::new()
    } else {
        rows.iter()
            .enumerate()
            .filter(|(_, r)| r.get(COL_MAC) == Some(&mac))
            .map(|(i, _)| i)
            .collect()
    };
    let Some(&current) = matching.last() else {
        rows.push(row);
        return true;
    };
    let changed = RESULT_KEY_COLS
        .iter()
        .any(|&c| rows[current].get(c) != row.get(c));
    let mut write = false;
    if changed {
        rows[current] = row;
        write = true;
    }
    if matching.len() > 1 {
        let drop = &matching[..matching.len() - 1];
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

/// One row of `dvr_records.csv` for the Database view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrResultRow {
    pub date_time: String,
    pub dvr_mac: String,
    pub imei: String,
    pub dvr_type: String,
    pub dvr_fw: String,
    pub storage: String,
    pub analog_hub: String,
    pub battery: String,
    pub fault_code: String,
    pub cameras_ok: String,
    pub supply_v: String,
    pub supply_a: String,
    pub time_to_pass: String,
    pub check: String,
    pub port: String,
}

impl DvrResultRow {
    fn from_record(r: &[String]) -> Self {
        let g = |i: usize| r.get(i).cloned().unwrap_or_default();
        Self {
            date_time: g(0),
            dvr_mac: g(1),
            imei: g(2),
            dvr_type: g(3),
            dvr_fw: g(4),
            storage: g(5),
            analog_hub: g(6),
            battery: g(7),
            fault_code: g(8),
            cameras_ok: g(9),
            supply_v: g(10),
            supply_a: g(11),
            time_to_pass: g(12),
            check: g(13),
            port: g(14),
        }
    }
}

/// The results CSV for the Database view (`state://dvr-results`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrResults {
    pub path: String,
    pub rows: Vec<DvrResultRow>,
}

/// Read, upsert, archive if needed and rewrite `path`. Returns whether it changed.
fn record_result(path: &Path, row: Vec<String>) -> Result<bool, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut rows = if path.is_file() {
        crate::tracker::read_records(path)?
    } else {
        Vec::new()
    };
    if !upsert_result(&mut rows, row) {
        return Ok(false);
    }
    if rows.len() > RESULTS_MAX {
        crate::tracker::archive_oldest_with(
            path,
            &RESULTS_HEADER,
            &mut rows,
            RESULTS_KEEP,
            RESULTS_MAX,
            "dvr",
        )?;
    }
    crate::tracker::write_csv(path, &RESULTS_HEADER, &rows)?;
    Ok(true)
}

// ---- per-port state (pure: returns records, no I/O) ------------------------------------

/// Something to write: change lines for the view and the `.log`, optionally
/// a frame dump, and for a PASS a row in the results CSV.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub kind: ChangeKind,
    pub lines: Vec<String>,
    pub frame: Option<String>,
    /// A PASS: record the current snapshot in `dvr_records.csv`.
    pub pass: Option<PassInfo>,
}

impl Record {
    fn lines(kind: ChangeKind, lines: Vec<String>) -> Self {
        Self {
            kind,
            lines,
            frame: None,
            pass: None,
        }
    }
    fn line(kind: ChangeKind, line: String) -> Self {
        Self::lines(kind, vec![line])
    }
}

/// Boot milestones, seconds after the window opened.
#[derive(Debug, Clone, Default, PartialEq)]
struct Milestones {
    screen: Option<u64>,
    connected: Option<u64>,
    storage: Option<u64>,
    cameras: Option<(u64, usize)>,
    fault0: Option<u64>,
}

#[derive(Debug, Clone)]
struct Window {
    label: String,
    start: Instant,
    ends_at_ms: i64,
    /// Opened by POWER ON: boot timings are meaningful.
    power_on: bool,
    milestones: Milestones,
    /// Times fault 20/21 appeared (normal while cameras come up).
    transient: u32,
    last_fault: Option<u32>,
    verdict: Option<(bool, String)>,
    first_ok_ms: Option<i64>,
}

impl Window {
    fn new(label: String, now: Instant, wall_ms: i64, power_on: bool) -> Self {
        Self {
            label,
            start: now,
            ends_at_ms: wall_ms + DVR_PASS_WINDOW.as_millis() as i64,
            power_on,
            milestones: Milestones::default(),
            transient: 0,
            last_fault: None,
            verdict: None,
            first_ok_ms: None,
        }
    }

    fn timings(&self) -> String {
        let m = &self.milestones;
        let s = |v: Option<u64>| v.map(|n| format!("{n} s")).unwrap_or("—".into());
        let mut t = format!(
            "screen {} · Connected {} · storage {} · {} · fault 0 at {}",
            s(m.screen),
            s(m.connected),
            s(m.storage),
            match m.cameras {
                Some((secs, n)) => format!("{n}/{n} cameras {secs} s"),
                None => "cameras —".into(),
            },
            s(m.fault0)
        );
        if self.transient > 0 {
            t.push_str(&format!(" · fault 20/21 seen {}×", self.transient));
        }
        t
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GapKind {
    /// No DVR frames from the unit.
    Screen,
    /// Frames arrive, but without `Connected`.
    Dvr,
}

#[derive(Debug, Clone)]
struct Gap {
    kind: GapKind,
    started: Instant,
    started_wall: String,
    alarmed: bool,
}

#[derive(Default)]
pub struct Port {
    monitoring: bool,
    once: bool,
    stop: Option<Arc<AtomicBool>>,
    phase: Option<DvrPhase>,
    message: String,
    error: bool,
    imei: Option<String>,
    last: Option<DvrSnapshot>,
    last_at: Option<Instant>,
    last_at_ms: Option<i64>,
    /// Last snapshot written to the files.
    recorded: Option<DvrSnapshot>,
    log: Option<PathBuf>,
    window: Option<Window>,
    /// Typed keys reach the unit; the monitor sends none of its own.
    unlocked: bool,
    gap: Option<Gap>,
    gap_alarm: bool,
    /// Write the full frame with the next snapshot (first, after power-on).
    dump_next: bool,
    changes: VecDeque<DvrChange>,
    last_emit: Option<Instant>,
}

impl Port {
    fn fresh_session(&mut self, now: Instant, wall_ms: i64, power: Option<bool>) {
        self.recorded = None;
        self.unlocked = false;
        self.gap = None;
        self.gap_alarm = false;
        self.dump_next = true;
        self.last = None;
        self.last_at = None;
        self.last_at_ms = None;
        // With the power known to be OFF, the window opens at POWER ON.
        self.window = (power != Some(false))
            .then(|| Window::new("monitoring start".into(), now, wall_ms, false));
    }

    /// A new frame while monitoring.
    pub fn on_snapshot(
        &mut self,
        snap: &DvrSnapshot,
        screen: &str,
        now: Instant,
        wall: DateTime<Local>,
    ) -> Vec<Record> {
        let mut out = Vec::new();
        let wall_ms = wall.timestamp_millis();

        // Gaps close.
        if let Some(g) = &self.gap {
            let back = match g.kind {
                GapKind::Screen => true,
                GapKind::Dvr => snap.connected(),
            };
            if back {
                let secs = now.duration_since(g.started).as_secs();
                let what = match g.kind {
                    GapKind::Screen => "DVR screen back",
                    GapKind::Dvr => "DVR back",
                };
                out.push(Record::line(ChangeKind::Gap, format!("{what} after {secs} s")));
                self.gap = None;
                self.gap_alarm = false;
            }
        }
        // The DVR stops answering while the unit keeps drawing the screen
        // (power loss, its 24-hour reboot): a gap, not a failure.
        if self.gap.is_none()
            && self.recorded.as_ref().is_some_and(|r| r.connected())
            && !snap.connected()
        {
            out.push(Record::line(
                ChangeKind::Gap,
                format!("DVR not answering (gap started {})", wall.format("%H:%M:%S")),
            ));
            self.gap = Some(Gap {
                kind: GapKind::Dvr,
                started: now,
                started_wall: wall.format("%H:%M:%S").to_string(),
                alarmed: false,
            });
        }

        // Changes → files.
        let frame = self.dump_next.then(|| parse::render_frame(screen));
        self.dump_next = false;
        match &self.recorded {
            None => {
                let mut r = Record::line(ChangeKind::Change, row("First snapshot", summary(snap)));
                r.frame = frame;
                out.push(r);
                self.recorded = Some(snap.clone());
            }
            Some(old) => {
                // Fast path: a redraw that only ticked the counter.
                let lines = if old.same_as(snap) { Vec::new() } else { diff(old, snap) };
                if !lines.is_empty() {
                    let mut r = Record::lines(ChangeKind::Change, lines);
                    r.frame = frame;
                    out.push(r);
                    self.recorded = Some(snap.clone());
                } else if let Some(f) = frame {
                    let mut r = Record::lines(ChangeKind::Info, vec![]);
                    r.frame = Some(f);
                    out.push(r);
                }
            }
        }

        // Pass check for this power-on.
        if let Some(w) = self.window.as_mut()
            && w.verdict.is_none()
        {
            let secs = now.duration_since(w.start).as_secs();
            let m = &mut w.milestones;
            m.screen.get_or_insert(secs);
            if snap.connected() {
                m.connected.get_or_insert(secs);
            }
            if snap.connected() && snap.storage_gb().is_some() {
                m.storage.get_or_insert(secs);
            }
            if snap.detected_count() > 0 && snap.all_detected_ok() {
                m.cameras.get_or_insert((secs, snap.detected_count()));
            }
            // Fault 0 means nothing without a DVR (no DVR shows 0 too).
            if snap.connected() && snap.fault_code() == Some(0) {
                m.fault0.get_or_insert(secs);
            }
            let code = snap.fault_code();
            if matches!(code, Some(20 | 21)) && code != w.last_fault {
                w.transient += 1;
            }
            w.last_fault = code;
            if fail_reason(snap).is_none() {
                let text = format!("after {secs} s");
                w.verdict = Some((true, text.clone()));
                w.first_ok_ms = Some(wall_ms);
                let mut lines = vec![row(
                    "PASS",
                    format!(
                        "{} · storage {} · cameras {}/{} OK, not judged ({text})",
                        w.label,
                        opt(&snap.storage),
                        snap.ok_count(),
                        snap.detected_count()
                    ),
                )];
                if w.power_on {
                    lines.push(row("Boot timings", w.timings()));
                }
                let mut r = Record::lines(ChangeKind::Pass, lines);
                r.pass = Some(PassInfo {
                    label: w.label.clone(),
                    secs,
                });
                out.push(r);
            }
        }

        self.last = Some(snap.clone());
        self.last_at = Some(now);
        self.last_at_ms = Some(wall_ms);
        out
    }

    /// Time-driven checks: pass window expiry, screen gaps, the 5 min alarm.
    pub fn tick(&mut self, now: Instant, wall: DateTime<Local>, power: Option<bool>) -> Vec<Record> {
        let mut out = Vec::new();
        if let Some(w) = self.window.as_mut()
            && w.verdict.is_none()
            && now.duration_since(w.start) >= DVR_PASS_WINDOW
        {
            let reason = match &self.last {
                Some(s) => fail_reason(s).unwrap_or_else(|| "checks never all passed in one frame".into()),
                None => "no DVR screen seen".into(),
            };
            out.push(self_fail(w, &reason));
        }

        let age = self.last_at.map(|t| now.duration_since(t));
        if self.gap.is_none()
            && let Some(age) = age
            && age >= DVR_REENTER
        {
            let started = self.last_at.unwrap_or(now);
            let since = wall - chrono::Duration::from_std(age).unwrap_or_default();
            out.push(Record::line(
                ChangeKind::Gap,
                format!(
                    "No DVR screen from the unit (gap started {})",
                    since.format("%H:%M:%S")
                ),
            ));
            self.gap = Some(Gap {
                kind: GapKind::Screen,
                started,
                started_wall: since.format("%H:%M:%S").to_string(),
                alarmed: false,
            });
        }
        // Silence with the power OFF is expected; with it ON (or unknown) for
        // more than 5 min it is marked red.
        if let Some(g) = self.gap.as_mut()
            && !g.alarmed
            && power != Some(false)
            && now.duration_since(g.started) >= DVR_GAP_ALARM
        {
            g.alarmed = true;
            self.gap_alarm = true;
            let what = match g.kind {
                GapKind::Screen => "No DVR screen",
                GapKind::Dvr => "DVR not answering",
            };
            out.push(Record::line(
                ChangeKind::Fail,
                format!(
                    "{what} for over {} min with the power ON (since {})",
                    DVR_GAP_ALARM.as_secs() / 60,
                    g.started_wall
                ),
            ));
        }
        out
    }

    /// Bench power switched. `cycle` = the cycle the phase belongs to.
    pub fn power_phase(&mut self, on: bool, cycle: Option<u32>, now: Instant, wall_ms: i64) -> Vec<Record> {
        let mut out = Vec::new();
        let label = match cycle {
            Some(n) => format!("cycle {n}"),
            None => "power on".into(),
        };
        if let Some(w) = self.window.as_mut()
            && w.verdict.is_none()
            && !on
        {
            out.push(self_fail(w, "power OFF before the checks passed"));
        }
        let marker = format!(
            "── POWER {} {}──",
            if on { "ON " } else { "OFF" },
            cycle.map(|n| format!("(cycle {n}) ")).unwrap_or_default()
        );
        let mut lines = vec![marker];
        if !on {
            lines.push("DVR shutdown and silence expected until power ON".into());
        }
        out.push(Record::lines(ChangeKind::Power, lines));
        if on {
            self.window = Some(Window::new(label, now, wall_ms, true));
            self.dump_next = true;
            self.gap_alarm = false;
            if let Some(g) = self.gap.as_mut() {
                // Measure the next alarm from power ON.
                g.started = now;
                g.alarmed = false;
            }
        }
        out
    }

    fn view(&self, port: &str, power: Option<bool>, cycle: Option<u32>) -> DvrView {
        DvrView {
            port: port.to_string(),
            monitoring: self.monitoring,
            once: self.once,
            phase: self.phase.unwrap_or(DvrPhase::Idle),
            message: self.message.clone(),
            error: self.error,
            imei: self.imei.clone(),
            fault: self
                .last
                .as_ref()
                .and_then(|s| s.fault_code())
                .map(parse::fault_info),
            snapshot: self.last.clone(),
            last_at: self.last_at_ms,
            first_ok_at: self.window.as_ref().and_then(|w| w.first_ok_ms),
            file: self.log.as_ref().map(|p| p.to_string_lossy().into_owned()),
            unlocked: self.unlocked,
            power,
            cycle,
            check: self.window.as_ref().map(|w| CheckView {
                label: w.label.clone(),
                passed: w.verdict.as_ref().map(|v| v.0),
                text: match &w.verdict {
                    Some((_, t)) => t.clone(),
                    None => "waiting".into(),
                },
                ends_at: w.ends_at_ms,
            }),
            gap_alarm: self.gap_alarm,
            stale_ms: DVR_STALE.as_millis() as u64,
        }
    }
}

fn self_fail(w: &mut Window, reason: &str) -> Record {
    w.verdict = Some((false, reason.to_string()));
    let mut lines = vec![row("FAIL", format!("{} · {reason}", w.label))];
    if w.power_on {
        lines.push(row("Boot timings", w.timings()));
    }
    Record::lines(ChangeKind::Fail, lines)
}

// ---- the monitor (state in AppState) -----------------------------------------------------

#[derive(Default)]
struct Inner {
    ports: HashMap<String, Port>,
    /// Bench power as last switched by the Power Supply view / cycle.
    power: Option<bool>,
    cycle: Option<u32>,
    /// Bumped on every power change (the loops reset their back-off).
    power_gen: u64,
}

#[derive(Default)]
pub struct DvrMonitor {
    inner: Mutex<Inner>,
    seq: AtomicU64,
    /// `dvr-monitor.log`, shared by every port.
    log: Mutex<RotatingFile>,
    /// One "cannot write" warning per log path.
    write_warned: Mutex<Vec<PathBuf>>,
    /// Serialises read-modify-write of the results CSV.
    results: Mutex<()>,
}

/// `<log folder>/dvr-monitor.log`.
pub fn log_path(app: &AppHandle) -> PathBuf {
    logger::dir()
        .unwrap_or_else(|| app.state::<AppState>().data_dir.clone())
        .join(LOG_FILE)
}

impl DvrMonitor {
    pub fn views(&self) -> Vec<DvrView> {
        let inner = self.inner.lock().unwrap();
        let mut v: Vec<DvrView> = inner
            .ports
            .iter()
            .map(|(port, p)| p.view(port, inner.power, inner.cycle))
            .collect();
        v.sort_by_key(|x| crate::serial::ports::sort_key(&x.port));
        v
    }

    /// Every port's change lines, oldest first.
    pub fn changes(&self) -> Vec<DvrChange> {
        let inner = self.inner.lock().unwrap();
        let mut all: Vec<DvrChange> = inner
            .ports
            .values()
            .flat_map(|p| p.changes.iter().cloned())
            .collect();
        all.sort_by_key(|c| c.seq);
        all
    }

    pub fn emit(&self, app: &AppHandle) {
        let _ = app.emit(events::DVR, self.views());
    }

    pub fn is_monitoring(&self, port: &str) -> bool {
        self.inner
            .lock()
            .unwrap()
            .ports
            .get(port)
            .is_some_and(|p| p.monitoring)
    }

    /// Monitored with the keys locked: operator input must not reach it.
    pub fn is_locked(&self, port: &str) -> bool {
        self.inner
            .lock()
            .unwrap()
            .ports
            .get(port)
            .is_some_and(|p| p.monitoring && !p.unlocked)
    }

    /// Monitored with the keys unlocked.
    pub fn is_unlocked(&self, port: &str) -> bool {
        self.inner
            .lock()
            .unwrap()
            .ports
            .get(port)
            .is_some_and(|p| p.monitoring && p.unlocked)
    }

    pub fn any_monitoring(&self) -> bool {
        self.inner.lock().unwrap().ports.values().any(|p| p.monitoring)
    }

    fn power_off(&self) -> bool {
        self.inner.lock().unwrap().power == Some(false)
    }

    fn power_gen(&self) -> u64 {
        self.inner.lock().unwrap().power_gen
    }

    fn last_at(&self, port: &str) -> Option<Instant> {
        self.inner.lock().unwrap().ports.get(port).and_then(|p| p.last_at)
    }

    /// The last DVR frame seen on `port` (monitored or not) and when it came.
    pub fn latest(&self, port: &str) -> Option<(DvrSnapshot, Instant)> {
        let inner = self.inner.lock().unwrap();
        let p = inner.ports.get(port)?;
        Some((p.last.clone()?, p.last_at?))
    }

    fn imei(&self, port: &str) -> Option<String> {
        self.inner.lock().unwrap().ports.get(port).and_then(|p| p.imei.clone())
    }

    fn has_recorded(&self, port: &str) -> bool {
        self.inner
            .lock()
            .unwrap()
            .ports
            .get(port)
            .is_some_and(|p| p.recorded.is_some())
    }

    /// Write `records` for `port` (files + view) and send the change events.
    fn apply(&self, app: &AppHandle, port: &str, p: &mut Port, records: Vec<Record>, wall: DateTime<Local>) {
        let time = wall.format("%H:%M:%S").to_string();
        let stamp = wall.format("%Y-%m-%d %H:%M:%S").to_string();
        for r in records {
            let mut lines = r.lines;
            // A PASS: the snapshot that passed is `last` (set before apply).
            if let (Some(pass), Some(snap)) = (&r.pass, p.last.clone()) {
                lines.extend(self.save_result(app, &stamp, port, p, &snap, pass));
            }
            if let Some(log) = &p.log {
                let mut text = String::new();
                for l in &lines {
                    text.push_str(&format!("{stamp}  {port}  {l}\n"));
                }
                if let Some(frame) = &r.frame {
                    text.push_str(&format!("{stamp}  {port}  Screen:\n"));
                    for l in frame.lines() {
                        text.push_str(&format!("    | {l}\n"));
                    }
                }
                self.append(log, &text);
            }
            if lines.is_empty() {
                continue;
            }
            let change = DvrChange {
                seq: self.seq.fetch_add(1, Ordering::Relaxed),
                port: port.to_string(),
                time: time.clone(),
                kind: r.kind,
                lines,
            };
            if matches!(r.kind, ChangeKind::Pass | ChangeKind::Fail) {
                logger::info(port, format!("DVR monitor: {}", change.lines.join(" · ")));
            }
            let _ = app.emit(events::DVR_CHANGE, &change);
            p.changes.push_back(change);
            while p.changes.len() > CHANGE_LIMIT {
                p.changes.pop_front();
            }
        }
    }

    /// Record a PASS in the results CSV. Returns lines for the timeline
    /// (the supply reading, where it was saved).
    fn save_result(
        &self,
        app: &AppHandle,
        stamp: &str,
        port: &str,
        p: &Port,
        snap: &DvrSnapshot,
        pass: &PassInfo,
    ) -> Vec<String> {
        let st = app.state::<AppState>();
        let reading = st.power.view().reading.filter(|r| r.is_fresh());
        let mut out = Vec::new();
        if let Some(r) = &reading {
            out.push(row("Supply", format!("{} V · {} A", r.volts(), r.amps())));
        }
        let path = Self::results_path(app);
        let result = {
            let _g = self.results.lock().unwrap();
            record_result(
                &path,
                result_row(stamp, port, p.imei.as_deref(), snap, pass, reading.as_ref()),
            )
        };
        match result {
            Ok(true) => {
                self.emit_results(app);
                out.push(row("Saved", format!("{RESULTS_FILE} (DVR {})", opt(&snap.mac))))
            }
            Ok(false) => out.push(row("Saved", format!("{RESULTS_FILE}: already has this DVR, unchanged"))),
            Err(e) => {
                logger::warn("dvr", format!("Cannot write {}: {e}", path.display()));
                out.push(row("Not saved", format!("cannot write {}: {e}", path.display())));
            }
        }
        out
    }

    fn append(&self, path: &Path, text: &str) {
        let r = {
            let mut log = self.log.lock().unwrap();
            log.set_path(path.to_path_buf());
            log.write(text)
        };
        if let Err(e) = r {
            let mut warned = self.write_warned.lock().unwrap();
            if !warned.iter().any(|p| p == path) {
                warned.push(path.to_path_buf());
                logger::warn("dvr", format!("Cannot write {}: {e}", path.display()));
            }
        }
    }

    /// A DVR frame from the actor (only while the setting is on).
    pub fn on_snapshot(&self, app: &AppHandle, port: &str, snap: &DvrSnapshot, screen: &str) {
        let now = Instant::now();
        let wall = Local::now();
        let emit = {
            let mut inner = self.inner.lock().unwrap();
            let mut p = inner.ports.remove(port).unwrap_or_default();
            let mut changed = false;
            // Until the session is open (IMEI read first) frames only update the view.
            if p.monitoring && p.log.is_some() {
                let records = p.on_snapshot(snap, screen, now, wall);
                changed = !records.is_empty();
                self.apply(app, port, &mut p, records, wall);
            } else {
                p.last = Some(snap.clone());
                p.last_at = Some(now);
                p.last_at_ms = Some(wall.timestamp_millis());
            }
            let emit = changed || p.last_emit.is_none_or(|t| now.duration_since(t) >= DVR_EMIT_INTERVAL);
            if emit {
                p.last_emit = Some(now);
            }
            inner.ports.insert(port.to_string(), p);
            emit
        };
        if emit {
            self.emit(app);
        }
    }

    /// Time-driven checks for one port. Returns the age of the last snapshot.
    fn tick(&self, app: &AppHandle, port: &str) -> Option<Duration> {
        let now = Instant::now();
        let wall = Local::now();
        let (age, changed) = {
            let mut inner = self.inner.lock().unwrap();
            let power = inner.power;
            let mut p = inner.ports.remove(port)?;
            let records = if p.monitoring && p.log.is_some() { p.tick(now, wall, power) } else { vec![] };
            let changed = !records.is_empty();
            self.apply(app, port, &mut p, records, wall);
            let age = p.last_at.map(|t| now.duration_since(t));
            inner.ports.insert(port.to_string(), p);
            (age, changed)
        };
        if changed {
            self.emit(app);
        }
        age
    }

    /// Bench power switched (Power Supply view or cycle). `cycle` = the cycle
    /// this phase belongs to, when a cycle is running.
    pub fn power_phase(&self, app: &AppHandle, on: bool, cycle: Option<u32>) {
        let now = Instant::now();
        let wall = Local::now();
        {
            let mut inner = self.inner.lock().unwrap();
            inner.power = Some(on);
            inner.cycle = cycle;
            inner.power_gen += 1;
            let ports: Vec<String> = inner
                .ports
                .iter()
                .filter(|(_, p)| p.monitoring)
                .map(|(k, _)| k.clone())
                .collect();
            for port in ports {
                let mut p = inner.ports.remove(&port).unwrap_or_default();
                let records = p.power_phase(on, cycle, now, wall.timestamp_millis());
                self.apply(app, &port, &mut p, records, wall);
                inner.ports.insert(port, p);
            }
        }
        self.emit(app);
    }

    fn set_phase(&self, app: &AppHandle, port: &str, phase: DvrPhase, message: &str, error: bool) {
        {
            let mut inner = self.inner.lock().unwrap();
            let p = inner.ports.entry(port.to_string()).or_default();
            if p.phase == Some(phase) && p.message == message && p.error == error {
                return;
            }
            p.phase = Some(phase);
            p.message = message.to_string();
            p.error = error;
        }
        self.emit(app);
    }

    /// Start monitoring `ports` (`once`: record one snapshot and stop).
    pub fn start(&self, app: &AppHandle, ports: &[String], once: bool) -> Result<(), String> {
        let st = app.state::<AppState>();
        if !st.settings.lock().unwrap().dvr_monitor {
            return Err("Enable the DVR monitor in Settings → Dev first.".into());
        }
        if st.run_active.load(Ordering::Relaxed) {
            return Err("The DVR monitor can't start during a run or auto stage.".into());
        }
        if ports.is_empty() {
            return Err("Choose a port to monitor.".into());
        }
        let mut handles = Vec::new();
        for port in ports {
            let h = st
                .devices
                .handle(port)
                .ok_or_else(|| format!("{port} is not connected."))?;
            if h.state() != DeviceState::Ready {
                return Err(format!("{port} isn't ready (it must show its main menu first)."));
            }
            if self.is_monitoring(port) {
                return Err(format!("{port} is already being monitored."));
            }
            handles.push(h);
        }
        let log = log_path(app);
        let version = app.package_info().version.to_string();
        for h in handles {
            self.start_one(app, &h, once, &log, &version);
        }
        self.emit(app);
        Ok(())
    }

    fn start_one(&self, app: &AppHandle, h: &DeviceHandle, once: bool, log: &Path, version: &str) {
        let port = h.port.clone();
        let imei = h.shared.lock().unwrap().fields.imei.clone();
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut inner = self.inner.lock().unwrap();
            let p = inner.ports.entry(port.clone()).or_default();
            p.monitoring = true;
            p.once = once;
            p.stop = Some(stop.clone());
            p.phase = Some(DvrPhase::Entering);
            p.message = "Starting…".into();
            p.error = false;
            p.imei = imei;
            p.unlocked = false;
            // The session is opened by the loop, once the IMEI is known.
            p.log = None;
        }
        let app2 = app.clone();
        let log = log.to_path_buf();
        let version = version.to_string();
        std::thread::spawn(move || run_loop(app2, port, stop, once, log, version));
    }

    /// Start a session in the DVR log (a header line, then the changes) and
    /// start recording. Called by the loop before it opens the DVR screen.
    fn open_session(&self, app: &AppHandle, port: &str, imei: Option<String>, once: bool, log: &Path, version: &str) {
        let now = Instant::now();
        let wall = Local::now();
        self.append(
            log,
            &format!(
                "{}  {port}  ════ DVR monitor session{} — Multi-Stager {version}, IMEI {}, results: {}\n",
                wall.format("%Y-%m-%d %H:%M:%S"),
                if once { " (capture once)" } else { "" },
                imei.as_deref().unwrap_or("unknown"),
                Self::results_path(app).display()
            ),
        );
        let log = log.to_path_buf();
        {
            let mut inner = self.inner.lock().unwrap();
            let power = inner.power;
            let Some(mut p) = inner.ports.remove(port) else {
                return;
            };
            // Stopped while the IMEI was being read.
            if !p.monitoring {
                inner.ports.insert(port.to_string(), p);
                return;
            }
            p.imei = imei.clone();
            p.log = Some(log.clone());
            p.fresh_session(now, wall.timestamp_millis(), power);
            let started = Record::line(
                ChangeKind::Info,
                format!(
                    "{} (IMEI {})",
                    if once { "Capture once" } else { "Monitoring started" },
                    imei.as_deref().unwrap_or("unknown")
                ),
            );
            self.apply(app, port, &mut p, vec![started], wall);
            inner.ports.insert(port.to_string(), p);
        }
        logger::info(
            port,
            format!(
                "DVR monitor {} → {}",
                if once { "capture once" } else { "started" },
                log.display()
            ),
        );
        self.emit(app);
    }

    /// Lock or unlock operator keys on a monitored port.
    pub fn set_unlocked(&self, app: &AppHandle, port: &str, unlocked: bool) -> Result<(), String> {
        let wall = Local::now();
        {
            let mut inner = self.inner.lock().unwrap();
            let Some(mut p) = inner.ports.remove(port) else {
                return Err(format!("{port} isn't being monitored."));
            };
            if !p.monitoring || p.unlocked == unlocked {
                let monitoring = p.monitoring;
                inner.ports.insert(port.to_string(), p);
                return if monitoring { Ok(()) } else { Err(format!("{port} isn't being monitored.")) };
            }
            p.unlocked = unlocked;
            let text = if unlocked {
                "Keys unlocked by the operator: typed keys go to the DVR screen; the monitor won't re-open it"
            } else {
                "Keys locked again"
            };
            self.apply(app, port, &mut p, vec![Record::line(ChangeKind::Info, text.into())], wall);
            inner.ports.insert(port.to_string(), p);
        }
        logger::info(
            port,
            format!("DVR monitor: keys {}", if unlocked { "unlocked" } else { "locked" }),
        );
        self.emit(app);
        Ok(())
    }

    /// Keys the operator typed to an unlocked port (for the session log).
    pub fn note_input(&self, app: &AppHandle, port: &str, keys: &str) {
        let wall = Local::now();
        let mut inner = self.inner.lock().unwrap();
        let Some(mut p) = inner.ports.remove(port) else {
            return;
        };
        if p.monitoring && p.unlocked {
            self.apply(app, port, &mut p, vec![Record::line(ChangeKind::Info, format!("Keys typed: {keys}"))], wall);
        }
        inner.ports.insert(port.to_string(), p);
    }

    /// Stop monitoring (all ports when `None`). Units are sent `ESC`, so they
    /// are left at the main menu, not on the DVR screen.
    pub fn stop(&self, app: &AppHandle, ports: Option<&[String]>, why: &str) -> usize {
        let st = app.state::<AppState>();
        let wall = Local::now();
        let stopped: Vec<String> = {
            let mut inner = self.inner.lock().unwrap();
            let names: Vec<String> = inner
                .ports
                .iter()
                .filter(|(k, p)| p.monitoring && ports.is_none_or(|l| l.contains(k)))
                .map(|(k, _)| k.clone())
                .collect();
            for port in &names {
                let mut p = inner.ports.remove(port).unwrap_or_default();
                if let Some(s) = p.stop.take() {
                    s.store(true, Ordering::Relaxed);
                }
                p.monitoring = false;
                p.unlocked = false;
                p.phase = Some(DvrPhase::Idle);
                p.message = format!("Stopped: {why}");
                p.error = false;
                self.apply(app, port, &mut p, vec![Record::line(ChangeKind::Info, format!("Monitoring stopped ({why})"))], wall);
                inner.ports.insert(port.clone(), p);
            }
            names
        };
        for port in &stopped {
            if let Some(h) = st.devices.handle(port)
                && h.state() != DeviceState::Staging
            {
                let _ = h.write_nowait(&[ESC], Duration::ZERO);
            }
            logger::info(port, format!("DVR monitor stopped ({why})"));
        }
        if !stopped.is_empty() {
            self.emit(app);
        }
        stopped.len()
    }

    /// The loop ended on its own (error, disconnect, capture done).
    fn finish(&self, app: &AppHandle, port: &str, stop: &Arc<AtomicBool>, phase: DvrPhase, message: &str, error: bool) {
        let wall = Local::now();
        {
            let mut inner = self.inner.lock().unwrap();
            let Some(mut p) = inner.ports.remove(port) else {
                return;
            };
            // A newer session owns the port: leave it alone.
            if p.stop.as_ref().is_some_and(|s| Arc::ptr_eq(s, stop)) {
                p.stop = None;
                p.monitoring = false;
                p.unlocked = false;
                p.phase = Some(phase);
                p.message = message.to_string();
                p.error = error;
                let kind = if error { ChangeKind::Fail } else { ChangeKind::Info };
                self.apply(app, port, &mut p, vec![Record::line(kind, message.to_string())], wall);
            }
            inner.ports.insert(port.to_string(), p);
        }
        if error {
            logger::error(port, format!("DVR monitor: {message}"));
        } else {
            logger::info(port, format!("DVR monitor: {message}"));
        }
        self.emit(app);
    }

    /// `<records folder>/dvr_records.csv`.
    pub fn results_path(app: &AppHandle) -> PathBuf {
        app.state::<AppState>().records_dir().join(RESULTS_FILE)
    }

    /// The results CSV's rows (empty if it doesn't exist yet).
    pub fn results(&self, app: &AppHandle) -> DvrResults {
        let path = Self::results_path(app);
        let rows = {
            let _g = self.results.lock().unwrap();
            if path.is_file() {
                crate::tracker::read_records(&path).unwrap_or_default()
            } else {
                Vec::new()
            }
        };
        DvrResults {
            path: path.to_string_lossy().into_owned(),
            rows: rows.iter().map(|r| DvrResultRow::from_record(r)).collect(),
        }
    }

    pub fn emit_results(&self, app: &AppHandle) {
        let _ = app.emit(events::DVR_RESULTS, self.results(app));
    }

    /// Create the results CSV (header only) if it doesn't exist, so it can be opened.
    pub fn ensure_results_file(&self, app: &AppHandle) -> Result<PathBuf, String> {
        let path = Self::results_path(app);
        let _g = self.results.lock().unwrap();
        if !path.is_file() {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            crate::tracker::write_csv(&path, &RESULTS_HEADER, &[])?;
        }
        Ok(path)
    }

    /// Delete every row (the header is kept).
    pub fn clear_results(&self, app: &AppHandle) -> Result<(), String> {
        let path = self.ensure_results_file(app)?;
        {
            let _g = self.results.lock().unwrap();
            crate::tracker::write_csv(&path, &RESULTS_HEADER, &[])?;
        }
        logger::info("dvr", format!("DVR results cleared ({})", path.display()));
        self.emit_results(app);
        Ok(())
    }

    /// Copy the results CSV and its archives into `dir` (records backup),
    /// holding the results lock only for the copy.
    pub fn snapshot_results_to(&self, app: &AppHandle, dir: &Path) -> Result<(), String> {
        let path = Self::results_path(app);
        let _g = self.results.lock().unwrap();
        crate::tracker::snapshot_csv(&path, dir)
    }

    /// Copy the results CSV to `dest`.
    pub fn export_results(&self, app: &AppHandle, dest: &Path) -> Result<(), String> {
        let path = self.ensure_results_file(app)?;
        let _g = self.results.lock().unwrap();
        std::fs::copy(&path, dest).map(|_| ()).map_err(|e| e.to_string())
    }

    /// Clear the view's change lines (files are kept).
    pub fn clear(&self, app: &AppHandle, port: Option<&str>) {
        {
            let mut inner = self.inner.lock().unwrap();
            for (k, p) in inner.ports.iter_mut() {
                if port.is_none_or(|x| x == k) {
                    p.changes.clear();
                }
            }
        }
        let _ = app.emit(events::DVR_CLEARED, port);
    }

    /// App exit: stop every loop and leave units at the main menu.
    pub fn shutdown(&self, app: &AppHandle) {
        self.stop(app, None, "app closing");
    }
}

// ---- the monitoring loop -------------------------------------------------------------------

/// Open the DVR screen: `ESC` + confirmed `Main Menu`, then `9 e o`, then wait
/// for a frame. Up to [`DVR_ENTER_ATTEMPTS`] tries.
fn enter(st: &AppState, h: &DeviceHandle, stop: &AtomicBool) -> Result<(), String> {
    let keys = commands::get(CommandId::DvrScreen).keys;
    debug_assert_eq!(keys[0], ESC);
    for _ in 0..DVR_ENTER_ATTEMPTS {
        if stop.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        // Never fire the keys blindly: `o` is "Disable Power/Prog Line" on
        // the DVR screen itself if an ESC were lost.
        if !h.is_alive(Some(stop)) {
            continue;
        }
        let sent = Instant::now();
        h.write(&keys[1..], KEY_GAP)?;
        let deadline = Instant::now() + DVR_ENTER_WAIT;
        while Instant::now() < deadline {
            if stop.load(Ordering::Relaxed) {
                return Err("stopped".into());
            }
            if st.dvr.last_at(&h.port).is_some_and(|t| t > sent) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Err("DVR screen not available on this unit".into())
}

fn wait(stop: &AtomicBool, d: Duration) -> bool {
    let until = Instant::now() + d;
    while Instant::now() < until {
        if stop.load(Ordering::Relaxed) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20).min(until - Instant::now()));
    }
    stop.load(Ordering::Relaxed)
}

/// The IMEI, reading it from the status screen (`ESC 4`) if it isn't known
/// yet, so the session files and results rows carry it.
fn read_imei(h: &DeviceHandle, stop: &AtomicBool) -> Option<String> {
    let known = || h.shared.lock().unwrap().fields.imei.clone();
    if let Some(i) = known() {
        return Some(i);
    }
    if !h.is_alive(Some(stop)) {
        return None;
    }
    let keys = commands::get(CommandId::StatusScreen).keys;
    debug_assert_eq!(keys[0], ESC);
    h.write(&keys[1..], KEY_GAP).ok()?;
    let deadline = Instant::now() + DVR_IMEI_WAIT;
    while Instant::now() < deadline {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        if let Some(i) = known() {
            return Some(i);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

fn run_loop(app: AppHandle, port: String, stop: Arc<AtomicBool>, once: bool, log: PathBuf, version: String) {
    let st = app.state::<AppState>();
    let dvr = &st.dvr;
    // The IMEI first, for the session header.
    let imei = match dvr.imei(&port) {
        Some(i) => Some(i),
        None => match st.devices.handle(&port) {
            Some(h) if h.state() == DeviceState::Ready => {
                dvr.set_phase(&app, &port, DvrPhase::Entering, "Reading the IMEI (status screen)…", false);
                read_imei(&h, &stop)
            }
            _ => None,
        },
    };
    if stop.load(Ordering::Relaxed) {
        return;
    }
    dvr.open_session(&app, &port, imei, once, &log, &version);
    let mut entered = false;
    let mut failures = 0usize;
    let mut next_try = Instant::now();
    let mut power_gen = dvr.power_gen();
    loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let Some(h) = st.devices.handle(&port) else {
            dvr.finish(&app, &port, &stop, DvrPhase::Idle, "Stopped: port disconnected", false);
            return;
        };
        match h.state() {
            DeviceState::Error => {
                dvr.finish(&app, &port, &stop, DvrPhase::Error, "Stopped: port lost", true);
                return;
            }
            DeviceState::Staging => {
                dvr.set_phase(&app, &port, DvrPhase::Paused, "Paused while staging", false);
                dvr.tick(&app, &port);
                if wait(&stop, LOOP_POLL) {
                    return;
                }
                continue;
            }
            _ => {}
        }
        if dvr.power_gen() != power_gen {
            power_gen = dvr.power_gen();
            failures = 0;
            next_try = Instant::now();
        }
        let age = dvr.tick(&app, &port);
        let power_off = dvr.power_off();
        let stale = age.is_none_or(|a| a >= DVR_REENTER);
        if dvr.is_unlocked(&port) {
            // The operator is typing on the unit: never send keys of our own
            // (an ESC would cancel a prompt they are answering).
            let msg = if stale && entered {
                "Keys unlocked: DVR screen not showing (lock to re-open it)"
            } else {
                "Keys unlocked: typed keys go to the DVR screen"
            };
            dvr.set_phase(&app, &port, DvrPhase::Watching, msg, false);
        } else if (!entered || stale) && !power_off && Instant::now() >= next_try {
            let msg = if entered {
                format!(
                    "No DVR screen for {} s: re-opening it…",
                    age.map(|a| a.as_secs()).unwrap_or(0)
                )
            } else {
                "Opening the DVR screen…".into()
            };
            dvr.set_phase(&app, &port, DvrPhase::Entering, &msg, false);
            match enter(&st, &h, &stop) {
                Ok(()) => {
                    entered = true;
                    failures = 0;
                    dvr.set_phase(&app, &port, DvrPhase::Watching, "Watching the DVR screen", false);
                }
                Err(_) if stop.load(Ordering::Relaxed) => return,
                Err(e) if !entered => {
                    dvr.finish(&app, &port, &stop, DvrPhase::Error, &e, true);
                    return;
                }
                Err(e) => {
                    let delay = DVR_REENTER_RETRY[failures.min(DVR_REENTER_RETRY.len() - 1)];
                    failures += 1;
                    next_try = Instant::now() + delay;
                    dvr.set_phase(
                        &app,
                        &port,
                        DvrPhase::Error,
                        &format!("{e}; retrying in {} s", delay.as_secs()),
                        true,
                    );
                }
            }
        } else if entered && !stale {
            dvr.set_phase(&app, &port, DvrPhase::Watching, "Watching the DVR screen", false);
        } else if power_off {
            dvr.set_phase(&app, &port, DvrPhase::Watching, "Power OFF: waiting for power ON", false);
        }

        if once && dvr.has_recorded(&port) {
            let _ = h.write(&[ESC], Duration::ZERO);
            dvr.finish(&app, &port, &stop, DvrPhase::Idle, "Captured one snapshot", false);
            return;
        }
        if wait(&stop, LOOP_POLL) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STANDARD: &str = include_str!("../tests/fixtures/dvr_standard.txt");
    const HEALTHY: &str = include_str!("../tests/fixtures/dvr_healthy.txt");
    const NO_DVR: &str = include_str!("../tests/fixtures/dvr_no_dvr.txt");
    /// Real bench capture: connected, 1000GB, Front camera at STATUS 01.
    const BENCH: &str = include_str!("../tests/fixtures/dvr_bench_1000gb.txt");

    fn snap(text: &str) -> DvrSnapshot {
        parse::parse(&text.replace('\n', "\n\n")).unwrap()
    }

    /// A synthetic fixture with its storage reported.
    fn stored(text: &str, size: &str) -> String {
        text.replace("Not reported by DVR", size)
    }

    #[test]
    fn diff_lines() {
        let a = snap(HEALTHY);
        let b = snap(STANDARD);
        let lines = diff(&a, &b);
        assert!(lines.contains(&"Fault Code     0 → 200 (DVR_ERR_CAMERA_FAULT: camera in fault)".to_string()));
        assert!(lines.contains(&"Camera Right   STATUS 03 → 01, ERR 00 → 02 (now fault)".to_string()));
        assert!(lines.iter().any(|l| l.starts_with("Vehicle ID")));
        // The counter alone is not a change.
        let c = snap(&HEALTHY.replace("12s", "13s"));
        assert!(diff(&a, &c).is_empty());
        // Status flags.
        let d = snap(&HEALTHY.replace("Cameras On, ", ""));
        assert_eq!(diff(&a, &d), vec!["DVR Status     - Cameras On".to_string()]);
        // A lower code uncovered by a higher one clearing.
        let e = snap(&STANDARD.replace("200    (One or more cameras in fault)", "40     (Not recording)"));
        assert!(diff(&b, &e).iter().any(|l| l.contains("200 → 40, now showing 40")));
        // Storage reported.
        let f = snap(&stored(HEALTHY, "4000GB"));
        assert_eq!(diff(&a, &f), vec!["Storage        Not reported by DVR → 4000GB".to_string()]);
    }

    #[test]
    fn production_check_is_storage_not_cameras() {
        assert_eq!(fail_reason(&snap(NO_DVR)).as_deref(), Some("DVR not connected"));
        assert_eq!(
            fail_reason(&snap(HEALTHY)).as_deref(),
            Some("storage not reported (Not reported by DVR)")
        );
        assert_eq!(fail_reason(&snap(&stored(HEALTHY, "1000GB"))), None);
        // Camera faults (fault 200, STATUS 01) don't block.
        assert_eq!(fail_reason(&snap(&stored(STANDARD, "4000GB"))), None);
        // The real bench frame passes (Front camera still at STATUS 01).
        let bench = snap(BENCH);
        assert_eq!(bench.storage_gb(), Some(1000));
        assert_eq!(bench.status.as_ref().unwrap().flags, vec!["Connected", "Cameras On", "Requests"]);
        assert_eq!(fail_reason(&bench), None);
        // Storage and hardware faults do.
        let usb = snap(&stored(HEALTHY, "1000GB").replace("0      (No fault)", "240    (USB storage)"));
        assert_eq!(fail_reason(&usb).as_deref(), Some("fault 240 USB storage absent, not ready or faulty"));
        let corrupt = snap(&stored(HEALTHY, "1000GB").replace("0      (No fault)", "41     (Corrupt)"));
        assert_eq!(fail_reason(&corrupt).as_deref(), Some("fault 41 all usable storage corrupt"));
    }

    #[test]
    fn results_rows_and_upsert_by_mac() {
        let s = snap(BENCH);
        let pass = PassInfo { label: "monitoring start".into(), secs: 44 };
        let reading = crate::power::Reading { millivolts: 14980, milliamps: 412, at: 0 };
        let row = result_row("2026-12-16 07:42:04", "COM5", Some("865326063274081"), &s, &pass, Some(&reading));
        assert_eq!(row.len(), RESULTS_HEADER.len());
        assert_eq!(
            row,
            [
                "2026-12-16 07:42:04", "BA27EBFFFEB592EF", "865326063274081", "1 (Standard)", "1.0.1_2.18-9",
                "1000GB", "Not found", "4021mV Charging", "0 (no active fault)", "3/4", "14.98", "0.412", "44",
                "monitoring start", "COM5",
            ]
        );

        let mut rows = Vec::new();
        assert!(upsert_result(&mut rows, row.clone()));
        // Same DVR, nothing key changed (a soak's next cycle): untouched.
        let mut again = row.clone();
        again[0] = "later".into();
        again[11] = "0.500".into();
        assert!(!upsert_result(&mut rows, again));
        assert_eq!(rows[0][0], "2026-12-16 07:42:04");
        // Same DVR, new firmware: replaced.
        let mut updated = row.clone();
        updated[4] = "1.0.1_2.18-10".into();
        assert!(upsert_result(&mut rows, updated));
        assert_eq!((rows.len(), rows[0][4].as_str()), (1, "1.0.1_2.18-10"));
        // Another DVR on the same tracker: a new row.
        let mut other = row.clone();
        other[1] = "BA27EBFFFE771BC6".into();
        assert!(upsert_result(&mut rows, other));
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn results_file_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("dvr").join(RESULTS_FILE);
        let s = snap(BENCH);
        let pass = PassInfo { label: "cycle 2".into(), secs: 30 };
        let row = result_row("t", "COM5", None, &s, &pass, None);
        assert!(record_result(&path, row.clone()).unwrap());
        assert!(!record_result(&path, row).unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("Date Time,DVR MAC,IMEI,DVR Type,DVR F/W,Storage,"));
        assert_eq!(text.matches("\r\n").count(), 2, "header + one row, CRLF");
    }

    #[test]
    fn session_records_changes_and_passes() {
        let mut p = Port::default();
        let t0 = Instant::now();
        let wall = Local::now();
        p.monitoring = true;
        p.fresh_session(t0, wall.timestamp_millis(), None);

        let r = p.on_snapshot(&snap(STANDARD), STANDARD, t0, wall);
        assert!(r[0].lines[0].starts_with("First snapshot"));
        assert!(r[0].frame.is_some(), "first frame dumped");
        // Counter tick: nothing recorded.
        let r = p.on_snapshot(&snap(&STANDARD.replace("88s", "89s")), STANDARD, t0 + Duration::from_secs(1), wall);
        assert!(r.is_empty());
        // Storage reported, cameras still faulty: change + PASS.
        let ready = stored(STANDARD, "1000GB");
        let r = p.on_snapshot(&snap(&ready), &ready, t0 + Duration::from_secs(30), wall);
        assert_eq!(r[0].kind, ChangeKind::Change);
        assert_eq!(r[1].kind, ChangeKind::Pass);
        assert_eq!(
            r[1].lines[0],
            "PASS           monitoring start · storage 1000GB · cameras 0/4 OK, not judged (after 30 s)"
        );
        assert_eq!(r[1].pass, Some(PassInfo { label: "monitoring start".into(), secs: 30 }));
        // Later changes are logged but keep the verdict.
        let r = p.on_snapshot(&snap(STANDARD), STANDARD, t0 + Duration::from_secs(40), wall);
        assert_eq!(r.len(), 1);
        assert!(p.window.as_ref().unwrap().verdict.as_ref().unwrap().0);
    }

    #[test]
    fn power_cycle_window_and_timings() {
        let mut p = Port::default();
        let t0 = Instant::now();
        let wall = Local::now();
        p.monitoring = true;
        p.fresh_session(t0, wall.timestamp_millis(), Some(false));
        assert!(p.window.is_none(), "power OFF: no window until POWER ON");

        let r = p.power_phase(true, Some(3), t0, wall.timestamp_millis());
        assert_eq!(r[0].lines[0], "── POWER ON  (cycle 3) ──");
        // Boot: no DVR, then connected without storage, then storage.
        p.on_snapshot(&snap(NO_DVR), NO_DVR, t0 + Duration::from_secs(18), wall);
        let waiting = snap(&STANDARD.replace("200    (One or more cameras in fault)", "20     (IP change)"));
        p.on_snapshot(&waiting, STANDARD, t0 + Duration::from_secs(24), wall);
        let ready = stored(HEALTHY, "4000GB");
        let r = p.on_snapshot(&snap(&ready), &ready, t0 + Duration::from_secs(41), wall);
        let pass = r.iter().find(|r| r.kind == ChangeKind::Pass).unwrap();
        assert_eq!(
            pass.lines[1],
            "Boot timings   screen 18 s · Connected 24 s · storage 41 s · 4/4 cameras 41 s · fault 0 at 41 s · fault 20/21 seen 1×"
        );

        // Next ON phase that never passes: fails at the window's end.
        p.power_phase(false, Some(3), t0 + Duration::from_secs(60), wall.timestamp_millis());
        p.power_phase(true, Some(4), t0 + Duration::from_secs(120), wall.timestamp_millis());
        let bad = snap(&stored(HEALTHY, "1000GB").replace("0      (No fault)", "240    (USB storage)"));
        p.on_snapshot(&bad, HEALTHY, t0 + Duration::from_secs(150), wall);
        let r = p.tick(t0 + Duration::from_secs(120) + DVR_PASS_WINDOW, wall, Some(true));
        let fail = r.iter().find(|r| r.kind == ChangeKind::Fail).unwrap();
        assert_eq!(fail.lines[0], "FAIL           cycle 4 · fault 240 USB storage absent, not ready or faulty");
    }

    #[test]
    fn power_off_before_pass_fails_the_cycle() {
        let mut p = Port::default();
        let t0 = Instant::now();
        p.monitoring = true;
        p.fresh_session(t0, 0, None);
        p.power_phase(true, Some(1), t0, 0);
        let r = p.power_phase(false, Some(1), t0 + Duration::from_secs(5), 0);
        assert_eq!(r[0].kind, ChangeKind::Fail);
        assert!(r[0].lines[0].contains("power OFF before the checks passed"));
    }

    #[test]
    fn new_session_starts_locked() {
        let mut p = Port {
            unlocked: true,
            ..Port::default()
        };
        p.fresh_session(Instant::now(), 0, None);
        assert!(!p.unlocked);
    }

    #[test]
    fn gaps_are_logged_and_alarm_only_with_power_on() {
        let mut p = Port::default();
        let t0 = Instant::now();
        let wall = Local::now();
        p.monitoring = true;
        p.fresh_session(t0, 0, None);
        let ready = stored(HEALTHY, "1000GB");
        p.on_snapshot(&snap(&ready), &ready, t0, wall);
        // Screen silent: a gap after DVR_REENTER.
        let r = p.tick(t0 + DVR_REENTER, wall, Some(false));
        assert_eq!(r[0].kind, ChangeKind::Gap);
        assert!(r[0].lines[0].starts_with("No DVR screen from the unit (gap started"));
        // Power OFF: no alarm however long.
        assert!(p.tick(t0 + DVR_GAP_ALARM * 2, wall, Some(false)).is_empty());
        assert!(!p.gap_alarm);
        // Power ON and still silent for 5 min: red.
        let on = t0 + DVR_GAP_ALARM * 2;
        p.power_phase(true, Some(2), on, 0);
        let r = p.tick(on + DVR_GAP_ALARM, wall, Some(true));
        assert!(r.iter().any(|r| r.kind == ChangeKind::Fail));
        assert!(p.gap_alarm);
        // Back.
        let r = p.on_snapshot(&snap(HEALTHY), HEALTHY, on + DVR_GAP_ALARM * 2, wall);
        assert!(r[0].lines[0].starts_with("DVR screen back after"));
        assert!(!p.gap_alarm);
        // DVR drops off while the screen keeps drawing (its 24 h reboot).
        let r = p.on_snapshot(&snap(NO_DVR), NO_DVR, on + DVR_GAP_ALARM * 3, wall);
        assert!(r[0].lines[0].starts_with("DVR not answering (gap started"));
        let r = p.on_snapshot(&snap(HEALTHY), HEALTHY, on + DVR_GAP_ALARM * 3 + Duration::from_secs(90), wall);
        assert_eq!(r[0].lines[0], "DVR back after 90 s");
    }
}

/// The actor side: a simulated unit on its DVR screen reports frames about
/// once a second, after the same `ESC` / `Main Menu` / `9 e o` the loop uses.
#[cfg(test)]
mod actor_tests {
    use std::sync::Mutex;

    use super::*;
    use crate::device::DeviceEvents;
    use crate::device::manager::DeviceManager;
    use crate::parsing::fields::ScreenFields;
    use crate::serial::sim::{self, SimBehaviour, SimDevice, SimDvr, SimModel};

    #[derive(Default)]
    struct Frames(Mutex<Vec<(Instant, DvrSnapshot)>>);
    impl DeviceEvents for Frames {
        fn terminal(&self, _: &str, _: u64, _: &[u8]) {}
        fn fields_changed(&self, _: &str) {}
        fn screen_settled(&self, _: &str, _: &ScreenFields) {}
        fn link_lost(&self, _: &str, _: &str) {}
        fn dvr_screen(&self, _: &str, snap: &DvrSnapshot, _: &str) {
            self.0.lock().unwrap().push((Instant::now(), snap.clone()));
        }
    }

    #[test]
    fn simulated_unit_reports_dvr_frames() {
        sim::add_for_test(SimDevice {
            id: 165,
            model: SimModel::Ml30,
            behaviour: SimBehaviour::Normal,
            imei: "351234567801650".into(),
            dvr: SimDvr::Fitted,
            dvr_storage: Default::default(),
        });
        let frames = Arc::new(Frames::default());
        let devices = DeviceManager::default();
        let h = devices.open("SIM165", frames.clone()).unwrap();
        assert!(h.is_alive(None));
        let keys = commands::get(CommandId::DvrScreen).keys;
        h.write(&keys[1..], KEY_GAP).unwrap();
        std::thread::sleep(Duration::from_millis(2_300));
        let got = frames.0.lock().unwrap().clone();
        devices.close_all();
        assert!((2..=4).contains(&got.len()), "{} frames", got.len());
        assert!(got.iter().all(|(_, s)| s.connected() && s.all_detected_ok()));
        // An unchanged frame (no server counter on the bench) is still
        // re-reported about once a second, so the screen counts as alive.
        assert_eq!(got[0].1, got[1].1);
    }
}
