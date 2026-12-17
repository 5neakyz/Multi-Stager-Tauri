//! Persisted settings (N-5 / U-5): theme, view mode, active tab, broadcast,
//! selected ports, the step list (files + order), simulator and tracker location.
//!
//! Stored as `settings.json` in the app data dir and written on every change.
//! **Rust owns this state**; the UI only ever sends a change request and then
//! renders whatever comes back in the `state://settings` / `state://steps` events.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::parsing::{dvr_update, firmware, personality};
use crate::power::PowerConfig;
use crate::protocol::commands::{self, CommandId};
use crate::serial::sim::{self, SimDevice, SimSpeed};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    Cert,
    Firm,
    Pers,
    Ble,
    Custom,
}

impl StepKind {
    pub fn default_label(self) -> &'static str {
        match self {
            StepKind::Cert => "Certificate",
            StepKind::Firm => "Firmware",
            StepKind::Pers => "Personality",
            StepKind::Ble => "BLE",
            StepKind::Custom => "Custom file",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub id: String,
    pub kind: StepKind,
    pub label: String,
    pub path: Option<String>,
    pub enabled: bool,
}

/// Colour theme. `Dark` / `Light` / `System` are the VS Code look; the rest
/// are the "Runner Terminal" schemes from `docs/design.md`, heavily inspired by
/// Bungie's *Marathon* art direction (not an original design).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
    System,
    DefaultRunner,
    GreenRunner,
    PurpleRunner,
    RedRunner,
    InvertedRunner,
    PinkRunner,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    Grid,
    Tabs,
    /// One large status tile per slot.
    Dashboard,
}

/// Screen every connected unit is sent to when a run finishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AfterRunScreen {
    /// Leave the units where they are.
    None,
    /// Production Test Screen (`ESC f`), the original behaviour.
    ProductionTest,
    /// Live status screen (`ESC 4`).
    Status,
    /// System Info Screen (`ESC g`).
    SystemInfo,
}

impl AfterRunScreen {
    pub fn command(self) -> Option<CommandId> {
        match self {
            AfterRunScreen::None => None,
            AfterRunScreen::ProductionTest => Some(CommandId::ProductionTest),
            AfterRunScreen::Status => Some(CommandId::StatusScreen),
            AfterRunScreen::SystemInfo => Some(CommandId::SystemInfo),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    pub view_mode: ViewMode,
    /// Which activity-bar view is open (restored after reload).
    pub active_view: String,
    /// Which device tab is selected in Tabs view mode.
    pub active_device: Option<String>,
    /// Keystrokes go to every connected device (Python behaviour) when true.
    pub broadcast: bool,
    pub selected_ports: Vec<String>,
    pub steps: Vec<Step>,
    /// Erase config once before the first firmware/personality push (P-8).
    pub erase_before_firm_or_pers: bool,
    /// Maintenance commands run after the file steps (subset of
    /// [`commands::POST_STAGING`], kept in that order).
    pub post_staging: Vec<CommandId>,
    /// Screen sent to every unit when a run finishes.
    pub after_run_screen: AfterRunScreen,
    pub simulator_enabled: bool,
    /// Settings → Dev: one entry per `SIMn` port.
    pub simulated_devices: Vec<SimDevice>,
    /// Settings → Dev: real-unit timings, or everything × 0.2.
    pub simulator_speed: SimSpeed,
    /// Pre-1.2 settings stored only a count; read once to build the list.
    #[serde(rename = "simulatorCount", skip_serializing)]
    pub legacy_simulator_count: Option<u8>,
    /// Pre-1.7 custom tracker CSV path. Read once: its folder becomes the
    /// records folder (see [`Settings::from_json`]).
    #[serde(rename = "trackerPath", skip_serializing)]
    pub legacy_tracker_path: Option<String>,
    /// Custom records folder (tracker and DVR results CSVs); `None` = the
    /// shared default (ProgramData).
    pub records_dir: Option<String>,
    /// Custom log folder; `None` = the shared default (ProgramData).
    pub log_dir: Option<String>,
    /// Settings → General: show the Logs view in the activity bar.
    pub show_logs: bool,
    /// Settings → General: show the Tracker view in the activity bar.
    pub show_tracker: bool,
    /// Settings → Dev: show the Dev Log view. Recording itself is started
    /// there and is not saved (off after every launch).
    pub dev_log: bool,
    /// Settings → Dev: show the Power Supply view (bench Tenma supply).
    pub power_supply: bool,
    /// Last values used in the Power Supply view.
    pub power: PowerConfig,
    /// Settings → Dev: show the DVR Monitor view.
    pub dvr_monitor: bool,
    /// Setup → DVR update: the DVR firmware package (`.deb`) the DVR
    /// Monitor's Update button installs. Never part of a staging run.
    pub dvr_firmware: Option<String>,
    /// Settings → Dev: show the Auto button in the Devices toolbar.
    pub auto_stage: bool,
    /// Auto stage: check in on a slot after this many seconds of silence.
    pub auto_silence_secs: u32,
    /// Settings → Devices: Connect opens ports and marks them Ready without
    /// the alive check (for a port with nothing, or something else, attached).
    pub skip_alive_check: bool,
    pub next_custom_id: u32,
}

/// Auto stage silence period: default and allowed range (seconds).
pub const AUTO_SILENCE_DEFAULT: u32 = 5;
pub const AUTO_SILENCE_MIN: u32 = 2;
pub const AUTO_SILENCE_MAX: u32 = 60;

pub fn builtin_steps() -> Vec<Step> {
    [
        ("cert", StepKind::Cert),
        ("firm", StepKind::Firm),
        ("pers", StepKind::Pers),
        ("ble", StepKind::Ble),
    ]
    .into_iter()
    .map(|(id, kind)| Step {
        id: id.into(),
        kind,
        label: kind.default_label().into(),
        path: None,
        enabled: false,
    })
    .collect()
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::DefaultRunner,
            view_mode: ViewMode::Grid,
            active_view: "devices".into(),
            active_device: None,
            broadcast: true,
            selected_ports: Vec::new(),
            steps: builtin_steps(),
            erase_before_firm_or_pers: true,
            post_staging: Vec::new(),
            after_run_screen: AfterRunScreen::ProductionTest,
            simulator_enabled: false,
            simulated_devices: sim::default_devices(4),
            simulator_speed: SimSpeed::Realistic,
            legacy_simulator_count: None,
            legacy_tracker_path: None,
            records_dir: None,
            log_dir: None,
            show_logs: true,
            show_tracker: true,
            dev_log: false,
            power_supply: false,
            power: PowerConfig::default(),
            dvr_monitor: false,
            dvr_firmware: None,
            auto_stage: false,
            auto_silence_secs: AUTO_SILENCE_DEFAULT,
            skip_alive_check: false,
            next_custom_id: 1,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|t| Self::from_json(&t))
            .unwrap_or_else(|| {
                let mut s = Settings::default();
                s.repair();
                s
            })
    }

    fn from_json(text: &str) -> Option<Self> {
        let mut s: Settings = serde_json::from_str(text).ok()?;
        // Old files had `simulatorCount` and no device list: rebuild the same
        // SIM1..SIMn layout so nothing changes for the user.
        if let Some(n) = s.legacy_simulator_count.take() {
            let has_list = serde_json::from_str::<serde_json::Value>(text)
                .ok()
                .is_some_and(|v| v.get("simulatedDevices").is_some());
            if !has_list {
                s.simulated_devices = sim::default_devices(n.max(1));
            }
        }
        // Old files could point the tracker CSV anywhere: keep the records
        // in that folder. (State copies a differently named file in.)
        if s.records_dir.is_none() {
            if let Some(p) = s.legacy_tracker_path.as_deref().filter(|p| !p.trim().is_empty()) {
                s.records_dir = Path::new(p)
                    .parent()
                    .filter(|d| !d.as_os_str().is_empty())
                    .map(|d| d.to_string_lossy().into_owned());
            }
        }
        s.repair();
        Some(s)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        // Write-then-rename so a crash never leaves a half-written file.
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, text).map_err(|e| e.to_string())?;
        fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// Make sure the four built-in steps exist exactly once and ids are unique.
    pub fn repair(&mut self) {
        for b in builtin_steps() {
            if !self.steps.iter().any(|s| s.id == b.id) {
                self.steps.push(b);
            }
        }
        let mut seen = std::collections::HashSet::new();
        self.steps.retain(|s| seen.insert(s.id.clone()));
        self.repair_sim_devices();
        if self.dvr_firmware.as_deref().is_some_and(|p| p.trim().is_empty()) {
            self.dvr_firmware = None;
        }
        self.set_post_staging(self.post_staging.clone());
        self.auto_silence_secs = self
            .auto_silence_secs
            .clamp(AUTO_SILENCE_MIN, AUTO_SILENCE_MAX);
    }

    /// Ids ≥ 1 and unique, at most [`sim::MAX_DEVICES`], valid IMEIs, sorted by id.
    fn repair_sim_devices(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.simulated_devices
            .retain(|d| d.id >= 1 && seen.insert(d.id));
        self.simulated_devices.sort_by_key(|d| d.id);
        self.simulated_devices.truncate(sim::MAX_DEVICES);
        for d in &mut self.simulated_devices {
            if !sim::valid_imei(&d.imei) {
                d.imei = sim::random_imei();
            }
        }
    }

    /// Validate and apply a new simulated-device list from the UI (edit or
    /// remove). Ids can't be invented here; new devices come from
    /// [`Settings::add_sim_device`]. Returns the ports that were removed.
    pub fn apply_sim_devices(&mut self, devices: Vec<SimDevice>) -> Result<Vec<String>, String> {
        for d in &devices {
            if !self.simulated_devices.iter().any(|o| o.id == d.id) {
                return Err(format!("unknown simulated device SIM{}", d.id));
            }
            if !sim::valid_imei(&d.imei) {
                return Err(format!("SIM{}: an IMEI is 15 digits", d.id));
            }
        }
        let removed: Vec<String> = self
            .simulated_devices
            .iter()
            .filter(|o| !devices.iter().any(|d| d.id == o.id))
            .map(|o| o.port())
            .collect();
        self.simulated_devices = devices;
        self.repair_sim_devices();
        self.selected_ports.retain(|p| !removed.contains(p));
        Ok(removed)
    }

    /// Add a standard SG14 on the lowest free `SIMn`, with a random IMEI.
    pub fn add_sim_device(&mut self) -> Result<u32, String> {
        if self.simulated_devices.len() >= sim::MAX_DEVICES {
            return Err(format!("At most {} simulated devices.", sim::MAX_DEVICES));
        }
        let id = (1..)
            .find(|i| !self.simulated_devices.iter().any(|d| d.id == *i))
            .unwrap();
        self.simulated_devices.push(SimDevice {
            id,
            model: sim::SimModel::Sg14,
            behaviour: sim::SimBehaviour::Normal,
            imei: sim::random_imei(),
            dvr: sim::SimDvr::Fitted,
            dvr_storage: Default::default(),
        });
        self.repair_sim_devices();
        Ok(id)
    }

    /// Simulated devices that show up as ports (none while the simulator is off).
    pub fn active_sim_devices(&self) -> &[SimDevice] {
        if self.simulator_enabled {
            &self.simulated_devices
        } else {
            &[]
        }
    }

    /// Keep only allowed post-staging commands, once each, in run order.
    pub fn set_post_staging(&mut self, ids: Vec<CommandId>) {
        self.post_staging = commands::POST_STAGING
            .iter()
            .copied()
            .filter(|id| ids.contains(id))
            .collect();
    }

    /// Validate and apply a new step list from the UI. Built-in steps cannot
    /// be removed or change kind; custom steps can be added/removed freely.
    pub fn apply_steps(&mut self, mut steps: Vec<Step>) -> Result<(), String> {
        for b in builtin_steps() {
            match steps.iter().find(|s| s.id == b.id) {
                Some(s) if s.kind != b.kind => {
                    return Err(format!("step {} cannot change kind", b.id));
                }
                Some(_) => {}
                None => return Err(format!("built-in step {} cannot be removed", b.label)),
            }
        }
        for s in &mut steps {
            if s.kind != StepKind::Custom && !builtin_steps().iter().any(|b| b.id == s.id) {
                return Err(format!("unknown built-in step {}", s.id));
            }
            if s.label.trim().is_empty() {
                s.label = s.kind.default_label().into();
            }
            if s.path.as_deref().is_some_and(|p| p.trim().is_empty()) {
                s.path = None;
            }
        }
        self.steps = steps;
        self.repair();
        Ok(())
    }

    /// Setup → Staging steps → Clear all: the four built-in steps in their
    /// default order, unticked, with no files; custom steps removed.
    pub fn reset_steps(&mut self) {
        self.steps = builtin_steps();
    }

    pub fn add_custom_step(&mut self) -> String {
        let id = format!("custom-{}", self.next_custom_id);
        self.next_custom_id += 1;
        let n = self
            .steps
            .iter()
            .filter(|s| s.kind == StepKind::Custom)
            .count()
            + 1;
        self.steps.push(Step {
            id: id.clone(),
            kind: StepKind::Custom,
            label: format!("Custom file {n}"),
            path: None,
            enabled: true,
        });
        id
    }

    /// Records folder: the custom one if set, else `default_dir`.
    pub fn records_folder(&self, default_dir: &Path) -> PathBuf {
        match &self.records_dir {
            Some(p) if !p.trim().is_empty() => PathBuf::from(p),
            _ => default_dir.to_path_buf(),
        }
    }

    /// Log folder: the custom one if set, else `default_dir`.
    pub fn log_folder(&self, default_dir: &Path) -> PathBuf {
        match &self.log_dir {
            Some(p) if !p.trim().is_empty() => PathBuf::from(p),
            _ => default_dir.to_path_buf(),
        }
    }

    pub fn enabled_step(&self, kind: StepKind) -> Option<&Step> {
        self.steps.iter().find(|s| s.kind == kind && s.enabled)
    }
}

/// Step + what we know about its file, for display (N-8).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepView {
    #[serde(flatten)]
    pub step: Step,
    pub file_name: Option<String>,
    pub file_size: Option<u64>,
    pub file_exists: bool,
    /// Expected firmware version (Firmware) or server IPs / PersonalityVer
    /// (Personality) extracted from the file.
    pub detail: Option<String>,
}

/// Setup → DVR update: the chosen DVR package and its version (`state://dvr-firmware`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrFirmwareView {
    pub path: Option<String>,
    pub file_name: Option<String>,
    pub file_size: Option<u64>,
    pub file_exists: bool,
    /// The package version (`2.18-9`), from the file name or the package.
    pub version: Option<String>,
}

pub fn dvr_firmware_view(path: Option<&str>) -> DvrFirmwareView {
    let meta = path.and_then(|p| fs::metadata(p).ok()).filter(|m| m.is_file());
    DvrFirmwareView {
        path: path.map(String::from),
        file_name: path.map(|p| {
            Path::new(p)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.to_string())
        }),
        file_size: meta.as_ref().map(|m| m.len()),
        file_exists: meta.is_some(),
        version: path.and_then(dvr_update::package_version),
    }
}

pub fn step_views(steps: &[Step]) -> Vec<StepView> {
    steps
        .iter()
        .map(|s| {
            let meta = s.path.as_deref().and_then(|p| fs::metadata(p).ok());
            let file_exists = meta.as_ref().is_some_and(|m| m.is_file());
            let file_name = s.path.as_deref().map(|p| {
                Path::new(p)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| p.to_string())
            });
            let detail = match (s.kind, s.path.as_deref(), file_exists) {
                (StepKind::Firm, Some(p), _) => Some(match firmware::expected_version(p) {
                    Some(v) => format!("Expected version {v}"),
                    None => "No version in file name — FW check will fail".into(),
                }),
                (StepKind::Pers, Some(p), true) => {
                    let info = personality::read_file(p);
                    let ips = if info.server_ips.is_empty() {
                        "no HostIP found".to_string()
                    } else {
                        format!("Servers {}", info.server_ips.join(", "))
                    };
                    Some(match info.personality_ver {
                        Some(v) => format!("{ips} · {v}"),
                        None => ips,
                    })
                }
                _ => None,
            };
            StepView {
                step: s.clone(),
                file_name,
                file_size: meta.filter(|m| m.is_file()).map(|m| m.len()),
                file_exists,
                detail,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_cannot_be_removed() {
        let mut s = Settings::default();
        let mut steps = s.steps.clone();
        steps.retain(|x| x.id != "firm");
        assert!(s.apply_steps(steps).is_err());
    }

    #[test]
    fn reset_steps_restores_defaults() {
        let mut s = Settings::default();
        s.add_custom_step();
        s.steps.reverse();
        s.steps[0].enabled = true;
        s.steps[1].path = Some("C:/fw.bin".into());
        s.reset_steps();
        assert_eq!(s.steps, builtin_steps());
    }

    #[test]
    fn custom_steps_add_reorder_remove() {
        let mut s = Settings::default();
        let id = s.add_custom_step();
        let mut steps = s.steps.clone();
        steps.rotate_right(1); // custom first
        s.apply_steps(steps).unwrap();
        assert_eq!(s.steps[0].id, id);
        let steps: Vec<Step> = s.steps.iter().filter(|x| x.id != id).cloned().collect();
        s.apply_steps(steps).unwrap();
        assert_eq!(s.steps.len(), 4);
    }

    #[test]
    fn post_staging_is_filtered_and_ordered() {
        let mut s = Settings::default();
        s.set_post_staging(vec![
            CommandId::EraseDebugs,
            CommandId::FactoryReset, // not allowed after staging
            CommandId::ResetBluetoothName,
            CommandId::EraseDebugs,
        ]);
        assert_eq!(
            s.post_staging,
            vec![CommandId::ResetBluetoothName, CommandId::EraseDebugs]
        );
    }

    #[test]
    fn old_settings_files_get_new_defaults() {
        let s: Settings = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(s.after_run_screen, AfterRunScreen::ProductionTest);
        assert!(s.post_staging.is_empty());
        assert!(s.log_dir.is_none());
        assert!(!s.auto_stage);
        assert!(!s.dvr_monitor);
        assert!(s.dvr_firmware.is_none());
        // Settings saved before these existed keep these views visible.
        assert!(s.show_logs);
        assert!(s.show_tracker);
        assert_eq!(s.auto_silence_secs, AUTO_SILENCE_DEFAULT);
        // Out-of-range silence periods are clamped on load.
        let s = Settings::from_json(r#"{"autoSilenceSecs":0}"#).unwrap();
        assert_eq!(s.auto_silence_secs, AUTO_SILENCE_MIN);
    }

    #[test]
    fn legacy_tracker_path_becomes_records_folder() {
        let s = Settings::from_json(r#"{"trackerPath":"D:\\shared\\tracker.csv"}"#).unwrap();
        assert_eq!(s.records_dir.as_deref(), Some("D:\\shared"));
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("trackerPath"));
        // An explicit records folder wins over the old tracker path.
        let s = Settings::from_json(r#"{"trackerPath":"D:\\a\\t.csv","recordsDir":"E:\\r"}"#)
            .unwrap();
        assert_eq!(s.records_dir.as_deref(), Some("E:\\r"));
    }

    #[test]
    fn legacy_simulator_count_becomes_device_list() {
        let s = Settings::from_json(r#"{"simulatorCount":6}"#).unwrap();
        assert_eq!(s.simulated_devices.len(), 6);
        assert_eq!(
            s.simulated_devices[1].behaviour,
            sim::SimBehaviour::NeedsCtrlX
        );
        assert_eq!(
            s.simulated_devices[3].behaviour,
            sim::SimBehaviour::Unresponsive
        );
        // Not written back.
        assert!(
            !serde_json::to_string(&s)
                .unwrap()
                .contains("simulatorCount")
        );
        // An explicit (even empty) list wins over a stale count.
        let s = Settings::from_json(r#"{"simulatorCount":6,"simulatedDevices":[]}"#).unwrap();
        assert!(s.simulated_devices.is_empty());
    }

    #[test]
    fn sim_devices_add_edit_remove() {
        let mut s = Settings {
            simulated_devices: sim::default_devices(3),
            selected_ports: vec!["SIM2".into(), "COM3".into()],
            ..Settings::default()
        };
        // Remove SIM2: deselected, and the next add reuses the gap.
        let mut list = s.simulated_devices.clone();
        list.retain(|d| d.id != 2);
        assert_eq!(s.apply_sim_devices(list).unwrap(), vec!["SIM2".to_string()]);
        assert_eq!(s.selected_ports, vec!["COM3".to_string()]);
        assert_eq!(s.add_sim_device().unwrap(), 2);
        assert!(sim::valid_imei(&s.simulated_devices[1].imei));
        // Edit: bad IMEI and unknown ids are rejected.
        let mut list = s.simulated_devices.clone();
        list[0].imei = "123".into();
        assert!(s.apply_sim_devices(list).is_err());
        let mut list = s.simulated_devices.clone();
        list[0].id = 99;
        assert!(s.apply_sim_devices(list).is_err());
        // Cap.
        while s.simulated_devices.len() < sim::MAX_DEVICES {
            s.add_sim_device().unwrap();
        }
        assert!(s.add_sim_device().is_err());
    }

    #[test]
    fn marathon_themes_use_lowercase_ids() {
        let s: Settings = serde_json::from_str(r#"{"theme":"pinkrunner"}"#).unwrap();
        assert_eq!(s.theme, Theme::PinkRunner);
        assert_eq!(
            serde_json::to_string(&Theme::GreenRunner).unwrap(),
            r#""greenrunner""#
        );
        assert_eq!(Settings::default().theme, Theme::DefaultRunner);
    }

    #[test]
    fn round_trips_json() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.json");
        let s = Settings {
            selected_ports: vec!["COM3".into()],
            post_staging: vec![CommandId::EraseReports],
            after_run_screen: AfterRunScreen::Status,
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }
}
