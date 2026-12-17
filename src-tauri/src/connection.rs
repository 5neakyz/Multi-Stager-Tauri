//! Connect / disconnect / probe (P-3, P-4, S-2, S-3).
//!
//! `connect` **reconciles** the open set with the selected ports: deselected
//! ports are closed, failed entries are retried, new ports opened, then every
//! selected device is alive-checked in parallel. It returns immediately; the
//! UI follows along through `state://devices` / `state://connecting`.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use tauri::{AppHandle, Manager};

use crate::device::{DeviceHandle, DeviceState};
use crate::logger;
use crate::state::{AppEvents, AppState};

const NOT_ALIVE: &str = "No main menu — check power, cable, or a low-voltage fault";

fn ensure_idle(st: &AppState) -> Result<(), String> {
    if st.run_active.load(Ordering::Relaxed) {
        return Err("A run is in progress — abort it first.".into());
    }
    if st.connecting.load(Ordering::Relaxed) {
        return Err("Already connecting…".into());
    }
    if st.dvr_update.any_active() {
        return Err("A DVR update is in progress — cancel it first.".into());
    }
    Ok(())
}

pub fn connect(app: AppHandle) -> Result<(), String> {
    let st = app.state::<AppState>();
    ensure_idle(&st)?;
    let (selected, skip_check) = {
        let s = st.settings.lock().unwrap();
        (s.selected_ports.clone(), s.skip_alive_check)
    };
    if selected.is_empty() {
        return Err("Select at least one port in Setup.".into());
    }
    st.connecting.store(true, Ordering::Relaxed);
    st.emit_connecting();

    let app2 = app.clone();
    std::thread::spawn(move || {
        let st = app2.state::<AppState>();
        // Reconcile: close deselected ports and failed entries (retry them).
        let mut closed = Vec::new();
        for port in st.devices.ports() {
            let failed = st
                .devices
                .shared(&port)
                .is_some_and(|s| s.lock().unwrap().state == DeviceState::Error);
            if !selected.contains(&port) || failed {
                st.devices.close(&port);
                logger::info(&port, "Disconnected");
                closed.push(port);
            }
        }
        crate::run::forget_ports(&st, &closed);
        st.emit_devices();

        let events: Arc<AppEvents> = Arc::new(AppEvents { app: app2.clone() });
        let mut handles = Vec::new();
        for port in &selected {
            match st.devices.open(port, events.clone()) {
                Ok(h) => {
                    logger::info(port, "Port open (115200 8N1)");
                    handles.push(h);
                }
                Err(e) => logger::error(port, e),
            }
        }
        st.emit_devices();
        if skip_check {
            // Settings → Devices: no alive check, the open port is usable as is.
            for h in &handles {
                st.devices.set_state(&h.port, DeviceState::Ready, None);
                logger::info(&h.port, "Ready (alive check skipped)");
            }
            st.emit_devices();
        } else {
            probe_handles(&app2, handles);
        }

        st.connecting.store(false, Ordering::Relaxed);
        st.emit_connecting();
    });
    Ok(())
}

/// Alive-check devices in parallel and set Ready / Unresponsive.
fn probe_handles(app: &AppHandle, handles: Vec<DeviceHandle>) {
    let st = app.state::<AppState>();
    for h in &handles {
        st.devices.set_state(&h.port, DeviceState::Probing, None);
    }
    st.emit_devices();
    let threads: Vec<_> = handles
        .into_iter()
        .map(|h| {
            let app = app.clone();
            std::thread::spawn(move || {
                let alive = h.is_alive(None);
                let st = app.state::<AppState>();
                if alive {
                    st.devices.set_state(&h.port, DeviceState::Ready, None);
                    logger::info(&h.port, "Alive (main menu drawn)");
                } else {
                    st.devices.set_state(
                        &h.port,
                        DeviceState::Unresponsive,
                        Some(NOT_ALIVE.into()),
                    );
                    logger::warn(&h.port, "Not alive: no main menu after 5 attempts");
                }
                st.emit_devices();
            })
        })
        .collect();
    for t in threads {
        let _ = t.join();
    }
}

pub fn probe(app: AppHandle, ports: Option<Vec<String>>) -> Result<(), String> {
    let st = app.state::<AppState>();
    ensure_idle(&st)?;
    let handles: Vec<DeviceHandle> = st
        .devices
        .handles()
        .into_iter()
        .filter(|h| ports.as_ref().is_none_or(|p| p.contains(&h.port)))
        .collect();
    if handles.is_empty() {
        return Err("No connected devices to probe.".into());
    }
    st.connecting.store(true, Ordering::Relaxed);
    st.emit_connecting();
    let app2 = app.clone();
    std::thread::spawn(move || {
        probe_handles(&app2, handles);
        let st = app2.state::<AppState>();
        st.connecting.store(false, Ordering::Relaxed);
        st.emit_connecting();
    });
    Ok(())
}

pub fn disconnect(app: AppHandle, ports: Option<Vec<String>>) -> Result<(), String> {
    let st = app.state::<AppState>();
    ensure_idle(&st)?;
    let targets = ports.unwrap_or_else(|| st.devices.ports());
    let app2 = app.clone();
    std::thread::spawn(move || {
        let st = app2.state::<AppState>();
        for p in &targets {
            st.devices.close(p);
            logger::info(p, "Disconnected");
        }
        crate::run::forget_ports(&st, &targets);
        st.emit_devices();
    });
    Ok(())
}
