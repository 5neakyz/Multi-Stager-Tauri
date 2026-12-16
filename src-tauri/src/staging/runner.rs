//! Per-device staging loop (doc 02 §6–§8).
//!
//! ```text
//! erased = false
//! for step in plan (display order):
//!     if erase rule && step is Firmware/Personality && !erased:
//!         erase_config()                      -> fail: "failed to erase config"
//!     is_alive()                              -> fail: "unit not responding"
//!     push (ESC 6 + XMODEM-1K)                -> fail: "failed to push <label>: …"
//!     install checker (30 s deadline)         -> fail: "install failed / CHECKER TIMEOUT"
//!     responsive (≤30 alive checks)           -> fail: "not responsive after install"
//! for task in after-staging tasks (Reset BT name, erase reports/datastore/debugs):
//!     responsive, send keys, settle           -> fail: "<task>: unit not responding"
//! responsive (once, if any task ran)          -> fail: "not responsive after <task>"
//! ```
//!
//! Every wait checks the device's cancel flag (N-1 / S-6).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::plan::Plan;
use super::progress::{Phase, RunTracker};
use crate::device::DeviceHandle;
use crate::logger;
use crate::protocol::commands::{self, CommandId};
use crate::protocol::markers::{InstallVerdict, evaluate_install};
use crate::protocol::timing::*;
use crate::settings::StepKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceOutcome {
    pub ok: bool,
    pub cancelled: bool,
    pub message: String,
    pub failed_step_id: Option<String>,
}

impl DeviceOutcome {
    fn fail(message: String, step: Option<&str>) -> Self {
        Self {
            ok: false,
            cancelled: false,
            message,
            failed_step_id: step.map(String::from),
        }
    }
    fn cancelled(step: Option<&str>) -> Self {
        Self {
            ok: false,
            cancelled: true,
            message: "Cancelled".into(),
            failed_step_id: step.map(String::from),
        }
    }
}

fn is_cancelled(c: &AtomicBool) -> bool {
    c.load(Ordering::Relaxed)
}

/// Sleep in small slices so cancellation is responsive.
fn sleep_cancellable(d: Duration, cancel: &AtomicBool) -> bool {
    let deadline = Instant::now() + d;
    while Instant::now() < deadline {
        if is_cancelled(cancel) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(25).min(deadline - Instant::now()));
    }
    true
}

pub fn stage_device(
    h: &DeviceHandle,
    plan: &Plan,
    cancel: &Arc<AtomicBool>,
    run: &Arc<RunTracker>,
) -> DeviceOutcome {
    let port = h.port.clone();
    let mut erased = false;
    let mut base_sent = 0u64;
    let set_phase = |phase: Phase, step: Option<usize>| {
        run.device(&port, true, |d| {
            d.phase = phase;
            if step.is_some() {
                d.step_index = step;
            }
        })
    };

    for (i, step) in plan.steps.iter().enumerate() {
        let sid = Some(step.id.as_str());
        if is_cancelled(cancel) {
            return DeviceOutcome::cancelled(sid);
        }

        if plan.erase_before_firm_or_pers
            && matches!(step.kind, StepKind::Firm | StepKind::Pers)
            && !erased
        {
            set_phase(Phase::ErasingConfig, Some(i));
            logger::info(
                &port,
                "Erasing config before first firmware/personality push",
            );
            if !erase_config(h, cancel) {
                if is_cancelled(cancel) {
                    return DeviceOutcome::cancelled(sid);
                }
                return DeviceOutcome::fail("failed to erase config".into(), sid);
            }
            erased = true;
        }

        set_phase(Phase::EnteringDownload, Some(i));
        if !h.is_alive(Some(cancel)) {
            if is_cancelled(cancel) {
                return DeviceOutcome::cancelled(sid);
            }
            return DeviceOutcome::fail(
                format!("failed to push {}: unit not responding", step.label),
                sid,
            );
        }

        set_phase(Phase::Transferring, Some(i));
        logger::info(
            &port,
            format!(
                "Pushing {} ({}, {} bytes)",
                step.label,
                step.file_name,
                step.data.len()
            ),
        );
        let progress_run = run.clone();
        let progress_port = port.clone();
        let base = base_sent;
        let mut acked = 0u64;
        let progress = Box::new(move |n: u64| {
            acked += n;
            let sent = base + acked;
            progress_run.device(&progress_port, false, |d| d.sent = sent);
        });
        if let Err(e) = h.push(step.data.clone(), cancel.clone(), progress) {
            if is_cancelled(cancel) {
                return DeviceOutcome::cancelled(sid);
            }
            logger::error(&port, format!("XMODEM failed for {}: {e}", step.label));
            return DeviceOutcome::fail(format!("failed to push {}: {e}", step.label), sid);
        }
        base_sent += step.data.len() as u64;
        run.device(&port, true, |d| d.sent = base_sent);

        set_phase(Phase::Installing, None);
        match install_check(h, cancel) {
            Ok(m) => logger::info(&port, format!("{}: {m}", step.label)),
            Err(e) => {
                if is_cancelled(cancel) {
                    return DeviceOutcome::cancelled(sid);
                }
                logger::error(&port, format!("{}: {e}", step.label));
                return DeviceOutcome::fail(format!("failed to push {}: {e}", step.label), sid);
            }
        }

        set_phase(Phase::AwaitingResponsive, None);
        if !responsive(h, cancel) {
            if is_cancelled(cancel) {
                return DeviceOutcome::cancelled(sid);
            }
            return DeviceOutcome::fail(
                format!(
                    "failed to push {}: unit not responsive after install",
                    step.label
                ),
                sid,
            );
        }
        set_phase(Phase::StepDone, None);
    }

    let mut last_task = None;
    for &id in &plan.post_staging {
        if is_cancelled(cancel) {
            return DeviceOutcome::cancelled(None);
        }
        let def = commands::get(id);
        run.device(&port, true, |d| {
            d.phase = Phase::PostStaging;
            d.step_index = None;
            d.action = Some(def.label.to_string());
        });
        logger::info(
            &port,
            format!(
                "After staging: {} ({})",
                def.label,
                commands::describe_keys(def.keys)
            ),
        );
        if !send_menu_command(h, def.keys, cancel) {
            if is_cancelled(cancel) {
                return DeviceOutcome::cancelled(None);
            }
            return DeviceOutcome::fail(format!("{}: unit not responding", def.label), None);
        }
        last_task = Some(def.label);
    }
    if let Some(label) = last_task {
        run.device(&port, true, |d| {
            d.phase = Phase::AwaitingResponsive;
            d.action = None;
        });
        if !responsive(h, cancel) {
            if is_cancelled(cancel) {
                return DeviceOutcome::cancelled(None);
            }
            return DeviceOutcome::fail(format!("unit not responsive after {label}"), None);
        }
    }

    DeviceOutcome {
        ok: true,
        cancelled: false,
        message: "Success".into(),
        failed_step_id: None,
    }
}

/// Python `erase_config`: up to 5 alive checks, then `ESC 9 h y`, settle.
pub fn erase_config(h: &DeviceHandle, cancel: &AtomicBool) -> bool {
    let mut alive = false;
    for _ in 0..ALIVE_ATTEMPTS {
        if h.is_alive(Some(cancel)) {
            alive = true;
            break;
        }
        if is_cancelled(cancel) {
            return false;
        }
    }
    if !alive {
        return false;
    }
    if h.write(commands::get(CommandId::EraseConfig).keys, KEY_GAP)
        .is_err()
    {
        return false;
    }
    sleep_cancellable(ERASE_SETTLE, cancel)
}

/// After-staging task: wait for the main menu (≤30 alive checks, the unit may
/// still be busy from the previous task), send the keys, settle.
pub fn send_menu_command(h: &DeviceHandle, keys: &[u8], cancel: &AtomicBool) -> bool {
    responsive(h, cancel)
        && h.write(keys, KEY_GAP).is_ok()
        && sleep_cancellable(ERASE_SETTLE, cancel)
}

/// Install checker (doc 02 §7) with the D-3 fix: a real deadline, always
/// sleeping between polls, and `Ctrl X` sent once.
pub fn install_check(h: &DeviceHandle, cancel: &AtomicBool) -> Result<&'static str, String> {
    let deadline = Instant::now() + INSTALL_TIMEOUT;
    let mut ctrl_x_sent = false;
    loop {
        if is_cancelled(cancel) {
            return Err("cancelled".into());
        }
        match evaluate_install(&h.screen_text()) {
            InstallVerdict::Failed(m) => return Err(m.to_string()),
            InstallVerdict::Passed(m) => return Ok(m),
            InstallVerdict::NeedsCtrlX if !ctrl_x_sent => {
                logger::info(&h.port, "Unit waiting for Ctrl X — confirming install");
                h.write(
                    commands::get(CommandId::ConfirmInstall).keys,
                    Duration::ZERO,
                )?;
                ctrl_x_sent = true;
            }
            _ => {}
        }
        if Instant::now() >= deadline {
            return Err("CHECKER TIMEOUT — no install result from the unit".into());
        }
        if !sleep_cancellable(INSTALL_POLL, cancel) {
            return Err("cancelled".into());
        }
    }
}

/// Post-install: up to 30 alive checks with 500 ms gaps.
pub fn responsive(h: &DeviceHandle, cancel: &AtomicBool) -> bool {
    for _ in 0..RESPONSIVE_ATTEMPTS {
        if is_cancelled(cancel) {
            return false;
        }
        if h.is_alive(Some(cancel)) {
            return true;
        }
        if !sleep_cancellable(RESPONSIVE_GAP, cancel) {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    //! End-to-end staging against the built-in simulator — no hardware.
    use super::*;
    use crate::device::manager::DeviceManager;
    use crate::device::{DeviceEvents, DeviceState};
    use crate::parsing::fields::ScreenFields;
    use crate::settings::Settings;
    use crate::staging::plan;
    use crate::staging::progress::{RunDevice, RunView};

    struct Null;
    impl DeviceEvents for Null {
        fn terminal(&self, _: &str, _: u64, _: &[u8]) {}
        fn fields_changed(&self, _: &str) {}
        fn screen_settled(&self, _: &str, _: &ScreenFields) {}
        fn link_lost(&self, _: &str, _: &str) {}
    }

    fn run_tracker(port: &str) -> Arc<RunTracker> {
        Arc::new(RunTracker::new(
            RunView {
                id: 1,
                running: true,
                started_at: 0,
                finished_at: None,
                steps: vec![],
                devices: vec![RunDevice::queued(port, 0)],
                skipped: vec![],
                sent: 0,
                total: 0,
                auto: false,
                stopping: false,
            },
            Box::new(|_| {}),
        ))
    }

    fn plan_with(dir: &std::path::Path) -> Plan {
        let fw = dir.join("SG14_V_24.5.2.1.bin");
        let mut image = vec![0u8; 3000];
        image.extend_from_slice(b"VER 24.5.2.1\0");
        std::fs::write(&fw, &image).unwrap();
        let pers = dir.join("pers.txt");
        std::fs::write(
            &pers,
            b"CONFIG\r\n\r\nHostIP   10.1.2.3\r\nPersonalityVer TEST_1\r\n",
        )
        .unwrap();
        let mut s = Settings::default();
        s.steps[1].enabled = true;
        s.steps[1].path = Some(fw.to_string_lossy().into());
        s.steps[2].enabled = true;
        s.steps[2].path = Some(pers.to_string_lossy().into());
        plan::build(&s).unwrap()
    }

    #[test]
    fn stages_simulated_unit_end_to_end() {
        let dir = tempfile::tempdir().unwrap();
        let plan = plan_with(dir.path());
        let devices = DeviceManager::default();
        let h = devices.open("SIM1", Arc::new(Null)).unwrap();
        assert!(h.is_alive(None));
        let run = run_tracker("SIM1");
        let cancel = Arc::new(AtomicBool::new(false));
        let out = stage_device(&h, &plan, &cancel, &run);
        assert!(out.ok, "{out:?}");
        let v = run.snapshot();
        assert_eq!(v.devices[0].sent, plan.bytes_per_device());
        devices.close_all();
    }

    #[test]
    fn runs_after_staging_tasks() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = plan_with(dir.path());
        plan.steps.clear();
        plan.post_staging = commands::POST_STAGING.to_vec();
        let devices = DeviceManager::default();
        let h = devices.open("SIM3", Arc::new(Null)).unwrap();
        let run = run_tracker("SIM3");
        let out = stage_device(&h, &plan, &Arc::new(AtomicBool::new(false)), &run);
        assert!(out.ok, "{out:?}");
        devices.close_all();
    }

    #[test]
    fn ctrl_x_unit_is_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        let mut plan = plan_with(dir.path());
        plan.steps.truncate(1); // firmware only
        let devices = DeviceManager::default();
        let h = devices.open("SIM2", Arc::new(Null)).unwrap();
        let run = run_tracker("SIM2");
        let out = stage_device(&h, &plan, &Arc::new(AtomicBool::new(false)), &run);
        assert!(out.ok, "{out:?}");
        devices.close_all();
    }

    /// Log-derived sequences the app has to sit through: the ML12 double boot
    /// (deaf while `PI: Replacing..`) and a unit asleep on battery.
    #[test]
    fn stages_ml12_and_sleeping_sg301() {
        use crate::serial::sim::{self, SimBehaviour, SimDevice, SimModel};
        for (id, model, behaviour) in [
            (93, SimModel::Ml12, SimBehaviour::Normal),
            (94, SimModel::Sg301, SimBehaviour::OnBattery),
        ] {
            sim::add_for_test(SimDevice {
                id,
                model,
                behaviour,
                imei: format!("3512345600{id:04}0"),
                dvr: sim::SimDvr::Fitted,
                dvr_storage: Default::default(),
            });
            let port = format!("SIM{id}");
            let dir = tempfile::tempdir().unwrap();
            let plan = plan_with(dir.path());
            let devices = DeviceManager::default();
            let h = devices.open(&port, Arc::new(Null)).unwrap();
            let run = run_tracker(&port);
            let out = stage_device(&h, &plan, &Arc::new(AtomicBool::new(false)), &run);
            assert!(out.ok, "{port}: {out:?}");
            devices.close_all();
        }
    }

    #[test]
    fn unresponsive_unit_fails_fast_and_cancel_works() {
        let dir = tempfile::tempdir().unwrap();
        let plan = plan_with(dir.path());
        let devices = DeviceManager::default();
        let h = devices.open("SIM4", Arc::new(Null)).unwrap();
        let run = run_tracker("SIM4");
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            c2.store(true, Ordering::Relaxed);
        });
        let started = Instant::now();
        let out = stage_device(&h, &plan, &cancel, &run);
        assert!(out.cancelled, "{out:?}");
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(h.state(), DeviceState::Probing);
        devices.close_all();
    }
}
