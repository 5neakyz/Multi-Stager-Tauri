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

use crate::connection;
use crate::device::DeviceState;
use crate::events;
use crate::logger;
use crate::protocol::commands::{self as cmd_table, CommandId};
use crate::protocol::keyboard;
use crate::protocol::timing::KEY_GAP;
use crate::run;
use crate::serial::ports::{self, PortInfo};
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
    let sim = {
        let s = st.settings.lock().unwrap();
        if s.simulator_enabled {
            s.simulator_count
        } else {
            0
        }
    };
    let list = ports::list(sim)?;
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
fn input_targets(
    st: &AppState,
    port: Option<&str>,
    broadcast: bool,
) -> Vec<crate::device::DeviceHandle> {
    st.devices
        .handles()
        .into_iter()
        .filter(|h| broadcast || Some(h.port.as_str()) == port)
        .filter(|h| h.state() != DeviceState::Staging)
        .collect()
}

/// Raw keyboard data from a terminal (xterm.js `onData`).
#[tauri::command]
pub fn send_input(st: State<'_, AppState>, data: String, port: Option<String>) -> Res<usize> {
    let k = keyboard::translate(&data);
    let broadcast = st.settings.lock().unwrap().broadcast || port.is_none();
    let targets = input_targets(&st, port.as_deref(), broadcast);
    if !k.bytes.is_empty() {
        for h in &targets {
            h.write_nowait(&k.bytes, std::time::Duration::ZERO)?;
        }
    }
    let staging = st.run_active.load(std::sync::atomic::Ordering::Relaxed);
    let where_ = if targets.is_empty() {
        if staging {
            "no idle devices (run in progress)".to_string()
        } else {
            "no connected devices".to_string()
        }
    } else if broadcast {
        format!("{} device(s)", targets.len())
    } else {
        targets[0].port.clone()
    };
    logger::input("keyboard", format!("{} → {where_}", k.names.join(" ")));
    Ok(targets.len())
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
        .collect();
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
    pub simulator_count: Option<u8>,
}

#[tauri::command]
pub fn update_settings(st: State<'_, AppState>, patch: SettingsPatch) -> Res<()> {
    let sim_changed = patch.simulator_enabled.is_some() || patch.simulator_count.is_some();
    if patch.erase_before_firm_or_pers.is_some() || patch.post_staging.is_some() {
        ensure_no_run(&st)?;
    }
    st.with_settings(|s| {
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
        if let Some(v) = patch.simulator_count {
            s.simulator_count = v.clamp(1, 16)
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

// ---- run ------------------------------------------------------------------------------

#[tauri::command]
pub fn start_run(app: AppHandle) -> Res<u64> {
    run::start_run(app)
}

#[tauri::command]
pub fn cancel_run(app: AppHandle, port: Option<String>) -> Res<()> {
    run::cancel_run(app, port)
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
        .set_file_name("tracker_log.csv")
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

/// Choose where the live tracker CSV is written (L-2; open question 2).
#[tauri::command]
pub fn choose_tracker_location(app: AppHandle) -> Res<()> {
    let app2 = app.clone();
    app.dialog()
        .file()
        .set_title("Tracker CSV location")
        .set_file_name("tracker_log.csv")
        .add_filter("CSV", &["csv"])
        .save_file(move |file| {
            let Some(dest) = file.and_then(|f| f.into_path().ok()) else {
                return;
            };
            let st = app2.state::<AppState>();
            let r = st
                .with_settings(|s| {
                    s.tracker_path = Some(dest.to_string_lossy().into_owned());
                    Ok(())
                })
                .and_then(|_| st.tracker_path_changed());
            match r {
                Ok(()) => logger::info("tracker", format!("Tracker CSV now at {}", dest.display())),
                Err(e) => logger::error("tracker", e),
            }
        });
    Ok(())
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

#[tauri::command]
pub fn reset_tracker_location(st: State<'_, AppState>) -> Res<()> {
    st.with_settings(|s| {
        s.tracker_path = None;
        Ok(())
    })?;
    st.tracker_path_changed()
}

// ---- files / folders / logs ------------------------------------------------------------

#[tauri::command]
pub fn open_path(app: AppHandle, which: String) -> Res<()> {
    let st = app.state::<AppState>();
    let path = match which.as_str() {
        "data" => st.data_dir.clone(),
        "log" => logger::path().ok_or("no log file")?,
        "tracker" => st.tracker.path(),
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
        "tracker" => st.tracker.path(),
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

#[tauri::command]
pub fn list_commands() -> Vec<cmd_table::CommandView> {
    cmd_table::list()
}
