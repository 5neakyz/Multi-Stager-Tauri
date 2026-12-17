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
use crate::backup::{Backup, BackupStatus};
use crate::device::manager::DeviceManager;
use crate::device::{DeviceEvents, DeviceView};
use crate::devlog::{self, DevLogEntry, DevLogStatus};
use crate::dvr::{DvrChange, DvrMonitor, DvrView};
use crate::dvr_update::{DvrUpdateView, DvrUpdater};
use crate::events::{self, TerminalChunk};
use crate::logger::{self, LogEntry};
use crate::parsing::dvr::DvrSnapshot;
use crate::parsing::fields::ScreenFields;
use crate::parsing::verdicts::Expectations;
use crate::parsing::{firmware, personality};
use crate::ioboard::{IoBoard, IoView};
use crate::power::{PowerSupply, PowerView};
use crate::protocol::commands::{self, CommandView};
use crate::serial::ports::PortInfo;
use crate::settings::{DvrFirmwareView, Settings, StepKind, StepView, dvr_firmware_view, step_views};
use crate::staging::progress::{RunTracker, RunView};
use crate::tracker::{self, Tracker, TrackerRow};

pub struct AppState {
    pub app: AppHandle,
    pub data_dir: PathBuf,
    /// Shared log folder used when no custom one is set.
    pub default_log_dir: PathBuf,
    /// Records folder used when no custom one is set: the shared `records`
    /// folder in ProgramData, or the data folder if that can't be created.
    pub default_records_dir: PathBuf,
    /// Folder of the record-keeping CSVs (tracker, DVR results) in use now.
    records_dir: Mutex<PathBuf>,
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
    /// Bench IO board relays (Power view).
    pub io: IoBoard,
    /// DVR monitor (Settings → Dev → DVR monitor).
    pub dvr: DvrMonitor,
    /// DVR firmware updates (DVR Monitor → Update).
    pub dvr_update: DvrUpdater,
    /// Records backup to a network folder (Settings → Files → Backups).
    pub backup: Backup,
}

/// Where the log and tracker files currently are (`state://paths`).
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathsView {
    pub log_path: Option<String>,
    pub tracker_path: String,
    pub records_dir: String,
}

/// Everything the UI needs to render from scratch.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub version: String,
    pub data_dir: String,
    pub log_path: Option<String>,
    pub tracker_path: String,
    pub records_dir: String,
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
    pub io: IoView,
    pub dvr: Vec<DvrView>,
    pub dvr_changes: Vec<DvrChange>,
    /// Setup → DVR update: the package and its version.
    pub dvr_firmware: DvrFirmwareView,
    pub dvr_updates: Vec<DvrUpdateView>,
    pub backup: BackupStatus,
}

/// Give record CSVs written before 1.7 (`tracker_log.csv`, `dvr_log.csv`)
/// their new names, so they aren't mistaken for log files.
fn rename_old_records(dir: &std::path::Path) {
    tracker::rename_csv(dir, tracker::OLD_FILE_NAME, tracker::FILE_NAME, "tracker");
    tracker::rename_csv(dir, crate::dvr::OLD_RESULTS_FILE, crate::dvr::RESULTS_FILE, "dvr");
}

impl AppState {
    pub fn new(
        app: AppHandle,
        data_dir: PathBuf,
        default_log_dir: PathBuf,
        default_records_dir: PathBuf,
        records_dir: PathBuf,
    ) -> Self {
        let settings_path = data_dir.join("settings.json");
        let settings = Settings::load(&settings_path);
        match settings.legacy_tracker_path.as_deref().filter(|p| !p.trim().is_empty()) {
            // Records used to live in the log folder (v1.5–1.6) and, before
            // that, in the data folder: move them to the records folder once.
            // Skipped once the records folder has a tracker under its new
            // name, or a leftover old file elsewhere would be moved in beside it.
            None if !records_dir.join(tracker::FILE_NAME).exists() => {
                for from in [&default_log_dir, &data_dir] {
                    tracker::migrate_csv(from, &records_dir, tracker::OLD_FILE_NAME, "tracker");
                }
            }
            None => {}
            // A custom tracker CSV (before 1.7) gave its folder to the records
            // folder; a file with another name is copied in under the usual one.
            Some(old) => {
                // Rename first, so an old `tracker_log.csv` here isn't copied.
                rename_old_records(&records_dir);
                let old = PathBuf::from(old);
                let new = records_dir.join(tracker::FILE_NAME);
                if old != new && old.is_file() && !new.exists() {
                    match std::fs::copy(&old, &new) {
                        Ok(_) => logger::info(
                            "tracker",
                            format!("Copied {} to {}", old.display(), new.display()),
                        ),
                        Err(e) => logger::warn(
                            "tracker",
                            format!("Could not copy {} to {}: {e}", old.display(), new.display()),
                        ),
                    }
                }
            }
        }
        let mut old_dvr = vec![default_log_dir.join(crate::dvr::OLD_DIR_NAME)];
        if let Some(dir) = logger::dir() {
            old_dvr.insert(0, dir.join(crate::dvr::OLD_DIR_NAME));
        }
        if !records_dir.join(crate::dvr::RESULTS_FILE).exists() {
            for from in &old_dvr {
                tracker::migrate_csv(from, &records_dir, crate::dvr::OLD_RESULTS_FILE, "dvr");
            }
        }
        rename_old_records(&records_dir);
        let tracker = Tracker::new(records_dir.join(tracker::FILE_NAME));
        let s = Self {
            app,
            data_dir,
            default_log_dir,
            default_records_dir,
            records_dir: Mutex::new(records_dir),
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
            io: IoBoard::default(),
            dvr: DvrMonitor::default(),
            dvr_update: DvrUpdater::default(),
            backup: Backup::default(),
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
            records_dir: self.records_dir().to_string_lossy().into_owned(),
            steps: step_views(&settings.steps),
            dvr_firmware: dvr_firmware_view(settings.dvr_firmware.as_deref()),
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
            io: self.io.view(),
            dvr: self.dvr.views(),
            dvr_changes: self.dvr.changes(),
            dvr_updates: self.dvr_update.views(),
            backup: self.backup.status(self),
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
        let _ = self
            .app
            .emit(events::DVR_FIRMWARE, dvr_firmware_view(settings.dvr_firmware.as_deref()));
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
                records_dir: self.records_dir().to_string_lossy().into_owned(),
            },
        );
    }

    pub fn emit_dev_log_status(&self) {
        let _ = self.app.emit(events::DEVLOG, devlog::status());
    }

    /// Start / stop dev log recording, in the current log folder. Recording
    /// is not saved: it is off after every launch.
    pub fn set_dev_log_recording(&self, on: bool) -> Result<(), String> {
        let dir = logger::dir().unwrap_or_else(|| self.data_dir.clone());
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
            crate::prepare_shared_dir(&folder);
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

    /// The folder of the record-keeping CSVs in use now.
    pub fn records_dir(&self) -> PathBuf {
        self.records_dir.lock().unwrap().clone()
    }

    /// Write the records (tracker and DVR results CSVs) to `dir` (`None` =
    /// shared default, ProgramData). Files already in the old folder stay
    /// there. The setting is only saved once the new folder can be used.
    pub fn set_records_dir(&self, dir: Option<String>) -> Result<(), String> {
        let dir = dir.filter(|d| !d.trim().is_empty());
        let folder = match dir.as_deref() {
            Some(d) => PathBuf::from(d),
            None => self.default_records_dir.clone(),
        };
        if dir.is_none() {
            crate::prepare_shared_dir(&folder);
        }
        std::fs::create_dir_all(&folder)
            .map_err(|e| format!("Cannot use {}: {e}", folder.display()))?;
        rename_old_records(&folder);
        // The PC keeps its bench number when the records folder moves.
        crate::backup::BackupSettings::copy_to(&self.records_dir(), &folder);
        self.tracker.set_path(folder.join(tracker::FILE_NAME))?;
        *self.records_dir.lock().unwrap() = folder.clone();
        self.with_settings(|s| {
            s.records_dir = dir;
            Ok(())
        })?;
        self.last_tracked.lock().unwrap().clear();
        self.emit_tracker();
        self.dvr.emit_results(&self.app);
        self.emit_paths();
        self.backup.emit(&self.app);
        logger::info("app", format!("Records folder now {}", folder.display()));
        Ok(())
    }

    /// A unit's checks all went green after staging: mark its stage record
    /// Passed (with the time to pass) and write its tracker row now.
    pub fn stage_passed(&self, port: &str) {
        let Some(shared) = self.devices.shared(port) else {
            return;
        };
        let fields = {
            let mut s = shared.lock().unwrap();
            if let Some(r) = s.stage.as_mut() {
                r.pass(std::time::Instant::now());
            }
            s.fields.clone()
        };
        if fields.imei.is_some() {
            self.track_screen(port, &fields);
        }
    }

    /// Record a screen for `port` through the upsert rules (doc 02 §11).
    pub fn track_screen(&self, port: &str, fields: &ScreenFields) -> bool {
        let mut fields = fields.clone();
        let (fw, pers, stage) = match self.devices.shared(port) {
            Some(s) => {
                let mut s = s.lock().unwrap();
                // FW version, BT name and satellites are on the status screen:
                // take the last-known values when this screen doesn't show them.
                if s.fields.imei.is_some() && s.fields.imei == fields.imei {
                    let known = s.fields.clone();
                    fields.fw_version = fields.fw_version.or(known.fw_version);
                    fields.bt_name = fields.bt_name.or(known.bt_name);
                    fields.num_sats = fields.num_sats.or(known.num_sats);
                }
                let stage = match (fields.imei.as_deref(), s.stage.as_mut()) {
                    (Some(imei), Some(r)) => r.info_for(imei),
                    _ => None,
                };
                (s.pushed_firmware.clone(), s.pushed_personality.clone(), stage)
            }
            None => (None, None, None),
        };
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let Some(row) =
            tracker::record_for(&fields, fw.as_deref(), pers.as_deref(), stage.as_ref(), now)
        else {
            return false;
        };
        // Skip identical screens (ignoring the timestamp and the satellite
        // count, which ticks every second).
        {
            let same = |a: &[String], b: &[String]| {
                a.len() == b.len()
                    && (1..a.len()).all(|i| i == tracker::COL_NUM_SATS || a[i] == b[i])
            };
            let mut last = self.last_tracked.lock().unwrap();
            if last.get(port).is_some_and(|prev| same(prev, &row)) {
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
        // No new backup runs; a run in progress is not waited for.
        self.backup.shutdown();
        // Leave units at the main menu, not on the live DVR screen.
        self.dvr.shutdown(&self.app);
        self.dvr_update.shutdown();
        // Leave the bench supply OFF if a power cycle was running.
        self.power.shutdown(&self.app);
        // Close the IO board's port (its relays keep their state).
        self.io.shutdown();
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
