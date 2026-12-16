//! The tracker's **DVR Commissioning** screen (`ESC 9 e o`), parsed into a
//! [`DvrSnapshot`] for the DVR monitor (`docs/plans/dvr-monitor.md`).
//!
//! The screen redraws itself every second (`ESC [2J` first), so the current
//! screen text holds one frame. Only a complete frame is parsed: it must hold
//! both the title and the last line (`Press shift + camera number…`).
//!
//! Status bits and battery codes have no table yet: they are kept as the raw
//! hex code plus the bracketed screen text. Fault codes come from the DVR
//! firmware (`docs/dvr-context/DVR_Logs_and_meaning.md`); the screen shows only
//! the highest active one.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

/// Screen title: the detection marker.
pub const TITLE: &str = "DVR Commissioning";
/// Last line of the frame: the "frame complete" marker.
pub const END_MARKER: &str = "Press shift + camera number";
/// Camera slots in screen order.
pub const SLOTS: [&str; 8] = ["Front", "Right", "Rear", "Left", "DFC", "Load", "Cam 7", "Cam 8"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrStatus {
    /// Raw hex code as shown, e.g. `A1`.
    pub code: String,
    /// Bracketed flags, trimmed, empties dropped: `["Connected", "Cameras On", "Requests"]`.
    pub flags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrBattery {
    /// Raw hex code as shown, e.g. `03`.
    pub code: String,
    pub mv: Option<u32>,
    /// Bracketed state text, e.g. `Fault/Standby`.
    pub state: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrFault {
    pub code: u32,
    /// The screen's own text, if any.
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrCamera {
    /// `Front`, `DFC`, `Cam 7`…
    pub pos: String,
    pub detected: bool,
    pub uid: Option<String>,
    pub status: Option<String>,
    pub err: Option<String>,
    pub model: Option<String>,
}

impl DvrCamera {
    fn empty(pos: &str) -> Self {
        Self {
            pos: pos.to_string(),
            detected: false,
            uid: None,
            status: None,
            err: None,
            model: None,
        }
    }

    /// Healthy: `STATUS 03` and `ERR 00` (decision §5.5). Anything else on a
    /// detected camera is a fault.
    pub fn ok(&self) -> bool {
        self.detected && self.status.as_deref() == Some("03") && self.err.as_deref() == Some("00")
    }

    /// Detected but its UID is still all zeros: the DVR hasn't identified it
    /// yet (or the slot is empty but uncommissioned).
    pub fn pending(&self) -> bool {
        self.detected && self.uid.as_deref().is_none_or(|u| u.chars().all(|c| c == '0'))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DvrSnapshot {
    /// `1 (Standard)` → `(1, "Standard")`.
    pub dvr_type: Option<(u32, String)>,
    pub mac: Option<String>,
    pub status: Option<DvrStatus>,
    pub battery: Option<DvrBattery>,
    pub fault: Option<DvrFault>,
    pub fw_version: Option<String>,
    pub analog_hub: Option<String>,
    pub storage: Option<String>,
    /// `None` when blank.
    pub vehicle_id: Option<String>,
    /// Ticks on every redraw: stored, but never treated as a change.
    pub last_server_secs: Option<u32>,
    /// Always the 8 slots, in screen order.
    pub cameras: Vec<DvrCamera>,
}

impl DvrSnapshot {
    /// `DVR Status` includes `Connected`. False = "No DVR connected" (§5.4).
    pub fn connected(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|s| s.flags.iter().any(|f| f.eq_ignore_ascii_case("Connected")))
    }

    pub fn detected_count(&self) -> usize {
        self.cameras.iter().filter(|c| c.detected).count()
    }

    pub fn ok_count(&self) -> usize {
        self.cameras.iter().filter(|c| c.ok()).count()
    }

    /// Every detected camera is `03` / `00`.
    pub fn all_detected_ok(&self) -> bool {
        self.cameras.iter().filter(|c| c.detected).all(|c| c.ok())
    }

    pub fn fault_code(&self) -> Option<u32> {
        self.fault.as_ref().map(|f| f.code)
    }

    /// Storage capacity in GB (`1000GB` → 1000, `4TB` → 4000). `None` while
    /// the screen says `Not reported by DVR` (or anything without a size).
    pub fn storage_gb(&self) -> Option<u32> {
        let c = STORAGE_SIZE.captures(self.storage.as_deref()?)?;
        let n: u32 = c[1].parse().ok()?;
        let gb = if c[2].eq_ignore_ascii_case("TB") { n.checked_mul(1000)? } else { n };
        (gb > 0).then_some(gb)
    }

    /// Equal apart from the `Last Server Connection` counter.
    pub fn same_as(&self, other: &DvrSnapshot) -> bool {
        DvrSnapshot {
            last_server_secs: None,
            ..self.clone()
        } == DvrSnapshot {
            last_server_secs: None,
            ..other.clone()
        }
    }
}

// ---- fault codes ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    Ok,
    /// Normal while cameras come up (20, 21).
    Transient,
    Warn,
    Fault,
    /// 254: expected during a power OFF phase, a fault otherwise.
    NoPower,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FaultInfo {
    pub name: String,
    pub meaning: String,
    pub severity: Severity,
}

/// What a fault code means. An unknown code is never OK.
pub fn fault_info(code: u32) -> FaultInfo {
    let (name, meaning, severity) = match code {
        0 => ("", "no active fault", Severity::Ok),
        10 => ("DVR_ERR_SHORT_CIRCUIT", "Ethernet-port short circuit", Severity::Fault),
        20 => ("DVR_ERR_WAIT_IP_CHANGE", "camera waiting for an IP change", Severity::Transient),
        21 => ("DVR_ERR_WAIT_CAM_REBOOT", "camera waiting to reboot after an IP change", Severity::Transient),
        40 => ("DVR_ERR_RECORDING_FAULT", "one or more cameras not storing footage", Severity::Fault),
        41 => ("DVR_ERR_STORAGE_CORRUPT", "all usable storage corrupt", Severity::Fault),
        100 => ("DVR_ERR_CAM_NONCOMM", "a found camera isn't commissioned", Severity::Warn),
        110 => ("DVR_ERR_HOST_FAULT_30", "no host connection for 30 min", Severity::Warn),
        111 => ("DVR_ERR_HOST_FAULT_60", "no host connection for 60 min", Severity::Warn),
        112 => ("DVR_ERR_HOST_FAULT_120", "no host connection for 120 min", Severity::Fault),
        200 => ("DVR_ERR_CAMERA_FAULT", "camera in fault", Severity::Fault),
        240 => ("DVR_ERR_STORAGE_NR", "USB storage absent, not ready or faulty", Severity::Fault),
        254 => ("DVR_ERR_NO_EXT_POWER", "no external power", Severity::NoPower),
        _ => {
            return FaultInfo {
                name: "unknown".into(),
                meaning: format!("unknown (code {code})"),
                severity: Severity::Fault,
            };
        }
    };
    FaultInfo {
        name: name.into(),
        meaning: meaning.into(),
        severity,
    }
}

/// `200 (DVR_ERR_CAMERA_FAULT: camera in fault)`, `0 (no active fault)`.
pub fn describe_fault(code: u32) -> String {
    let info = fault_info(code);
    if info.name.is_empty() || info.name == "unknown" {
        format!("{code} ({})", info.meaning)
    } else {
        format!("{code} ({}: {})", info.name, info.meaning)
    }
}

// ---- parser ---------------------------------------------------------------------------

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid DVR regex")
}

static TYPE: LazyLock<Regex> = LazyLock::new(|| re(r"^DVR Type:?\s+(\d+)\s*(?:\((.*)\))?"));
static MAC: LazyLock<Regex> = LazyLock::new(|| re(r"^DVR MAC:?[ \t]*(\S*)"));
static STATUS: LazyLock<Regex> =
    LazyLock::new(|| re(r"^DVR Status:?\s+0x([0-9A-Fa-f]+)\s*(?:\((.*)\))?"));
static BATTERY: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^Battery:?\s+0x([0-9A-Fa-f]+)(?:\s+(\d+)\s*mV)?\s*(?:\((.*)\))?")
});
static FAULT: LazyLock<Regex> = LazyLock::new(|| re(r"^Fault Code:?\s+(\d+)\s*(?:\((.*)\))?"));
static FW: LazyLock<Regex> = LazyLock::new(|| re(r"^F/W Version:?[ \t]*(.*)$"));
static HUB: LazyLock<Regex> = LazyLock::new(|| re(r"^Analog hub:?[ \t]*(.*)$"));
static STORAGE: LazyLock<Regex> = LazyLock::new(|| re(r"^Storage:?[ \t]*(.*)$"));
static STORAGE_SIZE: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)\b(\d+)\s*(GB|TB)\b"));
static VEHICLE: LazyLock<Regex> = LazyLock::new(|| re(r"^Vehicle ID:?[ \t]*(.*)$"));
static LAST_SERVER: LazyLock<Regex> =
    LazyLock::new(|| re(r"^DVR Last Server Connection:?\s+(\d+)\s*s"));
static CAM_HEADER: LazyLock<Regex> = LazyLock::new(|| re(r"^Pos\s+UID\s+STATUS"));
static CAM_ROW: LazyLock<Regex> = LazyLock::new(|| {
    re(r"^(.+?)\s+([0-9A-Fa-f]{12,})\s+(\S+)\s+(\S+)(?:\s+(.*))?$")
});
static CAM_MISSING: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)^(.+?)\s+camera not detected"));

fn text(s: Option<regex::Match>) -> Option<String> {
    s.map(|m| m.as_str().trim().to_string())
        .filter(|t| !t.is_empty())
}

/// True when `text` holds a complete DVR frame (cheap pre-check for the actor).
pub fn is_dvr_frame(text: &str) -> bool {
    text.contains(TITLE) && text.contains(END_MARKER)
}

/// Parse the current screen. `None` unless it is a complete DVR frame.
pub fn parse(screen: &str) -> Option<DvrSnapshot> {
    if !is_dvr_frame(screen) {
        return None;
    }
    // Only the latest frame: start at the last title.
    let start = screen.rfind(TITLE)?;
    let frame = &screen[start..];
    if !frame.contains(END_MARKER) {
        return None;
    }

    let mut snap = DvrSnapshot {
        dvr_type: None,
        mac: None,
        status: None,
        battery: None,
        fault: None,
        fw_version: None,
        analog_hub: None,
        storage: None,
        vehicle_id: None,
        last_server_secs: None,
        cameras: SLOTS.iter().map(|p| DvrCamera::empty(p)).collect(),
    };
    let mut in_table = false;
    let mut extra = SLOTS.len();
    for raw in frame.split(['\n', '\r']) {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if in_table {
            // Every `\r\n` leaves a blank line, so blanks don't end the table:
            // the action menu does.
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with('[') || trimmed.starts_with(END_MARKER) {
                in_table = false;
                continue;
            }
            if let Some(cam) = parse_camera(trimmed) {
                place_camera(&mut snap.cameras, cam, &mut extra);
            }
            continue;
        }
        if CAM_HEADER.is_match(trimmed) {
            in_table = true;
        } else if let Some(c) = TYPE.captures(trimmed) {
            if let Ok(n) = c[1].parse() {
                snap.dvr_type = Some((n, text(c.get(2)).unwrap_or_default()));
            }
        } else if let Some(c) = MAC.captures(trimmed) {
            snap.mac = text(c.get(1));
        } else if let Some(c) = STATUS.captures(trimmed) {
            snap.status = Some(DvrStatus {
                code: c[1].to_uppercase(),
                flags: c
                    .get(2)
                    .map(|m| {
                        m.as_str()
                            .split(',')
                            .map(|f| f.trim().to_string())
                            // Real units print `Requests, <invisible>)`:
                            // a flag needs at least one letter or digit.
                            .filter(|f| f.chars().any(|c| c.is_alphanumeric()))
                            .collect()
                    })
                    .unwrap_or_default(),
            });
        } else if let Some(c) = BATTERY.captures(trimmed) {
            snap.battery = Some(DvrBattery {
                code: c[1].to_uppercase(),
                mv: c.get(2).and_then(|m| m.as_str().parse().ok()),
                state: text(c.get(3)),
            });
        } else if let Some(c) = FAULT.captures(trimmed) {
            if let Ok(code) = c[1].parse() {
                snap.fault = Some(DvrFault {
                    code,
                    text: text(c.get(2)),
                });
            }
        } else if let Some(c) = FW.captures(trimmed) {
            snap.fw_version = text(c.get(1));
        } else if let Some(c) = HUB.captures(trimmed) {
            snap.analog_hub = text(c.get(1));
        } else if let Some(c) = STORAGE.captures(trimmed) {
            snap.storage = text(c.get(1));
        } else if let Some(c) = VEHICLE.captures(trimmed) {
            snap.vehicle_id = text(c.get(1));
        } else if let Some(c) = LAST_SERVER.captures(trimmed) {
            snap.last_server_secs = c[1].parse().ok();
        }
    }
    Some(snap)
}

fn parse_camera(line: &str) -> Option<DvrCamera> {
    if let Some(c) = CAM_MISSING.captures(line) {
        return Some(DvrCamera::empty(c[1].trim()));
    }
    if let Some(c) = CAM_ROW.captures(line) {
        return Some(DvrCamera {
            pos: c[1].trim().to_string(),
            detected: true,
            uid: Some(c[2].to_uppercase()),
            status: Some(c[3].to_string()),
            err: Some(c[4].to_string()),
            model: text(c.get(5)),
        });
    }
    // A bare slot name (blank row, e.g. no DVR connected).
    SLOTS
        .iter()
        .find(|s| s.eq_ignore_ascii_case(line.trim()))
        .map(|s| DvrCamera::empty(s))
}

/// Put a parsed row into its slot (by name), or after the 8 known slots.
fn place_camera(cams: &mut Vec<DvrCamera>, cam: DvrCamera, extra: &mut usize) {
    if let Some(i) = SLOTS.iter().position(|s| s.eq_ignore_ascii_case(&cam.pos)) {
        cams[i] = DvrCamera {
            pos: SLOTS[i].to_string(),
            ..cam
        };
    } else if !cams.iter().any(|c| c.pos.eq_ignore_ascii_case(&cam.pos)) {
        cams.insert((*extra).min(cams.len()), cam);
        *extra += 1;
    }
}

/// Screen text → readable frame for the `.log` file: one line per screen line
/// (the screen buffer turns each `\r\n` into two newlines).
pub fn render_frame(screen: &str) -> String {
    let start = screen.rfind(TITLE).unwrap_or(0);
    let frame = screen[start..].replace("\r\n", "\n").replace("\n\n", "\n");
    let mut lines: Vec<&str> = frame.lines().map(|l| l.trim_end()).collect();
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    let mut out = String::from("\t\t ");
    out.push_str(&lines.join("\n"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const STANDARD: &str = include_str!("../../tests/fixtures/dvr_standard.txt");
    const NO_DVR: &str = include_str!("../../tests/fixtures/dvr_no_dvr.txt");
    const HEALTHY: &str = include_str!("../../tests/fixtures/dvr_healthy.txt");

    /// What the screen buffer makes of a frame: every `\r\n` becomes two
    /// newlines (fixtures are stored with plain line ends).
    fn screen(frame: &str) -> String {
        frame.replace("\r\n", "\n").replace('\n', "\n\n")
    }

    #[test]
    fn parses_the_captured_frame() {
        let s = parse(&screen(STANDARD)).expect("complete frame");
        assert_eq!(s.dvr_type, Some((1, "Standard".into())));
        assert_eq!(s.mac.as_deref(), Some("BA27EBFFFE086FB0"));
        let st = s.status.as_ref().unwrap();
        assert_eq!(st.code, "A1");
        assert_eq!(st.flags, vec!["Connected", "Cameras On", "Requests"]);
        assert!(s.connected());
        let b = s.battery.as_ref().unwrap();
        assert_eq!((b.code.as_str(), b.mv), ("03", Some(3944)));
        assert_eq!(b.state.as_deref(), Some("Fault/Standby"));
        assert_eq!(
            s.fault,
            Some(DvrFault {
                code: 200,
                text: Some("One or more cameras in fault".into())
            })
        );
        assert_eq!(s.fw_version.as_deref(), Some("1.0.1_2.18-6"));
        assert_eq!(s.analog_hub.as_deref(), Some("Not found"));
        assert_eq!(s.storage.as_deref(), Some("Not reported by DVR"));
        assert_eq!(s.vehicle_id, None, "blank vehicle ID");
        assert_eq!(s.last_server_secs, Some(88));

        assert_eq!(s.cameras.len(), 8);
        let pos: Vec<&str> = s.cameras.iter().map(|c| c.pos.as_str()).collect();
        assert_eq!(pos, SLOTS);
        let right = &s.cameras[1];
        assert!(right.detected);
        assert_eq!(right.uid.as_deref(), Some("020001FFFE556456"));
        assert_eq!((right.status.as_deref(), right.err.as_deref()), (Some("01"), Some("02")));
        assert_eq!(right.model.as_deref(), Some("FH8856V2_GC2053,IPC-FH8852V210"));
        assert!(!right.ok(), "01/02 is a fault");
        assert_eq!(s.detected_count(), 4);
        assert!(!s.all_detected_ok());
        assert!(s.cameras[4..].iter().all(|c| !c.detected));
    }

    #[test]
    fn half_drawn_frame_is_ignored() {
        let text = screen(STANDARD);
        let cut = text.find("Rear").unwrap();
        assert!(parse(&text[..cut]).is_none());
        assert!(parse("Main Menu\n1 - Debugs").is_none());
    }

    #[test]
    fn no_dvr_connected() {
        let s = parse(&screen(NO_DVR)).unwrap();
        assert!(!s.connected());
        assert_eq!(s.mac, None);
        assert_eq!(s.status.as_ref().unwrap().flags, Vec::<String>::new());
        assert_eq!(s.detected_count(), 0);
        assert_eq!(s.cameras.len(), 8);
    }

    #[test]
    fn healthy_cameras() {
        let s = parse(&screen(HEALTHY)).unwrap();
        assert!(s.connected());
        assert_eq!(s.detected_count(), 4);
        assert!(s.all_detected_ok());
        assert_eq!(s.ok_count(), 4);
        assert_eq!(s.fault_code(), Some(0));
        assert_eq!(s.vehicle_id.as_deref(), Some("AB12 CDE"));
    }

    #[test]
    fn only_the_latest_frame_counts() {
        let two = format!("{}\n{}", screen(STANDARD), screen(HEALTHY));
        assert_eq!(parse(&two).unwrap().fault_code(), Some(0));
    }

    #[test]
    fn counter_is_not_a_change() {
        let a = parse(&screen(STANDARD)).unwrap();
        let b = parse(&screen(&STANDARD.replace("88s", "89s"))).unwrap();
        assert_ne!(a, b);
        assert!(a.same_as(&b));
        let c = parse(&screen(&STANDARD.replace("200    (", "0      ("))).unwrap();
        assert!(!a.same_as(&c));
    }

    #[test]
    fn storage_capacity() {
        let s = parse(&screen(STANDARD)).unwrap();
        assert_eq!(s.storage_gb(), None, "Not reported by DVR");
        for (text, gb) in [("1000GB", Some(1000)), ("    4000GB", Some(4000)), ("2 TB", Some(2000)), ("0GB", None)] {
            let t = screen(&STANDARD.replace("Not reported by DVR", text));
            assert_eq!(parse(&t).unwrap().storage_gb(), gb, "{text}");
        }
    }

    #[test]
    fn blank_status_flag_is_dropped() {
        let t = screen(&STANDARD.replace("Requests, )", "Requests, \u{8}\u{8})"));
        assert_eq!(parse(&t).unwrap().status.unwrap().flags, vec!["Connected", "Cameras On", "Requests"]);
    }

    #[test]
    fn zero_uid_camera_is_pending() {
        let t = screen(&STANDARD.replace("020001FFFE556456", "0000000000000000"));
        let s = parse(&t).unwrap();
        assert!(s.cameras[1].pending());
        assert!(!s.cameras[0].pending());
        assert!(!s.cameras[5].pending(), "not detected");
    }

    #[test]
    fn fault_table() {
        assert_eq!(fault_info(0).severity, Severity::Ok);
        assert_eq!(fault_info(20).severity, Severity::Transient);
        assert_eq!(fault_info(240).severity, Severity::Fault);
        assert_eq!(fault_info(254).severity, Severity::NoPower);
        let unknown = fault_info(77);
        assert_eq!(unknown.severity, Severity::Fault);
        assert_eq!(unknown.meaning, "unknown (code 77)");
        assert_eq!(describe_fault(200), "200 (DVR_ERR_CAMERA_FAULT: camera in fault)");
        assert_eq!(describe_fault(0), "0 (no active fault)");
    }

    #[test]
    fn labels_with_or_without_colon() {
        let text = screen(&STANDARD.replace("Analog hub:", "Analog hub ").replace("Storage     ", "Storage:    "));
        let s = parse(&text).unwrap();
        assert_eq!(s.analog_hub.as_deref(), Some("Not found"));
        assert_eq!(s.storage.as_deref(), Some("Not reported by DVR"));
    }

    #[test]
    fn renders_frame_for_the_log() {
        let r = render_frame(&screen(STANDARD));
        assert!(r.starts_with("\t\t DVR Commissioning\n\nDVR Type"));
        assert!(r.ends_with("Press shift + camera number to decommission"));
    }
}
