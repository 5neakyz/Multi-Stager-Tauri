//! Persisted settings (N-5 / U-5): theme, view mode, active tab, broadcast,
//! selected ports, the step list (files + order), simulator and tracker location.
//!
//! Stored as `settings.json` in the app data dir and written on every change.
//! **Rust owns this state**; the UI only ever sends a change request and then
//! renders whatever comes back in the `state://settings` / `state://steps` events.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::parsing::{firmware, personality};
use crate::protocol::commands::{self, CommandId};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    Grid,
    Tabs,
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
    pub simulator_count: u8,
    /// Custom tracker CSV path; `None` = `<app data>/tracker_log.csv`.
    pub tracker_path: Option<String>,
    /// Custom log folder; `None` = the shared default (ProgramData).
    pub log_dir: Option<String>,
    pub next_custom_id: u32,
}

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
            theme: Theme::Dark,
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
            simulator_count: 4,
            tracker_path: None,
            log_dir: None,
            next_custom_id: 1,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let mut s: Settings = fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        s.repair();
        s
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
        self.simulator_count = self.simulator_count.clamp(1, 16);
        self.set_post_staging(self.post_staging.clone());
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

    pub fn tracker_file(&self, data_dir: &Path) -> PathBuf {
        match &self.tracker_path {
            Some(p) if !p.trim().is_empty() => PathBuf::from(p),
            _ => data_dir.join("tracker_log.csv"),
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
