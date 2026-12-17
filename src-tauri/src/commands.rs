//! IPC commands — thin wrappers that validate input and delegate to the
//! modules that own the state. See docs/03-ipc-contract.md for the full table.
//!
//! Long operations (connect, probe, run) return immediately; progress arrives
//! as `state://*` events. Errors are plain strings, shown to the operator.

use std::path::PathBuf;

use base64::Engine;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::auto;
use crate::connection;
use crate::device::DeviceState;
use crate::devlog;
use crate::dvr::{self, DvrView};
use crate::events;
use crate::ioboard;
use crate::logger;
use crate::power::{self, PowerConfig};
use crate::protocol::commands::{self as cmd_table, CommandId};
use crate::protocol::keyboard;
use crate::protocol::timing::KEY_GAP;
use crate::run;
use crate::serial::ports::{self, PortInfo};
use crate::serial::sim::SimDevice;
use crate::settings::{AfterRunScreen, Settings, Step, StepKind, Theme, ViewMode};
use crate::state::{AppSnapshot, AppState};

type Res<T> = Result<T, String>;

#[tauri::command]
pub fn get_snapshot(st: State<'_, AppState>) -> AppSnapshot {
    st.snapshot()
}

// ---- ports & connection -------------------------------------------------------

#[tauri::command]
pub fn refresh_ports(st: State<'_, AppState>) -> Res<Vec<PortInfo>> {
    let sims = {
        let s = st.settings.lock().unwrap();
        crate::serial::sim::configure(&s.simulated_devices);
        crate::serial::sim::set_speed(s.simulator_speed);
        s.active_sim_devices().to_vec()
    };
    let list = ports::list(&sims)?;
    *st.ports.lock().unwrap() = list.clone();
    st.emit_ports();
    Ok(list)
}

#[tauri::command]
pub fn set_selected_ports(st: State<'_, AppState>, ports: Vec<String>) -> Res<()> {
    let mut ports = ports;
    ports.dedup();
    crate::serial::ports::sort_names(&mut ports);
    st.with_settings(|s| {
        s.selected_ports = ports;
        Ok(())
    })
}

#[tauri::command]
pub fn connect(app: AppHandle) -> Res<()> {
    connection::connect(app)
}

#[tauri::command]
pub fn disconnect(app: AppHandle, ports: Option<Vec<String>>) -> Res<()> {
    connection::disconnect(app, ports)
}

#[tauri::command]
pub fn probe(app: AppHandle, ports: Option<Vec<String>>) -> Res<()> {
    connection::probe(app, ports)
}

// ---- device input ---------------------------------------------------------------

/// Devices that may receive operator input: connected, not part of a run
/// (typing ESC during an install would cancel it on ML30 units).
///
/// DVR monitor: a key typed on the live DVR screen could trigger a DVR
/// action, so a monitored unit with its keys locked receives nothing, whether
/// the key was typed in its own terminal or broadcast. Its port is returned
/// in the second list so the terminal can say it is locked. Once the operator
/// unlocks its keys, input goes straight to the DVR screen and the monitor
/// keeps running.
fn input_targets(
    st: &AppState,
    port: Option<&str>,
    broadcast: bool,
) -> (Vec<crate::device::DeviceHandle>, Vec<String>) {
    let (locked, targets): (Vec<_>, Vec<_>) = st
        .devices
        .handles()
        .into_iter()
        .filter(|h| broadcast || Some(h.port.as_str()) == port)
        .filter(|h| h.state() != DeviceState::Staging)
        .partition(|h| st.dvr.is_locked(&h.port));
    (targets, locked.into_iter().map(|h| h.port.clone()).collect())
}

/// Stop the DVR monitor on ports a quick command is about to be sent to.
fn stop_dvr_for_input(st: &AppState, targets: &[crate::device::DeviceHandle]) {
    let monitored: Vec<String> = targets
        .iter()
        .filter(|h| st.dvr.is_monitoring(&h.port))
        .map(|h| h.port.clone())
        .collect();
    if !monitored.is_empty() {
        st.dvr.stop(&st.app, Some(&monitored), "command sent to the unit");
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputResult {
    /// Devices the keys were written to.
    pub sent: usize,
    /// Ports that would have received them but are locked by the DVR monitor.
    pub locked: Vec<String>,
}

/// Raw keyboard data from a terminal (xterm.js `onData`).
#[tauri::command]
pub fn send_input(st: State<'_, AppState>, data: String, port: Option<String>) -> Res<InputResult> {
    let k = keyboard::translate(&data);
    let broadcast = st.settings.lock().unwrap().broadcast || port.is_none();
    let (targets, locked) = input_targets(&st, port.as_deref(), broadcast);
    if !k.bytes.is_empty() {
        for h in &targets {
            h.write_nowait(&k.bytes, std::time::Duration::ZERO)?;
            if st.dvr.is_unlocked(&h.port) {
                st.dvr.note_input(&st.app, &h.port, &k.names.join(" "));
            }
        }
    }
    let staging = st.run_active.load(std::sync::atomic::Ordering::Relaxed);
    let mut where_ = if targets.is_empty() {
        if !locked.is_empty() {
            "nothing sent".to_string()
        } else if staging {
            "no idle devices (run in progress)".to_string()
        } else {
            "no connected devices".to_string()
        }
    } else if broadcast {
        format!("{} device(s)", targets.len())
    } else {
        targets[0].port.clone()
    };
    if !locked.is_empty() {
        where_.push_str(&format!(" ({} locked by the DVR monitor)", locked.join(", ")));
    }
    logger::input("keyboard", format!("{} → {where_}", k.names.join(" ")));
    Ok(InputResult {
        sent: targets.len(),
        locked,
    })
}

/// A quick or maintenance command from the table.
#[tauri::command]
pub fn run_command(
    st: State<'_, AppState>,
    id: CommandId,
    ports: Option<Vec<String>>,
) -> Res<usize> {
    let def = cmd_table::get(id);
    let targets: Vec<_> = st
        .devices
        .handles()
        .into_iter()
        .filter(|h| ports.as_ref().is_none_or(|p| p.contains(&h.port)))
        .filter(|h| h.state() != DeviceState::Staging)
        // "All devices" skips DVR-monitored units; named ports stop their monitor.
        .filter(|h| ports.is_some() || !st.dvr.is_monitoring(&h.port))
        .collect();
    // Quick commands leave the DVR screen on purpose: they stop the monitor
    // even when its keys are unlocked.
    stop_dvr_for_input(&st, &targets);
    if targets.is_empty() {
        return Err("No idle connected devices.".into());
    }
    for h in &targets {
        h.write_nowait(def.keys, KEY_GAP)?;
    }
    logger::info(
        "app",
        format!(
            "{} ({}) → {}",
            def.label,
            cmd_table::describe_keys(def.keys),
            targets
                .iter()
                .map(|h| h.port.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    );
    Ok(targets.len())
}

// ---- terminal -----------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalHistoryView {
    pub data: String,
    pub end: u64,
}

#[tauri::command]
pub fn get_terminal_history(st: State<'_, AppState>, port: String) -> Res<TerminalHistoryView> {
    let shared = st.devices.shared(&port).ok_or("unknown device")?;
    let (bytes, end) = shared.lock().unwrap().history.snapshot();
    Ok(TerminalHistoryView {
        data: base64::engine::general_purpose::STANDARD.encode(bytes),
        end,
    })
}

#[tauri::command]
pub fn clear_terminal(st: State<'_, AppState>, port: String) -> Res<()> {
    let shared = st.devices.shared(&port).ok_or("unknown device")?;
    shared.lock().unwrap().history.clear();
    let _ = st.app.emit(events::TERMINAL_CLEARED, &port);
    Ok(())
}

// ---- steps --------------------------------------------------------------------------

#[tauri::command]
pub fn set_steps(st: State<'_, AppState>, steps: Vec<Step>) -> Res<()> {
    ensure_no_run(&st)?;
    st.with_settings(|s| s.apply_steps(steps))
}

/// Clear all: built-in steps only, default order, unticked, no files.
#[tauri::command]
pub fn reset_steps(st: State<'_, AppState>) -> Res<()> {
    ensure_no_run(&st)?;
    st.with_settings(|s| {
        s.reset_steps();
        Ok(())
    })
}

#[tauri::command]
pub fn add_custom_step(st: State<'_, AppState>) -> Res<String> {
    ensure_no_run(&st)?;
    st.with_settings(|s| Ok(s.add_custom_step()))
}

#[tauri::command]
pub fn set_step_path(st: State<'_, AppState>, id: String, path: Option<String>) -> Res<()> {
    ensure_no_run(&st)?;
    st.with_settings(|s| set_path(s, &id, path))
}

fn set_path(s: &mut Settings, id: &str, path: Option<String>) -> Res<()> {
    let step = s
        .steps
        .iter_mut()
        .find(|x| x.id == id)
        .ok_or("unknown step")?;
    step.enabled = step.enabled || path.is_some();
    step.path = path;
    Ok(())
}

/// Open a native file picker for a step; the chosen path is stored in Rust and
/// broadcast via `state://steps` (nothing is returned to the component).
#[tauri::command]
pub fn pick_step_file(app: AppHandle, id: String) -> Res<()> {
    let st = app.state::<AppState>();
    ensure_no_run(&st)?;
    let (kind, current) = {
        let s = st.settings.lock().unwrap();
        let step = s.steps.iter().find(|x| x.id == id).ok_or("unknown step")?;
        (step.kind, step.path.clone())
    };
    let mut dialog = app.dialog().file().set_title("Select file");
    dialog = match kind {
        StepKind::Firm | StepKind::Ble => dialog.add_filter("Firmware", &["bin", "hex", "img"]),
        StepKind::Pers => dialog.add_filter("Personality", &["txt", "cfg", "per"]),
        StepKind::Cert => dialog.add_filter("Certificate", &["pem", "crt", "cer", "der", "bin"]),
        StepKind::Custom => dialog,
    };
    dialog = dialog.add_filter("All files", &["*"]);
    if let Some(dir) = current
        .as_deref()
        .and_then(|p| PathBuf::from(p).parent().map(|d| d.to_path_buf()))
    {
        dialog = dialog.set_directory(dir);
    }
    let app2 = app.clone();
    dialog.pick_file(move |file| {
        let Some(path) = file.and_then(|f| f.into_path().ok()) else {
            return;
        };
        let st = app2.state::<AppState>();
        let path = path.to_string_lossy().into_owned();
        if let Err(e) = st.with_settings(|s| set_path(s, &id, Some(path.clone()))) {
            logger::error("app", e);
        }
    });
    Ok(())
}

fn ensure_no_run(st: &AppState) -> Res<()> {
    if st.run_active.load(std::sync::atomic::Ordering::Relaxed) {
        Err("Steps can't change during a run.".into())
    } else {
        Ok(())
    }
}

// ---- settings -----------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub theme: Option<Theme>,
    pub view_mode: Option<ViewMode>,
    pub active_view: Option<String>,
    /// Empty string clears it.
    pub active_device: Option<String>,
    pub broadcast: Option<bool>,
    pub erase_before_firm_or_pers: Option<bool>,
    pub post_staging: Option<Vec<CommandId>>,
    pub after_run_screen: Option<AfterRunScreen>,
    pub simulator_enabled: Option<bool>,
    pub simulator_speed: Option<crate::serial::sim::SimSpeed>,
    pub dev_log: Option<bool>,
    pub power_supply: Option<bool>,
    pub auto_stage: Option<bool>,
    pub auto_silence_secs: Option<u32>,
    pub dvr_monitor: Option<bool>,
    pub show_logs: Option<bool>,
    pub show_tracker: Option<bool>,
    pub skip_alive_check: Option<bool>,
}

#[tauri::command]
pub fn update_settings(st: State<'_, AppState>, patch: SettingsPatch) -> Res<()> {
    let sim_changed = patch.simulator_enabled.is_some() || patch.simulator_speed.is_some();
    if patch.erase_before_firm_or_pers.is_some() || patch.post_staging.is_some() {
        ensure_no_run(&st)?;
    }
    // Disabling the dev log also stops recording.
    if patch.dev_log == Some(false) {
        st.set_dev_log_recording(false)?;
    }
    // Hiding the Power Supply view stops a running cycle (output goes OFF).
    if patch.power_supply == Some(false) {
        st.power.stop_cycle(&st.app);
        let _ = st.power.disconnect(&st.app);
        st.io.disconnect(&st.app);
    }
    // Hiding the DVR Monitor view stops all monitoring (units go back to the menu).
    if patch.dvr_monitor == Some(false) {
        st.dvr.stop(&st.app, None, "DVR monitor turned off");
    }
    // Hiding the Auto button stops a running auto session (staging units finish).
    if patch.auto_stage == Some(false) && st.auto.lock().unwrap().is_some() {
        auto::stop_auto(st.app.clone())?;
    }
    st.with_settings(|s| {
        if let Some(v) = patch.auto_stage {
            s.auto_stage = v;
        }
        if let Some(v) = patch.auto_silence_secs {
            s.auto_silence_secs = v.clamp(
                crate::settings::AUTO_SILENCE_MIN,
                crate::settings::AUTO_SILENCE_MAX,
            );
        }
        if let Some(v) = patch.show_logs {
            s.show_logs = v;
            if !v && s.active_view == "logs" {
                s.active_view = "settings".into();
            }
        }
        if let Some(v) = patch.show_tracker {
            s.show_tracker = v;
            if !v && s.active_view == "tracker" {
                s.active_view = "settings".into();
            }
        }
        if let Some(v) = patch.dvr_monitor {
            s.dvr_monitor = v;
            if !v && s.active_view == "dvr" {
                s.active_view = "settings".into();
            }
        }
        if let Some(v) = patch.power_supply {
            s.power_supply = v;
            if !v && s.active_view == "power" {
                s.active_view = "settings".into();
            }
        }
        if let Some(v) = patch.dev_log {
            s.dev_log = v;
            // Its view disappears with it.
            if !v && s.active_view == "devlog" {
                s.active_view = "settings".into();
            }
        }
        if let Some(v) = patch.theme {
            s.theme = v
        }
        if let Some(v) = patch.view_mode {
            s.view_mode = v
        }
        if let Some(v) = patch.active_view {
            s.active_view = v
        }
        if let Some(v) = patch.active_device {
            s.active_device = if v.is_empty() { None } else { Some(v) }
        }
        if let Some(v) = patch.broadcast {
            s.broadcast = v
        }
        if let Some(v) = patch.skip_alive_check {
            s.skip_alive_check = v
        }
        if let Some(v) = patch.erase_before_firm_or_pers {
            s.erase_before_firm_or_pers = v
        }
        if let Some(v) = patch.post_staging {
            s.set_post_staging(v)
        }
        if let Some(v) = patch.after_run_screen {
            s.after_run_screen = v
        }
        if let Some(v) = patch.simulator_enabled {
            s.simulator_enabled = v
        }
        if let Some(v) = patch.simulator_speed {
            s.simulator_speed = v
        }
        if !s.simulator_enabled {
            s.selected_ports
                .retain(|p| crate::serial::sim::sim_index(p).is_none());
        }
        Ok(())
    })?;
    if sim_changed {
        refresh_ports(st)?;
    }
    Ok(())
}

// ---- simulated devices (Settings → Dev) ----------------------------------------------
//
// Changes apply to a port the next time it connects (an open simulated unit
// keeps the type / behaviour / IMEI it was opened with).

fn ensure_no_run_sim(st: &AppState) -> Res<()> {
    if st.run_active.load(std::sync::atomic::Ordering::Relaxed) {
        Err("Simulated devices can't change during a run.".into())
    } else {
        Ok(())
    }
}

/// Edit or remove simulated devices (the whole list, like `set_steps`).
#[tauri::command]
pub fn set_sim_devices(st: State<'_, AppState>, devices: Vec<SimDevice>) -> Res<()> {
    ensure_no_run_sim(&st)?;
    let removed = st.with_settings(|s| s.apply_sim_devices(devices))?;
    for port in &removed {
        crate::serial::sim::forget(port);
    }
    refresh_ports(st)?;
    Ok(())
}

/// Add a simulated SG14 on the lowest free `SIMn`; returns its id.
#[tauri::command]
pub fn add_sim_device(st: State<'_, AppState>) -> Res<u32> {
    ensure_no_run_sim(&st)?;
    let id = st.with_settings(|s| s.add_sim_device())?;
    refresh_ports(st)?;
    Ok(id)
}

/// Give a simulated device a new random (Luhn-valid) IMEI.
#[tauri::command]
pub fn randomize_sim_imei(st: State<'_, AppState>, id: u32) -> Res<()> {
    ensure_no_run_sim(&st)?;
    st.with_settings(|s| {
        let d = s
            .simulated_devices
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or_else(|| format!("unknown simulated device SIM{id}"))?;
        d.imei = crate::serial::sim::random_imei();
        Ok(())
    })?;
    refresh_ports(st)?;
    Ok(())
}

// ---- run ------------------------------------------------------------------------------

#[tauri::command]
pub fn start_run(app: AppHandle) -> Res<u64> {
    run::start_run(app)
}

#[tauri::command]
pub fn cancel_run(app: AppHandle, port: Option<String>) -> Res<()> {
    run::cancel_run(app, port)
}

// ---- auto stage (Settings → Dev → Enable auto stage) -------------------------------------

#[tauri::command]
pub fn start_auto(app: AppHandle) -> Res<u64> {
    // Auto stage checks in with its own keys: it would fight the monitor.
    if app.state::<AppState>().dvr.any_monitoring() {
        return Err("Stop the DVR monitor before starting auto stage.".into());
    }
    auto::start_auto(app)
}

#[tauri::command]
pub fn stop_auto(app: AppHandle) -> Res<()> {
    auto::stop_auto(app)
}

#[tauri::command]
pub fn auto_retry(app: AppHandle, port: String) -> Res<()> {
    auto::retry(app, port)
}

/// Simulated port: pull the unit out (the port stays open, the unit goes silent).
#[tauri::command]
pub fn sim_pull_unit(st: State<'_, AppState>, port: String) -> Res<()> {
    crate::serial::sim::pull_unit(&port)?;
    logger::info(&port, "Simulated unit pulled");
    st.emit_devices();
    Ok(())
}

/// Simulated port: plug in a new unit (random IMEI, factory flash, boots).
#[tauri::command]
pub fn sim_insert_unit(st: State<'_, AppState>, port: String) -> Res<()> {
    crate::serial::sim::insert_unit(&port)?;
    logger::info(&port, "New simulated unit inserted");
    st.emit_devices();
    Ok(())
}

// ---- tracker ------------------------------------------------------------------------

#[tauri::command]
pub fn clear_tracker(st: State<'_, AppState>) -> Res<()> {
    st.clear_tracker()?;
    logger::info("tracker", "Tracker log cleared");
    Ok(())
}

#[tauri::command]
pub fn export_tracker(app: AppHandle) -> Res<()> {
    let app2 = app.clone();
    app.dialog()
        .file()
        .set_title("Export tracker CSV")
        .set_file_name(crate::tracker::FILE_NAME)
        .add_filter("CSV", &["csv"])
        .save_file(move |file| {
            let Some(dest) = file.and_then(|f| f.into_path().ok()) else {
                return;
            };
            let st = app2.state::<AppState>();
            match st.tracker.export(&dest) {
                Ok(()) => logger::info("tracker", format!("Exported to {}", dest.display())),
                Err(e) => logger::error("tracker", format!("Export failed: {e}")),
            }
        });
    Ok(())
}

// ---- log files (Logs view file picker) ---------------------------------------------------

/// The current file of a log type: `app`, `dev`, `dvr` or `power`, and
/// whether it is still being written.
fn log_kind_path(app: &AppHandle, kind: &str) -> Res<(PathBuf, bool)> {
    let st = app.state::<AppState>();
    let dir = logs_folder(&st);
    Ok(match kind {
        "app" => (logger::path().ok_or("no log file")?, true),
        "dev" => (dir.join(devlog::FILE_NAME), devlog::enabled()),
        "dvr" => (dvr::log_path(app), st.dvr.any_monitoring()),
        "power" => (
            dir.join(crate::power::STATE_LOG_FILE),
            st.settings.lock().unwrap().power_supply,
        ),
        _ => return Err(format!("unknown log: {kind}")),
    })
}

/// One file of a log type, by name (only the log's own files).
fn log_file(app: &AppHandle, kind: &str, name: &str) -> Res<PathBuf> {
    let (path, live) = log_kind_path(app, kind)?;
    logger::log_files(&path, live)
        .into_iter()
        .find(|f| f.name == name)
        .map(|f| PathBuf::from(f.path))
        .ok_or_else(|| format!("No log file named {name}"))
}

/// The log's files that exist (`.log`, `.log.1`, `.log.2`), newest first.
#[tauri::command]
pub fn list_log_files(app: AppHandle, kind: String) -> Res<Vec<logger::LogFile>> {
    let (path, live) = log_kind_path(&app, &kind)?;
    Ok(logger::log_files(&path, live))
}

/// The text of one log file (its last 2 MiB if larger).
#[tauri::command]
pub fn read_log_file(app: AppHandle, kind: String, name: String) -> Res<String> {
    logger::read_tail(&log_file(&app, &kind, &name)?)
}

/// Open one log file in the default app.
#[tauri::command]
pub fn open_log_file(app: AppHandle, kind: String, name: String) -> Res<()> {
    let path = log_file(&app, &kind, &name)?;
    app.opener()
        .open_path(path.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}

// ---- DVR results CSV (Database → DVR) ------------------------------------------------

#[tauri::command]
pub fn get_dvr_results(app: AppHandle) -> dvr::DvrResults {
    app.state::<AppState>().dvr.results(&app)
}

#[tauri::command]
pub fn clear_dvr_results(app: AppHandle) -> Res<()> {
    app.state::<AppState>().dvr.clear_results(&app)
}

#[tauri::command]
pub fn export_dvr_results(app: AppHandle) -> Res<()> {
    let app2 = app.clone();
    app.dialog()
        .file()
        .set_title("Export DVR results CSV")
        .set_file_name(dvr::RESULTS_FILE)
        .add_filter("CSV", &["csv"])
        .save_file(move |file| {
            let Some(dest) = file.and_then(|f| f.into_path().ok()) else {
                return;
            };
            match app2.state::<AppState>().dvr.export_results(&app2, &dest) {
                Ok(()) => logger::info("dvr", format!("DVR results exported to {}", dest.display())),
                Err(e) => logger::error("dvr", format!("DVR results export failed: {e}")),
            }
        });
    Ok(())
}

/// Choose the folder the records (tracker and DVR results CSVs) are written to.
#[tauri::command]
pub fn choose_records_folder(app: AppHandle) -> Res<()> {
    let app2 = app.clone();
    app.dialog()
        .file()
        .set_title("Records folder")
        .pick_folder(move |folder| {
            let Some(dir) = folder.and_then(|f| f.into_path().ok()) else {
                return;
            };
            let st = app2.state::<AppState>();
            if let Err(e) = st.set_records_dir(Some(dir.to_string_lossy().into_owned())) {
                logger::error("app", e);
            }
        });
    Ok(())
}

/// Go back to the shared default records folder.
#[tauri::command]
pub fn reset_records_folder(st: State<'_, AppState>) -> Res<()> {
    st.set_records_dir(None)
}

/// Choose the folder the log file is written to.
#[tauri::command]
pub fn choose_log_folder(app: AppHandle) -> Res<()> {
    let app2 = app.clone();
    app.dialog()
        .file()
        .set_title("Log folder")
        .pick_folder(move |folder| {
            let Some(dir) = folder.and_then(|f| f.into_path().ok()) else {
                return;
            };
            let st = app2.state::<AppState>();
            if let Err(e) = st.set_log_dir(Some(dir.to_string_lossy().into_owned())) {
                logger::error("app", e);
            }
        });
    Ok(())
}

/// Go back to the shared default log folder.
#[tauri::command]
pub fn reset_log_folder(st: State<'_, AppState>) -> Res<()> {
    st.set_log_dir(None)
}

// ---- files / folders / logs ------------------------------------------------------------

#[tauri::command]
pub fn open_path(app: AppHandle, which: String) -> Res<()> {
    let st = app.state::<AppState>();
    let path = match which.as_str() {
        "data" => st.data_dir.clone(),
        "logs" => logs_folder(&st),
        "records" => records_folder(&st)?,
        "log" => logger::path().ok_or("no log file")?,
        "devlog" => devlog::path().ok_or("The dev log is not being recorded.")?,
        "tracker" => st.tracker.path(),
        "dvrResults" => st.dvr.ensure_results_file(&app)?,
        _ => return Err("unknown target".into()),
    };
    app.opener()
        .open_path(path.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reveal_path(app: AppHandle, which: String) -> Res<()> {
    let st = app.state::<AppState>();
    let path = match which.as_str() {
        "log" => logger::path().ok_or("no log file")?,
        "devlog" => devlog::path().ok_or("The dev log is not being recorded.")?,
        "tracker" => st.tracker.path(),
        "dvrLog" => dvr::log_path(&app),
        "dvrResults" => st.dvr.ensure_results_file(&app)?,
        _ => st.data_dir.clone(),
    };
    app.opener()
        .reveal_item_in_dir(path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clear_logs() {
    logger::clear();
}

/// Dev Log view → Record / Stop. Only while the dev log is enabled in Settings → Dev.
#[tauri::command]
pub fn set_dev_log_recording(st: State<'_, AppState>, on: bool) -> Res<()> {
    if on && !st.settings.lock().unwrap().dev_log {
        return Err("Enable the dev log in Settings → Dev first.".into());
    }
    st.set_dev_log_recording(on)
}

#[tauri::command]
pub fn clear_dev_log() {
    devlog::clear();
}

#[tauri::command]
pub fn list_commands() -> Vec<cmd_table::CommandView> {
    cmd_table::list()
}

// ---- bench power supply (Settings → Dev → Power supply) --------------------------------
//
// Operations return at once; the result arrives in `state://power`.

fn ensure_power_enabled(st: &AppState) -> Res<()> {
    if st.settings.lock().unwrap().power_supply {
        Ok(())
    } else {
        Err("Enable the power supply in Settings → Dev first.".into())
    }
}

/// Remember the form values (port, voltage, ON/OFF minutes).
fn remember_power(st: &AppState, f: impl FnOnce(&mut PowerConfig)) -> Res<()> {
    st.with_settings(|s| {
        f(&mut s.power);
        Ok(())
    })
}

#[tauri::command]
pub fn set_power_config(st: State<'_, AppState>, config: PowerConfig) -> Res<()> {
    remember_power(&st, |c| {
        *c = PowerConfig {
            port: config.port.filter(|p| !p.trim().is_empty()),
            on_minutes: config.on_minutes.clamp(1, power::MAX_MINUTES),
            off_minutes: config.off_minutes.clamp(1, power::MAX_MINUTES),
            voltage: config.voltage.trim().to_string(),
            io_port: config.io_port.filter(|p| !p.trim().is_empty()),
        }
    })
}

#[tauri::command]
pub fn power_set_voltage(app: AppHandle, port: String, voltage: String) -> Res<()> {
    let st = app.state::<AppState>();
    ensure_power_enabled(&st)?;
    power::set_voltage_op(app.clone(), &port, &voltage)?;
    remember_power(&st, |c| {
        c.port = Some(port);
        c.voltage = voltage.trim().to_string();
    })
}

#[tauri::command]
pub fn power_toggle_output(app: AppHandle, port: String) -> Res<()> {
    let st = app.state::<AppState>();
    ensure_power_enabled(&st)?;
    power::toggle_output_op(app.clone(), &port)?;
    remember_power(&st, |c| c.port = Some(port))
}

#[tauri::command]
pub fn power_refresh(app: AppHandle, port: String) -> Res<()> {
    let st = app.state::<AppState>();
    ensure_power_enabled(&st)?;
    power::refresh_op(app.clone(), &port)?;
    remember_power(&st, |c| c.port = Some(port))
}

#[tauri::command]
pub fn power_start_cycle(
    app: AppHandle,
    port: String,
    on_minutes: u32,
    off_minutes: u32,
) -> Res<()> {
    let st = app.state::<AppState>();
    ensure_power_enabled(&st)?;
    power::start_cycle(app.clone(), &port, on_minutes, off_minutes)?;
    remember_power(&st, |c| {
        c.port = Some(port);
        c.on_minutes = on_minutes;
        c.off_minutes = off_minutes;
    })
}

#[tauri::command]
pub fn power_stop_cycle(app: AppHandle) -> Res<()> {
    let st = app.state::<AppState>();
    if !st.power.stop_cycle(&app) {
        return Err("No power cycle is running.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn power_interrupt_cycle(app: AppHandle) -> Res<()> {
    let st = app.state::<AppState>();
    if !st.power.interrupt_cycle(&app) {
        return Err("No power cycle is running.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn power_connect(app: AppHandle, port: String) -> Res<()> {
    let st = app.state::<AppState>();
    ensure_power_enabled(&st)?;
    power::connect_op(app.clone(), &port)?;
    remember_power(&st, |c| c.port = Some(port.trim().to_string()))
}

#[tauri::command]
pub fn power_disconnect(app: AppHandle) -> Res<()> {
    app.state::<AppState>().power.disconnect(&app)
}

// ---- bench IO board (Power view) ---------------------------------------------------------
//
// Quick single-byte exchanges, so these run inline; the state follows in `state://io`.

#[tauri::command]
pub fn io_connect(app: AppHandle, port: String) -> Res<()> {
    let st = app.state::<AppState>();
    ensure_power_enabled(&st)?;
    remember_power(&st, |c| c.io_port = Some(port.trim().to_string()))?;
    ioboard::connect(&app, &port)
}

#[tauri::command]
pub fn io_disconnect(app: AppHandle) -> Res<()> {
    app.state::<AppState>().io.disconnect(&app);
    Ok(())
}

#[tauri::command]
pub fn io_set_channel(app: AppHandle, channel: u8, on: bool) -> Res<()> {
    ioboard::set_channel(&app, channel, on)
}

#[tauri::command]
pub fn io_all_off(app: AppHandle) -> Res<()> {
    ioboard::switch_all_off(&app)
}

#[tauri::command]
pub fn io_refresh(app: AppHandle) -> Res<()> {
    ioboard::refresh(&app)
}

// ---- DVR monitor (Settings → Dev → Enable DVR monitor) ------------------------------------
//
// Results arrive in `state://dvr` and `dvr://change`.

/// The folder of the `.log` files.
fn logs_folder(st: &AppState) -> PathBuf {
    logger::dir().unwrap_or_else(|| st.data_dir.clone())
}

/// The folder of the record-keeping CSVs, created if missing.
fn records_folder(st: &AppState) -> Res<PathBuf> {
    let dir = st.records_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    Ok(dir)
}

#[tauri::command]
pub fn dvr_start(app: AppHandle, ports: Vec<String>) -> Res<()> {
    app.state::<AppState>().dvr.start(&app, &ports, false)
}

/// Stop monitoring (all ports when omitted); units are sent ESC.
#[tauri::command]
pub fn dvr_stop(app: AppHandle, ports: Option<Vec<String>>) -> Res<()> {
    app.state::<AppState>()
        .dvr
        .stop(&app, ports.as_deref(), "stopped by the operator");
    Ok(())
}

/// Open the DVR screen, record one snapshot, go back to the main menu.
#[tauri::command]
pub fn dvr_capture_once(app: AppHandle, port: String) -> Res<()> {
    app.state::<AppState>().dvr.start(&app, &[port], true)
}

/// Unlock (or lock again) operator keys on a monitored port.
#[tauri::command]
pub fn dvr_set_unlocked(app: AppHandle, port: String, unlocked: bool) -> Res<()> {
    app.state::<AppState>().dvr.set_unlocked(&app, &port, unlocked)
}

#[tauri::command]
pub fn get_dvr(st: State<'_, AppState>) -> Vec<DvrView> {
    st.dvr.views()
}

/// Clear the view's change lines (the files are kept).
#[tauri::command]
pub fn clear_dvr(app: AppHandle, port: Option<String>) -> Res<()> {
    app.state::<AppState>().dvr.clear(&app, port.as_deref());
    Ok(())
}

// ---- DVR firmware update (Setup → DVR update, DVR Monitor → Update) -------------------
//
// Progress arrives in `state://dvr-update`; the chosen file in `state://dvr-firmware`.

fn ensure_no_dvr_update(st: &AppState) -> Res<()> {
    if st.dvr_update.any_active() {
        Err("The DVR firmware file can't change during a DVR update.".into())
    } else {
        Ok(())
    }
}

/// Set (or clear, with `null`) the DVR firmware package.
#[tauri::command]
pub fn set_dvr_firmware(st: State<'_, AppState>, path: Option<String>) -> Res<()> {
    ensure_no_dvr_update(&st)?;
    st.with_settings(|s| {
        s.dvr_firmware = path.filter(|p| !p.trim().is_empty());
        Ok(())
    })
}

/// Native file picker for the DVR firmware package.
#[tauri::command]
pub fn pick_dvr_firmware(app: AppHandle) -> Res<()> {
    let st = app.state::<AppState>();
    ensure_no_dvr_update(&st)?;
    let current = st.settings.lock().unwrap().dvr_firmware.clone();
    let mut dialog = app
        .dialog()
        .file()
        .set_title("Select the DVR firmware package")
        .add_filter("DVR firmware package", &["deb"])
        .add_filter("All files", &["*"]);
    if let Some(dir) = current
        .as_deref()
        .and_then(|p| PathBuf::from(p).parent().map(|d| d.to_path_buf()))
    {
        dialog = dialog.set_directory(dir);
    }
    let app2 = app.clone();
    dialog.pick_file(move |file| {
        let Some(path) = file.and_then(|f| f.into_path().ok()) else {
            return;
        };
        let st = app2.state::<AppState>();
        let path = path.to_string_lossy().into_owned();
        let r = ensure_no_dvr_update(&st).and_then(|_| {
            st.with_settings(|s| {
                s.dvr_firmware = Some(path.clone());
                Ok(())
            })
        });
        if let Err(e) = r {
            logger::error("app", e);
        }
    });
    Ok(())
}

/// Update the DVR behind `port` to the Setup → DVR update package.
#[tauri::command]
pub fn dvr_update_start(app: AppHandle, port: String) -> Res<()> {
    app.state::<AppState>().dvr_update.start(&app, &port)
}

#[tauri::command]
pub fn dvr_update_cancel(app: AppHandle, port: String) -> Res<()> {
    app.state::<AppState>().dvr_update.cancel(&app, &port)
}

/// Remove a finished update's result from the DVR Monitor view.
#[tauri::command]
pub fn dvr_update_dismiss(app: AppHandle, port: String) -> Res<()> {
    app.state::<AppState>().dvr_update.dismiss(&app, &port);
    Ok(())
}

// ---- records backup (Settings → Files → Backups) -----------------------------------------
//
// Settings live in `backup-settings.json` in the records folder; results
// arrive as `state://backup`. Commands that touch the network folder are
// async, so a slow share never blocks the window.

#[tauri::command]
pub fn set_backup_enabled(app: AppHandle, on: bool) -> Res<()> {
    app.state::<AppState>().backup.set_enabled(&app, on)
}

/// Pick the network folder (the Windows picker accepts a typed UNC path).
#[tauri::command]
pub fn choose_backup_folder(app: AppHandle) -> Res<()> {
    let app2 = app.clone();
    let mut dialog = app.dialog().file().set_title("Backup network folder");
    let st = app.state::<AppState>();
    if let Some(p) = crate::backup::Backup::settings(&st).path() {
        dialog = dialog.set_directory(p);
    }
    dialog.pick_folder(move |folder| {
        let Some(dir) = folder.and_then(|f| f.into_path().ok()) else {
            return;
        };
        let st = app2.state::<AppState>();
        if let Err(e) = st.backup.set_path(&app2, Some(dir.to_string_lossy().into_owned())) {
            logger::error("backup", e);
        }
    });
    Ok(())
}

#[tauri::command]
pub fn clear_backup_folder(app: AppHandle) -> Res<()> {
    app.state::<AppState>().backup.set_path(&app, None)
}

/// Use `bench-{n}`. Returns a warning (changing nothing) if that folder holds
/// another PC's backup, unless `force`.
#[tauri::command]
pub async fn set_backup_bench(app: AppHandle, n: u32, force: bool) -> Res<Option<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<AppState>().backup.set_bench(&app, n, force)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Reachable and writable? Returns a message for the operator.
#[tauri::command]
pub async fn test_backup_folder(app: AppHandle) -> Res<String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<AppState>().backup.test(&app))
        .await
        .map_err(|e| e.to_string())?
}

/// Start a backup now (ignores the schedule and backoff).
#[tauri::command]
pub fn backup_now(app: AppHandle) -> Res<()> {
    app.state::<AppState>().backup.start(&app)
}
