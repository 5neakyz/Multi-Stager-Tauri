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
//! * Changes (ignoring the `Last Server Connection` counter) go to one CSV and
//!   one `.log` per monitoring session in `<log folder>/dvr/`, and to the view.
//! * Each power-on (and the start of monitoring) opens a pass window of
//!   [`DVR_PASS_WINDOW`]: it passes when one frame shows `Connected`, fault 0,
//!   every detected camera `03`/`00` and no fewer cameras than the session's
//!   first OK frame.
//!
//! The word "tracker" is never used here: in this app it means the staging record.

use std::collections::{HashMap, VecDeque};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::device::{DeviceHandle, DeviceState};
use crate::events;
use crate::logger;
use crate::parsing::dvr::{self as parse, DvrSnapshot, FaultInfo};
use crate::protocol::commands::{self, CommandId};
use crate::protocol::timing::*;
use crate::state::AppState;

/// Sub-folder of the log folder for the session files.
pub const DIR_NAME: &str = "dvr";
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
    /// The session's CSV.
    pub file: Option<String>,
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
        if c.ok() { " (OK)" } else { " (fault)" }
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
        "Connected · {}/{} cameras OK · fault {fault} · F/W {}",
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

/// Why a snapshot doesn't pass the checks (`None` = it passes).
pub fn fail_reason(s: &DvrSnapshot, baseline: Option<usize>) -> Option<String> {
    if !s.connected() {
        return Some("DVR not connected".into());
    }
    match s.fault_code() {
        Some(0) => {}
        Some(code) => {
            let info = parse::fault_info(code);
            return Some(format!("fault {code} {}", info.meaning));
        }
        None => return Some("no fault code on the screen".into()),
    }
    if let Some(c) = s.cameras.iter().find(|c| c.detected && !c.ok()) {
        return Some(format!(
            "{} camera STATUS {} ERR {}",
            c.pos,
            c.status.as_deref().unwrap_or("?"),
            c.err.as_deref().unwrap_or("?")
        ));
    }
    if let Some(n) = baseline
        && s.detected_count() < n
    {
        return Some(format!(
            "only {} of {n} cameras detected",
            s.detected_count()
        ));
    }
    None
}

// ---- CSV -----------------------------------------------------------------------------------

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn csv_header() -> String {
    let mut cols: Vec<String> = [
        "time", "port", "imei", "event", "dvr_type", "dvr_mac", "dvr_fw", "status_code",
        "status_flags", "battery_code", "battery_mv", "battery_state", "fault_code",
        "fault_name", "fault_text", "analog_hub", "storage", "vehicle_id", "last_server_secs",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for i in 1..=8 {
        for f in ["pos", "uid", "status", "err", "model"] {
            cols.push(format!("cam{i}_{f}"));
        }
    }
    cols.join(",")
}

/// One CSV row: snapshot columns are blank for marker rows.
pub fn csv_row(time: &str, port: &str, imei: Option<&str>, event: &str, s: Option<&DvrSnapshot>) -> String {
    let mut v: Vec<String> = vec![time.into(), port.into(), imei.unwrap_or("").into(), event.into()];
    let o = |x: &Option<String>| x.clone().unwrap_or_default();
    match s {
        None => v.extend(std::iter::repeat_n(String::new(), 15 + 8 * 5)),
        Some(s) => {
            v.push(
                s.dvr_type
                    .as_ref()
                    .map(|(n, l)| format!("{n} ({l})"))
                    .unwrap_or_default(),
            );
            v.push(o(&s.mac));
            v.push(o(&s.fw_version));
            v.push(s.status.as_ref().map(|x| format!("0x{}", x.code)).unwrap_or_default());
            v.push(s.status.as_ref().map(|x| x.flags.join("; ")).unwrap_or_default());
            v.push(s.battery.as_ref().map(|b| format!("0x{}", b.code)).unwrap_or_default());
            v.push(
                s.battery
                    .as_ref()
                    .and_then(|b| b.mv)
                    .map(|m| m.to_string())
                    .unwrap_or_default(),
            );
            v.push(s.battery.as_ref().and_then(|b| b.state.clone()).unwrap_or_default());
            v.push(s.fault_code().map(|c| c.to_string()).unwrap_or_default());
            v.push(s.fault_code().map(|c| parse::fault_info(c).name).unwrap_or_default());
            v.push(s.fault.as_ref().and_then(|f| f.text.clone()).unwrap_or_default());
            v.push(o(&s.analog_hub));
            v.push(o(&s.storage));
            v.push(o(&s.vehicle_id));
            v.push(s.last_server_secs.map(|n| n.to_string()).unwrap_or_default());
            for i in 0..8 {
                match s.cameras.get(i) {
                    Some(c) => {
                        v.push(c.pos.clone());
                        v.push(o(&c.uid));
                        v.push(if c.detected { o(&c.status) } else { "not detected".into() });
                        v.push(o(&c.err));
                        v.push(o(&c.model));
                    }
                    None => v.extend(std::iter::repeat_n(String::new(), 5)),
                }
            }
        }
    }
    v.iter().map(|f| csv_field(f)).collect::<Vec<_>>().join(",")
}

// ---- per-port state (pure: returns records, no I/O) ------------------------------------

/// Something to write: change lines for the view and the `.log`, optionally a
/// CSV row (with or without snapshot columns) and a frame dump.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub kind: ChangeKind,
    pub lines: Vec<String>,
    /// CSV `event` column; `None` = no CSV row.
    pub csv_event: Option<String>,
    pub csv_snapshot: bool,
    pub frame: Option<String>,
}

impl Record {
    fn lines(kind: ChangeKind, lines: Vec<String>) -> Self {
        Self {
            kind,
            lines,
            csv_event: None,
            csv_snapshot: false,
            frame: None,
        }
    }
    fn line(kind: ChangeKind, line: String) -> Self {
        Self::lines(kind, vec![line])
    }
    fn csv(mut self, event: &str, snapshot: bool) -> Self {
        self.csv_event = Some(event.to_string());
        self.csv_snapshot = snapshot;
        self
    }
}

/// Boot milestones, seconds after the window opened.
#[derive(Debug, Clone, Default, PartialEq)]
struct Milestones {
    screen: Option<u64>,
    connected: Option<u64>,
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
            "screen {} · Connected {} · {} · fault 0 at {}",
            s(m.screen),
            s(m.connected),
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
    csv: Option<PathBuf>,
    log: Option<PathBuf>,
    window: Option<Window>,
    /// Detected cameras in the session's first OK snapshot.
    baseline: Option<usize>,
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
        self.baseline = None;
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
                let mut r = Record::line(ChangeKind::Change, row("First snapshot", summary(snap)))
                    .csv("first", true);
                r.frame = frame;
                out.push(r);
                self.recorded = Some(snap.clone());
            }
            Some(old) => {
                // Fast path: a redraw that only ticked the counter.
                let lines = if old.same_as(snap) { Vec::new() } else { diff(old, snap) };
                if !lines.is_empty() {
                    let mut r = Record::lines(ChangeKind::Change, lines).csv("change", true);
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
            if fail_reason(snap, self.baseline).is_none() {
                self.baseline.get_or_insert(snap.detected_count());
                let text = format!("after {secs} s");
                w.verdict = Some((true, text.clone()));
                w.first_ok_ms = Some(wall_ms);
                let mut lines = vec![row(
                    "PASS",
                    format!(
                        "{} · {}/{} cameras OK, fault 0 ({text})",
                        w.label,
                        snap.ok_count(),
                        snap.detected_count()
                    ),
                )];
                if w.power_on {
                    lines.push(row("Boot timings", w.timings()));
                }
                out.push(Record::lines(ChangeKind::Pass, lines).csv(&format!("PASS {} {text}", w.label), false));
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
                Some(s) => fail_reason(s, self.baseline).unwrap_or_else(|| "checks never all passed in one frame".into()),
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
        let event = format!(
            "POWER {}{}",
            if on { "ON" } else { "OFF" },
            cycle.map(|n| format!(" (cycle {n})")).unwrap_or_default()
        );
        let mut lines = vec![marker];
        if !on {
            lines.push("DVR shutdown and silence expected until power ON".into());
        }
        out.push(Record::lines(ChangeKind::Power, lines).csv(&event, false));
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
            file: self.csv.as_ref().map(|p| p.to_string_lossy().into_owned()),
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
    Record::lines(ChangeKind::Fail, lines).csv(&format!("FAIL {} {reason}", w.label), false)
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
    /// One "cannot write" warning per session file.
    write_warned: Mutex<Vec<PathBuf>>,
}

/// `<log folder>/dvr`.
pub fn folder(app: &AppHandle) -> PathBuf {
    logger::path()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| app.state::<AppState>().data_dir.clone())
        .join(DIR_NAME)
}

fn safe_name(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect()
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
            if let Some(log) = &p.log {
                let mut text = String::new();
                for l in &r.lines {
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
            if let (Some(csv), Some(event)) = (&p.csv, &r.csv_event) {
                // The snapshot being recorded is `recorded` (set before apply).
                let snap = if r.csv_snapshot { p.recorded.as_ref() } else { None };
                self.append(csv, &format!("{}\n", csv_row(&stamp, port, p.imei.as_deref(), event, snap)));
            }
            if r.lines.is_empty() {
                continue;
            }
            let change = DvrChange {
                seq: self.seq.fetch_add(1, Ordering::Relaxed),
                port: port.to_string(),
                time: time.clone(),
                kind: r.kind,
                lines: r.lines,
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

    fn append(&self, path: &Path, text: &str) {
        let r = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut f| f.write_all(text.as_bytes()));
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
            if p.monitoring {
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
            let records = if p.monitoring { p.tick(now, wall, power) } else { vec![] };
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
        let dir = folder(app);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        let version = app.package_info().version.to_string();
        for h in handles {
            self.start_one(app, &h, once, &dir, &version);
        }
        self.emit(app);
        Ok(())
    }

    fn start_one(&self, app: &AppHandle, h: &DeviceHandle, once: bool, dir: &Path, version: &str) {
        let port = h.port.clone();
        let imei = h.shared.lock().unwrap().fields.imei.clone();
        let now = Instant::now();
        let wall = Local::now();
        let base = format!(
            "dvr_{}_{}",
            safe_name(imei.as_deref().unwrap_or(&port)),
            wall.format("%Y%m%d-%H%M%S")
        );
        let csv = dir.join(format!("{base}.csv"));
        let log = dir.join(format!("{base}.log"));
        self.append(&csv, &format!("{}\n", csv_header()));
        self.append(
            &log,
            &format!(
                "DVR monitor session{} — Multi-Stager {version}\nPort {port}, IMEI {}, started {}\nCSV: {}\n\n",
                if once { " (capture once)" } else { "" },
                imei.as_deref().unwrap_or("unknown"),
                wall.format("%Y-%m-%d %H:%M:%S"),
                csv.display()
            ),
        );
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut inner = self.inner.lock().unwrap();
            let power = inner.power;
            let p = inner.ports.entry(port.clone()).or_default();
            p.monitoring = true;
            p.once = once;
            p.stop = Some(stop.clone());
            p.phase = Some(DvrPhase::Entering);
            p.message = "Opening the DVR screen…".into();
            p.error = false;
            p.imei = imei.clone();
            p.csv = Some(csv.clone());
            p.log = Some(log);
            p.fresh_session(now, wall.timestamp_millis(), power);
            let started = Record::line(
                ChangeKind::Info,
                format!(
                    "{} (IMEI {})",
                    if once { "Capture once" } else { "Monitoring started" },
                    imei.as_deref().unwrap_or("unknown")
                ),
            );
            let mut taken = std::mem::take(p);
            self.apply(app, &port, &mut taken, vec![started], wall);
            *inner.ports.get_mut(&port).unwrap() = taken;
        }
        logger::info(
            &port,
            format!(
                "DVR monitor {} → {}",
                if once { "capture once" } else { "started" },
                csv.display()
            ),
        );
        let app2 = app.clone();
        std::thread::spawn(move || run_loop(app2, port, stop, once));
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

fn run_loop(app: AppHandle, port: String, stop: Arc<AtomicBool>, once: bool) {
    let st = app.state::<AppState>();
    let dvr = &st.dvr;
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
        if (!entered || stale) && !power_off && Instant::now() >= next_try {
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

    fn snap(text: &str) -> DvrSnapshot {
        parse::parse(&text.replace('\n', "\n\n")).unwrap()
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
    }

    #[test]
    fn fail_reasons() {
        assert_eq!(fail_reason(&snap(HEALTHY), None), None);
        assert_eq!(fail_reason(&snap(NO_DVR), None).as_deref(), Some("DVR not connected"));
        assert_eq!(
            fail_reason(&snap(STANDARD), None).as_deref(),
            Some("fault 200 camera in fault")
        );
        let usb = snap(&HEALTHY.replace("0      (No fault)", "240    (USB storage)"));
        assert_eq!(fail_reason(&usb, None).as_deref(), Some("fault 240 USB storage absent, not ready or faulty"));
        let cam = snap(&HEALTHY.replace("020001FFFE556456      03       00", "020001FFFE556456      01       02"));
        assert_eq!(fail_reason(&cam, None).as_deref(), Some("Right camera STATUS 01 ERR 02"));
        assert_eq!(fail_reason(&snap(HEALTHY), Some(5)).as_deref(), Some("only 4 of 5 cameras detected"));
    }

    #[test]
    fn csv_has_fixed_columns() {
        let cols = csv_header().split(',').count();
        assert_eq!(cols, 19 + 40);
        let s = snap(STANDARD);
        let line = csv_row("2026-12-15 10:00:00", "SIM1", Some("350000000000001"), "first", Some(&s));
        // Quoted fields contain commas; count via a tiny CSV split.
        let mut n = 1;
        let mut quoted = false;
        for ch in line.chars() {
            match ch {
                '"' => quoted = !quoted,
                ',' if !quoted => n += 1,
                _ => {}
            }
        }
        assert_eq!(n, cols);
        assert!(line.contains("\"MT9D111,IPC-HI3516EV200\""));
        let marker = csv_row("t", "SIM1", None, "POWER ON (cycle 2)", None);
        assert_eq!(marker.split(',').count(), cols);
    }

    #[test]
    fn session_records_changes_and_passes() {
        let mut p = Port::default();
        let t0 = Instant::now();
        let wall = Local::now();
        p.monitoring = true;
        p.fresh_session(t0, wall.timestamp_millis(), None);

        let r = p.on_snapshot(&snap(STANDARD), STANDARD, t0, wall);
        assert_eq!(r[0].csv_event.as_deref(), Some("first"));
        assert!(r[0].frame.is_some(), "first frame dumped");
        // Counter tick: nothing recorded.
        let r = p.on_snapshot(&snap(&STANDARD.replace("88s", "89s")), STANDARD, t0 + Duration::from_secs(1), wall);
        assert!(r.is_empty());
        // Cameras OK, fault 0: change + PASS.
        let r = p.on_snapshot(&snap(HEALTHY), HEALTHY, t0 + Duration::from_secs(30), wall);
        assert_eq!(r[0].kind, ChangeKind::Change);
        assert_eq!(r[1].kind, ChangeKind::Pass);
        assert!(r[1].lines[0].contains("after 30 s"), "{:?}", r[1].lines);
        assert_eq!(p.baseline, Some(4));
        // Later faults are logged but keep the verdict.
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
        assert_eq!(r[0].csv_event.as_deref(), Some("POWER ON (cycle 3)"));
        assert_eq!(r[0].lines[0], "── POWER ON  (cycle 3) ──");
        // Boot: no DVR, then transient 20, then healthy.
        p.on_snapshot(&snap(NO_DVR), NO_DVR, t0 + Duration::from_secs(18), wall);
        let waiting = snap(&STANDARD.replace("200    (One or more cameras in fault)", "20     (IP change)"));
        p.on_snapshot(&waiting, STANDARD, t0 + Duration::from_secs(24), wall);
        let r = p.on_snapshot(&snap(HEALTHY), HEALTHY, t0 + Duration::from_secs(41), wall);
        let pass = r.iter().find(|r| r.kind == ChangeKind::Pass).unwrap();
        assert_eq!(
            pass.lines[1],
            "Boot timings   screen 18 s · Connected 24 s · 4/4 cameras 41 s · fault 0 at 41 s · fault 20/21 seen 1×"
        );

        // Next ON phase that never passes: fails at the window's end.
        p.power_phase(false, Some(3), t0 + Duration::from_secs(60), wall.timestamp_millis());
        p.power_phase(true, Some(4), t0 + Duration::from_secs(120), wall.timestamp_millis());
        let bad = snap(&HEALTHY.replace("0      (No fault)", "240    (USB storage)"));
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
    fn gaps_are_logged_and_alarm_only_with_power_on() {
        let mut p = Port::default();
        let t0 = Instant::now();
        let wall = Local::now();
        p.monitoring = true;
        p.fresh_session(t0, 0, None);
        p.on_snapshot(&snap(HEALTHY), HEALTHY, t0, wall);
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
        // The counter ticks, so consecutive frames differ only in it.
        assert!(got[0].1.same_as(&got[1].1));
        assert_ne!(got[0].1, got[1].1);
    }
}
