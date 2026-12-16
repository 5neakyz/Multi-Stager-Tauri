//! Screen field extraction (doc 02 §9). Regexes are the Python ones, made
//! case-insensitive with `(?i)` and using ASCII `[0-9]`.
//!
//! Deliberate differences from Python (documented in docs/02-rust-core.md):
//! * GPS accepts both `GPS Fix` (Production Test Screen) **and** `GPSFix`
//!   (Status screen). Python's `\s+` required a space, so the status screen
//!   never produced a GPS value — doc 02 flagged this as "verify".
//! * `fw_version` falls back to the Status screen `Ver : x.y.z` line when no
//!   `FW Version` line is present.
//! * `family` (SG14 / MTU4 / ML30…) is read from the `<family> Time` banner.
//! * `bt_name` (`BT name : SG14-221780`, Status screen) is new — Python
//!   ignored it. Its digits are checked against the IMEI in `verdicts`.
//!   Only text on the same line counts: right after boot the field is blank
//!   and the next line starts `GPS err`. A blank or missing BT name falls back
//!   to `BLE name`.
//! * The family banner may end in one letter.
//! * `num_sats` (`Num Sats :17`, Status screen) is new, for the tracker CSV.
//!   It ticks every second, so [`ScreenFields::merge_from`] updates it
//!   without reporting a change.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenFields {
    pub imei: Option<String>,
    pub iccid: Option<String>,
    pub server_ip: Option<String>,
    pub server_connection: Option<String>,
    pub gprs: Option<String>,
    pub gps: Option<String>,
    pub fw_version: Option<String>,
    pub family: Option<String>,
    pub bt_name: Option<String>,
    /// Satellites in view (`Num Sats`).
    pub num_sats: Option<String>,
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).unwrap());
    };
}

re!(IMEI, r"(?i)\bIMEI\s*[:：]?\s*([0-9]{15,17})");
re!(ICCID, r"(?i)\bICCID\s*[:：]?\s*([0-9]{18,20})");
re!(
    SRVR,
    r"(?i)\bSRVR\s*[:：]?\s*((?:[0-9]{1,3}\.){3}[0-9]{1,3})(?:\s+(Connected|Not\s+Connected|Trying|Disabled))?"
);
re!(
    GPRS,
    r"(?i)\bGPRS\s*[:：]?\s*(Connected|Trying|Disabled|Not\s+Connected)"
);
re!(GPS, r"(?i)\bGPS\s*(?:Fix)?\s*[:：]?\s*(TRUE|FALSE)\b");
re!(
    FW_VERSION,
    r"(?i)FW\s+Version\s*[:：]?\s*([0-9]+(?:\.[0-9]+)+)"
);
re!(
    STATUS_VER,
    r"(?im)^[ \t]*Ver\s*[:：]\s*([0-9]+(?:\.[0-9]+)+)"
);
re!(FAMILY, r"(?m)^[ \t]*([A-Z]{2,4}[0-9]{1,3}[A-Z]?)\s+Time\b");
// `[ \t]*`, not `\s*`: a blank name must not take the next line's first word.
re!(BT_NAME, r"(?i)\bBT[ \t]+name[ \t]*[:：][ \t]*(\S+)");
re!(BLE_NAME, r"(?i)\bBLE[ \t]+name[ \t]*[:：][ \t]*(\S+)");
re!(NUM_SATS, r"(?i)\bNum[ \t]*Sats[ \t]*[:：][ \t]*([0-9]+)");
re!(WS, r"\s+");

fn norm(s: &str) -> String {
    WS.replace_all(s.trim(), " ").into_owned()
}

/// Parse one screen of text.
pub fn parse(text: &str) -> ScreenFields {
    let cap1 = |re: &Regex| re.captures(text).map(|c| c[1].to_string());
    let srvr = SRVR.captures(text);
    ScreenFields {
        imei: cap1(&IMEI),
        iccid: cap1(&ICCID),
        server_ip: srvr.as_ref().map(|c| c[1].to_string()),
        server_connection: srvr
            .as_ref()
            .and_then(|c| c.get(2))
            .map(|m| title_case(&norm(m.as_str()))),
        gprs: GPRS.captures(text).map(|c| title_case(&norm(&c[1]))),
        gps: GPS.captures(text).map(|c| c[1].to_uppercase()),
        fw_version: cap1(&FW_VERSION).or_else(|| cap1(&STATUS_VER)),
        family: cap1(&FAMILY),
        bt_name: cap1(&BT_NAME).or_else(|| cap1(&BLE_NAME)),
        num_sats: cap1(&NUM_SATS),
    }
}

/// `connected` → `Connected`, `not connected` → `Not Connected` (units print
/// title case; keep CSV values stable regardless of regex case-insensitivity).
fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl ScreenFields {
    /// Merge newer values over older ones (keeps last-known values for the
    /// device card when the screen changes to e.g. the main menu).
    /// Returns true if anything changed, except `num_sats`: it changes every
    /// second on the status screen and is updated silently.
    pub fn merge_from(&mut self, newer: &ScreenFields) -> bool {
        let mut changed = false;
        macro_rules! m {
            ($f:ident) => {
                if newer.$f.is_some() && newer.$f != self.$f {
                    self.$f = newer.$f.clone();
                    changed = true;
                }
            };
        }
        m!(imei);
        m!(iccid);
        m!(server_ip);
        m!(server_connection);
        m!(gprs);
        m!(gps);
        m!(fw_version);
        m!(family);
        m!(bt_name);
        if newer.num_sats.is_some() {
            self.num_sats = newer.num_sats.clone();
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real SG14 status screen capture (playground/info.txt), after the
    /// actor's normalisation (`\r` → `\n`).
    const SG14_STATUS: &str = "SG14 Time\t:16/07/24,13:46:49 \tUptime: 00.03:07:27\n\n\
IMEI\t\t:867624064221780\tQuectel EC25: EC25EFAR08A04M4G\n\n\
Ver\t\t:24.1.1.1\tcrc 0x8040 size:791588\n\n\
Sig Q\t\t:18 = 58 Percent \n\nGPRS\t\t:Connected  \n\n\
IP\t\t:10.24.10.18\n\nIMSI\t\t:204047180211499\n\n\
ICCID\t\t:89314404001316738334\n\n\
SRVR\t\t:172.17.168.157\t\tConnected\t5432\n\n\
GPSFix\t\t:TRUE FC 5  \tCh1 'Camera'\t:Low      (DPD)\n\n\
GPS AvCNO\t:24.44\t\tBT name\t\t:SG14-221780\n\n";

    #[test]
    fn parses_real_status_screen() {
        let f = parse(SG14_STATUS);
        assert_eq!(f.imei.as_deref(), Some("867624064221780"));
        assert_eq!(f.iccid.as_deref(), Some("89314404001316738334"));
        assert_eq!(f.server_ip.as_deref(), Some("172.17.168.157"));
        assert_eq!(f.server_connection.as_deref(), Some("Connected"));
        assert_eq!(f.gprs.as_deref(), Some("Connected"));
        assert_eq!(f.gps.as_deref(), Some("TRUE"));
        assert_eq!(f.fw_version.as_deref(), Some("24.1.1.1"));
        assert_eq!(f.family.as_deref(), Some("SG14"));
        assert_eq!(f.bt_name.as_deref(), Some("SG14-221780"));
    }

    #[test]
    fn parses_tracker_test_screen_format() {
        // Same screen shape the Python tracker tests use.
        let text = "Production Test Screen\nIMEI: 123456789012345\nICCID: 123456789012345678\n\
SRVR: 192.0.2.1 Not  Connected\nGPRS: Trying\nGPS Fix: FALSE\nFW Version: 3.90.2\n";
        let f = parse(text);
        assert_eq!(f.imei.as_deref(), Some("123456789012345"));
        assert_eq!(f.server_connection.as_deref(), Some("Not Connected"));
        assert_eq!(f.gprs.as_deref(), Some("Trying"));
        assert_eq!(f.gps.as_deref(), Some("FALSE"));
        assert_eq!(f.fw_version.as_deref(), Some("3.90.2"));
    }

    /// ML12 status screen just after boot (dev log, tabs as the unit sends
    /// them): BT name, IP, IMSI and ICCID are still blank.
    const ML12_BOOTING: &str = "ML12 Time\t:14/12/26,09:39:30\tUptime: 00.00:00:02\n\
IMEI\t\t:358244082207566\tGemalto PLS62W: Ant: 0 0\n\n\
Ver\t\t:26.12.0\tcrc 0x7d40 size:684064\nSig Q\t\t:255 = 0 Percent\n\
GPRS\t\t:Trying\nIP\t\t:\nIMSI\t\t:\nICCID\t\t:\n\
SRVR\t\t:172.17.168.157\t\tNot Connected\t5432\n\
GPSFix\t\t:FALSE FC 0\tCh1 'Camera'\t:Low      (DPD)\n\
GPS AvCNO\t:0.00\t\tBT name\t\t:\nGPS err (HDOP)\t:\n";

    #[test]
    fn blank_fields_stay_blank() {
        let f = parse(ML12_BOOTING);
        assert_eq!(f.family.as_deref(), Some("ML12"));
        assert_eq!(f.bt_name, None, "was `GPS`, from the next line");
        assert_eq!(f.iccid, None);
        assert_eq!(f.gprs.as_deref(), Some("Trying"));
        // SG14 layout: own `BT name` row, then a blank `BLE name`.
        let sg14 = "SG14 Time\t:14/12/26,12:38:49\tUptime: 00.00:00:02\n\
BT name\t\t:\nGPS err (HDOP)\t:\nBLEVer\t\t:1.0.3\t\tBLE name\t:\n\nCurrent Bearer\t:GSM\n";
        assert_eq!(parse(sg14).bt_name, None);
    }

    #[test]
    fn sg301s_family_and_ble_name() {
        let text = "SG301S Time\t:14/12/26,07:34:07\tUptime: 00.00:00:03\n\
IMEI\t\t:868531066846960\tQuectel EG91x:\n\
Ver\t\t:26.9.3.3F\tcrc 0xdd41 size:724992\n\
GPS err (HDOP)\t:\n\
BLEVer\t\t:1.2.2\t\tBLE name\t:LE-SG301S-846960\n";
        let f = parse(text);
        assert_eq!(f.family.as_deref(), Some("SG301S"));
        assert_eq!(f.bt_name.as_deref(), Some("LE-SG301S-846960"));
        assert_eq!(f.fw_version.as_deref(), Some("26.9.3.3"));
    }

    #[test]
    fn main_menu_has_no_fields() {
        let f = parse("\t\t\tMain Menu\n\n 1 - Debugs\n f - Production Test Screen\n");
        assert_eq!(f, ScreenFields::default());
    }

    #[test]
    fn merge_keeps_last_known() {
        let mut a = parse("IMEI: 123456789012345\nGPRS: Trying");
        let changed = a.merge_from(&parse("GPRS: Connected"));
        assert!(changed);
        assert_eq!(a.imei.as_deref(), Some("123456789012345"));
        assert_eq!(a.gprs.as_deref(), Some("Connected"));
        assert!(!a.merge_from(&ScreenFields::default()));
    }

    #[test]
    fn num_sats() {
        let f = parse("GPSFix\t:TRUE\nNum Sats\t:17\t\tCh2 'Unknown'\t:High\t(DPU)\n");
        assert_eq!(f.num_sats.as_deref(), Some("17"));
        assert_eq!(parse("Num Sats        :0              Ch2").num_sats.as_deref(), Some("0"));
        assert_eq!(parse("Main Menu").num_sats, None);
        // A new satellite count alone is not a change.
        let mut known = parse("IMEI: 356000000000001\nNum Sats :3");
        assert!(!known.merge_from(&parse("Num Sats :4")));
        assert_eq!(known.num_sats.as_deref(), Some("4"));
    }
}
