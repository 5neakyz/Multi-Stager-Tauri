//! Plan building / validation (P-9): every enabled step must have an existing
//! file **before** any unit is touched. Files are read once into memory and
//! shared by all device threads.

use std::path::Path;
use std::sync::Arc;

use crate::protocol::commands::CommandId;
use crate::settings::{Settings, StepKind};

#[derive(Debug, Clone)]
pub struct PlannedStep {
    pub id: String,
    pub kind: StepKind,
    pub label: String,
    pub file_name: String,
    pub data: Arc<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub steps: Vec<PlannedStep>,
    /// Erase config once before the first firmware/personality step (P-8).
    pub erase_before_firm_or_pers: bool,
    /// Maintenance commands run after the file steps, in order.
    pub post_staging: Vec<CommandId>,
}

impl Plan {
    pub fn bytes_per_device(&self) -> u64 {
        self.steps.iter().map(|s| s.data.len() as u64).sum()
    }

    /// File name pushed for a kind, if the plan contains it.
    pub fn file_for(&self, kind: StepKind) -> Option<String> {
        self.steps
            .iter()
            .find(|s| s.kind == kind)
            .map(|s| s.file_name.clone())
    }
}

pub fn build(settings: &Settings) -> Result<Plan, String> {
    let enabled: Vec<_> = settings.steps.iter().filter(|s| s.enabled).collect();
    if enabled.is_empty() && settings.post_staging.is_empty() {
        return Err(
            "Nothing to run — tick at least one file or after-staging task in Setup.".into(),
        );
    }
    let mut steps = Vec::new();
    for s in enabled {
        let Some(path) = s.path.as_deref().filter(|p| !p.trim().is_empty()) else {
            return Err(format!("No file selected for {}.", s.label));
        };
        let data = std::fs::read(path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                format!("File not found for {}: {path}", s.label)
            } else {
                format!("Cannot read file for {}: {e}", s.label)
            }
        })?;
        if data.is_empty() {
            return Err(format!("File for {} is empty: {path}", s.label));
        }
        steps.push(PlannedStep {
            id: s.id.clone(),
            kind: s.kind,
            label: s.label.clone(),
            file_name: Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string()),
            data: Arc::new(data),
        });
    }
    Ok(Plan {
        steps,
        erase_before_firm_or_pers: settings.erase_before_firm_or_pers,
        post_staging: settings.post_staging.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_and_missing() {
        let mut s = Settings::default();
        assert!(build(&s).unwrap_err().contains("Nothing to run"));
        s.steps[1].enabled = true;
        assert!(
            build(&s)
                .unwrap_err()
                .contains("No file selected for Firmware")
        );
        s.steps[1].path = Some("Z:/nope/fw.bin".into());
        assert!(build(&s).unwrap_err().contains("File not found"));
    }

    #[test]
    fn after_staging_tasks_alone_are_a_valid_plan() {
        let s = Settings {
            post_staging: vec![CommandId::EraseReports],
            ..Settings::default()
        };
        let p = build(&s).unwrap();
        assert!(p.steps.is_empty());
        assert_eq!(p.post_staging, vec![CommandId::EraseReports]);
    }

    #[test]
    fn keeps_display_order() {
        let dir = tempfile::tempdir().unwrap();
        let fw = dir.path().join("SG14_24.5.2.1.bin");
        let pers = dir.path().join("pers.txt");
        std::fs::write(&fw, b"firmware").unwrap();
        std::fs::write(&pers, b"CONFIG\n").unwrap();
        let mut s = Settings::default();
        s.steps[1].enabled = true;
        s.steps[1].path = Some(fw.to_string_lossy().into());
        s.steps[2].enabled = true;
        s.steps[2].path = Some(pers.to_string_lossy().into());
        s.steps.swap(1, 2);
        let p = build(&s).unwrap();
        assert_eq!(p.steps[0].kind, StepKind::Pers);
        assert_eq!(p.steps[1].file_name, "SG14_24.5.2.1.bin");
        assert_eq!(p.bytes_per_device(), 15);
    }
}
