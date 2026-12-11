//! Pass/fail rules for the device cards (doc 02 §9 "Colour verdicts", U-4).
//!
//! | Field | Pass | Fail | Other |
//! |---|---|---|---|
//! | FW version (only if a firmware step is enabled) | == version from file name | otherwise | – |
//! | Server IP (only if a personality step is enabled) | in personality HostIP set | otherwise | – |
//! | Server connection | Connected | anything else | – |
//! | GPRS | Connected | – | Trying → warn, else neutral |
//! | GPS fix | TRUE | FALSE | – |

use serde::Serialize;

use super::fields::ScreenFields;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Pass,
    Fail,
    Warn,
    Neutral,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verdicts {
    pub fw_version: Option<Verdict>,
    pub server_ip: Option<Verdict>,
    pub server_connection: Option<Verdict>,
    pub gprs: Option<Verdict>,
    pub gps: Option<Verdict>,
}

/// What we expect, derived from the current step list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Expectations {
    /// Firmware step enabled → expected version from its file name (if any).
    pub check_firmware: bool,
    pub firmware_version: Option<String>,
    /// Personality step enabled → expected server IPs from the file.
    pub check_server_ip: bool,
    pub server_ips: Vec<String>,
}

pub fn evaluate(f: &ScreenFields, exp: &Expectations) -> Verdicts {
    let eq = |a: &Option<String>, b: &str| a.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(b));
    Verdicts {
        fw_version: match (&f.fw_version, exp.check_firmware) {
            (Some(v), true) => Some(if exp.firmware_version.as_deref() == Some(v.as_str()) {
                Verdict::Pass
            } else {
                Verdict::Fail
            }),
            _ => None,
        },
        server_ip: match (&f.server_ip, exp.check_server_ip) {
            (Some(ip), true) => Some(if exp.server_ips.contains(ip) {
                Verdict::Pass
            } else {
                Verdict::Fail
            }),
            _ => None,
        },
        server_connection: f.server_connection.as_ref().map(|_| {
            if eq(&f.server_connection, "connected") {
                Verdict::Pass
            } else {
                Verdict::Fail
            }
        }),
        gprs: f.gprs.as_ref().map(|_| {
            if eq(&f.gprs, "connected") {
                Verdict::Pass
            } else if eq(&f.gprs, "trying") {
                Verdict::Warn
            } else {
                Verdict::Neutral
            }
        }),
        gps: f.gps.as_ref().map(|_| {
            if eq(&f.gps, "true") {
                Verdict::Pass
            } else {
                Verdict::Fail
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> ScreenFields {
        ScreenFields {
            fw_version: Some("24.5.2.1".into()),
            server_ip: Some("172.17.168.157".into()),
            server_connection: Some("Not Connected".into()),
            gprs: Some("Trying".into()),
            gps: Some("TRUE".into()),
            ..Default::default()
        }
    }

    #[test]
    fn checks_only_enabled_steps() {
        let v = evaluate(&fields(), &Expectations::default());
        assert_eq!(v.fw_version, None);
        assert_eq!(v.server_ip, None);
        assert_eq!(v.server_connection, Some(Verdict::Fail));
        assert_eq!(v.gprs, Some(Verdict::Warn));
        assert_eq!(v.gps, Some(Verdict::Pass));
    }

    #[test]
    fn compares_against_expectations() {
        let exp = Expectations {
            check_firmware: true,
            firmware_version: Some("24.5.2.1".into()),
            check_server_ip: true,
            server_ips: vec!["10.0.0.1".into()],
        };
        let v = evaluate(&fields(), &exp);
        assert_eq!(v.fw_version, Some(Verdict::Pass));
        assert_eq!(v.server_ip, Some(Verdict::Fail));
    }
}
