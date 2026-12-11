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
