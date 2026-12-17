//! Run coordinator (P-10, P-14…P-16, P-25, N-1, N-2).
//!
//! ```text
//! start_run:
//!   plan = validate(settings)                  -> error before touching any unit
//!   targets = devices in state Ready           (alive subset; others "skipped")
//!   spawn one thread per target → runner::stage_device
//!   join all
//!   record per-device pushed files (S-5), log results
//!   send the chosen after-run screen to every connected device
//!     (Production Test ESC f by default; Status ESC 4, Sys Info ESC g, or none)
//!   tracker: wait ≤5 s per device for a settled screen with an IMEI
//!     (skipped when no screen is sent)
//!   enable continuous tracker capture
//! ```

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use crate::device::{DeviceHandle, DeviceState};
use crate::events;
use crate::logger;
use crate::parsing::fields;
use crate::protocol::commands;
use crate::protocol::timing::{KEY_GAP, TRACKER_POST_RUN_WAIT, TRACKER_SETTLE};
use crate::settings::StepKind;
use crate::staging::plan::{self, Plan};
use crate::staging::progress::{Phase, RunDevice, RunStep, RunTracker, RunView, now_ms};
use crate::staging::runner::{self, DeviceOutcome};
use crate::state::AppState;

pub fn start_run(app: AppHandle) -> Result<u64, String> {
    let st = app.state::<AppState>();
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
        let all = st.devices.handles();
        let (targets, skipped): (Vec<_>, Vec<_>) = all
            .into_iter()
            .partition(|h| h.state() == DeviceState::Ready);
        if targets.is_empty() {
            return Err(
                "No ready devices — connect and wait for green before running.".to_string(),
            );
        }
        Ok((plan, targets, skipped))
    })();
    let (plan, targets, skipped) = match prepared {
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
        steps: run_steps(&plan),
        devices: targets
            .iter()
            .map(|h| RunDevice::queued(&h.port, per_device))
            .collect(),
        skipped: skipped.iter().map(|h| h.port.clone()).collect(),
        sent: 0,
        total: per_device * targets.len() as u64,
        auto: false,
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

    let mut cancels = HashMap::new();
    for h in &targets {
        cancels.insert(h.port.clone(), Arc::new(AtomicBool::new(false)));
        st.devices.set_state(&h.port, DeviceState::Staging, None);
    }
    *st.cancels.lock().unwrap() = cancels.clone();
    st.emit_devices();
    tracker.update(true, |_| {});

    logger::info(
        "stager",
        format!(
            "Run #{id}: {} step(s) [{}] on {} device(s){}",
            plan.steps.len() + plan.post_staging.len(),
            describe_plan(&plan),
            targets.len(),
            if skipped.is_empty() {
                String::new()
            } else {
                format!(
                    "; skipped (not ready): {}",
                    skipped
                        .iter()
                        .map(|h| h.port.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        ),
    );

    let plan = Arc::new(plan);
    std::thread::Builder::new()
        .name(format!("run-{id}"))
        .spawn(move || coordinate(app, plan, targets, cancels, tracker))
        .map_err(|e| e.to_string())?;
    Ok(id)
}

/// The run view's step list for `plan`.
pub fn run_steps(plan: &Plan) -> Vec<RunStep> {
    plan.steps
        .iter()
        .map(|s| RunStep {
            id: s.id.clone(),
            kind: s.kind,
            label: s.label.clone(),
            file_name: s.file_name.clone(),
            size: s.data.len() as u64,
        })
        .collect()
}

/// Log the plan once at the start of a run or auto session.
pub fn describe_plan(plan: &Plan) -> String {
    plan.steps
        .iter()
        .map(|s| s.label.as_str())
        .chain(plan.post_staging.iter().map(|&c| commands::get(c).label))
        .collect::<Vec<_>>()
        .join(" → ")
}

fn coordinate(
    app: AppHandle,
    plan: Arc<Plan>,
    targets: Vec<DeviceHandle>,
    cancels: HashMap<String, Arc<AtomicBool>>,
    tracker: Arc<RunTracker>,
) {
    let st = app.state::<AppState>();

    // One thread per device (S-7: no pool limit).
    let workers: Vec<_> = targets
        .iter()
        .map(|h| {
            let h = h.clone();
            let plan = plan.clone();
            let cancel = cancels[&h.port].clone();
            let tracker = tracker.clone();
            std::thread::spawn(move || {
                // The IMEI on the card may be the previous unit's: the
                // after-run screen's tracker row claims the record instead.
                h.shared.lock().unwrap().stage =
                    Some(crate::device::StageRecord::start(None, Instant::now()));
                let out = runner::stage_device(&h, &plan, &cancel, &tracker);
                // Only screens shown after staging may turn the unit green.
                if out.ok {
                    h.shared.lock().unwrap().forget_readings();
                }
                (h, out)
            })
        })
        .collect();

    let mut results = Vec::new();
    for w in workers {
        if let Ok((h, out)) = w.join() {
            record_outcome(&st, &plan, &h, &out, &tracker);
            results.push((h, out));
        }
    }
    st.emit_devices();

    // P-16: the chosen screen (Production Test by default) on every connected
    // device, then P-25: post-run tracker capture from that screen.
    after_run_screen(&st, &st.devices.handles());
    st.tracker_capture.store(true, Ordering::Relaxed);
    // Readings that went green before the result was recorded.
    for (h, _) in &results {
        verify_pass(&st, &h.port);
    }

    let passed = results.iter().filter(|(_, o)| o.ok).count();
    tracker.update(true, |v| {
        v.running = false;
        v.finished_at = Some(now_ms());
    });
    logger::info(
        "stager",
        format!(
            "Run finished: {passed}/{} staged OK (each is Passed once all its checks are green)",
            results.len()
        ),
    );
    st.cancels.lock().unwrap().clear();
    st.run_active.store(false, Ordering::SeqCst);
    st.emit_devices();
}

/// Everything that happens when one device finishes, in a normal run or an
/// auto session: record the result, then send the after-run screen and capture
/// the tracker row from it.
pub fn finish_device(
    st: &AppState,
    plan: &Plan,
    h: &DeviceHandle,
    out: &DeviceOutcome,
    tracker: &RunTracker,
) {
    record_outcome(st, plan, h, out, tracker);
    st.emit_devices();
    after_run_screen(st, std::slice::from_ref(h));
    st.tracker_capture.store(true, Ordering::Relaxed);
}

/// Record one device's result: run view, log line, the files pushed to it
/// (S-5), and its state back to Ready.
fn record_outcome(
    st: &AppState,
    plan: &Plan,
    h: &DeviceHandle,
    out: &DeviceOutcome,
    tracker: &RunTracker,
) {
    let phase = if out.ok {
        Phase::Passed
    } else if out.cancelled {
        Phase::Cancelled
    } else {
        Phase::Failed
    };
    tracker.device(&h.port, true, |d| {
        d.phase = phase;
        d.ok = Some(out.ok);
        d.message = Some(out.message.clone());
        d.failed_step_id = out.failed_step_id.clone();
        d.action = None;
    });
    let status = if out.ok { "PASS" } else { "FAIL" };
    let line = format!("{} - {status} - {}", h.port, out.message);
    if out.ok {
        logger::info("stager", line);
    } else {
        logger::error("stager", line);
    }
    if let Some(shared) = st.devices.shared(&h.port) {
        let mut s = shared.lock().unwrap();
        // Stage Result for the tracker row.
        s.stage
            .get_or_insert_with(|| crate::device::StageRecord::start(None, Instant::now()))
            .finish(out.ok, out.cancelled);
    }
    // S-5: remember what was pushed to *this* device.
    if out.ok
        && let Some(shared) = st.devices.shared(&h.port)
    {
        let mut s = shared.lock().unwrap();
        if let Some(f) = plan.file_for(StepKind::Firm) {
            s.pushed_firmware = Some(f);
        }
        if let Some(p) = plan.file_for(StepKind::Pers) {
            s.pushed_personality = Some(p);
        }
    }
    if h.state() == DeviceState::Staging {
        st.devices.set_state(&h.port, DeviceState::Ready, None);
    }
}

/// Ports were disconnected: drop their results from the last run, so a unit
/// connected there next starts with no result. Once no port is left, the run
/// itself is cleared (status bar too). Only called while no run is active.
pub fn forget_ports(st: &AppState, ports: &[String]) {
    let mut run = st.run.lock().unwrap();
    let Some(tracker) = run.clone() else {
        return;
    };
    tracker.update(true, |v| v.devices.retain(|d| !ports.contains(&d.port)));
    if tracker.snapshot().devices.is_empty() {
        *run = None;
        let _ = st.app.emit(events::RUN, None::<RunView>);
    }
}

/// After a normal run (or once an auto session has ended): a unit that staged
/// OK is Passed the first time all its checks are green (FW / server IP when
/// the run pushed them, server connected, GPS); until then it shows "Staged:
/// awaiting connection". Called whenever a device's readings change. A running
/// auto session does this itself, per unit (`auto::slot_loop`).
pub fn verify_pass(st: &AppState, port: &str) {
    let Some(tracker) = st.run.lock().unwrap().clone() else {
        return;
    };
    let v = tracker.snapshot();
    if v.auto && v.running {
        return;
    }
    if !v
        .devices
        .iter()
        .any(|d| d.port == port && d.ok == Some(true) && !d.verified)
    {
        return;
    }
    let check_fw = v.steps.iter().any(|s| s.kind == StepKind::Firm);
    let check_ip = v.steps.iter().any(|s| s.kind == StepKind::Pers);
    let green = st
        .device_verdicts(port)
        .is_some_and(|vd| crate::auto::unmet_checks(&vd, check_fw, check_ip).is_empty());
    if green {
        logger::info(port, "Passed: all checks green");
        tracker.device(port, true, |d| d.verified = true);
        st.stage_passed(port);
    }
}

/// P-16 / P-25: send the chosen after-run screen to `devices`, then wait for a
/// settled screen with an IMEI on each and write its tracker row.
fn after_run_screen(st: &AppState, devices: &[DeviceHandle]) {
    let screen = st.settings.lock().unwrap().after_run_screen;
    match screen.command() {
        Some(id) => {
            let keys = commands::get(id).keys;
            let before: HashMap<String, u64> = devices
                .iter()
                .map(|h| (h.port.clone(), h.screen_generation()))
                .collect();
            for h in devices {
                let _ = h.write_nowait(keys, KEY_GAP);
            }
            capture_after_run(st, devices, &before);
        }
        None => logger::info(
            "tracker",
            "No after-run screen set; tracker rows are written the next time a unit shows its IMEI",
        ),
    }
}

/// Wait up to 5 s per device (in parallel) for a *new*, settled screen with an
/// IMEI, and record it.
fn capture_after_run(st: &AppState, devices: &[DeviceHandle], before: &HashMap<String, u64>) {
    let deadline = Instant::now() + TRACKER_POST_RUN_WAIT;
    let mut pending: Vec<&DeviceHandle> = devices.iter().collect();
    let mut last_gen: HashMap<String, (u64, Instant)> = HashMap::new();
    while !pending.is_empty() && Instant::now() < deadline {
        pending.retain(|h| {
            let generation = h.screen_generation();
            if Some(&generation) == before.get(&h.port) {
                return true; // nothing new yet
            }
            let entry = last_gen
                .entry(h.port.clone())
                .or_insert((generation, Instant::now()));
            if entry.0 != generation {
                *entry = (generation, Instant::now());
                return true;
            }
            if entry.1.elapsed() < TRACKER_SETTLE {
                return true;
            }
            let f = fields::parse(&h.screen_text());
            if f.imei.is_none() {
                return true;
            }
            st.track_screen(&h.port, &f);
            false
        });
        std::thread::sleep(Duration::from_millis(100));
    }
    for h in pending {
        logger::warn(
            "tracker",
            format!(
                "{}: no IMEI on the post-run screen; tracker row not written",
                h.port
            ),
        );
    }
}

/// Abort the whole run (`port = None`) or one device.
pub fn cancel_run(app: AppHandle, port: Option<String>) -> Result<(), String> {
    let st = app.state::<AppState>();
    let cancels = st.cancels.lock().unwrap();
    if cancels.is_empty() {
        return Err("No run in progress.".into());
    }
    match port {
        Some(p) => {
            let c = cancels
                .get(&p)
                .ok_or_else(|| format!("{p} is not part of the run"))?;
            c.store(true, Ordering::Relaxed);
            logger::warn("stager", format!("{p}: abort requested"));
        }
        None => {
            // An auto session ends too, not just its current units.
            if let Some(session) = st.auto.lock().unwrap().as_ref() {
                session.abort();
            }
            for c in cancels.values() {
                c.store(true, Ordering::Relaxed);
            }
            logger::warn("stager", "Abort requested for all devices");
        }
    }
    Ok(())
}
