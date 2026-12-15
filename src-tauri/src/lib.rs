//! Multi-Stager — Tauri v2 backend.
//!
//! Architecture (docs/01-architecture.md): **all state and behaviour live in
//! Rust**. The Svelte UI is a view that rehydrates from `get_snapshot` and
//! follows `state://*` events, so switching views never loses information.
//!
//! Module map:
//! * `protocol`   – unit knowledge: timings, markers, key table, keyboard, XMODEM-1K
//! * `serial`     – port listing, `Transport` trait, real serial port, simulator
//! * `device`     – per-port actor thread, screen buffer, terminal history, manager
//! * `parsing`    – screen fields, firmware/personality expectations, verdicts
//! * `staging`    – plan validation, per-device runner, run progress model
//! * `tracker`    – tracker CSV with IMEI upsert rules
//! * `settings`   – persisted settings + step list
//! * `logger`     – ring buffer + file + live log events
//! * `devlog`     – opt-in diagnostic trace: TX, screen changes, parsing
//! * `power`      – opt-in bench power supply (Tenma 72-2535/2550) control
//! * `dvr`        – opt-in DVR monitor: watches a unit's DVR Commissioning screen
//! * `state`      – `AppState`, snapshot, emitters
//! * `connection` / `run` – connect/probe/disconnect and the run coordinator
//! * `auto`       – auto stage: per-slot swap detection and staging
//! * `commands`   – IPC surface

mod auto;
mod commands;
mod connection;
mod device;
mod devlog;
mod dvr;
mod events;
mod logger;
mod parsing;
mod power;
mod protocol;
mod run;
mod serial;
mod settings;
mod staging;
mod state;
mod tracker;

use tauri::Manager;

use std::path::PathBuf;

use settings::Settings;
use state::AppState;

/// Default log folder shared by all users: `C:\ProgramData\Multi-Stager\logs`.
/// `None` off Windows (the log stays in the app data folder).
fn shared_log_dir() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let base = std::env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    Some(base.join("Multi-Stager").join("logs"))
}

/// Create the log folder. When this user creates it, grant every user Modify
/// on it: by default a file in ProgramData is read-only to everyone except the
/// user who created it, which would stop other users writing or rotating the log.
pub(crate) fn prepare_log_dir(dir: &std::path::Path) -> bool {
    let existed = dir.is_dir();
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    #[cfg(windows)]
    if !existed {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // S-1-5-32-545 = BUILTIN\Users (works in every Windows language).
        let _ = std::process::Command::new("icacls")
            .arg(dir)
            .args(["/grant", "*S-1-5-32-545:(OI)(CI)M", "/Q"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    #[cfg(not(windows))]
    let _ = existed;
    true
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();

    // N-11: two instances fighting over COM ports is a real hazard.
    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }));
    }

    let app = builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default());
            std::fs::create_dir_all(&data_dir).ok();
            // The log is shared by every Windows user of the PC (ProgramData)
            // unless a custom folder is set in Settings. If it can't be used,
            // fall back to the per-user data folder rather than lose the log.
            let default_log_dir = shared_log_dir().unwrap_or_else(|| data_dir.clone());
            let wanted =
                Settings::load(&data_dir.join("settings.json")).log_folder(&default_log_dir);
            let mut log_dir = wanted.clone();
            if !(prepare_log_dir(&wanted)
                && logger::init(app.handle().clone(), &wanted.join(logger::FILE_NAME)))
            {
                log_dir = data_dir.clone();
                logger::init(app.handle().clone(), &log_dir.join(logger::FILE_NAME));
            }
            logger::info(
                "app",
                format!(
                    "Multi-Stager {} starting; data folder {}; log folder {}",
                    app.package_info().version,
                    data_dir.display(),
                    log_dir.display()
                ),
            );
            if log_dir != wanted {
                logger::warn(
                    "app",
                    format!(
                        "Log folder {} is not writable; logging to the data folder instead",
                        wanted.display()
                    ),
                );
            }
            devlog::init(app.handle().clone());
            let st = AppState::new(app.handle().clone(), data_dir, default_log_dir);
            app.manage(st);
            let st = app.state::<AppState>();
            // Initial port list (non-fatal if enumeration fails).
            if let Err(e) = commands::refresh_ports(st) {
                logger::warn("app", e);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::refresh_ports,
            commands::set_selected_ports,
            commands::connect,
            commands::disconnect,
            commands::probe,
            commands::send_input,
            commands::run_command,
            commands::get_terminal_history,
            commands::clear_terminal,
            commands::set_steps,
            commands::reset_steps,
            commands::add_custom_step,
            commands::set_step_path,
            commands::pick_step_file,
            commands::update_settings,
            commands::set_sim_devices,
            commands::add_sim_device,
            commands::randomize_sim_imei,
            commands::start_run,
            commands::cancel_run,
            commands::start_auto,
            commands::stop_auto,
            commands::auto_retry,
            commands::sim_pull_unit,
            commands::sim_insert_unit,
            commands::clear_tracker,
            commands::export_tracker,
            commands::choose_tracker_location,
            commands::reset_tracker_location,
            commands::choose_log_folder,
            commands::reset_log_folder,
            commands::open_path,
            commands::reveal_path,
            commands::clear_logs,
            commands::clear_dev_log,
            commands::set_dev_log_recording,
            commands::list_commands,
            commands::set_power_config,
            commands::power_set_voltage,
            commands::power_toggle_output,
            commands::power_refresh,
            commands::power_start_cycle,
            commands::power_stop_cycle,
            commands::dvr_start,
            commands::dvr_stop,
            commands::dvr_capture_once,
            commands::get_dvr,
            commands::clear_dvr,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|handle, event| {
        // P-4: cleanly close every port on exit.
        if let tauri::RunEvent::Exit = event
            && let Some(st) = handle.try_state::<AppState>()
        {
            st.shutdown();
        }
    });
}
