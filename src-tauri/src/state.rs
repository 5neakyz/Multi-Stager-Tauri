//! `AppState` — the single owner of all application state.
//!
//! The Svelte UI is a *view*: it gets a full [`AppSnapshot`] once
//! (`get_snapshot`) and then replaces slices of its mirror from `state://*`
//! events. Components can mount/unmount freely (tab switches) because nothing
//! they show lives only in the component.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::auto::AutoSession;
use crate::device::manager::DeviceManager;
use crate::device::{DeviceEvents, DeviceView};
use crate::devlog::{self, DevLogEntry, DevLogStatus};
use crate::dvr::{DvrChange, DvrMonitor, DvrView};
use crate::events::{self, TerminalChunk};
use crate::logger::{self, LogEntry};
use crate::parsing::dvr::DvrSnapshot;
use crate::parsing::fields::ScreenFields;
use crate::parsing::verdicts::Expectations;
use crate::parsing::{firmware, personality};
use crate::power::{PowerSupply, PowerView};
use crate::protocol::commands::{self, CommandView};
use crate::serial::ports::PortInfo;
use crate::settings::{Settings, StepKind, StepView, step_views};
use crate::staging::progress::{RunTracker, RunView};
use crate::tracker::{self, Tracker, TrackerRow};

pub struct AppState {
    pub app: AppHandle,
    pub data_dir: PathBuf,
    /// Shared log folder used when no custom one is set.
    pub default_log_dir: PathBuf,
    /// Folder of the tracker CSV when no custom path is set: the shared log
    /// folder, or the data folder if that can't be created.
    default_tracker_dir: PathBuf,
    settings_path: PathBuf,
    pub settings: Mutex<Settings>,
    pub ports: Mutex<Vec<PortInfo>>,
    pub devices: DeviceManager,
    /// Current or last run (kept after it finishes so results persist).
    pub run: Mutex<Option<Arc<RunTracker>>>,
    pub run_active: AtomicBool,
    /// The running auto session (`run_active` is also true while it runs).
    pub auto: Mutex<Option<Arc<AutoSession>>>,
    pub cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
    pub next_run_id: AtomicU64,
    pub connecting: AtomicBool,
    pub tracker: Tracker,
    /// Continuous tracker capture starts after the first run (Python parity).
    pub tracker_capture: AtomicBool,
    last_tracked: Mutex<HashMap<String, Vec<String>>>,
    expectations: Mutex<Expectations>,
    /// Bench power supply (Settings → Dev → Power supply).
    pub power: PowerSupply,
    /// DVR monitor (Settings → Dev → DVR monitor).
    pub dvr: DvrMonitor,
}

/// Where the log and tracker files currently are (`state://paths`).
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathsView {
    pub log_path: Option<String>,
    pub tracker_path: String,
}

/// Everything the UI needs to render from scratch.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub version: String,
    pub data_dir: String,
    pub log_path: Option<String>,
    pub tracker_path: String,
    pub settings: Settings,
    pub steps: Vec<StepView>,
    pub ports: Vec<PortInfo>,
    pub devices: Vec<DeviceView>,
    pub connecting: bool,
    pub run: Option<RunView>,
    pub tracker: Vec<TrackerRow>,
    pub logs: Vec<LogEntry>,
    pub dev_log_status: DevLogStatus,
    pub dev_logs: Vec<DevLogEntry>,
    pub commands: Vec<CommandView>,
    pub power: PowerView,
    pub dvr: Vec<DvrView>,
    pub dvr_changes: Vec<DvrChange>,
}

impl AppState {
    pub fn new(app: AppHandle, data_dir: PathBuf, default_log_dir: PathBuf) -> Self {
        let settings_path = data_dir.join("settings.json");
        let settings = Settings::load(&settings_path);
        // The tracker sits beside the log in the shared ProgramData folder.
        let default_tracker_dir = if crate::prepare_log_dir(&default_log_dir) {
            default_log_dir.clone()
        } else {
            data_dir.clone()
        };
        if settings.tracker_path.is_none() && default_tracker_dir != data_dir {
            tracker::migrate(&data_dir, &default_tracker_dir);
        }
        let tracker = Tracker::new(settings.tracker_file(&default_tracker_dir));
        let s = Self {
            app,
            data_dir,
            default_log_dir,
            default_tracker_dir,
            settings_path,
            settings: Mutex::new(settings),
            ports: Mutex::new(Vec::new()),
            devices: DeviceManager::default(),
            run: Mutex::new(None),
            run_active: AtomicBool::new(false),
            auto: Mutex::new(None),
            cancels: Mutex::new(HashMap::new()),
            next_run_id: AtomicU64::new(1),
            connecting: AtomicBool::new(false),
            tracker,
            tracker_capture: AtomicBool::new(false),
            last_tracked: Mutex::new(HashMap::new()),
            expectations: Mutex::new(Expectations::default()),
            power: PowerSupply::default(),
            dvr: DvrMonitor::default(),
        };
        s.recompute_expectations();
        s
    }

    pub fn snapshot(&self) -> AppSnapshot {
        let settings = self.settings.lock().unwrap().clone();
        AppSnapshot {
            version: self.app.package_info().version.to_string(),
            data_dir: self.data_dir.to_string_lossy().into_owned(),
            log_path: logger::path().map(|p| p.to_string_lossy().into_owned()),
            tracker_path: self.tracker.path().to_string_lossy().into_owned(),
            steps: step_views(&settings.steps),
            settings,
            ports: self.ports.lock().unwrap().clone(),
            devices: self.device_views(),
            connecting: self.connecting.load(Ordering::Relaxed),
            run: self.run.lock().unwrap().as_ref().map(|r| r.snapshot()),
            tracker: self.tracker.rows(),
            logs: logger::recent(),
            dev_log_status: devlog::status(),
            dev_logs: devlog::recent(),
            commands: commands::list(),
            power: self.power.view(),
            dvr: self.dvr.views(),
            dvr_changes: self.dvr.changes(),
        }
    }

    // ---- settings -------------------------------------------------------------

    /// Mutate settings, persist, and broadcast. Returns the closure's result.
    pub fn with_settings<T>(
        &self,
        f: impl FnOnce(&mut Settings) -> Result<T, String>,
    ) -> Result<T, String> {
        let (result, settings) = {
            let mut s = self.settings.lock().unwrap();
            let r = f(&mut s)?;
            (r, s.clone())
        };
        if let Err(e) = settings.save(&self.settings_path) {
            logger::warn("app", format!("Could not save settings: {e}"));
        }
        let _ = self.app.emit(events::SETTINGS, &settings);
        let _ = self.app.emit(events::STEPS, step_views(&settings.steps));
        self.recompute_expectations();
        Ok(result)
    }

    /// Expected FW / server IPs from the enabled Firmware / Personality steps.
    fn recompute_expectations(&self) {
        let s = self.settings.lock().unwrap().clone();
        let fw = s.enabled_step(StepKind::Firm);
        let pers = s.enabled_step(StepKind::Pers);
        let exp = Expectations {
            check_firmware: fw.is_some(),
            firmware_version: fw
                .and_then(|st| st.path.as_deref())
                .and_then(firmware::expected_version),
            check_server_ip: pers.is_some(),
            server_ips: pers
                .and_then(|st| st.path.as_deref())
                .map(|p| personality::read_file(p).server_ips)
                .unwrap_or_default(),
        };
        let changed = {
            let mut e = self.expectations.lock().unwrap();
            let changed = *e != exp;
            *e = exp;
            changed
        };
        if changed {
            self.emit_devices();
        }
    }

    // ---- emitters -------------------------------------------------------------

    pub fn device_views(&self) -> Vec<DeviceView> {
        let exp = self.expectations.lock().unwrap().clone();
        self.devices.views(&exp)
    }

    /// Current verdicts for one device.
    pub fn device_verdicts(&self, port: &str) -> Option<crate::parsing::verdicts::Verdicts> {
        let exp = self.expectations.lock().unwrap().clone();
        let shared = self.devices.shared(port)?;
        let s = shared.lock().unwrap();
        Some(crate::parsing::verdicts::evaluate(&s.fields, &exp))
    }

    pub fn emit_devices(&self) {
        let _ = self.app.emit(events::DEVICES, self.device_views());
    }

    pub fn emit_ports(&self) {
        let _ = self
            .app
            .emit(events::PORTS, self.ports.lock().unwrap().clone());
    }

    pub fn emit_tracker(&self) {
        let _ = self.app.emit(events::TRACKER, self.tracker.rows());
    }

    pub fn emit_paths(&self) {
        let _ = self.app.emit(
            events::PATHS,
            PathsView {
                log_path: logger::path().map(|p| p.to_string_lossy().into_owned()),
                tracker_path: self.tracker.path().to_string_lossy().into_owned(),
            },
        );
    }

    pub fn emit_dev_log_status(&self) {
        let _ = self.app.emit(events::DEVLOG, devlog::status());
    }

    /// Start / stop dev log recording, in the current log folder. Recording
    /// is not saved: it is off after every launch.
    pub fn set_dev_log_recording(&self, on: bool) -> Result<(), String> {
        let dir = logger::path()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| self.data_dir.clone());
        let version = self.app.package_info().version.to_string();
        devlog::set_enabled(on, &dir, &version)?;
        if on {
            self.log_dev_session_start();
        }
        self.emit_dev_log_status();
        Ok(())
    }

    /// Context at the top of a dev log session: what is connected and how.
    fn log_dev_session_start(&self) {
        let s = self.settings.lock().unwrap().clone();
        let steps: Vec<String> = s
            .steps
            .iter()
            .filter(|st| st.enabled)
            .map(|st| {
                format!(
                    "{} = {}",
                    st.label,
                    st.path.as_deref().unwrap_or("(no file)")
                )
            })
            .collect();
        let devices: Vec<String> = self
            .device_views()
            .iter()
            .map(|d| {
                format!(
                    "{} {:?}{}",
                    d.port,
                    d.state,
                    if d.simulated { " (simulated)" } else { "" }
                )
            })
            .collect();
        devlog::record(
            devlog::Kind::App,
            None,
            "devlog",
            format!(
                "Connected: {}\nSteps: {}\nAfter-staging: {:?}; after-run screen: {:?}; broadcast: {}",
                if devices.is_empty() {
                    "none".into()
                } else {
                    devices.join(", ")
                },
                if steps.is_empty() {
                    "none".into()
                } else {
                    steps.join("; ")
                },
                s.post_staging,
                s.after_run_screen,
                s.broadcast
            ),
        );
    }

    /// Move the log file to `dir` (`None` = shared default, ProgramData). The setting is
    /// only saved once the new file is open.
    pub fn set_log_dir(&self, dir: Option<String>) -> Result<(), String> {
        let folder = match dir.as_deref().filter(|d| !d.trim().is_empty()) {
            Some(d) => PathBuf::from(d),
            None => self.default_log_dir.clone(),
        };
        if dir.is_none() {
            crate::prepare_log_dir(&folder);
        }
        let file = folder.join(logger::FILE_NAME);
        logger::set_path(&file)?;
        if let Err(e) = devlog::set_dir(&folder) {
            logger::warn("app", e);
        }
        self.emit_dev_log_status();
        self.with_settings(|s| {
            s.log_dir = dir;
            Ok(())
        })?;
        self.emit_paths();
        logger::info("app", format!("Log file now at {}", file.display()));
        Ok(())
    }

    pub fn emit_connecting(&self) {
        let _ = self
            .app
            .emit(events::CONNECTING, self.connecting.load(Ordering::Relaxed));
    }

    // ---- tracker --------------------------------------------------------------

    pub fn tracker_path_changed(&self) -> Result<(), String> {
        let path = self.settings.lock().unwrap().tracker_file(&self.default_tracker_dir);
        self.tracker.set_path(path)?;
        self.last_tracked.lock().unwrap().clear();
        self.emit_tracker();
        self.emit_paths();
        Ok(())
    }

    /// Record a screen for `port` through the upsert rules (doc 02 §11).
    pub fn track_screen(&self, port: &str, fields: &ScreenFields) -> bool {
        let (fw, pers) = match self.devices.shared(port) {
            Some(s) => {
                let s = s.lock().unwrap();
                (s.pushed_firmware.clone(), s.pushed_personality.clone())
            }
            None => (None, None),
        };
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let Some(row) = tracker::record_for(fields, fw.as_deref(), pers.as_deref(), now) else {
            return false;
        };
        // Skip identical screens (ignoring the timestamp).
        {
            let mut last = self.last_tracked.lock().unwrap();
            if last.get(port).is_some_and(|prev| prev[1..] == row[1..]) {
                return true;
            }
            last.insert(port.to_string(), row.clone());
        }
        match self.tracker.record(row) {
            Ok(true) => {
                logger::info(
                    "tracker",
                    format!(
                        "{port}: tracker row written for IMEI {}",
                        fields.imei.as_deref().unwrap_or("?")
                    ),
                );
                self.emit_tracker();
            }
            Ok(false) => {}
            Err(e) => logger::error("tracker", format!("Cannot write tracker CSV: {e}")),
        }
        true
    }

    pub fn clear_tracker(&self) -> Result<(), String> {
        self.tracker.clear()?;
        self.last_tracked.lock().unwrap().clear();
        self.emit_tracker();
        Ok(())
    }

    // ---- lifecycle ------------------------------------------------------------

    pub fn shutdown(&self) {
        // Leave units at the main menu, not on the live DVR screen.
        self.dvr.shutdown(&self.app);
        // Leave the bench supply OFF if a power cycle was running.
        self.power.shutdown(&self.app);
        if let Some(session) = self.auto.lock().unwrap().as_ref() {
            session.abort();
        }
        for c in self.cancels.lock().unwrap().values() {
            c.store(true, Ordering::Relaxed);
        }
        self.devices.close_all();
        logger::info("app", "Closed all ports, exiting");
    }
}

/// Actor callbacks → app state / events.
pub struct AppEvents {
    pub app: AppHandle,
}

impl DeviceEvents for AppEvents {
    fn terminal(&self, port: &str, offset: u64, bytes: &[u8]) {
        let chunk = TerminalChunk {
            port,
            offset,
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        };
        let _ = self.app.emit(events::TERMINAL_DATA, chunk);
    }

    fn fields_changed(&self, port: &str) {
        let st = self.app.state::<AppState>();
        st.emit_devices();
        crate::run::verify_pass(&st, port);
    }

    fn screen_settled(&self, port: &str, fields: &ScreenFields) {
        let st = self.app.state::<AppState>();
        if st.tracker_capture.load(Ordering::Relaxed) {
            st.track_screen(port, fields);
        }
    }

    fn dvr_screen(&self, port: &str, snap: &DvrSnapshot, screen: &str) {
        let st = self.app.state::<AppState>();
        if st.settings.lock().unwrap().dvr_monitor {
            st.dvr.on_snapshot(&self.app, port, snap, screen);
        }
    }

    fn link_lost(&self, port: &str, error: &str) {
        let st = self.app.state::<AppState>();
        logger::error(port, format!("Port lost: {error}"));
        st.devices.mark_lost(port, error);
        st.emit_devices();
    }
}
