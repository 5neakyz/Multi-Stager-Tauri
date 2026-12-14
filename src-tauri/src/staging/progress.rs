//! Run progress model (`state://run`).
//!
//! The whole `RunView` is small (a handful of devices), so the UI simply
//! replaces its copy on every event. Notifications are throttled to ≤10 Hz
//! except for "force" updates (phase changes, results), which always go out.
//! The last run stays in Rust after it finishes, so results survive tab
//! switches and webview reloads.

use std::sync::Mutex;
use std::time::Instant;

use serde::Serialize;

use crate::protocol::timing::PROGRESS_EMIT_INTERVAL;
use crate::settings::StepKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Queued,
    ErasingConfig,
    EnteringDownload,
    Transferring,
    Installing,
    AwaitingResponsive,
    StepDone,
    /// Running an after-staging task (`RunDevice::action` names it).
    PostStaging,
    Passed,
    Failed,
    Cancelled,
}

/// What an auto stage slot is doing (`RunDevice::slot`, auto sessions only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SlotState {
    /// No unit: waiting for output, checking in after each silence period.
    Waiting,
    /// Output seen: waiting for the unit to finish booting.
    Booting,
    /// Alive check + status screen in progress.
    Checking,
    /// A unit answered but its status screen shows no IMEI.
    NoImei,
    Staging,
    /// Second attempt after a failure (automatic, or the Retry button).
    Retrying,
    /// Finished (`ok` says how); waiting for the unit to be swapped.
    Done,
    /// The session ended, or the port was lost.
    Stopped,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunStep {
    pub id: String,
    pub kind: StepKind,
    pub label: String,
    pub file_name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunDevice {
    pub port: String,
    pub phase: Phase,
    pub step_index: Option<usize>,
    pub sent: u64,
    pub total: u64,
    pub ok: Option<bool>,
    pub message: Option<String>,
    pub failed_step_id: Option<String>,
    /// Label of the after-staging task in progress.
    pub action: Option<String>,
    /// Auto sessions: what the slot is doing.
    pub slot: Option<SlotState>,
    /// Auto sessions: IMEI of the unit in the slot.
    pub imei: Option<String>,
    /// The unit staged OK and its checks (FW, server IP, server connected,
    /// GPS) have all been green: Passed. Until then: awaiting connection.
    /// Set by `auto::slot_loop` in auto sessions, `run::verify_pass` otherwise.
    pub verified: bool,
    /// Auto sessions, units in this slot: passed (staged and all green),
    /// failed staging, and staged but never all green before they left.
    pub units_passed: u32,
    pub units_failed: u32,
    pub units_unverified: u32,
}

impl RunDevice {
    pub fn queued(port: &str, total: u64) -> Self {
        Self {
            port: port.to_string(),
            phase: Phase::Queued,
            step_index: None,
            sent: 0,
            total,
            ok: None,
            message: None,
            failed_step_id: None,
            action: None,
            slot: None,
            imei: None,
            verified: false,
            units_passed: 0,
            units_failed: 0,
            units_unverified: 0,
        }
    }

    /// Clear the per-unit progress and result (auto: next unit, or a retry).
    pub fn reset_unit(&mut self) {
        self.phase = Phase::Queued;
        self.step_index = None;
        self.sent = 0;
        self.ok = None;
        self.message = None;
        self.failed_step_id = None;
        self.action = None;
        self.verified = false;
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunView {
    pub id: u64,
    pub running: bool,
    /// Unix epoch ms; the UI derives the elapsed timer from these.
    pub started_at: u64,
    pub finished_at: Option<u64>,
    pub steps: Vec<RunStep>,
    pub devices: Vec<RunDevice>,
    /// Connected devices left out because they were not Ready (N-2).
    pub skipped: Vec<String>,
    pub sent: u64,
    pub total: u64,
    /// An auto session: runs until stopped, units swapped per slot.
    pub auto: bool,
    /// Auto session: Stop pressed, slots still staging are finishing.
    pub stopping: bool,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub type Notify = Box<dyn Fn(&RunView) + Send + Sync>;

/// Shared, mutable run state + throttled notification.
pub struct RunTracker {
    view: Mutex<RunView>,
    last_emit: Mutex<Instant>,
    notify: Notify,
}

impl RunTracker {
    pub fn new(view: RunView, notify: Notify) -> Self {
        Self {
            view: Mutex::new(view),
            last_emit: Mutex::new(Instant::now() - PROGRESS_EMIT_INTERVAL),
            notify,
        }
    }

    pub fn snapshot(&self) -> RunView {
        self.view.lock().unwrap().clone()
    }

    pub fn update(&self, force: bool, f: impl FnOnce(&mut RunView)) {
        let snapshot = {
            let mut v = self.view.lock().unwrap();
            f(&mut v);
            v.sent = v.devices.iter().map(|d| d.sent).sum();
            let mut last = self.last_emit.lock().unwrap();
            if force || last.elapsed() >= PROGRESS_EMIT_INTERVAL {
                *last = Instant::now();
                Some(v.clone())
            } else {
                None
            }
        };
        if let Some(s) = snapshot {
            (self.notify)(&s);
        }
    }

    pub fn device(&self, port: &str, force: bool, f: impl FnOnce(&mut RunDevice)) {
        self.update(force, |v| {
            if let Some(d) = v.devices.iter_mut().find(|d| d.port == port) {
                f(d);
            }
        });
    }
}
