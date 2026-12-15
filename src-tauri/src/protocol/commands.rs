//! Key-sequence command table (doc 02 §4) — the single source of truth.
//!
//! In the Python app this table was duplicated across four GUI files (and one
//! copy sent `"g "` with a stray space, issue U-10). The UI renders its quick
//! and maintenance buttons from [`list`], so labels/keys can't drift.

use serde::{Deserialize, Serialize};

const ESC: u8 = 0x1B;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandId {
    MainMenu,
    ViewConfig,
    StatusScreen,
    Download,
    ProductionTest,
    SystemInfo,
    EraseConfig,
    EraseReports,
    EraseDatastore,
    EraseBlockstore,
    EraseDebugs,
    ImmediateReset,
    FactoryReset,
    ResetBluetoothName,
    ConfirmInstall,
    DvrScreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandGroup {
    /// Shown on the Devices toolbar.
    Quick,
    /// Shown on the Maintenance page.
    Maintenance,
    /// Used internally by the stager only.
    Internal,
}

#[derive(Debug, Clone, Copy)]
pub struct CommandDef {
    pub id: CommandId,
    pub label: &'static str,
    pub keys: &'static [u8],
    pub group: CommandGroup,
    /// Destructive commands require confirmation in the UI (N-9).
    pub destructive: bool,
    pub description: &'static str,
}

pub const COMMANDS: &[CommandDef] = &[
    CommandDef {
        id: CommandId::MainMenu,
        label: "Main",
        keys: &[ESC],
        group: CommandGroup::Quick,
        destructive: false,
        description: "Return to the main menu (ESC)",
    },
    CommandDef {
        id: CommandId::ViewConfig,
        label: "Config",
        keys: &[ESC, b'3'],
        group: CommandGroup::Quick,
        destructive: false,
        description: "View config (ESC 3)",
    },
    CommandDef {
        id: CommandId::StatusScreen,
        label: "Status",
        keys: &[ESC, b'4'],
        group: CommandGroup::Quick,
        destructive: false,
        description: "Live status screen, refreshes ~1 s (ESC 4)",
    },
    CommandDef {
        id: CommandId::ProductionTest,
        label: "Prod TS",
        keys: &[ESC, b'f'],
        group: CommandGroup::Quick,
        destructive: false,
        description: "Production Test Screen (ESC f)",
    },
    CommandDef {
        id: CommandId::SystemInfo,
        label: "Sys Info",
        keys: &[ESC, b'g'],
        group: CommandGroup::Quick,
        destructive: false,
        description: "System Info Screen (ESC g)",
    },
    CommandDef {
        id: CommandId::Download,
        label: "Download",
        keys: &[ESC, b'6'],
        group: CommandGroup::Internal,
        destructive: false,
        description: "Open the XMODEM download menu (ESC 6)",
    },
    CommandDef {
        id: CommandId::EraseConfig,
        label: "Erase Config",
        keys: &[ESC, b'9', b'h', b'y'],
        group: CommandGroup::Maintenance,
        destructive: true,
        description: "ESC 9 h y — also run automatically before the first firmware/personality push",
    },
    CommandDef {
        id: CommandId::EraseReports,
        label: "Erase Reports",
        keys: &[ESC, b'9', b'i', b'y'],
        group: CommandGroup::Maintenance,
        destructive: true,
        description: "ESC 9 i y",
    },
    CommandDef {
        id: CommandId::EraseDatastore,
        label: "Erase DataStore",
        keys: &[ESC, b'9', b'j', b'y'],
        group: CommandGroup::Maintenance,
        destructive: true,
        description: "ESC 9 j y",
    },
    CommandDef {
        id: CommandId::EraseBlockstore,
        label: "Erase BlockStore",
        keys: &[ESC, b'9', b'k', b'a'],
        group: CommandGroup::Maintenance,
        destructive: true,
        description: "ESC 9 k a",
    },
    CommandDef {
        id: CommandId::EraseDebugs,
        label: "Erase Debugs",
        keys: &[ESC, b'9', b'k', b'b'],
        group: CommandGroup::Maintenance,
        destructive: true,
        description: "ESC 9 k b",
    },
    CommandDef {
        id: CommandId::ImmediateReset,
        label: "Immediate Reset",
        keys: &[ESC, b'9', b'l'],
        group: CommandGroup::Maintenance,
        destructive: true,
        description: "ESC 9 l — reboots the unit",
    },
    CommandDef {
        id: CommandId::FactoryReset,
        label: "Factory Reset",
        keys: &[ESC, b'9', b'v', b'y'],
        group: CommandGroup::Maintenance,
        destructive: true,
        description: "ESC 9 v y",
    },
    CommandDef {
        id: CommandId::ResetBluetoothName,
        label: "Reset Bluetooth Name",
        keys: &[ESC, b'9', b'd', b'w', b'b', 0x01],
        group: CommandGroup::Maintenance,
        destructive: true,
        description: "ESC 9 d w b ^A",
    },
    CommandDef {
        id: CommandId::ConfirmInstall,
        label: "Confirm Install",
        keys: &[0x18],
        group: CommandGroup::Internal,
        destructive: false,
        description: "Ctrl X — confirms an ML30 3.17 firmware install",
    },
    CommandDef {
        id: CommandId::DvrScreen,
        label: "DVR",
        // All lowercase: the DVR screen treats upper-case letters as other
        // commands. Never derive these bytes from a label.
        keys: &[ESC, b'9', b'e', b'o'],
        group: CommandGroup::Internal,
        destructive: false,
        description: "DVR Commissioning screen (ESC 9 e o), used by the DVR monitor only",
    },
];

/// Maintenance commands that can run on every unit after the file steps
/// (Setup → "After staging"), in this order.
pub const POST_STAGING: &[CommandId] = &[
    CommandId::ResetBluetoothName,
    CommandId::EraseReports,
    CommandId::EraseDatastore,
    CommandId::EraseDebugs,
];

pub fn get(id: CommandId) -> &'static CommandDef {
    COMMANDS
        .iter()
        .find(|c| c.id == id)
        .expect("every CommandId has a table entry")
}

/// Serializable view of a command for the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandView {
    pub id: CommandId,
    pub label: &'static str,
    pub group: CommandGroup,
    pub destructive: bool,
    pub description: &'static str,
    /// Human readable keys, e.g. `ESC 9 h y`.
    pub keys: String,
}

pub fn describe_keys(keys: &[u8]) -> String {
    keys.iter()
        .map(|&b| match b {
            0x1B => "ESC".to_string(),
            0x01..=0x1A => format!("^{}", (b'@' + b) as char),
            _ => (b as char).to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn list() -> Vec<CommandView> {
    COMMANDS
        .iter()
        .filter(|c| c.group != CommandGroup::Internal)
        .map(|c| CommandView {
            id: c.id,
            label: c.label,
            group: c.group,
            destructive: c.destructive,
            description: c.description,
            keys: describe_keys(c.keys),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_id_resolves() {
        for c in COMMANDS {
            assert_eq!(get(c.id).id, c.id);
        }
    }

    #[test]
    fn system_info_has_no_stray_space() {
        assert_eq!(get(CommandId::SystemInfo).keys, &[0x1B, b'g']);
    }

    #[test]
    fn post_staging_keys_match_spec() {
        let keys = |id| describe_keys(get(id).keys);
        assert_eq!(keys(CommandId::ResetBluetoothName), "ESC 9 d w b ^A");
        assert_eq!(keys(CommandId::EraseReports), "ESC 9 i y");
        assert_eq!(keys(CommandId::EraseDatastore), "ESC 9 j y");
        assert_eq!(keys(CommandId::EraseDebugs), "ESC 9 k b");
    }

    #[test]
    fn dvr_screen_keys_are_lowercase_bytes() {
        assert_eq!(get(CommandId::DvrScreen).keys, &[0x1B, 0x39, 0x65, 0x6F]);
        assert!(!list().iter().any(|c| c.id == CommandId::DvrScreen));
    }

    #[test]
    fn describes_control_keys() {
        assert_eq!(describe_keys(&[0x1B, b'9', b'd', 0x01]), "ESC 9 d ^A");
        assert_eq!(describe_keys(&[0x18]), "^X");
    }
}
