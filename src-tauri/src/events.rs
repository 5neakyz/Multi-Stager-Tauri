//! Event names (Rust → UI). See docs/03-ipc-contract.md.
//!
//! `state://*` events always carry the **complete** current value of that slice
//! of state, so the UI never merges partial updates — it replaces. That keeps
//! the Svelte mirror trivially consistent with Rust.

use serde::Serialize;

pub const DEVICES: &str = "state://devices";
pub const RUN: &str = "state://run";
pub const SETTINGS: &str = "state://settings";
pub const STEPS: &str = "state://steps";
pub const PORTS: &str = "state://ports";
pub const TRACKER: &str = "state://tracker";
pub const CONNECTING: &str = "state://connecting";
/// `{ logPath, trackerPath, recordsDir }` after the log or records folder moves.
pub const PATHS: &str = "state://paths";
/// `DevLogStatus` when dev log recording starts / stops or its file moves.
pub const DEVLOG: &str = "state://devlog";
/// `PowerView` whenever the bench power supply state changes.
pub const POWER: &str = "state://power";
/// `IoView` whenever the bench IO board state changes.
pub const IO: &str = "state://io";
/// `DvrView[]` whenever the DVR monitor's state changes (≤1/s per port).
pub const DVR: &str = "state://dvr";
/// `DvrChange`: new change lines from the DVR monitor.
pub const DVR_CHANGE: &str = "dvr://change";
/// Port name (or null = all): the DVR view's change lines were cleared.
pub const DVR_CLEARED: &str = "dvr://cleared";
/// `DvrFirmwareView`: the Setup → DVR update package and its version.
pub const DVR_FIRMWARE: &str = "state://dvr-firmware";
/// `DvrUpdateView[]` whenever a DVR firmware update changes (≤10/s).
pub const DVR_UPDATE: &str = "state://dvr-update";
/// The DVR results CSV (`dvr_records.csv`) changed: the complete [`crate::dvr::DvrResults`].
pub const DVR_RESULTS: &str = "state://dvr-results";

/// `BackupStatus` after every change to the records backup.
pub const BACKUP: &str = "state://backup";

pub const TERMINAL_DATA: &str = "terminal://data";
pub const TERMINAL_CLEARED: &str = "terminal://cleared";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalChunk<'a> {
    pub port: &'a str,
    /// Absolute offset of the first byte (see `device::history`).
    pub offset: u64,
    /// Base64 of the raw bytes.
    pub data: String,
}
