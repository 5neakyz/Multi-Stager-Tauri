//! DVR firmware update (DVR Monitor → Update). Never part of a staging run.
//!
//! ```text
//! start (DVR Monitor → Update, file from Setup → DVR update):
//!   stop the DVR monitor on the port (restarted at the end)
//!   device → Staging (no typed keys, no runs, no quick commands)
//!   push the .deb (ESC 6 + XMODEM-1K)      -> fail: "push to the tracker failed"
//!   install checker + responsive           -> the tracker stores it and restarts
//!   ESC 9 e o: wait ≤3 min for the DVR to show Connected
//!   ESC 9 e u (DVR Firmware Update screen), then follow its State line:
//!     0  no package stored    ≥15 s        -> fail: the push did not take
//!     1  package validating                   wait
//!     3  package stored                       press u (again after 10 s, ≤3 times)
//!     5  waiting for DVR      ≥90 s        -> press c, fail: DVR did not respond
//!     7/8 sending package     no progress 60 s -> press c, fail: stalled
//!     9  DVR validating                       wait
//!     10 update sent, DVR rebooting           press c, go on
//!     other                   ≥120 s       -> press c, fail
//!   ESC 9 e o: wait ≤5 min for F/W Version = the package version
//!   end: ESC (or the DVR monitor again), device → Ready
//! ```
//!
//! On the update screen only `u` and `c` are ever sent (and ESC to leave);
//! every wait checks the cancel flag. Cancel presses `c` once `u` was pressed
//! ("Cancel in-progress update").

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::device::{DeviceHandle, DeviceState};
use crate::events;
use crate::logger;
use crate::parsing::dvr::DvrSnapshot;
use crate::parsing::dvr_update::{self as parse, UpdateScreen, state};
use crate::protocol::timing::*;
use crate::settings;
use crate::staging::progress::now_ms;
use crate::staging::runner;
use crate::state::AppState;

const ESC: u8 = 0x1B;
const POLL: Duration = Duration::from_millis(200);
/// After `ESC`: the DVR Firmware Update screen (all lowercase).
const UPDATE_SCREEN_KEYS: &[u8] = b"9eu";
/// After `ESC`: the DVR Commissioning screen (see `CommandId::DvrScreen`).
const DVR_SCREEN_KEYS: &[u8] = b"9eo";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdatePhase {
    /// Package → tracker (XMODEM).
    Pushing,
    /// The tracker stores the package and restarts.
    Storing,
    /// Waiting on `9 e o` for the DVR to show `Connected`.
    Connecting,
    /// Opening `9 e u`.
    Opening,
    /// Following the update screen (tracker → DVR).
    Updating,
    /// Update sent: waiting for the DVR to report the new version.
    Rebooting,
    Passed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrUpdateView {
    pub port: String,
    pub active: bool,
    pub phase: UpdatePhase,
    pub message: String,
    pub file_name: String,
    /// Package version (`2.18-9`), if the file has one.
    pub version: Option<String>,
    /// Package bytes acknowledged by the tracker / package size.
    pub sent: u64,
    pub total: u64,
    /// The update screen's `State` number and text.
    pub dvr_state: Option<u32>,
    pub dvr_state_text: Option<String>,
    /// Tracker → DVR: bytes sent / package size (states 7 and 8).
    pub dvr_progress: Option<(u64, u64)>,
    pub starting_version: Option<String>,
    /// The DVR's F/W as last seen (update screen, then DVR Commissioning).
    pub current_version: Option<String>,
    pub started_at: u64,
    pub finished_at: Option<u64>,
}

struct Job {
    view: DvrUpdateView,
    cancel: Arc<AtomicBool>,
    last_emit: Option<Instant>,
}

#[derive(Default)]
pub struct DvrUpdater {
    jobs: Mutex<HashMap<String, Job>>,
}

enum Stop {
    Cancelled,
    Failed(String),
}

type Step<T> = Result<T, Stop>;

fn fail<T>(message: impl Into<String>) -> Step<T> {
    Err(Stop::Failed(message.into()))
}

impl DvrUpdater {
    pub fn views(&self) -> Vec<DvrUpdateView> {
        let mut v: Vec<DvrUpdateView> =
            self.jobs.lock().unwrap().values().map(|j| j.view.clone()).collect();
        v.sort_by_key(|x| crate::serial::ports::sort_key(&x.port));
        v
    }

    pub fn emit(&self, app: &AppHandle) {
        let _ = app.emit(events::DVR_UPDATE, self.views());
    }

    pub fn is_active(&self, port: &str) -> bool {
        self.jobs
            .lock()
            .unwrap()
            .get(port)
            .is_some_and(|j| j.view.active)
    }

    pub fn any_active(&self) -> bool {
        self.jobs.lock().unwrap().values().any(|j| j.view.active)
    }

    fn view(&self, port: &str) -> Option<DvrUpdateView> {
        self.jobs.lock().unwrap().get(port).map(|j| j.view.clone())
    }

    /// Change a port's view; progress-only changes are throttled.
    fn update(&self, app: &AppHandle, port: &str, force: bool, f: impl FnOnce(&mut DvrUpdateView)) {
        let emit = {
            let mut jobs = self.jobs.lock().unwrap();
            let Some(j) = jobs.get_mut(port) else {
                return;
            };
            f(&mut j.view);
            let now = Instant::now();
            let due = force || j.last_emit.is_none_or(|t| now.duration_since(t) >= PROGRESS_EMIT_INTERVAL);
            if due {
                j.last_emit = Some(now);
            }
            due
        };
        if emit {
            self.emit(app);
        }
    }

    fn set_phase(&self, app: &AppHandle, port: &str, phase: UpdatePhase, message: &str) {
        self.update(app, port, true, |v| {
            v.phase = phase;
            v.message = message.to_string();
        });
    }

    /// Update the DVR behind `port` with the Setup → DVR update package.
    pub fn start(&self, app: &AppHandle, port: &str) -> Result<(), String> {
        let st = app.state::<AppState>();
        let (enabled, path) = {
            let s = st.settings.lock().unwrap();
            (s.dvr_monitor, s.dvr_firmware.clone())
        };
        if !enabled {
            return Err("Enable the DVR monitor in Settings → Dev first.".into());
        }
        if st.connecting.load(Ordering::Relaxed) {
            return Err("Wait for connect to finish.".into());
        }
        if st.run_active.load(Ordering::Relaxed) {
            return Err("A DVR update can't start during a run or auto stage.".into());
        }
        let path = path.ok_or("Choose the DVR firmware file in Setup → DVR update first.")?;
        let data = std::fs::read(&path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                format!("DVR firmware file not found: {path}")
            } else {
                format!("Cannot read the DVR firmware file: {e}")
            }
        })?;
        if data.is_empty() {
            return Err(format!("The DVR firmware file is empty: {path}"));
        }
        let h = st
            .devices
            .handle(port)
            .ok_or_else(|| format!("{port} is not connected."))?;
        if self.is_active(port) {
            return Err(format!("{port} is already updating its DVR."));
        }
        if h.state() != DeviceState::Ready {
            return Err(format!("{port} isn't ready (it must show its main menu first)."));
        }
        let file = settings::dvr_firmware_view(Some(&path));
        let file_name = file.file_name.unwrap_or_default();
        let version = file.version;

        // The monitor would fight over the screen: stop it, restart it at the end.
        let was_monitoring = st.dvr.is_monitoring(port);
        if was_monitoring {
            st.dvr.stop(app, Some(&[port.to_string()]), "DVR firmware update");
        }
        let starting = st.dvr.latest(port).and_then(|(s, _)| s.fw_version);
        let cancel = Arc::new(AtomicBool::new(false));
        self.jobs.lock().unwrap().insert(
            port.to_string(),
            Job {
                view: DvrUpdateView {
                    port: port.to_string(),
                    active: true,
                    phase: UpdatePhase::Pushing,
                    message: "Starting…".into(),
                    file_name: file_name.clone(),
                    version: version.clone(),
                    sent: 0,
                    total: data.len() as u64,
                    dvr_state: None,
                    dvr_state_text: None,
                    dvr_progress: None,
                    starting_version: starting.clone(),
                    current_version: starting.clone(),
                    started_at: now_ms(),
                    finished_at: None,
                },
                cancel: cancel.clone(),
                last_emit: None,
            },
        );
        st.devices.set_state(port, DeviceState::Staging, None);
        st.emit_devices();
        self.emit(app);
        logger::info(
            port,
            format!(
                "DVR update: {file_name} ({} bytes{}), DVR F/W now {}",
                data.len(),
                version.as_deref().map(|v| format!(", version {v}")).unwrap_or_default(),
                starting.as_deref().unwrap_or("unknown")
            ),
        );
        let app2 = app.clone();
        let data = Arc::new(data);
        std::thread::Builder::new()
            .name(format!("dvr-update-{port}"))
            .spawn(move || run(app2, h, data, version, cancel, was_monitoring))
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn cancel(&self, app: &AppHandle, port: &str) -> Result<(), String> {
        let jobs = self.jobs.lock().unwrap();
        let j = jobs
            .get(port)
            .filter(|j| j.view.active)
            .ok_or_else(|| format!("{port} isn't updating its DVR."))?;
        j.cancel.store(true, Ordering::Relaxed);
        drop(jobs);
        logger::warn(port, "DVR update: cancel requested");
        self.update(app, port, true, |v| v.message = "Cancelling…".into());
        Ok(())
    }

    /// Remove a finished update's result from the view.
    pub fn dismiss(&self, app: &AppHandle, port: &str) {
        self.jobs
            .lock()
            .unwrap()
            .retain(|p, j| p != port || j.view.active);
        self.emit(app);
    }

    /// App exit: stop every update (the units are being closed anyway).
    pub fn shutdown(&self) {
        for j in self.jobs.lock().unwrap().values() {
            j.cancel.store(true, Ordering::Relaxed);
        }
    }
}

fn run(
    app: AppHandle,
    h: DeviceHandle,
    data: Arc<Vec<u8>>,
    version: Option<String>,
    cancel: Arc<AtomicBool>,
    was_monitoring: bool,
) {
    let st = app.state::<AppState>();
    let port = h.port.clone();
    let (phase, message) = match drive(&app, &h, data, version.as_deref(), &cancel) {
        Ok(m) => {
            logger::info(&port, format!("DVR update: PASS - {m}"));
            (UpdatePhase::Passed, m)
        }
        Err(Stop::Cancelled) => {
            logger::warn(&port, "DVR update: cancelled");
            (UpdatePhase::Cancelled, "Cancelled".to_string())
        }
        Err(Stop::Failed(m)) => {
            logger::error(&port, format!("DVR update: FAIL - {m}"));
            (UpdatePhase::Failed, m)
        }
    };
    // Give the unit back: on the monitored DVR screen again, else at the main
    // menu (single keys on the DVR screens are live DVR commands).
    if h.state() == DeviceState::Staging {
        if !was_monitoring {
            let _ = h.write(&[ESC], Duration::ZERO);
        }
        st.devices.set_state(&port, DeviceState::Ready, None);
        st.emit_devices();
    }
    st.dvr_update.update(&app, &port, true, |v| {
        v.active = false;
        v.phase = phase;
        v.message = message;
        v.finished_at = Some(now_ms());
    });
    if was_monitoring
        && h.state() == DeviceState::Ready
        && let Err(e) = st.dvr.start(&app, std::slice::from_ref(&port), false)
    {
        logger::warn(&port, format!("DVR monitor not restarted after the update: {e}"));
    }
}

/// Cancelled, or the port failed.
fn check(h: &DeviceHandle, cancel: &AtomicBool) -> Step<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(Stop::Cancelled);
    }
    if h.state() == DeviceState::Error {
        return fail("port lost");
    }
    Ok(())
}

/// After a failed wait: cancelled / port lost win over `message`.
fn failed<T>(h: &DeviceHandle, cancel: &AtomicBool, message: impl Into<String>) -> Step<T> {
    check(h, cancel)?;
    fail(message)
}

fn drive(
    app: &AppHandle,
    h: &DeviceHandle,
    data: Arc<Vec<u8>>,
    version: Option<&str>,
    cancel: &Arc<AtomicBool>,
) -> Step<String> {
    let st = app.state::<AppState>();
    let up = &st.dvr_update;
    let port = h.port.as_str();

    // 1. The package to the tracker, the same way staging pushes a file.
    up.set_phase(app, port, UpdatePhase::Pushing, "Pushing the package to the tracker");
    if !h.is_alive(Some(cancel)) {
        return failed(h, cancel, "tracker not responding (no main menu)");
    }
    let total = data.len() as u64;
    let (app2, port2) = (app.clone(), port.to_string());
    let mut acked = 0u64;
    let progress = Box::new(move |n: u64| {
        acked += n;
        app2.state::<AppState>()
            .dvr_update
            .update(&app2, &port2, false, |v| v.sent = acked.min(total));
    });
    if let Err(e) = h.push(data, cancel.clone(), progress) {
        return failed(h, cancel, format!("push to the tracker failed: {e}"));
    }
    up.update(app, port, true, |v| {
        v.sent = total;
        v.phase = UpdatePhase::Storing;
        v.message = "The tracker is storing the package (it restarts)".into();
    });
    match runner::install_check(h, cancel) {
        Ok(m) => logger::info(port, format!("DVR update: package stored, {m}")),
        Err(e) => return failed(h, cancel, format!("the tracker did not take the package: {e}")),
    }
    if !runner::responsive(h, cancel) {
        return failed(h, cancel, "the tracker did not come back after storing the package");
    }

    // 2. The DVR must be connected before the tracker can send it anything.
    up.set_phase(app, port, UpdatePhase::Connecting, "Waiting for the DVR to connect (9 e o)");
    wait_for_dvr(app, h, cancel)?;

    // 3. The tracker sends it to the DVR (`9 e u`).
    up.set_phase(app, port, UpdatePhase::Opening, "Opening the DVR Firmware Update screen (9 e u)");
    open_update_screen(h, cancel)?;
    follow_update_screen(h, cancel, |s, new_state| {
        up.update(app, port, new_state, |v| {
            v.phase = UpdatePhase::Updating;
            v.message = describe(s);
            v.dvr_state = Some(s.state);
            v.dvr_state_text = Some(s.text.clone());
            v.dvr_progress = s.progress;
            if s.starting_version.is_some() {
                v.starting_version = s.starting_version.clone();
            }
            if s.current_version.is_some() {
                v.current_version = s.current_version.clone();
            }
        })
    })?;

    // 4. The DVR reboots into the new firmware (`9 e o`).
    up.set_phase(
        app,
        port,
        UpdatePhase::Rebooting,
        "Update sent: the DVR is rebooting. Waiting for it to report the new version",
    );
    verify(app, h, version, cancel)
}

/// `ESC` + confirmed main menu, then `keys`, until `seen()` (≤3 tries).
fn open(h: &DeviceHandle, cancel: &AtomicBool, keys: &[u8], seen: impl Fn() -> bool) -> Step<bool> {
    for _ in 0..DVR_ENTER_ATTEMPTS {
        check(h, cancel)?;
        if !h.is_alive(Some(cancel)) {
            continue;
        }
        h.write(keys, KEY_GAP).map_err(Stop::Failed)?;
        let deadline = Instant::now() + DVR_ENTER_WAIT;
        while Instant::now() < deadline {
            check(h, cancel)?;
            if seen() {
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    check(h, cancel)?;
    Ok(false)
}

fn open_update_screen(h: &DeviceHandle, cancel: &AtomicBool) -> Step<()> {
    let seen = || parse::parse_update_screen(&h.screen_text()).is_some();
    if open(h, cancel, UPDATE_SCREEN_KEYS, seen)? {
        Ok(())
    } else {
        fail("the DVR Firmware Update screen (9 e u) did not open")
    }
}

/// What the view says for an update screen state.
fn describe(s: &UpdateScreen) -> String {
    match s.state {
        state::NO_PACKAGE => "Tracker: no package stored".into(),
        state::VALIDATING => "Tracker: validating the package".into(),
        state::STORED => "Tracker: package stored, starting the update (u)".into(),
        state::WAITING_FOR_DVR => "Waiting for the DVR to respond".into(),
        state::SENDING | state::SENDING_LAST => "Sending the package to the DVR".into(),
        state::DVR_VALIDATING => "The DVR is validating the package".into(),
        state::SENT => "Update sent: the DVR is rebooting".into(),
        _ => s.describe(),
    }
}

/// Drive the update screen from "package stored" to "update sent" (state 10).
/// `report(frame, new_state)` is called for every changed frame.
fn follow_update_screen(
    h: &DeviceHandle,
    cancel: &AtomicBool,
    mut report: impl FnMut(&UpdateScreen, bool),
) -> Step<()> {
    let port = h.port.as_str();
    let press = |key: u8, why: &str| {
        logger::info(port, format!("DVR update: pressing {} ({why})", key as char));
        h.write(&[key], Duration::ZERO).map_err(Stop::Failed)
    };
    let started = Instant::now();
    let mut last: Option<UpdateScreen> = None;
    let mut state_since = started;
    let mut last_frame = started;
    let mut presses = 0u32;
    let mut last_press: Option<Instant> = None;
    let mut progress_at = started;
    let mut reopened = false;
    loop {
        if cancel.load(Ordering::Relaxed) {
            if presses > 0 {
                let _ = press(b'c', "cancel the in-progress update");
            }
            return Err(Stop::Cancelled);
        }
        check(h, cancel)?;
        let now = Instant::now();
        if now.duration_since(started) >= DVR_UPDATE_TIMEOUT {
            let _ = press(b'c', "cancel: taking too long");
            return fail(format!(
                "the update did not finish within {} min",
                DVR_UPDATE_TIMEOUT.as_secs() / 60
            ));
        }
        match parse::parse_update_screen(&h.screen_text()) {
            None => {
                if now.duration_since(last_frame) >= DVR_UPDATE_FRAME_GAP {
                    if reopened {
                        return fail("the DVR Firmware Update screen stopped redrawing");
                    }
                    logger::warn(port, "DVR update: update screen not redrawing; opening it again");
                    open_update_screen(h, cancel)?;
                    reopened = true;
                    last_frame = Instant::now();
                }
            }
            Some(s) => {
                last_frame = now;
                let new_state = last.as_ref().map(|l| l.state) != Some(s.state);
                if new_state {
                    state_since = now;
                    logger::info(port, format!("DVR update: {}", s.describe()));
                }
                let counters = (s.retries, s.error_code);
                if last.as_ref().map(|l| (l.retries, l.error_code)) != Some(counters)
                    && (s.retries.unwrap_or(0) > 0 || s.error_code.unwrap_or(0) > 0)
                {
                    logger::warn(
                        port,
                        format!(
                            "DVR update: retries {}, from state {}, error code {}",
                            s.retries.unwrap_or(0),
                            s.from_state.unwrap_or(0),
                            s.error_code.unwrap_or(0)
                        ),
                    );
                }
                if s.progress != last.as_ref().and_then(|l| l.progress) {
                    progress_at = now;
                }
                if last.as_ref() != Some(&s) {
                    report(&s, new_state);
                }
                let in_state = now.duration_since(state_since);
                match s.state {
                    state::NO_PACKAGE if in_state >= DVR_UPDATE_NO_PACKAGE => {
                        return fail("the tracker has no DVR package stored (state 0): the push did not take");
                    }
                    state::STORED
                        if last_press.is_none_or(|t| now.duration_since(t) >= DVR_UPDATE_PRESS_RETRY) =>
                    {
                        if presses >= DVR_UPDATE_PRESSES {
                            return fail("the tracker did not start the update (still state 3 after pressing u)");
                        }
                        press(b'u', "update DVR with stored package")?;
                        presses += 1;
                        last_press = Some(now);
                    }
                    state::WAITING_FOR_DVR if in_state >= DVR_UPDATE_RESPONSE_TIMEOUT => {
                        let _ = press(b'c', "cancel: no DVR response");
                        return fail(format!(
                            "the DVR did not respond (state 5, waiting for DVR response, for {} s). \
                             Check the DVR is connected and awake, then try again",
                            in_state.as_secs()
                        ));
                    }
                    state::SENDING | state::SENDING_LAST if now.duration_since(progress_at) >= DVR_UPDATE_STALL => {
                        let _ = press(b'c', "cancel: transfer stalled");
                        let at = s
                            .progress
                            .map(|(a, b)| format!(" at {a}/{b} bytes"))
                            .unwrap_or_default();
                        return fail(format!("sending to the DVR stalled{at}"));
                    }
                    state::SENT => {
                        press(b'c', "reset screen")?;
                        return Ok(());
                    }
                    state::NO_PACKAGE
                    | state::STORED
                    | state::WAITING_FOR_DVR
                    | state::SENDING
                    | state::SENDING_LAST => {}
                    _ if in_state >= DVR_UPDATE_STATE_TIMEOUT => {
                        let _ = press(b'c', "cancel: stuck");
                        return fail(format!(
                            "the tracker stayed at \"{}\" for {} s",
                            s.describe(),
                            in_state.as_secs()
                        ));
                    }
                    _ => {}
                }
                last = Some(s);
            }
        }
        std::thread::sleep(POLL);
    }
}

/// Open the DVR Commissioning screen and watch its frames until `done`
/// returns a result, re-opening it when it stops redrawing. `Ok(None)` after
/// `timeout`. The DVR's F/W goes to the view as it changes.
fn watch_dvr_screen<T>(
    app: &AppHandle,
    h: &DeviceHandle,
    cancel: &AtomicBool,
    timeout: Duration,
    mut done: impl FnMut(&DvrSnapshot) -> Option<T>,
) -> Step<Option<T>> {
    let st = app.state::<AppState>();
    let up = &st.dvr_update;
    let port = h.port.as_str();
    let fresh_frame = |since: Instant| st.dvr.latest(port).is_some_and(|(_, t)| t > since);
    let opened = Instant::now();
    if !open(h, cancel, DVR_SCREEN_KEYS, || fresh_frame(opened))? {
        return fail("the DVR Commissioning screen (9 e o) did not open");
    }
    let deadline = opened + timeout;
    let mut shown = up.view(port).and_then(|v| v.current_version);
    let mut reopened_at = Instant::now();
    loop {
        check(h, cancel)?;
        let latest = st.dvr.latest(port).filter(|(_, t)| *t > opened);
        if let Some((snap, _)) = &latest {
            if snap.fw_version.is_some() && snap.fw_version != shown {
                shown = snap.fw_version.clone();
                if let Some(fw) = &shown {
                    logger::info(port, format!("DVR update: DVR reports F/W {fw}"));
                }
                let fw = shown.clone();
                up.update(app, port, true, |v| v.current_version = fw);
            }
            if let Some(r) = done(snap) {
                return Ok(Some(r));
            }
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        // The screen went away (the tracker restarted…): open it again.
        let stale = latest.is_none_or(|(_, t)| t.elapsed() >= DVR_REENTER);
        if stale && reopened_at.elapsed() >= DVR_REENTER {
            reopened_at = Instant::now();
            let since = Instant::now();
            open(h, cancel, DVR_SCREEN_KEYS, || fresh_frame(since))?;
        }
        std::thread::sleep(POLL);
    }
}

/// Before `u`: the DVR must be connected, or the tracker waits for its
/// response forever (state 5, `docs/example_logs/dvr_test_failed_update`).
fn wait_for_dvr(app: &AppHandle, h: &DeviceHandle, cancel: &AtomicBool) -> Step<()> {
    let connected = watch_dvr_screen(app, h, cancel, DVR_UPDATE_CONNECT_WAIT, |s| s.connected().then_some(()))?;
    match connected {
        Some(()) => Ok(()),
        None => fail(format!(
            "the DVR is not connected: the DVR Commissioning screen did not show it Connected within {} min",
            DVR_UPDATE_CONNECT_WAIT.as_secs() / 60
        )),
    }
}

/// After state 10: wait for the DVR to report the package's version.
fn verify(app: &AppHandle, h: &DeviceHandle, version: Option<&str>, cancel: &AtomicBool) -> Step<String> {
    let st = app.state::<AppState>();
    let port = h.port.as_str();
    let starting = st.dvr_update.view(port).and_then(|v| v.starting_version);
    let mut last_fw: Option<String> = None;
    let updated = watch_dvr_screen(app, h, cancel, DVR_UPDATE_VERIFY_TIMEOUT, |s| {
        let fw = s.fw_version.clone()?;
        last_fw = Some(fw.clone());
        let done = match version {
            Some(v) => parse::fw_matches(&fw, v),
            // No version to compare: any change from the starting one.
            None => starting.as_deref().is_some_and(|s| s != fw),
        };
        done.then_some(fw)
    })?;
    if let Some(fw) = updated {
        return Ok(format!("DVR updated, it reports F/W {fw}"));
    }
    let mins = DVR_UPDATE_VERIFY_TIMEOUT.as_secs() / 60;
    fail(match (version, last_fw) {
        (Some(v), Some(fw)) => {
            format!("the DVR still reports F/W {fw} {mins} min after the update (expected {v})")
        }
        (None, Some(fw)) => format!(
            "the DVR still reports F/W {fw} {mins} min after the update (the file has no version to compare)"
        ),
        (_, None) => format!("the DVR reported no F/W version within {mins} min of the update"),
    })
}

#[cfg(test)]
mod tests {
    //! The update screen against the built-in simulator — no hardware, no app.
    use super::*;
    use crate::device::DeviceEvents;
    use crate::device::manager::DeviceManager;
    use crate::parsing::dvr_update::tests::deb_with_version;
    use crate::parsing::fields::ScreenFields;
    use crate::serial::sim::{self, SimBehaviour, SimDevice, SimDvr, SimModel};

    struct Null;
    impl DeviceEvents for Null {
        fn terminal(&self, _: &str, _: u64, _: &[u8]) {}
        fn fields_changed(&self, _: &str) {}
        fn screen_settled(&self, _: &str, _: &ScreenFields) {}
        fn link_lost(&self, _: &str, _: &str) {}
    }

    fn unit(id: u32, dvr: SimDvr) -> String {
        sim::add_for_test(SimDevice {
            id,
            model: SimModel::Sg14,
            behaviour: SimBehaviour::Normal,
            imei: format!("3512345600{id:04}0"),
            dvr,
            dvr_storage: Default::default(),
        });
        format!("SIM{id}")
    }

    /// Push the package and wait for the tracker to restart (steps 1 of `drive`).
    fn push(h: &DeviceHandle, cancel: &Arc<AtomicBool>, version: &str) {
        let deb = Arc::new(deb_with_version(version));
        h.push(deb, cancel.clone(), Box::new(|_| {})).unwrap();
        runner::install_check(h, cancel).unwrap();
        assert!(runner::responsive(h, cancel));
    }

    /// F/W on the DVR Commissioning screen once the DVR is identified.
    fn dvr_fw(h: &DeviceHandle, cancel: &AtomicBool) -> Option<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        assert!(h.is_alive(Some(cancel)));
        h.write(DVR_SCREEN_KEYS, KEY_GAP).unwrap();
        while Instant::now() < deadline {
            let snap = crate::parsing::dvr::parse(&h.screen_text());
            if let Some(fw) = snap.and_then(|s| s.fw_version) {
                return Some(fw);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    #[test]
    fn updates_the_simulated_dvr() {
        let port = unit(81, SimDvr::Fitted);
        let devices = DeviceManager::default();
        let h = devices.open(&port, Arc::new(Null)).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        assert_eq!(dvr_fw(&h, &cancel).as_deref(), Some("1.0.1_2.18-1"));
        push(&h, &cancel, "2.18-9");
        open_update_screen(&h, &cancel).ok().unwrap();
        let mut states = Vec::new();
        follow_update_screen(&h, &cancel, |s, new| {
            if new {
                states.push(s.state);
            }
        })
        .ok()
        .expect("reaches state 10");
        assert_eq!(states.first(), Some(&state::STORED));
        // At test speed states 7–9 can pass between two polls.
        assert!(states.contains(&state::WAITING_FOR_DVR), "{states:?}");
        assert_eq!(states.last(), Some(&state::SENT));
        // `c` reset the screen: the package is gone.
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(parse::parse_update_screen(&h.screen_text()).map(|s| s.state), Some(state::NO_PACKAGE));
        // The DVR rebooted into the package's version.
        let fw = dvr_fw(&h, &cancel).unwrap();
        assert!(parse::fw_matches(&fw, "2.18-9"), "{fw}");
        devices.close_all();
    }

    #[test]
    fn missing_dvr_never_answers_and_cancel_presses_c() {
        let port = unit(82, SimDvr::None);
        let devices = DeviceManager::default();
        let h = devices.open(&port, Arc::new(Null)).unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        push(&h, &cancel, "2.18-9");
        open_update_screen(&h, &cancel).ok().unwrap();
        let c2 = cancel.clone();
        let mut stuck_at = None;
        let r = follow_update_screen(&h, &cancel, |s, _| {
            if s.state == state::WAITING_FOR_DVR {
                stuck_at = Some(s.state);
                c2.store(true, Ordering::Relaxed);
            }
        });
        assert!(matches!(r, Err(Stop::Cancelled)));
        assert_eq!(stuck_at, Some(state::WAITING_FOR_DVR));
        // Cancel pressed `c`: back to validating / stored, not stuck at 5.
        std::thread::sleep(Duration::from_millis(100));
        let s = parse::parse_update_screen(&h.screen_text()).unwrap();
        assert!(matches!(s.state, state::VALIDATING | state::STORED), "{s:?}");
        devices.close_all();
    }

    #[test]
    fn simulated_units_start_with_a_stored_package() {
        let port = unit(83, SimDvr::Fitted);
        let devices = DeviceManager::default();
        let h = devices.open(&port, Arc::new(Null)).unwrap();
        let cancel = AtomicBool::new(false);
        open_update_screen(&h, &cancel).ok().unwrap();
        let s = parse::parse_update_screen(&h.screen_text()).unwrap();
        assert_eq!(s.state, state::STORED);
        assert_eq!(s.text, "package stored. Press [u] to update");
        assert_eq!(describe(&s), "Tracker: package stored, starting the update (u)");
        devices.close_all();
    }
}
