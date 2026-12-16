//! Devices: one actor thread per connected port.
//!
//! ```text
//! DeviceHandle ──mpsc──► DeviceActor (dedicated OS thread, owns the Transport)
//!      │                    ├─ Terminal mode: read → history + screen → events
//!      │                    └─ Push: ESC 6 → wait 'C' → XMODEM-1K → back to terminal
//!      └──── Arc<Mutex<DeviceShared>> ◄── written by the actor, read by anyone
//! ```
//!
//! Key rule (doc 04 §3): **exactly one owner per serial port**. There is no
//! "pause the listener and hope" (D-2, D-5): XMODEM runs inside the actor.

pub mod actor;
pub mod debug_lines;
pub mod history;
pub mod manager;
pub mod screen;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::parsing::dvr::DvrSnapshot;
use crate::parsing::fields::ScreenFields;
use crate::parsing::verdicts::{self, Expectations, Verdicts};
use crate::protocol::markers::MAIN_MENU;
use crate::protocol::timing::{ALIVE_ATTEMPTS, ALIVE_WAIT};
use history::TerminalHistory;
use screen::ScreenBuffer;

/// Device lifecycle (doc 04 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceState {
    /// Port opened, alive check running.
    Probing,
    /// Drew its main menu.
    Ready,
    /// Port open but the unit did not draw its main menu.
    Unresponsive,
    /// Part of the active run.
    Staging,
    /// Could not open / lost the port. `detail` has the reason.
    Error,
}

/// How staging ended for a unit (tracker Stage Result column).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageResult {
    /// Staged OK; its checks have not all been green (yet).
    Staged,
    /// Staged OK and all checks green.
    Passed,
    Failed,
    Cancelled,
}

impl StageResult {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Staged => "Staged",
            Self::Passed => "Passed",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }
}

/// What staging did to the unit behind a port, for its tracker row.
#[derive(Debug, Clone)]
pub struct StageRecord {
    /// The staged unit. `None` until known: then the first tracker row
    /// written after staging (the after-run screen) claims it.
    pub imei: Option<String>,
    /// Start of staging (of the first attempt, for an auto stage retry).
    pub started: Instant,
    /// `None` while staging.
    pub result: Option<StageResult>,
    /// Start of staging → all checks green.
    pub time_to_pass: Option<Duration>,
}

impl StageRecord {
    pub fn start(imei: Option<String>, now: Instant) -> Self {
        Self {
            imei,
            started: now,
            result: None,
            time_to_pass: None,
        }
    }

    pub fn finish(&mut self, ok: bool, cancelled: bool) {
        self.result = Some(if ok {
            StageResult::Staged
        } else if cancelled {
            StageResult::Cancelled
        } else {
            StageResult::Failed
        });
        self.time_to_pass = None;
    }

    /// All checks green: Passed, timed from the start of staging.
    pub fn pass(&mut self, now: Instant) {
        if self.result == Some(StageResult::Staged) {
            self.result = Some(StageResult::Passed);
            self.time_to_pass = Some(now.duration_since(self.started));
        }
    }

    /// Stage Result / Time To Pass for a tracker row of `imei`. `None` while
    /// staging or when the record belongs to another unit.
    pub fn info_for(&mut self, imei: &str) -> Option<crate::tracker::StageInfo> {
        let result = self.result?;
        match self.imei.as_deref() {
            Some(i) if i != imei => return None,
            Some(_) => {}
            None => self.imei = Some(imei.to_string()),
        }
        Some(crate::tracker::StageInfo {
            result: result.as_str().to_string(),
            time_to_pass_secs: self.time_to_pass.map(|d| d.as_secs()),
        })
    }
}

/// Everything known about one device. Shared between its actor (writer of
/// screen/history/fields) and the rest of the app.
#[derive(Debug)]
pub struct DeviceShared {
    pub port: String,
    pub simulated: bool,
    pub state: DeviceState,
    pub detail: Option<String>,
    pub screen: ScreenBuffer,
    pub history: TerminalHistory,
    /// Last-known values, merged across screens (for the device card).
    pub fields: ScreenFields,
    /// File names pushed to *this* device in its last successful run (S-5).
    pub pushed_firmware: Option<String>,
    pub pushed_personality: Option<String>,
    /// Staging of the unit behind the port (tracker Stage Result / Time To Pass).
    pub stage: Option<StageRecord>,
    /// When the port last produced any output (auto stage swap detection).
    pub last_rx: Instant,
    /// When the port last produced a debug line (`dd/mm/yy,hh:mm:ss …`).
    pub last_debug_rx: Option<Instant>,
    /// When the port last printed a ready line (`Starting Main Loop`,
    /// `Debug on PORTA`): the unit has finished booting.
    pub last_ready_rx: Option<Instant>,
}

impl DeviceShared {
    pub fn new(port: &str, simulated: bool, state: DeviceState) -> Self {
        Self {
            port: port.to_string(),
            simulated,
            state,
            detail: None,
            screen: ScreenBuffer::default(),
            history: TerminalHistory::default(),
            fields: ScreenFields::default(),
            pushed_firmware: None,
            pushed_personality: None,
            stage: None,
            last_rx: Instant::now(),
            last_debug_rx: None,
            last_ready_rx: None,
        }
    }

    /// Drop the readings that staging changes (FW, server, link state), so
    /// only screens shown after staging can make the unit look good.
    pub fn forget_readings(&mut self) {
        let f = &mut self.fields;
        f.fw_version = None;
        f.server_ip = None;
        f.server_connection = None;
        f.gprs = None;
        f.gps = None;
    }

    /// Forget everything learned about the unit behind the port (auto stage:
    /// the unit was removed or swapped).
    pub fn forget_unit(&mut self) {
        self.fields = ScreenFields::default();
        self.pushed_firmware = None;
        self.pushed_personality = None;
        self.stage = None;
    }

    pub fn view(&self, exp: &Expectations) -> DeviceView {
        DeviceView {
            port: self.port.clone(),
            simulated: self.simulated,
            state: self.state,
            detail: self.detail.clone(),
            fields: self.fields.clone(),
            verdicts: verdicts::evaluate(&self.fields, exp),
            pushed_firmware: self.pushed_firmware.clone(),
            pushed_personality: self.pushed_personality.clone(),
            sim_unit_present: self
                .simulated
                .then(|| crate::serial::sim::unit_present(&self.port)),
        }
    }
}

/// What the UI renders for a device (`state://devices`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub port: String,
    pub simulated: bool,
    pub state: DeviceState,
    pub detail: Option<String>,
    pub fields: ScreenFields,
    pub verdicts: Verdicts,
    pub pushed_firmware: Option<String>,
    pub pushed_personality: Option<String>,
    /// Simulated ports only: whether a unit is plugged in (Pull / Insert).
    pub sim_unit_present: Option<bool>,
}

/// Callbacks from actors to the application (implemented in `state.rs`;
/// a no-op implementation is used in tests).
pub trait DeviceEvents: Send + Sync {
    /// New raw bytes for the terminal view, starting at absolute `offset`.
    fn terminal(&self, port: &str, offset: u64, bytes: &[u8]);
    /// Merged fields changed (device card needs refresh).
    fn fields_changed(&self, port: &str);
    /// A screen has stopped changing; `fields` are parsed from it alone.
    fn screen_settled(&self, port: &str, fields: &ScreenFields);
    /// The port failed (unplugged…). The actor has stopped.
    fn link_lost(&self, port: &str, error: &str);
    /// A complete DVR Commissioning frame that differs from the last one
    /// (about once a second while the screen is open: its counter ticks).
    /// `screen` is the text it was parsed from.
    fn dvr_screen(&self, _port: &str, _snap: &DvrSnapshot, _screen: &str) {}
}

pub type ProgressFn = Box<dyn FnMut(u64) + Send>;

pub enum DeviceCmd {
    /// Write bytes, one at a time with `gap` between them (0 = all at once).
    Write {
        bytes: Vec<u8>,
        gap: Duration,
        reply: Option<Sender<Result<(), String>>>,
    },
    /// `ESC 6` → wait for the receiver → XMODEM-1K send. Reply = payload bytes sent.
    Push {
        data: Arc<Vec<u8>>,
        cancel: Arc<AtomicBool>,
        progress: ProgressFn,
        reply: Sender<Result<u64, String>>,
    },
    Shutdown,
}

/// Cheap, cloneable API over a device actor. Blocking methods are meant to be
/// called from worker threads (staging runner, connect), never the UI thread.
#[derive(Clone)]
pub struct DeviceHandle {
    pub port: String,
    tx: Sender<DeviceCmd>,
    pub shared: Arc<Mutex<DeviceShared>>,
}

const ESC: u8 = 0x1B;

impl DeviceHandle {
    pub fn new(port: &str, tx: Sender<DeviceCmd>, shared: Arc<Mutex<DeviceShared>>) -> Self {
        Self {
            port: port.to_string(),
            tx,
            shared,
        }
    }

    /// Write and wait until the bytes have been written.
    pub fn write(&self, bytes: &[u8], gap: Duration) -> Result<(), String> {
        let (rtx, rrx) = mpsc::channel();
        self.tx
            .send(DeviceCmd::Write {
                bytes: bytes.to_vec(),
                gap,
                reply: Some(rtx),
            })
            .map_err(|_| format!("{}: device disconnected", self.port))?;
        let wait = gap * bytes.len() as u32 + Duration::from_secs(5);
        rrx.recv_timeout(wait)
            .map_err(|_| format!("{}: write timed out", self.port))?
    }

    /// Queue a write without waiting (keyboard passthrough, quick commands).
    pub fn write_nowait(&self, bytes: &[u8], gap: Duration) -> Result<(), String> {
        self.tx
            .send(DeviceCmd::Write {
                bytes: bytes.to_vec(),
                gap,
                reply: None,
            })
            .map_err(|_| format!("{}: device disconnected", self.port))
    }

    pub fn push(
        &self,
        data: Arc<Vec<u8>>,
        cancel: Arc<AtomicBool>,
        progress: ProgressFn,
    ) -> Result<u64, String> {
        let (rtx, rrx) = mpsc::channel();
        self.tx
            .send(DeviceCmd::Push {
                data,
                cancel,
                progress,
                reply: rtx,
            })
            .map_err(|_| format!("{}: device disconnected", self.port))?;
        rrx.recv()
            .map_err(|_| format!("{}: device disconnected during transfer", self.port))?
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(DeviceCmd::Shutdown);
    }

    pub fn screen_text(&self) -> String {
        self.shared.lock().unwrap().screen.text()
    }

    pub fn screen_contains(&self, needle: &str) -> bool {
        self.shared.lock().unwrap().screen.contains(needle)
    }

    pub fn screen_generation(&self) -> u64 {
        self.shared.lock().unwrap().screen.generation()
    }

    pub fn clear_screen(&self) {
        self.shared.lock().unwrap().screen.reset();
    }

    pub fn state(&self) -> DeviceState {
        self.shared.lock().unwrap().state
    }

    /// `(last output, last debug line)` seen on the port.
    pub fn rx_times(&self) -> (Instant, Option<Instant>) {
        let s = self.shared.lock().unwrap();
        (s.last_rx, s.last_debug_rx)
    }

    /// When the port last printed a ready line (the unit finished booting).
    pub fn last_ready(&self) -> Option<Instant> {
        self.shared.lock().unwrap().last_ready_rx
    }

    /// Liveness check (doc 02 §5): up to 5 × (ESC, ≤500 ms) waiting for
    /// "Main Menu". The screen is cleared first so stale text can't pass.
    pub fn is_alive(&self, cancel: Option<&AtomicBool>) -> bool {
        for _ in 0..ALIVE_ATTEMPTS {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return false;
            }
            self.clear_screen();
            if self.write(&[ESC], Duration::ZERO).is_err() {
                return false;
            }
            let deadline = Instant::now() + ALIVE_WAIT;
            while Instant::now() < deadline {
                if self.screen_contains(MAIN_MENU) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        false
    }
}

#[cfg(test)]
mod stage_tests {
    use super::*;

    #[test]
    fn stage_record_lifecycle() {
        let t0 = Instant::now();
        let mut r = StageRecord::start(None, t0);
        assert!(r.info_for("1").is_none(), "nothing while staging");
        r.pass(t0); // not staged yet: ignored
        r.finish(true, false);
        let i = r.info_for("1").unwrap();
        assert_eq!((i.result.as_str(), i.time_to_pass_secs), ("Staged", None));
        assert!(r.info_for("2").is_none(), "claimed by the first unit");
        r.pass(t0 + Duration::from_secs(75));
        let i = r.info_for("1").unwrap();
        assert_eq!((i.result.as_str(), i.time_to_pass_secs), ("Passed", Some(75)));
        let mut f = StageRecord::start(Some("9".into()), t0);
        f.finish(false, false);
        f.pass(t0);
        assert_eq!(f.info_for("9").unwrap().result, "Failed");
    }
}
