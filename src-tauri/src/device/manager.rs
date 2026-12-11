//! `DeviceManager`: the set of connected devices (port → actor + shared state).
//!
//! Ports that failed to open are kept as `Error` entries (no actor) so the UI
//! can show *why* (D-4, D-10) — they are removed on the next disconnect/connect.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use super::actor::Actor;
use super::{DeviceEvents, DeviceHandle, DeviceShared, DeviceState, DeviceView};
use crate::parsing::verdicts::Expectations;
use crate::serial::{self, ports, sim};

struct Entry {
    shared: Arc<Mutex<DeviceShared>>,
    handle: Option<DeviceHandle>,
    join: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub struct DeviceManager {
    entries: Mutex<BTreeMap<String, Entry>>,
}

impl DeviceManager {
    /// Open the port and start its actor. Idempotent for already-open ports.
    pub fn open(&self, port: &str, events: Arc<dyn DeviceEvents>) -> Result<DeviceHandle, String> {
        if let Some(h) = self.handle(port) {
            return Ok(h);
        }
        let simulated = sim::sim_index(port).is_some();
        let transport = match serial::open(port) {
            Ok(t) => t,
            Err(e) => {
                let mut shared = DeviceShared::new(port, simulated, DeviceState::Error);
                shared.detail = Some(e.clone());
                self.entries.lock().unwrap().insert(
                    port.to_string(),
                    Entry {
                        shared: Arc::new(Mutex::new(shared)),
                        handle: None,
                        join: None,
                    },
                );
                return Err(e);
            }
        };
        let shared = Arc::new(Mutex::new(DeviceShared::new(
            port,
            simulated,
            DeviceState::Probing,
        )));
        let (tx, rx) = mpsc::channel();
        let handle = DeviceHandle::new(port, tx, shared.clone());
        let actor = Actor::new(port, transport, rx, shared.clone(), events);
        let join = std::thread::Builder::new()
            .name(format!("device-{port}"))
            .spawn(move || actor.run())
            .map_err(|e| format!("{port}: cannot start device thread: {e}"))?;
        self.entries.lock().unwrap().insert(
            port.to_string(),
            Entry {
                shared,
                handle: Some(handle.clone()),
                join: Some(join),
            },
        );
        Ok(handle)
    }

    /// Stop the actor (closing the port) and forget the device.
    pub fn close(&self, port: &str) {
        let entry = self.entries.lock().unwrap().remove(port);
        if let Some(mut e) = entry {
            if let Some(h) = &e.handle {
                h.shutdown();
            }
            if let Some(j) = e.join.take() {
                let _ = j.join();
            }
        }
    }

    pub fn close_all(&self) {
        for p in self.ports() {
            self.close(&p);
        }
    }

    /// Mark a device whose actor stopped (port lost) as Error.
    pub fn mark_lost(&self, port: &str, error: &str) {
        if let Some(e) = self.entries.lock().unwrap().get_mut(port) {
            e.handle = None;
            let mut s = e.shared.lock().unwrap();
            s.state = DeviceState::Error;
            s.detail = Some(error.to_string());
        }
    }

    pub fn handle(&self, port: &str) -> Option<DeviceHandle> {
        self.entries
            .lock()
            .unwrap()
            .get(port)
            .and_then(|e| e.handle.clone())
    }

    /// Handles of all devices with a running actor, COM-numeric order.
    pub fn handles(&self) -> Vec<DeviceHandle> {
        let mut v: Vec<DeviceHandle> = self
            .entries
            .lock()
            .unwrap()
            .values()
            .filter_map(|e| e.handle.clone())
            .collect();
        v.sort_by_key(|h| ports::sort_key(&h.port));
        v
    }

    pub fn shared(&self, port: &str) -> Option<Arc<Mutex<DeviceShared>>> {
        self.entries
            .lock()
            .unwrap()
            .get(port)
            .map(|e| e.shared.clone())
    }

    pub fn ports(&self) -> Vec<String> {
        let mut v: Vec<String> = self.entries.lock().unwrap().keys().cloned().collect();
        ports::sort_names(&mut v);
        v
    }

    pub fn set_state(&self, port: &str, state: DeviceState, detail: Option<String>) {
        if let Some(shared) = self.shared(port) {
            let mut s = shared.lock().unwrap();
            s.state = state;
            s.detail = detail;
        }
    }

    pub fn views(&self, exp: &Expectations) -> Vec<DeviceView> {
        let shared: Vec<Arc<Mutex<DeviceShared>>> = self
            .entries
            .lock()
            .unwrap()
            .values()
            .map(|e| e.shared.clone())
            .collect();
        let mut v: Vec<DeviceView> = shared.iter().map(|s| s.lock().unwrap().view(exp)).collect();
        v.sort_by_key(|d| ports::sort_key(&d.port));
        v
    }
}
