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
//! * `state`      – `AppState`, snapshot, emitters
//! * `connection` / `run` – connect/probe/disconnect and the run coordinator
//! * `commands`   – IPC surface

mod commands;
mod connection;
mod device;
mod events;
mod logger;
mod parsing;
mod protocol;
mod run;
mod serial;
mod settings;
mod staging;
mod state;
mod tracker;

use tauri::Manager;

use state::AppState;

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
            logger::init(app.handle().clone(), &data_dir.join("multi-stager.log"));
            logger::info(
                "app",
                format!(
                    "Multi-Stager {} starting; data folder {}",
                    app.package_info().version,
                    data_dir.display()
                ),
            );
            let st = AppState::new(app.handle().clone(), data_dir);
            app.manage(st);
            // Initial port list (non-fatal if enumeration fails).
            let st = app.state::<AppState>();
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
            commands::add_custom_step,
            commands::set_step_path,
            commands::pick_step_file,
            commands::update_settings,
            commands::start_run,
            commands::cancel_run,
            commands::clear_tracker,
            commands::export_tracker,
            commands::choose_tracker_location,
            commands::reset_tracker_location,
            commands::open_path,
            commands::reveal_path,
            commands::clear_logs,
            commands::list_commands,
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
