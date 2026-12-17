//! Auto stage: every connected slot stages each new unit by itself.
//!
//! ```text
//! Waiting ──output──► Booting ──check-in: alive + IMEI──► Staging ──► Done (pass/fail)
//!    ▲                                                                   │
//!    └──────────────── check-in: not alive (unit removed) ◄──────────────┘
//! ```
//!
//! An auto session is **one long run** (`run_active` stays true, `RunView.auto`)
//! until it is stopped. The plan is checked and loaded once at the start, so
//! every unit gets the same files. Each slot has its own watcher thread.
//!
//! Each slot's COM port stays open: only the unit behind it changes. The rule
//! is **output means a unit is there; after a period of silence, check in**
//! (`Settings::auto_silence_secs`). A check-in is the normal alive check, then
//! the status screen (`ESC 4`) to read the IMEI. The status screen and the
//! after-run screens redraw every second, so silence afterwards means the unit
//! was removed or has changed screen.
//!
//! Most units also say when they have finished booting: a **ready line**
//! (`Starting Main Loop`, `Debug on PORTA`; see `device::debug_lines`). A
//! slot checks in [`AUTO_READY_GRACE`] after one, without waiting for the
//! boot chatter to go quiet (which on a real SG14 took 11–47 s instead of
//! ~3 s). Silence stays the fallback for units that print no ready line.
//!
//! A finished unit that stops answering may only be asleep (battery units):
//! before it counts as removed, the slot waits [`AUTO_WAKE_WAIT`] for the
//! check-in's ESC to wake it.
//!
//! The decisions live in [`SlotLogic`], a pure state machine with no I/O, so
//! they are unit-tested with made-up timestamps.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use crate::device::{DeviceHandle, DeviceState};
use crate::events;
use crate::logger;
use crate::parsing::fields;
use crate::parsing::verdicts::{Verdict, Verdicts};
use crate::protocol::commands::{self, CommandId};
use crate::protocol::timing::{
    AUTO_MIN_BOOT, AUTO_POLL, AUTO_READY_GRACE, AUTO_STATUS_WAIT, AUTO_WAKE_WAIT, KEY_GAP,
};
use crate::run;
use crate::settings::StepKind;
use crate::staging::plan::{self, Plan};
use crate::staging::progress::{RunDevice, RunTracker, RunView, SlotState, now_ms};
use crate::staging::runner::{self, DeviceOutcome};
use crate::state::AppState;

const WAITING: &str = "Auto stage: waiting for a unit";

// ---- the slot state machine (pure) ----------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotPhase {
    /// No unit known to be in the slot.
    Empty,
    /// A unit answered, but showed no IMEI.
    NoImei,
    /// Stage this unit next. `attempt` 2 is the retry.
    Staging { imei: String, attempt: u8 },
    /// Finished; waiting for the unit to be swapped.
    Done,
}

/// What a check-in found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckResult {
    NotAlive,
    NoImei,
    Imei(String),
}

/// What changed after a check-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transition {
    /// Still no unit.
    StillEmpty,
    /// The finished unit is gone.
    Removed,
    /// Alive, but no IMEI on the status screen.
    NoImei,
    /// The unit last staged here is still there.
    SameUnit,
    /// A unit to stage.
    Stage(String),
}

/// One slot's decisions. Time is passed in, so tests control it.
#[derive(Debug)]
pub struct SlotLogic {
    pub phase: SlotPhase,
    /// Last check-in (or when the slot finished staging). Output before this
    /// is ignored; silence is measured from here at the earliest.
    checked_at: Instant,
    /// Check in at the next poll (session start, Retry button).
    check_now: bool,
    /// Empty: when the boot clock started (first debug line, else first output).
    boot_from: Option<Instant>,
    /// Empty: `boot_from` came from a debug line.
    boot_from_debug: bool,
    /// Done / NoImei: first debug line since `checked_at` (the unit rebooted).
    debug_since_check: Option<Instant>,
    /// Last ready line since `checked_at`: the unit has finished booting.
    ready_at: Option<Instant>,
    /// The IMEI this slot last staged (never staged again without Retry).
    pub last_imei: Option<String>,
    /// Retry pressed: the next check-in stages the unit whatever its IMEI.
    retry_requested: bool,
}

/// After a staging attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterStage {
    /// Failed for the first time: stage it again.
    Retry,
    /// Finished (passed, failed twice, or cancelled).
    Final,
}

impl SlotLogic {
    /// A new slot checks in at its first poll: a unit may already be there.
    pub fn new(now: Instant) -> Self {
        Self {
            phase: SlotPhase::Empty,
            checked_at: now,
            check_now: true,
            boot_from: None,
            boot_from_debug: false,
            debug_since_check: None,
            ready_at: None,
            last_imei: None,
            retry_requested: false,
        }
    }

    /// Empty slot that has seen output: a unit is booting.
    pub fn booting(&self) -> bool {
        self.phase == SlotPhase::Empty && self.boot_from.is_some()
    }

    /// Retry button: check in at once and stage the unit, IMEI guard or not.
    pub fn request_retry(&mut self) {
        self.retry_requested = true;
        self.check_now = true;
    }

    /// Note the port's last ready line (call before [`Self::poll`]).
    pub fn ready_seen(&mut self, last_ready_rx: Option<Instant>) {
        if let Some(t) = last_ready_rx.filter(|&t| t > self.checked_at) {
            self.ready_at = Some(t);
        }
    }

    /// A ready line was printed and its grace time has passed.
    fn ready_due(&self, now: Instant) -> bool {
        self.ready_at.is_some_and(|t| now >= t + AUTO_READY_GRACE)
    }

    /// Look at the port's output times; true when it's time to check in.
    /// `last_rx` / `last_debug_rx` are when the port last printed anything /
    /// a debug line.
    pub fn poll(
        &mut self,
        now: Instant,
        last_rx: Instant,
        last_debug_rx: Option<Instant>,
        silence: Duration,
    ) -> bool {
        let new_output = last_rx > self.checked_at;
        let new_debug = last_debug_rx.filter(|&t| t > self.checked_at);
        let quiet_for = now.saturating_duration_since(last_rx.max(self.checked_at));
        match self.phase {
            SlotPhase::Staging { .. } => false,
            SlotPhase::Empty => {
                // Any output wakes the slot; the boot clock counts from the
                // first debug line, the clearest sign of a power-up.
                if let Some(t) = new_debug
                    && !self.boot_from_debug
                {
                    self.boot_from = Some(t);
                    self.boot_from_debug = true;
                } else if new_output && self.boot_from.is_none() {
                    self.boot_from = Some(last_rx);
                }
                if self.check_now || self.ready_due(now) {
                    return true;
                }
                match self.boot_from {
                    Some(t) => now >= t + AUTO_MIN_BOOT && quiet_for >= silence,
                    // Nothing printed: check in after every silence period (a
                    // unit can be plugged in without printing).
                    None => quiet_for >= silence,
                }
            }
            SlotPhase::NoImei => {
                // The status screen keeps redrawing, so silence never comes:
                // look again after each silence period.
                self.check_now || now.saturating_duration_since(self.checked_at) >= silence
            }
            SlotPhase::Done => {
                if self.debug_since_check.is_none() {
                    self.debug_since_check = new_debug;
                }
                if self.check_now || self.ready_due(now) {
                    return true;
                }
                match self.debug_since_check {
                    // Debug output: the unit left the after-run screen
                    // (rebooted), so silence no longer means "removed".
                    Some(t) => now >= t + AUTO_MIN_BOOT,
                    None => quiet_for >= silence,
                }
            }
        }
    }

    /// Apply a check-in's result.
    pub fn checked(&mut self, now: Instant, result: CheckResult) -> Transition {
        self.checked_at = now;
        self.check_now = false;
        self.debug_since_check = None;
        self.ready_at = None;
        let retry = std::mem::take(&mut self.retry_requested);
        let t = match result {
            CheckResult::NotAlive if self.phase == SlotPhase::Empty => Transition::StillEmpty,
            CheckResult::NotAlive => {
                self.phase = SlotPhase::Empty;
                self.boot_from = None;
                self.boot_from_debug = false;
                Transition::Removed
            }
            CheckResult::NoImei => {
                self.phase = SlotPhase::NoImei;
                Transition::NoImei
            }
            CheckResult::Imei(imei) if retry => {
                // One attempt: a manual retry is not retried again.
                self.phase = SlotPhase::Staging {
                    imei: imei.clone(),
                    attempt: 2,
                };
                Transition::Stage(imei)
            }
            CheckResult::Imei(imei) if self.last_imei.as_deref() == Some(imei.as_str()) => {
                self.phase = SlotPhase::Done;
                Transition::SameUnit
            }
            CheckResult::Imei(imei) => {
                self.phase = SlotPhase::Staging {
                    imei: imei.clone(),
                    attempt: 1,
                };
                Transition::Stage(imei)
            }
        };
        if self.phase != SlotPhase::Empty {
            self.boot_from = None;
            self.boot_from_debug = false;
        }
        t
    }

    /// Apply a staging attempt's outcome. A first failure is retried once,
    /// unless the session is stopping; cancelled units are not retried.
    pub fn staged(&mut self, outcome: &DeviceOutcome, stopping: bool) -> AfterStage {
        let SlotPhase::Staging { imei, attempt } = &self.phase else {
            return AfterStage::Final;
        };
        if !outcome.ok && !outcome.cancelled && *attempt == 1 && !stopping {
            self.phase = SlotPhase::Staging {
                imei: imei.clone(),
                attempt: 2,
            };
            return AfterStage::Retry;
        }
        self.last_imei = Some(imei.clone());
        self.phase = SlotPhase::Done;
        AfterStage::Final
    }

    /// The slot finished a unit (after-run screen sent): output from before
    /// now, such as the reboot during install, is ignored.
    pub fn rearm(&mut self, now: Instant) {
        self.checked_at = now;
        self.debug_since_check = None;
        self.ready_at = None;
    }
}

/// Checks a staged unit must pass to count as Passed: FW and server IP when
/// the plan has a Firmware / Personality step, server connected and GPS always.
/// Returns the ones not green yet.
pub fn unmet_checks(v: &Verdicts, check_fw: bool, check_server_ip: bool) -> Vec<&'static str> {
    let pass = |x: Option<Verdict>| x == Some(Verdict::Pass);
    let mut out = Vec::new();
    if check_fw && !pass(v.fw_version) {
        out.push("FW");
    }
    if check_server_ip && !pass(v.server_ip) {
        out.push("server IP");
    }
    if !pass(v.server_connection) {
        out.push("server connected");
    }
    if !pass(v.gps) {
        out.push("GPS");
    }
    out
}

// ---- the session -----------------------------------------------------------------

/// A running auto session (`AppState::auto`).
#[derive(Default)]
pub struct AutoSession {
    /// Stop pressed: take no new units, let staging slots finish.
    stopping: AtomicBool,
    /// Abort (or app exit): end now. Also the check-ins' cancel flag.
    aborted: Arc<AtomicBool>,
    /// Ports whose Retry button was pressed.
    retries: Mutex<HashSet<String>>,
}

impl AutoSession {
    pub fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }
    pub fn aborted(&self) -> bool {
        self.aborted.load(Ordering::Relaxed)
    }
    pub fn abort(&self) {
        self.aborted.store(true, Ordering::Relaxed);
    }
    fn take_retry(&self, port: &str) -> bool {
        self.retries.lock().unwrap().remove(port)
    }
}

pub fn start_auto(app: AppHandle) -> Result<u64, String> {
    let st = app.state::<AppState>();
    if !st.settings.lock().unwrap().auto_stage {
        return Err("Enable auto stage in Settings → Dev first.".into());
    }
    if st.connecting.load(Ordering::Relaxed) {
        return Err("Wait for connect to finish.".into());
    }
    if st.dvr_update.any_active() {
        return Err("Wait for the DVR update to finish.".into());
    }
    if st.run_active.swap(true, Ordering::SeqCst) {
        return Err("A run is already in progress.".into());
    }
    let prepared = (|| {
        let plan = plan::build(&st.settings.lock().unwrap())?;
        // Unresponsive ports are empty slots; ports in Error are left out.
        let slots = st.devices.handles();
        if slots.is_empty() {
            return Err("No connected ports — connect the slots first.".to_string());
        }
        let skipped: Vec<String> = st
            .devices
            .ports()
            .into_iter()
            .filter(|p| !slots.iter().any(|h| &h.port == p))
            .collect();
        Ok((plan, slots, skipped))
    })();
    let (plan, slots, skipped) = match prepared {
        Ok(p) => p,
        Err(e) => {
            st.run_active.store(false, Ordering::SeqCst);
            return Err(e);
        }
    };

    let id = st.next_run_id.fetch_add(1, Ordering::Relaxed);
    let per_device = plan.bytes_per_device();
    let view = RunView {
        id,
        running: true,
        started_at: now_ms(),
        finished_at: None,
        steps: run::run_steps(&plan),
        devices: slots
            .iter()
            .map(|h| RunDevice {
                slot: Some(SlotState::Waiting),
                ..RunDevice::queued(&h.port, per_device)
            })
            .collect(),
        skipped,
        sent: 0,
        total: 0,
        auto: true,
        stopping: false,
    };
    let emit_app = app.clone();
    let tracker = Arc::new(RunTracker::new(
        view,
        Box::new(move |v| {
            let _ = emit_app.emit(events::RUN, Some(v));
        }),
    ));
    *st.run.lock().unwrap() = Some(tracker.clone());
    *st.cancels.lock().unwrap() = slots
        .iter()
        .map(|h| (h.port.clone(), Arc::new(AtomicBool::new(false))))
        .collect();
    let session = Arc::new(AutoSession::default());
    *st.auto.lock().unwrap() = Some(session.clone());
    tracker.update(true, |_| {});

    let silence = st.settings.lock().unwrap().auto_silence_secs;
    logger::info(
        "auto",
        format!(
            "Auto session #{id} started: {} step(s) [{}] on {} slot(s): {}; check-in after {silence} s of silence",
            plan.steps.len() + plan.post_staging.len(),
            run::describe_plan(&plan),
            slots.len(),
            slots
                .iter()
                .map(|h| h.port.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    );

    let plan = Arc::new(plan);
    std::thread::Builder::new()
        .name(format!("auto-{id}"))
        .spawn(move || coordinate(app, plan, slots, session, tracker))
        .map_err(|e| e.to_string())?;
    Ok(id)
}

/// Stop: no new units; slots already staging finish, then the session ends.
pub fn stop_auto(app: AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    let auto = st.auto.lock().unwrap().clone();
    let session = auto.ok_or("No auto session is running.")?;
    if !session.stopping.swap(true, Ordering::Relaxed) {
        logger::info("auto", "Stop requested: finishing units already staging");
        if let Some(t) = st.run.lock().unwrap().as_ref() {
            t.update(true, |v| v.stopping = true);
        }
    }
    Ok(())
}

/// Retry button: restage the unit in `port`, IMEI guard or not.
pub fn retry(app: AppHandle, port: String) -> Result<(), String> {
    let st = app.state::<AppState>();
    let auto = st.auto.lock().unwrap().clone();
    let session = auto.ok_or("No auto session is running.")?;
    if session.stopping() {
        return Err("The auto session is stopping.".into());
    }
    let slot = st
        .run
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|t| t.snapshot().devices.into_iter().find(|d| d.port == port))
        .and_then(|d| d.slot);
    if slot != Some(SlotState::Done) {
        return Err(format!("{port} has no finished unit to retry."));
    }
    session.retries.lock().unwrap().insert(port.clone());
    logger::info(&port, "Retry requested");
    Ok(())
}

fn coordinate(
    app: AppHandle,
    plan: Arc<Plan>,
    slots: Vec<DeviceHandle>,
    session: Arc<AutoSession>,
    tracker: Arc<RunTracker>,
) {
    let workers: Vec<_> = slots
        .into_iter()
        .map(|h| {
            let (app, plan, session, tracker) =
                (app.clone(), plan.clone(), session.clone(), tracker.clone());
            std::thread::Builder::new()
                .name(format!("auto-slot-{}", h.port))
                .spawn(move || slot_loop(&app, &plan, &h, &session, &tracker))
        })
        .collect();
    for w in workers.into_iter().flatten() {
        let _ = w.join();
    }

    let st = app.state::<AppState>();
    let mut passed = 0;
    let mut failed = 0;
    let mut unverified = 0;
    tracker.update(true, |v| {
        v.running = false;
        v.stopping = false;
        v.finished_at = Some(now_ms());
        for d in &mut v.devices {
            passed += d.units_passed;
            failed += d.units_failed;
            unverified += d.units_unverified;
            if d.slot != Some(SlotState::Done) {
                d.slot = Some(SlotState::Stopped);
            }
        }
    });
    for h in st.devices.handles() {
        let (state, detail) = {
            let s = h.shared.lock().unwrap();
            (s.state, s.detail.clone())
        };
        if state == DeviceState::Staging {
            st.devices.set_state(&h.port, DeviceState::Ready, None);
        } else if detail.as_deref() == Some(WAITING) {
            st.devices.set_state(
                &h.port,
                DeviceState::Unresponsive,
                Some("No unit when auto stage ended".into()),
            );
        }
    }
    logger::info(
        "auto",
        format!(
            "Auto session {}: {passed} unit(s) passed, {failed} failed staging, {unverified} staged but never all green",
            if session.aborted() {
                "aborted"
            } else {
                "stopped"
            }
        ),
    );
    st.cancels.lock().unwrap().clear();
    *st.auto.lock().unwrap() = None;
    st.run_active.store(false, Ordering::SeqCst);
    st.emit_devices();
}

/// One slot's watcher: poll the port, check in, stage, repeat.
fn slot_loop(
    app: &AppHandle,
    plan: &Plan,
    h: &DeviceHandle,
    session: &AutoSession,
    tracker: &Arc<RunTracker>,
) {
    let st = app.state::<AppState>();
    let port = h.port.as_str();
    let set_slot = |s: SlotState| tracker.device(port, true, |d| d.slot = Some(s));
    let mut logic = SlotLogic::new(Instant::now());
    let mut shown_booting = false;
    // IMEI of the unit that staged OK but is not all green yet.
    let mut awaiting: Option<String> = None;
    let check_fw = plan.file_for(StepKind::Firm).is_some();
    let check_ip = plan.file_for(StepKind::Pers).is_some();
    // Count the unit as Passed the first time all its checks are green.
    let verify = |awaiting: &mut Option<String>| {
        let Some(imei) = awaiting.as_deref() else {
            return;
        };
        let green = st
            .device_verdicts(port)
            .is_some_and(|v| unmet_checks(&v, check_fw, check_ip).is_empty());
        if green {
            logger::info(
                port,
                format!("Auto stage: IMEI {imei} passed (all checks green)"),
            );
            tracker.device(port, true, |d| {
                d.verified = true;
                d.units_passed += 1;
            });
            st.stage_passed(port);
            *awaiting = None;
        }
    };
    // The unit leaves the slot: if it never went green, count it as such.
    let left = |awaiting: &mut Option<String>| {
        if let Some(imei) = awaiting.take() {
            logger::warn(
                port,
                format!("Auto stage: IMEI {imei} left the slot without all checks green"),
            );
            tracker.device(port, true, |d| d.units_unverified += 1);
        }
    };

    loop {
        if session.aborted() || session.stopping() {
            break;
        }
        if h.state() == DeviceState::Error {
            tracker.device(port, true, |d| {
                d.slot = Some(SlotState::Stopped);
                d.message = Some("Port lost".into());
            });
            break;
        }
        if session.take_retry(port) {
            logic.request_retry();
        }

        if let SlotPhase::Staging { imei, attempt } = logic.phase.clone() {
            left(&mut awaiting);
            let out = stage_unit(&st, plan, h, &imei, attempt, tracker);
            if out.ok
                && let Some(s) = st.devices.shared(port)
            {
                s.lock().unwrap().forget_readings();
            }
            if logic.staged(&out, session.stopping()) == AfterStage::Retry {
                logger::warn(
                    port,
                    format!(
                        "Auto stage: IMEI {imei} failed ({}); retrying once",
                        out.message
                    ),
                );
                continue;
            }
            run::finish_device(&st, plan, h, &out, tracker);
            tracker.device(port, true, |d| {
                d.slot = Some(SlotState::Done);
                if !out.ok && !out.cancelled {
                    d.units_failed += 1;
                }
            });
            if out.ok {
                awaiting = Some(imei.clone());
                verify(&mut awaiting);
            }
            logic.rearm(Instant::now());
            continue;
        }
        verify(&mut awaiting);

        let (last_rx, last_debug_rx) = h.rx_times();
        let silence = Duration::from_secs(st.settings.lock().unwrap().auto_silence_secs as u64);
        logic.ready_seen(h.last_ready());
        if !logic.poll(Instant::now(), last_rx, last_debug_rx, silence) {
            if logic.booting() != shown_booting {
                shown_booting = logic.booting();
                if shown_booting {
                    set_slot(SlotState::Booting);
                }
            }
            std::thread::sleep(AUTO_POLL);
            continue;
        }

        let before = tracker
            .snapshot()
            .devices
            .iter()
            .find(|d| d.port == port)
            .and_then(|d| d.slot);
        set_slot(SlotState::Checking);
        let mut result = check_in(h, &session.aborted);
        if result == CheckResult::NotAlive && logic.phase == SlotPhase::Done {
            // Removed, or asleep and woken by the check-in's ESC?
            result = recheck_if_woken(h, &session.aborted);
        }
        if session.aborted() {
            break;
        }
        shown_booting = false;
        match logic.checked(Instant::now(), result) {
            Transition::StillEmpty => {
                st.devices
                    .set_state(port, DeviceState::Unresponsive, Some(WAITING.into()));
                set_slot(SlotState::Waiting);
            }
            Transition::Removed => {
                left(&mut awaiting);
                logger::info(port, "Auto stage: unit removed; waiting for the next unit");
                if let Some(s) = st.devices.shared(port) {
                    s.lock().unwrap().forget_unit();
                }
                st.devices
                    .set_state(port, DeviceState::Unresponsive, Some(WAITING.into()));
                tracker.device(port, true, |d| {
                    d.reset_unit();
                    d.imei = None;
                    d.slot = Some(SlotState::Waiting);
                });
            }
            Transition::NoImei => {
                st.devices.set_state(port, DeviceState::Ready, None);
                if before != Some(SlotState::NoImei) {
                    logger::warn(
                        port,
                        "Auto stage: unit answered but shows no IMEI; not staged",
                    );
                }
                set_slot(SlotState::NoImei);
            }
            Transition::SameUnit => {
                st.devices.set_state(port, DeviceState::Ready, None);
                set_slot(SlotState::Done);
            }
            Transition::Stage(_) => {
                st.devices.set_state(port, DeviceState::Ready, None);
            }
        }
        st.emit_devices();
    }
    // Session over (or port lost): a last look, then count what never went green.
    verify(&mut awaiting);
    left(&mut awaiting);
}

/// Stage the unit in the slot once. The slot's cancel flag is replaced, so an
/// Abort of the previous unit doesn't carry over.
fn stage_unit(
    st: &AppState,
    plan: &Plan,
    h: &DeviceHandle,
    imei: &str,
    attempt: u8,
    tracker: &Arc<RunTracker>,
) -> DeviceOutcome {
    let port = h.port.as_str();
    let new_unit = tracker
        .snapshot()
        .devices
        .iter()
        .find(|d| d.port == port)
        .is_some_and(|d| d.imei.as_deref() != Some(imei));
    if new_unit && let Some(s) = st.devices.shared(port) {
        // Values from the previous unit must not show on the card.
        let mut s = s.lock().unwrap();
        s.forget_unit();
        s.fields.imei = Some(imei.to_string());
    }
    if let Some(s) = st.devices.shared(port) {
        // Time To Pass counts from the first attempt.
        let mut s = s.lock().unwrap();
        let retry = attempt > 1 && s.stage.as_ref().is_some_and(|r| r.imei.as_deref() == Some(imei));
        if !retry {
            s.stage = Some(crate::device::StageRecord::start(Some(imei.to_string()), Instant::now()));
        }
    }
    tracker.device(port, true, |d| {
        d.reset_unit();
        d.imei = Some(imei.to_string());
        d.slot = Some(if attempt > 1 {
            SlotState::Retrying
        } else {
            SlotState::Staging
        });
    });
    let cancel = Arc::new(AtomicBool::new(false));
    st.cancels
        .lock()
        .unwrap()
        .insert(port.to_string(), cancel.clone());
    st.devices.set_state(port, DeviceState::Staging, None);
    st.emit_devices();
    logger::info(
        port,
        if attempt > 1 {
            format!("Auto stage: restaging IMEI {imei}")
        } else {
            format!("Auto stage: new unit, IMEI {imei}; staging")
        },
    );
    runner::stage_device(h, plan, &cancel, tracker)
}

/// A finished unit stopped answering. A sleeping unit wakes on the check-in's
/// ESC and prints within [`AUTO_WAKE_WAIT`]: check in again if it does. A
/// unit that was swapped meanwhile also prints, and is then found as new.
fn recheck_if_woken(h: &DeviceHandle, abort: &AtomicBool) -> CheckResult {
    let since = Instant::now();
    let deadline = since + AUTO_WAKE_WAIT;
    while Instant::now() < deadline {
        if abort.load(Ordering::Relaxed) {
            return CheckResult::NotAlive;
        }
        if h.rx_times().0 > since {
            // Give a waking unit time to reach its main loop.
            let ready_by = Instant::now() + Duration::from_secs(3);
            while Instant::now() < ready_by && h.last_ready().is_none_or(|t| t <= since) {
                std::thread::sleep(AUTO_POLL);
            }
            return check_in(h, abort);
        }
        std::thread::sleep(AUTO_POLL);
    }
    CheckResult::NotAlive
}

/// Check in on a slot: alive check, then the status screen and its IMEI.
fn check_in(h: &DeviceHandle, abort: &AtomicBool) -> CheckResult {
    if !h.is_alive(Some(abort)) {
        return CheckResult::NotAlive;
    }
    h.clear_screen();
    if h.write(commands::get(CommandId::StatusScreen).keys, KEY_GAP)
        .is_err()
    {
        return CheckResult::NotAlive;
    }
    let deadline = Instant::now() + AUTO_STATUS_WAIT;
    while Instant::now() < deadline {
        if abort.load(Ordering::Relaxed) {
            return CheckResult::NotAlive;
        }
        if let Some(imei) = fields::parse(&h.screen_text()).imei {
            return CheckResult::Imei(imei);
        }
        std::thread::sleep(AUTO_POLL);
    }
    CheckResult::NoImei
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::DeviceEvents;
    use crate::device::manager::DeviceManager;
    use crate::parsing::fields::ScreenFields;
    use crate::serial::sim;

    struct Null;
    impl DeviceEvents for Null {
        fn terminal(&self, _: &str, _: u64, _: &[u8]) {}
        fn fields_changed(&self, _: &str) {}
        fn screen_settled(&self, _: &str, _: &ScreenFields) {}
        fn link_lost(&self, _: &str, _: &str) {}
    }

    /// The real check-in against the simulator: a unit, no unit, a new unit.
    #[test]
    fn check_in_sees_pull_and_insert_on_a_simulated_port() {
        let devices = DeviceManager::default();
        let h = devices.open("SIM91", Arc::new(Null)).unwrap();
        let abort = AtomicBool::new(false);
        let CheckResult::Imei(first) = check_in(&h, &abort) else {
            panic!("no IMEI from a present unit");
        };

        sim::pull_unit("SIM91").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(check_in(&h, &abort), CheckResult::NotAlive);

        let before = Instant::now();
        sim::insert_unit("SIM91").unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let (last_rx, last_debug) = h.rx_times();
        assert!(last_rx > before);
        assert!(
            last_debug.is_some_and(|t| t > before),
            "boot burst not seen as debug"
        );
        // Deaf for its first seconds, then it answers with a new IMEI.
        std::thread::sleep(Duration::from_secs(4));
        let CheckResult::Imei(second) = check_in(&h, &abort) else {
            panic!("no IMEI from the inserted unit");
        };
        assert_ne!(first, second);
        devices.close_all();
    }

    const SILENCE: Duration = Duration::from_secs(5);

    #[test]
    fn passed_needs_the_checks_for_the_staged_steps_green() {
        let all = Verdicts {
            fw_version: Some(Verdict::Pass),
            server_ip: Some(Verdict::Pass),
            server_connection: Some(Verdict::Pass),
            gps: Some(Verdict::Pass),
            ..Verdicts::default()
        };
        assert!(unmet_checks(&all, true, true).is_empty());
        // Not read yet counts as not green.
        let unread = Verdicts {
            fw_version: None,
            gps: Some(Verdict::Fail),
            ..all.clone()
        };
        assert_eq!(unmet_checks(&unread, true, true), vec!["FW", "GPS"]);
        // FW / server IP only matter when the plan stages them.
        let no_files = Verdicts {
            fw_version: None,
            server_ip: None,
            ..all.clone()
        };
        assert!(unmet_checks(&no_files, false, false).is_empty());
        assert_eq!(
            unmet_checks(&Verdicts::default(), false, false),
            vec!["server connected", "GPS"]
        );
    }

    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn ok() -> DeviceOutcome {
        DeviceOutcome {
            ok: true,
            cancelled: false,
            message: "Success".into(),
            failed_step_id: None,
        }
    }

    fn fail() -> DeviceOutcome {
        DeviceOutcome {
            ok: false,
            cancelled: false,
            message: "failed to push Firmware".into(),
            failed_step_id: Some("firm".into()),
        }
    }

    /// A slot that has staged `imei` and finished at `t`.
    fn done_slot(t: Instant, imei: &str) -> SlotLogic {
        let mut l = SlotLogic::new(t);
        assert_eq!(
            l.checked(t, CheckResult::Imei(imei.into())),
            Transition::Stage(imei.into())
        );
        assert_eq!(l.staged(&ok(), false), AfterStage::Final);
        l.rearm(t);
        l
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// The SG14 power-on from the dev log: output every few seconds for 51 s
    /// (largest early gap 5.4 s), `Starting Main Loop` at 2.3 s. The ready line
    /// gets a check-in at ~2.8 s; silence alone would wait until 11.5 s.
    #[test]
    fn ready_line_checks_in_without_waiting_for_silence() {
        let t0 = Instant::now();
        let mut l = SlotLogic::new(t0);
        assert!(l.poll(t0, t0, None, SILENCE));
        assert_eq!(l.checked(t0, CheckResult::NotAlive), Transition::StillEmpty);
        let boot = t0 + s(10);
        let ready = boot + ms(2_300);
        // Boot chatter, no ready line yet: keep waiting.
        l.ready_seen(None);
        assert!(!l.poll(boot + ms(2_000), boot + ms(2_000), Some(boot), SILENCE));
        // Ready line; still printing, but check in after the grace time.
        l.ready_seen(Some(ready));
        assert!(!l.poll(ready + ms(300), ready + ms(300), Some(ready), SILENCE));
        assert!(l.poll(ready + ms(500), ready + ms(450), Some(ready), SILENCE));
        // A ready line from before the check-in doesn't trigger again.
        let now = ready + ms(600);
        assert_eq!(
            l.checked(now, CheckResult::Imei("351234567890128".into())),
            Transition::Stage("351234567890128".into())
        );
        l.staged(&ok(), false);
        l.rearm(now + s(60));
        l.ready_seen(Some(ready));
        assert!(!l.poll(now + s(61), now + s(61), Some(ready), SILENCE));
        // Done, then a reboot: its ready line checks in at once too.
        let reboot = now + s(70);
        l.ready_seen(Some(reboot + ms(2_300)));
        assert!(l.poll(reboot + ms(2_800), reboot + ms(2_800), Some(reboot), SILENCE));
    }

    /// Against the simulator: an inserted unit prints its ready line ~2.3 s
    /// after power-on and answers a check-in right then.
    #[test]
    fn inserted_unit_is_ready_after_its_main_loop_starts() {
        let devices = DeviceManager::default();
        let h = devices.open("SIM95", Arc::new(Null)).unwrap();
        let abort = AtomicBool::new(false);
        let before = Instant::now();
        sim::insert_unit("SIM95").unwrap();
        let deadline = before + s(5);
        while h.last_ready().is_none_or(|t| t < before) && Instant::now() < deadline {
            std::thread::sleep(ms(20));
        }
        let ready = h.last_ready().expect("ready line seen");
        assert!(ready - before < s(3), "ready after {:?}", ready - before);
        std::thread::sleep(AUTO_READY_GRACE);
        assert!(matches!(check_in(&h, &abort), CheckResult::Imei(_)));
        // Found well before the 10 s minimum boot time of the silence rule.
        assert!(before.elapsed() < AUTO_MIN_BOOT, "{:?}", before.elapsed());
        devices.close_all();
    }

    /// A sleeping battery unit is woken by the check-in's ESC: not "removed".
    #[test]
    fn sleeping_unit_is_woken_not_removed() {
        sim::add_for_test(sim::SimDevice {
            id: 96,
            model: sim::SimModel::Sg301,
            behaviour: sim::SimBehaviour::OnBattery,
            imei: "351234567890961".into(),
            dvr: sim::SimDvr::Fitted,
            dvr_storage: Default::default(),
        });
        let devices = DeviceManager::default();
        let h = devices.open("SIM96", Arc::new(Null)).unwrap();
        let abort = AtomicBool::new(false);
        // The ESC that found it asleep (wake-up takes 6 s; 0.12 s in tests).
        h.write(&[0x1b], KEY_GAP).unwrap();
        assert_eq!(
            recheck_if_woken(&h, &abort),
            CheckResult::Imei("351234567890961".into())
        );
        devices.close_all();
    }

    #[test]
    fn new_slot_checks_in_at_once_then_after_each_silence() {
        let t0 = Instant::now();
        let mut l = SlotLogic::new(t0);
        assert!(l.poll(t0, t0, None, SILENCE));
        assert_eq!(l.checked(t0, CheckResult::NotAlive), Transition::StillEmpty);
        // No output at all: check in after every silence period.
        assert!(!l.poll(t0 + s(4), t0, None, SILENCE));
        assert!(l.poll(t0 + s(5), t0, None, SILENCE));
    }

    #[test]
    fn booting_unit_waits_for_the_minimum_boot_time() {
        let t0 = Instant::now();
        let mut l = SlotLogic::new(t0);
        l.checked(t0, CheckResult::NotAlive);
        // First debug line at +1 s, then a 6 s gap in the boot output.
        let debug = t0 + s(1);
        assert!(!l.poll(t0 + s(2), debug, Some(debug), SILENCE));
        assert!(l.booting());
        assert!(!l.poll(t0 + s(7), debug, Some(debug), SILENCE)); // silent 6 s, but mid-boot
        // After the boot time, the next silence period triggers the check-in.
        let last = t0 + s(9);
        assert!(!l.poll(t0 + s(12), last, Some(debug), SILENCE));
        assert!(l.poll(t0 + s(14), last, Some(debug), SILENCE));
        assert_eq!(
            l.checked(t0 + s(15), CheckResult::Imei("A".into())),
            Transition::Stage("A".into())
        );
        assert!(!l.booting());
    }

    #[test]
    fn boot_clock_counts_from_the_first_debug_line() {
        let t0 = Instant::now();
        let mut l = SlotLogic::new(t0);
        l.checked(t0, CheckResult::NotAlive);
        // "Resetting…" banner (not debug) at +1 s, first debug line at +3 s.
        assert!(!l.poll(t0 + s(1), t0 + s(1), None, SILENCE));
        let debug = t0 + s(3);
        assert!(!l.poll(t0 + s(3), debug, Some(debug), SILENCE));
        assert!(!l.poll(t0 + s(12), debug, Some(debug), SILENCE)); // 11 s from banner, 9 from debug
        assert!(l.poll(t0 + s(13), debug, Some(debug), SILENCE));
    }

    #[test]
    fn reboot_during_staging_is_not_a_swap() {
        let t0 = Instant::now();
        let mut l = SlotLogic::new(t0);
        l.checked(t0, CheckResult::Imei("A".into()));
        // Staging: polls never trigger, whatever the port does.
        let reboot = t0 + s(20);
        assert!(!l.poll(t0 + s(60), reboot, Some(reboot), SILENCE));
        assert_eq!(l.staged(&ok(), false), AfterStage::Final);
        let done = t0 + s(60);
        l.rearm(done);
        // The after-run screen redraws every second: no check-in.
        for i in 1..30 {
            assert!(!l.poll(done + s(i), done + s(i), Some(reboot), SILENCE));
        }
        // The install reboot's debug lines don't count either: only silence.
        assert!(!l.poll(done + s(33), done + s(29), Some(reboot), SILENCE));
        assert!(l.poll(done + s(34), done + s(29), Some(reboot), SILENCE));
    }

    #[test]
    fn same_imei_is_not_staged_again() {
        let t0 = Instant::now();
        let mut l = done_slot(t0, "A");
        assert!(l.poll(t0 + s(5), t0, None, SILENCE));
        assert_eq!(
            l.checked(t0 + s(6), CheckResult::Imei("A".into())),
            Transition::SameUnit
        );
        assert_eq!(l.phase, SlotPhase::Done);
        // Removed, then the same unit plugged back in: still not restaged.
        assert_eq!(
            l.checked(t0 + s(20), CheckResult::NotAlive),
            Transition::Removed
        );
        assert_eq!(
            l.checked(t0 + s(40), CheckResult::Imei("A".into())),
            Transition::SameUnit
        );
    }

    #[test]
    fn different_imei_after_a_check_in_is_staged() {
        let t0 = Instant::now();
        let mut l = done_slot(t0, "A");
        assert_eq!(
            l.checked(t0 + s(6), CheckResult::Imei("B".into())),
            Transition::Stage("B".into())
        );
        assert_eq!(
            l.phase,
            SlotPhase::Staging {
                imei: "B".into(),
                attempt: 1
            }
        );
    }

    #[test]
    fn debug_output_after_done_checks_in_after_the_boot_time() {
        let t0 = Instant::now();
        let mut l = done_slot(t0, "A");
        // Unit swapped within the silence window: the new one prints debug.
        let debug = t0 + s(2);
        assert!(!l.poll(t0 + s(8), t0 + s(8), Some(debug), SILENCE));
        assert!(!l.poll(t0 + s(11), t0 + s(11), Some(debug), SILENCE));
        assert!(l.poll(t0 + s(12), t0 + s(12), Some(debug), SILENCE));
    }

    #[test]
    fn failure_retries_once_then_stays_failed() {
        let t0 = Instant::now();
        let mut l = SlotLogic::new(t0);
        l.checked(t0, CheckResult::Imei("A".into()));
        assert_eq!(l.staged(&fail(), false), AfterStage::Retry);
        assert_eq!(
            l.phase,
            SlotPhase::Staging {
                imei: "A".into(),
                attempt: 2
            }
        );
        assert_eq!(l.staged(&fail(), false), AfterStage::Final);
        assert_eq!(l.phase, SlotPhase::Done);
        assert_eq!(l.last_imei.as_deref(), Some("A"));
    }

    #[test]
    fn cancelled_or_stopping_units_are_not_retried() {
        let t0 = Instant::now();
        let mut l = SlotLogic::new(t0);
        l.checked(t0, CheckResult::Imei("A".into()));
        let cancelled = DeviceOutcome {
            cancelled: true,
            ..fail()
        };
        assert_eq!(l.staged(&cancelled, false), AfterStage::Final);
        let mut l = SlotLogic::new(t0);
        l.checked(t0, CheckResult::Imei("B".into()));
        assert_eq!(l.staged(&fail(), true), AfterStage::Final);
    }

    #[test]
    fn retry_button_restages_the_same_imei_once() {
        let t0 = Instant::now();
        let mut l = done_slot(t0, "A");
        l.request_retry();
        assert!(l.poll(t0 + s(1), t0 + s(1), None, SILENCE));
        assert_eq!(
            l.checked(t0 + s(2), CheckResult::Imei("A".into())),
            Transition::Stage("A".into())
        );
        // A manual retry is a single attempt.
        assert_eq!(l.staged(&fail(), false), AfterStage::Final);
        // Retry with the unit gone: back to empty.
        l.request_retry();
        assert_eq!(
            l.checked(t0 + s(9), CheckResult::NotAlive),
            Transition::Removed
        );
    }

    #[test]
    fn no_imei_checks_again_after_each_silence_period() {
        let t0 = Instant::now();
        let mut l = SlotLogic::new(t0);
        assert_eq!(l.checked(t0, CheckResult::NoImei), Transition::NoImei);
        // Status screen redrawing every second; still re-checked on time.
        assert!(!l.poll(t0 + s(4), t0 + s(4), None, SILENCE));
        assert!(l.poll(t0 + s(5), t0 + s(5), None, SILENCE));
        assert_eq!(
            l.checked(t0 + s(6), CheckResult::Imei("A".into())),
            Transition::Stage("A".into())
        );
    }
}
