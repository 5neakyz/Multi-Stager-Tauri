//! Per-family texts and timings for the simulated units.
//!
//! Most families come from real dev-log captures
//! (`docs/example_logs/`, reviewed in `docs/simulator-review.md`); MTU4 keeps
//! the layout of the original Python simulator (`playground/info.txt`).
//! All times are **realistic** milliseconds; the transport scales them by the
//! simulator speed.

use super::SimModel;

/// When things become known after a boot (ms of uptime).
#[derive(Debug, Clone, Copy)]
pub(super) struct LinkTimes {
    /// IMSI / ICCID (SIM card read).
    pub sim: u64,
    /// BT name filled in.
    pub bt: u64,
    /// GPS sees satellites (`Num Sats` > 0, `FC` starts counting).
    pub sats: u64,
    pub gprs: u64,
    pub server: u64,
    pub gps_fix: u64,
}

/// How a unit installs a firmware image after the transfer.
#[derive(Debug, Clone, Copy)]
pub(super) enum FirmwareInstall {
    /// "Resetting in two seconds...", then silent and deaf while the
    /// bootloader copies the image, then a normal boot.
    Silent { ms: u64 },
    /// ML12: reboots after 2 s, finds the image (`PI: Replacing..`), is deaf
    /// for `replace_ms`, then boots twice.
    BootThenReplace { replace_ms: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BootKind {
    /// Reset, reboot after an install.
    Normal,
    /// Power applied (Insert new unit): RTC not set yet, so the first lines
    /// carry `01/01/70` stamps.
    Cold,
    /// Woken from battery sleep by serial activity.
    Wake,
    /// ML12 first boot after a firmware download: ends in `PI: Replacing..`.
    PreInstall,
}

/// One boot-log line: offset, whether the unit prefixes its time stamp, text.
pub(super) type BootLine = (u64, bool, String);

pub(super) struct BootScript {
    pub lines: Vec<BootLine>,
    /// Keys are ignored until this offset (`Starting Main Loop`). `None`: the
    /// unit stays deaf (ML12 pre-install boot).
    pub ready_ms: Option<u64>,
}

/// Values the boot log prints.
pub(super) struct BootInfo<'a> {
    pub imei: &'a str,
    pub imsi: &'a str,
    pub iccid: &'a str,
    pub fw_version: &'a str,
    pub fw_size: usize,
    pub fw_crc: u16,
    pub supply: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gprs {
    Trying,
    Connected,
    Disabled,
}

/// Everything the Status screen shows.
pub(super) struct StatusInfo<'a> {
    pub now: String,
    pub uptime: u64,
    pub imei: &'a str,
    pub imsi: &'a str,
    pub iccid: &'a str,
    pub ip: &'a str,
    pub fw_version: &'a str,
    pub fw_size: usize,
    pub fw_crc: u16,
    pub host_ip: &'a str,
    pub root_key: Option<&'a str>,
    pub sim_ready: bool,
    pub bt_ready: bool,
    pub gprs: Gprs,
    pub server: bool,
    pub gps_fix: bool,
    pub sats: u32,
    pub fix_count: u32,
    /// `None`: battery only (`Power :Off (0.00v)`).
    pub supply: Option<f32>,
    /// Battery only: seconds until the unit goes to sleep.
    pub shutdown_left: Option<u64>,
    /// Simulated port, e.g. `SIM3` (MTU4 layout only).
    pub port: &'a str,
}

const SIGNAL_GOOD: &str = "18 = 58 Percent";

impl SimModel {
    /// Family string the unit prints (banner, status screen, BT name).
    pub fn family(self) -> &'static str {
        match self {
            SimModel::Sg14 => "SG14",
            SimModel::Ml12 => "ML12",
            SimModel::Sg301 => "SG301S",
            SimModel::Ml30 => "MTU4",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SimModel::Sg14 => "SG14",
            SimModel::Ml12 => "ML12",
            SimModel::Sg301 => "SG301S",
            SimModel::Ml30 => "ML30 (MTU4)",
        }
    }

    /// Firmware a factory-fresh unit reports: version, image size, CRC.
    /// Older than the versions in the logs, so a firmware step visibly upgrades.
    pub(super) fn factory_firmware(self) -> (&'static str, usize, u16) {
        match self {
            SimModel::Sg14 => ("24.1.1.1", 791_588, 0x8040),
            SimModel::Ml12 => ("25.6.0", 671_232, 0x5a17),
            SimModel::Sg301 => ("26.9.3.2F", 724_480, 0x1c2e),
            SimModel::Ml30 => ("3.90.2", 545_436, 0x96c0),
        }
    }

    pub(super) fn link_times(self) -> LinkTimes {
        match self {
            SimModel::Ml12 => LinkTimes {
                sim: 23_000,
                bt: 15_000,
                sats: 17_000,
                gprs: 42_000,
                server: 44_000,
                gps_fix: 44_000,
            },
            SimModel::Sg301 => LinkTimes {
                sim: 0,
                bt: 0,
                sats: 8_000,
                gprs: 12_000,
                server: 19_000,
                gps_fix: 22_000,
            },
            // SG14 from its log; MTU4 has no capture, so it shares it.
            SimModel::Sg14 | SimModel::Ml30 => LinkTimes {
                sim: 0,
                bt: 20_000,
                sats: 45_000,
                gprs: 32_000,
                server: 37_000,
                gps_fix: 60_000,
            },
        }
    }

    pub(super) fn firmware_install(self) -> FirmwareInstall {
        match self {
            SimModel::Ml12 => FirmwareInstall::BootThenReplace { replace_ms: 28_000 },
            SimModel::Sg301 => FirmwareInstall::Silent { ms: 16_000 },
            SimModel::Sg14 => FirmwareInstall::Silent { ms: 18_000 },
            SimModel::Ml30 => FirmwareInstall::Silent { ms: 3_000 },
        }
    }

    /// Signal line before the modem has registered.
    fn signal_searching(self) -> &'static str {
        match self {
            SimModel::Ml12 => "255 = 0 Percent",
            _ => "0 = 0 Percent",
        }
    }

    // ---- menus ----------------------------------------------------------------

    /// Keys the main menu answers to (anything else is ignored).
    pub(super) fn main_keys(self) -> &'static [u8] {
        match self {
            SimModel::Ml12 => b"13456789bcf",
            SimModel::Sg14 => b"13456789bcfg",
            SimModel::Sg301 => b"13456789bcfgp",
            SimModel::Ml30 => b"123456789bcfg",
        }
    }

    pub(super) fn main_menu(self) -> String {
        let items: &[&str] = match self {
            SimModel::Ml30 => &[
                "1 - Debugs",
                "2 - Logs",
                "3 - View Config",
                "4 - Status Screen",
                "5 - Configure",
                "6 - Download",
                "7 - Telematic Event Data",
                "8 - Telematic Summary Data",
                "9 - Advanced Menu",
                "b - Performance Counters Screen",
                "c - Commissioning Menu",
                "f - Production Test Screen",
                "g - System Info Screen",
            ],
            _ => &[
                "1 - Debugs",
                "3 - View Config",
                "4 - Status Screen",
                "5 - Configure",
                "6 - Download",
                "7 - Telematic Event Data",
                "8 - Telematic Summary Data",
                "9 - Advanced Menu",
                "b - Performance Counters Screen",
                "c - Commissioning Menu",
                "f - Production Test Screen",
                "g - System Info Screen",
                "p - Provisioning Screen",
            ],
        };
        let keys = self.main_keys();
        let mut s = String::from("\x1b[2J\r\t\t\tMain Menu\r\n\r\n\r\n");
        for item in items {
            if keys.contains(&item.as_bytes()[0]) {
                s.push_str("\t\t  ");
                s.push_str(item);
                s.push_str("\r\n");
            }
        }
        s.push_str("\r\n\r\n Enter option >");
        s
    }

    pub(super) fn advanced_menu(self) -> String {
        let items: &[&str] = match self {
            SimModel::Ml30 => &[
                "d - Bluetooth",
                "h - Erase Config",
                "i - Erase Reports",
                "j - Erase DataStore",
                "k - Erase Block/Debug store",
                "l - Immediate Reset",
                "v - Factory Reset",
            ],
            _ => &[
                "a - Direct GSM",
                "b - Direct GPS",
                "c - Direct Bluetooth",
                "d - Device Tests",
                "e - Device Info",
                "f - Current Settings",
                "h - Erase Config",
                "i - Erase Reports",
                "j - Erase DataStore",
                "k - Erase Debugs",
                "l - Immediate Reset",
                "m - Erase ASSET",
                "n - Power supply control",
                "o - Bluetooth LE Screen",
                "p - Upgrade GSM",
                "q - Proprietary CAN debug",
                "r - Telematic Debug",
                "s - DFM Debug",
                "t - Wifi Screen",
                "u - Vehicle Activation",
                "v - Factory Reset",
                "w - Set Speed Derived Distance",
                "x - Upload Messages",
                "z - Direct I Modem",
                "3 - RS485 Direct",
            ],
        };
        let mut s = String::from("\x1b[2J\r\t\t\tAdvanced Menu\r\n\r\n\r\n");
        for item in items {
            s.push_str("\t\t  ");
            s.push_str(item);
            s.push_str("\r\n");
        }
        s.push_str("\r\n\r\n Enter option >");
        s
    }

    // ---- boot log ---------------------------------------------------------------

    /// The debug output of one boot, condensed from the captures.
    pub(super) fn boot_log(self, u: &BootInfo, kind: BootKind) -> BootScript {
        let fam = self.family();
        let line = |ms: u64, text: String| -> BootLine { (ms, true, text) };
        let bare = |ms: u64, text: &str| -> BootLine { (ms, false, text.to_string()) };
        let supply_line = match u.supply {
            Some(v) => format!("Supply is {v:.2}, state In 12v Range"),
            None => "Supply is 0.00, state Off".to_string(),
        };
        let vsup = u.supply.unwrap_or(0.0);
        let version_line = format!(
            "V{},FrSz:{},CRC=0x{:04x}",
            u.fw_version, u.fw_size, u.fw_crc
        );

        if self == SimModel::Sg301 {
            let mut lines = vec![
                bare(0, "GETVER,F"),
                line(1_000, "Debug on PORTA!!!".into()),
                line(1_000, supply_line.clone()),
            ];
            if kind == BootKind::Wake {
                return BootScript {
                    lines,
                    ready_ms: Some(1_000),
                };
            }
            lines.extend([
                line(1_100, version_line),
                line(1_100, "Enable GPS!".into()),
                line(1_150, "Asset Block: read OK".into()),
                line(1_150, format!("IMSI: {}", u.imsi)),
                line(1_150, format!("CCID: {}", u.iccid)),
                line(1_150, format!("IMEI: {}", u.imei)),
                line(1_200, "CT: Bearer GSM".into()),
                line(1_250, "Starting Main Loop".into()),
            ]);
            return BootScript {
                lines,
                ready_ms: Some(1_250),
            };
        }

        let mut lines = vec![line(0, format!("Hello from {fam}"))];
        match self {
            SimModel::Sg14 => lines.extend([
                line(0, "BS: Restore ok 748 bytes, 0x80018404".into()),
                line(0, format!("{fam} POR: Supply check")),
                line(900, format!("Vsup {vsup:.2}, Vbatt 3.83, Batt OK")),
                line(900, format!("{fam} POR: OK")),
                line(950, "USB: Hub reset requested".into()),
                line(1_400, "I2C error W 0x58 0xffffffff".into()),
                line(1_450, "USB hub configs ERROR".into()),
                line(1_450, "USB: Hub reset complete".into()),
                line(1_500, "Found LSM6DSO".into()),
                line(1_500, "IntCert: Updating cert".into()),
                line(1_500, "Certificate type 4".into()),
            ]),
            SimModel::Ml12 => lines.extend([
                line(0, format!("{fam} POR: Supply check")),
                line(1_000, format!("Vsup {vsup:.2}, Vbatt 3.89, Batt OK")),
                line(1_000, format!("{fam} POR: OK")),
                line(1_000, "Found LSM6DS3".into()),
            ]),
            _ => {}
        }
        lines.extend([
            bare(1_550, "Restore state, sz 145"),
            line(1_550, "Set fuel level 0x00".into()),
            line(1_550, "Flags m e".into()),
            line(1_600, "CCE: Setting states to 0x00000000".into()),
        ]);
        if self == SimModel::Ml12 {
            lines.push(line(2_000, "A/Ds failed to prime in 500ms".into()));
        }
        lines.extend([
            line(2_050, "FillBasicEventBlock tp 0x20, sz 61".into()),
            line(2_050, "FillCRCBlock type 0x53, size 4".into()),
            line(2_050, "Panic init: Original logic".into()),
            line(2_100, "TKSM: Timer mode enabled".into()),
            line(2_100, version_line),
        ]);
        if kind == BootKind::PreInstall {
            lines.extend([
                line(2_150, "PI: New firmware image found..".into()),
                line(2_150, "PI: Marking new firmware as old".into()),
                line(2_150, "PI: Replacing..".into()),
            ]);
            return BootScript {
                lines,
                ready_ms: None,
            };
        }
        lines.extend([
            line(2_150, "Enable GPS!".into()),
            line(2_150, "Function timer initialised".into()),
            line(2_200, "Asset Block: read OK".into()),
            line(2_200, format!("AssetIMEI {}", u.imei)),
            line(2_200, format!("IMEI: {}", u.imei)),
            line(2_200, "CT: Bearer GSM".into()),
            line(2_250, "Starting Main Loop".into()),
            line(2_250, supply_line),
            line(2_300, "DFU: No new Firmware".into()),
            line(3_300, "Debug on PORTA!!!".into()),
        ]);
        BootScript {
            lines,
            ready_ms: Some(2_250),
        }
    }

    // ---- status screen ----------------------------------------------------------

    pub(super) fn status_screen(self, s: &StatusInfo) -> String {
        if self == SimModel::Ml30 {
            return self.status_mtu4(s);
        }
        let fam = self.family();
        let tail = &s.imei[s.imei.len().saturating_sub(6)..];
        let blank_unless = |ready: bool, v: &str| if ready { v.to_string() } else { String::new() };
        let up = format!(
            "{:02}.{:02}:{:02}:{:02}",
            s.uptime / 86_400,
            (s.uptime / 3_600) % 24,
            (s.uptime / 60) % 60,
            s.uptime % 60
        );
        let modem = match (self, s.sim_ready || s.gprs != Gprs::Trying) {
            (SimModel::Ml12, false) => "Gemalto PLS62W: Ant: 0 0".to_string(),
            (SimModel::Ml12, true) => "Gemalto PLS62W: 02.000Ant: 278 0".to_string(),
            (SimModel::Sg301, false) => "Quectel EG91x:".to_string(),
            (SimModel::Sg301, true) => "Quectel EG916: EG916QGLLGR01A05M04".to_string(),
            (_, false) => "Quectel Ex25:".to_string(),
            (_, true) => "Quectel EC25: EC25EFAR08A04M4G".to_string(),
        };
        let gprs = match s.gprs {
            Gprs::Trying => "Trying",
            Gprs::Connected => "Connected",
            Gprs::Disabled => "Disabled",
        };
        let sig = if s.gprs == Gprs::Connected {
            SIGNAL_GOOD
        } else if s.gprs == Gprs::Disabled {
            "255 = 0 Percent"
        } else {
            self.signal_searching()
        };
        let ip = blank_unless(s.gprs == Gprs::Connected, s.ip);
        let srvr = if s.server { "Connected" } else { "Not Connected" };
        let (retain, sleep) = match self {
            SimModel::Ml12 => (900, 28_800),
            _ => (7_200, 43_200),
        };
        let root = s.root_key.unwrap_or("Not installed");
        let gps_ver = match (self, s.sats > 0 || s.gps_fix) {
            (SimModel::Ml12, true) => "HW:00080000\tSW:ROM CORE 3.01 (107888)",
            (SimModel::Ml12, false) => "HW:\tSW:",
            (SimModel::Sg301, _) => "HW:EG91x\tSW:Not Read Yet",
            _ => "HW:EG25\t\tSW:Not Read Yet",
        };
        let (power, ignition) = match s.supply {
            Some(v) if s.uptime >= 3 => (format!("On ({v:.2}v)"), "On"),
            Some(v) => (format!("? ({v:.2}v)"), "Off"),
            None => ("Off (0.00v)".to_string(), "Off"),
        };
        let fix = if s.gps_fix {
            "TRUE FC 25 H".to_string()
        } else {
            format!("FALSE FC {}", s.fix_count)
        };
        let dpu = if s.uptime >= 3 && s.supply.is_some() { "High" } else { "Low" };
        let ch4 = match self {
            SimModel::Sg301 => "Ch4 'Ignition'\t:Low      (DPD)".to_string(),
            _ => format!("Ch4 'PTO'\t:{dpu}     (DPU)"),
        };
        let shutdown = match s.shutdown_left {
            Some(n) => format!("{n}s"),
            None => format!("{retain}s"),
        };
        let (cap, charge) = match s.supply {
            Some(_) if s.uptime >= 3 => ("16.11 (3.87v)", "Charging"),
            Some(_) => ("unknown (3.72v)", "Undefined"),
            None => ("2.37 (3.70v)", "Undefined"),
        };
        let (fhacc, hdop) = if s.gps_fix { ("0.46", "0.78") } else { ("", "") };
        let cno = if s.sats > 0 { "28.55" } else { "0.00" };
        let bt = blank_unless(s.bt_ready, &format!("{fam}-{tail}"));

        let mut o = String::from("\x1b[2J\r\t\t\tStatus Screen\r\n\r\n");
        o += &format!("{fam} Time\t:{}\tUptime: {up}\r\n", s.now);
        o += &format!("IMEI\t\t:{}\t{modem}\r\n", s.imei);
        if self == SimModel::Ml12 {
            o += "\r\n";
        }
        o += &format!("Ver\t\t:{}\tcrc 0x{:04x} size:{}\r\n", s.fw_version, s.fw_crc, s.fw_size);
        o += &format!("Sig Q\t\t:{sig}\r\n");
        o += &format!("GPRS\t\t:{gprs}\r\n");
        o += &format!("IP\t\t:{ip}\r\n");
        o += &format!("IMSI\t\t:{}\r\n", blank_unless(s.sim_ready, s.imsi));
        o += &format!("ICCID\t\t:{}\r\n", blank_unless(s.sim_ready, s.iccid));
        o += &format!("SRVR\t\t:{}\t\t{srvr}\t5432\r\n", s.host_ip);
        o += &format!("Power Retain\t:{retain}\tSleep: {sleep}=0\tRe-try: 6\r\n");
        o += "VIN\t\t:\t\t\tDriverId :Unknown\r\n";
        o += "VRN\t\t:\r\n";
        o += &format!("Root Key Hash\t:{root}\r\n");
        o += "\r\n";
        o += &format!("GPSVer\t\t:{gps_ver}\r\n");
        o += &format!("Latitude\t: 53.01385498\tPower\t\t:{power}\r\n");
        o += &format!("Longitude\t: -1.31477355\tIgnition\t:{ignition}\r\n");
        o += &format!("GPSFix\t\t:{fix}\tCh1 'Camera'\t:Low      (DPD)\r\n");
        o += &format!("Num Sats\t:{}\t\tCh2 'Unknown'\t:{dpu}     (DPU)\r\n", s.sats);
        o += &format!("Speed\t\t:  0.000000\tCh3 'Unknown'\t:{dpu}     (DPU)\r\n");
        o += &format!("Course\t\t:  0.000000\t{ch4}\r\n");
        o += &format!("Distance\t:0000000000\tShut Down\t:{shutdown}\r\n");
        o += &format!("GPS Antenna\t:0\t\tBatt Capacity\t:{cap}\r\n");
        o += &format!("GPS err (fHacc)\t:{fhacc}\t\tCharge State\t:{charge}\r\n");
        match self {
            SimModel::Ml12 => o += &format!("GPS AvCNO\t:{cno}\t\tBT name\t\t:{bt}\r\n"),
            SimModel::Sg14 => {
                o += &format!("GPS AvCNO\t:{cno}\t\tHW Build Type\t:BASE\r\n");
                o += &format!("BT name\t\t:{bt}\r\n");
            }
            _ => o += &format!("GPS AvCNO\t:{cno}\t\tHW Build Type\t:UNKNOWN\r\n"),
        }
        o += &format!("GPS err (HDOP)\t:{hdop}\r\n");
        match self {
            SimModel::Sg301 => {
                o += &format!("BLEVer\t\t:1.2.2\t\tBLE name\t:LE-{fam}-{tail}\r\n");
                o += "Board Temp\t:28.00(Accel)\tBatt Temp\t:Not Available\r\n";
            }
            SimModel::Sg14 => {
                o += "BLEVer\t\t:1.0.3\t\tBLE name\t:\r\n\r\n";
            }
            _ => {}
        }
        if matches!(self, SimModel::Ml12 | SimModel::Sg14) {
            o += "Current Bearer\t:GSM\t\tESP32Ver\t:\r\n";
            o += "WifiSTAIP\t:\tWifiMAC\t\t:\r\n";
            o += "WifiSrvr\t:\tWifiPort :0\tServer :Not Connected\r\n";
        }
        o
    }

    /// The original simulator's MTU4 layout (no capture of a newer one).
    fn status_mtu4(self, s: &StatusInfo) -> String {
        let fam = self.family();
        let tail = &s.imei[s.imei.len().saturating_sub(6)..];
        let gprs = match s.gprs {
            Gprs::Trying => "Trying",
            Gprs::Connected => "Connected",
            Gprs::Disabled => "Disabled",
        };
        let sig = if s.gprs == Gprs::Connected {
            SIGNAL_GOOD
        } else {
            "255 = 0 Percent"
        };
        let srvr = if s.server {
            "Connected    "
        } else {
            "Not Connected "
        };
        let ip = if s.gprs == Gprs::Connected { s.ip } else { "" };
        let gps = if s.gps_fix { "TRUE" } else { "FALSE" };
        let power = match s.supply {
            Some(v) => format!("On ({v:.2}v)"),
            None => "Off (0.00v)".to_string(),
        };
        let shutdown = s.shutdown_left.unwrap_or(7_200);
        format!(
            "\x1b[2J\r\t\t\tStatus Screen\r\n\
\r\n\
{fam} Time\t:{now} \tUptime: {d:02}.{h:02}:{m:02}:{sec:02}\r\n\
IMEI\t\t:{imei}\tSimulated modem: {port}\r\n\
Ver\t\t:{ver}\tcrc 0x{crc:04x} size:{size}\r\n\
Sig Q\t\t:{sig} \r\n\
GPRS\t\t:{gprs}\r\n\
IP\t\t:{ip}\r\n\
IMSI\t\t:{imsi}\r\n\
ICCID\t\t:{iccid}\r\n\
SRVR\t\t:{host}\t\t{srvr}\t5432\r\n\
Power Retain\t:7200\tSleep: 43200=0\tRe-try: 6 \r\n\
VIN\t\t:                 \tDriverId :Unknown\r\n\
VRN\t\t:               \r\n\
\r\n\
GPSVer\t\t:HW:00040007\tSW:7.03 (45969)\r\n\
Latitude\t: 53.03206634\tPower\t\t:{power}\r\n\
Longitude\t: -1.46555531\tIgnition\t:On\r\n\
GPSFix\t\t:{gps} FC {fc}  \tCh1 'Camera'\t:Low\t(DPD)\r\n\
Num Sats\t:{sats}\t\tCh2 'Unknown'\t:High\t(DPU)\r\n\
Speed\t\t:  0.385215\tCh3 'Unknown'\t:High\t(DPU)\r\n\
Course\t\t:  0.000000\tCh4 'PTO'\t:High\t(DPU)\r\n\
Distance\t:0000010301\tShut Down\t:{shutdown}s\r\n\
GPS Antenna\t:0\t\tBatt Capacity\t:unknown (3.78v)\r\n\
GPS err (fHacc)\t:6.50\t\tCharge State\t:Fault\r\n\
GPS AvCNO\t:22.54\t\tBT name\t\t:{fam}-{tail}\r\n\
GPS err (HDOP)\t:0.96\r\n\
Commissioning field: \r\n",
            now = s.now,
            d = s.uptime / 86_400,
            h = (s.uptime / 3_600) % 24,
            m = (s.uptime / 60) % 60,
            sec = s.uptime % 60,
            imei = s.imei,
            port = s.port,
            ver = s.fw_version,
            crc = s.fw_crc,
            size = s.fw_size,
            imsi = s.imsi,
            iccid = s.iccid,
            host = s.host_ip,
            fc = if s.gps_fix { 25 } else { s.fix_count },
            sats = s.sats,
        )
    }
}

// ---- DVR Commissioning screen (`ESC 9 e o`) ------------------------------------------------

/// The bench's four IP cameras (from the real logs in
/// `docs/example_logs/dvr_test_*`): position, UID, full model, the model shown
/// while the DVR is still reading it (`None` = none shown).
pub(super) const DVR_CAMERAS: [(&str, &str, &str, Option<&str>); 4] = [
    ("Front", "5857E8FFFE21FD39", "IPG-7820PSS", None),
    ("Right", "020001FFFE556456", "FH8856V2_GC2053,IPC-FH8852V210", Some("FH8856V2_GC2053")),
    ("Rear", "02000BFFFEEE77E7", "MT9D111,IPC-HI3516EV200", None),
    ("Left", "020001FFFE90B10B", "FH8856V2_GC2053,IPC-FH8852V210", Some("FH8856V2_GC2053")),
];
const DVR_EMPTY_SLOTS: [&str; 4] = ["DFC", "Load", "Cam 7", "Cam 8"];
/// The DVR's firmware until it is updated (the bench DVR before its update).
pub(super) const DVR_FW: &str = "1.0.1_2.18-1";
/// What a DVR package with no readable `Version:` installs.
pub(super) const DVR_FW_UPDATE: &str = "2.18-9";
/// Size of the package a simulated unit starts with (the bench `dvr_2.18-9_pkg.deb`).
pub(super) const DVR_PACKAGE_SIZE: usize = 488_688;

/// One IP camera row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CamSim {
    NotDetected,
    /// Detected, UID not read yet: `0000000000000000  <status>  00  Analog`.
    Unknown { status: &'static str },
    Known {
        status: &'static str,
        err: &'static str,
        /// False while only the first part of the model is shown.
        full_model: bool,
    },
}

/// What the simulated DVR shows at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct DvrSim {
    /// The tracker has read the DVR's type, MAC and F/W.
    pub identified: bool,
    pub connected: bool,
    /// `F/W Version` (shown once identified).
    pub fw: String,
    pub mac: String,
    /// Battery code, millivolts, state text.
    pub battery: (u8, u32, &'static str),
    pub fault: u32,
    /// `Not found` or blank (real units show both).
    pub analog_hub: &'static str,
    /// `1000GB` / `4000GB`; `None` = `Not reported by DVR`.
    pub storage: Option<&'static str>,
    pub cameras: [CamSim; 4],
}

impl DvrSim {
    /// The screen before the DVR answers (also: no DVR fitted).
    pub fn absent() -> Self {
        Self {
            identified: false,
            connected: false,
            fw: String::new(),
            mac: String::new(),
            battery: (0, 0, "Test"),
            fault: 0,
            analog_hub: "Not found",
            storage: None,
            cameras: [CamSim::NotDetected; 4],
        }
    }
}

fn dvr_fault_text(code: u32) -> &'static str {
    match code {
        0 => "No Error",
        20 => "Camera waiting for IP change",
        21 => "Camera waiting to reboot",
        200 => "One or more cameras in fault",
        240 => "USB storage absent, not ready or faulty",
        _ => "Fault",
    }
}

/// The DVR Commissioning frame, laid out like the real captures
/// (`tests/fixtures/dvr_bench_1000gb.txt`): 13-column labels, status flags
/// ending `, ` + two backspaces, the storage size indented further than
/// `Not reported by DVR`, `Never` for the server connection (no server on the
/// bench), two camera row shapes, and the action menu ending without a line
/// break.
pub(super) fn dvr_screen(d: &DvrSim) -> String {
    let mut s = String::from("\x1b[2J\t\t DVR Commissioning\r\n\r\n");
    let line = |s: &mut String, label: &str, value: &str| {
        s.push_str(format!("{label:<13}{value}").trim_end());
        s.push_str("\r\n");
    };
    if d.identified {
        line(&mut s, "DVR Type", "1 (Standard)");
        line(&mut s, "DVR MAC", &d.mac);
    } else {
        line(&mut s, "DVR Type", "0 (Unknown)");
        line(&mut s, "DVR MAC", "0000000000000000");
    }
    if d.connected {
        line(&mut s, "DVR Status", "0xA1 (Connected, Cameras On, Requests, \x08\x08)");
    } else {
        line(&mut s, "DVR Status", "0x00 (Not Connected)");
    }
    let (code, mv, state) = d.battery;
    line(&mut s, "Battery", &format!("0x{code:02X} {mv}mV ({state})"));
    line(&mut s, "Fault Code", &format!("{:<5}({})", d.fault, dvr_fault_text(d.fault)));
    line(&mut s, "F/W Version", if d.identified { &d.fw } else { "" });
    line(&mut s, "Analog hub:", d.analog_hub);
    match d.storage {
        Some(size) => s.push_str(&format!("Storage          {size}\r\n")),
        None => line(&mut s, "Storage", "Not reported by DVR"),
    }
    line(&mut s, "Vehicle ID", "");
    s.push_str("DVR Last Server Connection  Never\r\n\r\n");
    s.push_str("Pos         UID                   STATUS   ERR   Model\r\n");
    for (i, (pos, uid, model, partial)) in DVR_CAMERAS.iter().enumerate() {
        match d.cameras[i] {
            CamSim::NotDetected => s.push_str(&format!("{pos:<6}camera not detected\r\n")),
            CamSim::Unknown { status } => s.push_str(&format!(
                "{pos:<12}{:<22}{status:<9}{:<6}Analog\r\n",
                "0000000000000000", "00"
            )),
            CamSim::Known { status, err, full_model } => {
                let m = if full_model { model } else { partial.unwrap_or(model) };
                s.push_str(&format!("{pos:<12}{uid:<22}{status:<9}{err:<6}{m}\r\n"));
            }
        }
    }
    for pos in DVR_EMPTY_SLOTS {
        s.push_str(&format!("{pos:<6}camera not detected\r\n"));
    }
    s.push_str(
        "\r\n\
[c] Commissioning mode      [v] Recording mode\r\n\
[w] WiFi on                 [f] WiFi off\r\n\
[s] Shutdown DVR            [r] Wake-up DVR\r\n\
[1] Set Front camera        [3] Set Rear camera\r\n\
[2] Set Right camera        [4] Set Left camera\r\n\
[5] Set Driver camera       [6] Set Load camera\r\n\
[7] Set Camera 7            [8] Set Camera 8\r\n\
[p] Enable Power/Prog Line  [o] Disable Power/Prog Line\r\n\
[Q] Decommission            [D] Restore default config\r\n\
[A] Program Power Chip      [U] Commission USB storage\r\n\
[e] Enter vehicle ID        [H] Decommission analog hub\r\n\
\r\n\
Press shift + camera number to decommission",
    );
    s
}

/// The screen after `ESC 9 e` (the real one has more entries).
pub(super) fn device_info_menu() -> String {
    "\x1b[2J\r\t\t\tDevice Info\r\n\r\n\r\n\
     \t\t  n - DVR Info\r\n\
     \t\t  o - DVR Commissioning\r\n\
     \t\t  u - DVR Firmware Update\r\n\r\n\r\n Enter option >"
        .into()
}

// ---- DVR Firmware Update screen (`ESC 9 e u`) ----------------------------------------------

/// One frame of the DVR Firmware Update screen.
pub(super) struct DvrUpdateFrame<'a> {
    /// The DVR's F/W (`None`: the DVR hasn't reported one; no version lines).
    pub version: Option<&'a str>,
    pub state: u32,
    /// Bytes sent to the DVR / package size (states 7 and 8).
    pub progress: Option<(u64, u64)>,
    /// Seconds in the current state (`Time (s)`).
    pub secs: u64,
}

fn dvr_update_state_text(state: u32) -> &'static str {
    match state {
        0 => "no package stored, use the Download screen",
        1 => "package validating",
        3 => "package stored. Press [u] to update",
        5 => "waiting for DVR response",
        7 | 8 => "sending package",
        9 => "DVR validating",
        10 => "Update sent. DVR rebooting. Press [c] to reset screen",
        _ => "unknown",
    }
}

/// Laid out like `docs/example_logs/dodgy-dvr-update-commision`: title, the
/// two keys, the versions (when the DVR has reported one), retries, state,
/// and while sending the progress, time and a 50-character bar.
pub(super) fn dvr_update_screen(f: &DvrUpdateFrame) -> String {
    let mut s = String::from(
        "\x1b[2J\t\t DVR Firmware Update\r\n\r\n\
[c] Cancel in-progress update or return to start\r\n\
[u] Update DVR with stored package\r\n\r\n",
    );
    if let Some(v) = f.version {
        s.push_str(&format!("Starting Version: [{v}]\r\nCurrent Version : [{v}]\r\n\r\n"));
    }
    s.push_str("Retries  : 0, from state: 16, error code: 0\r\n");
    s.push_str(&format!("State    : {}, {}\r\n", f.state, dvr_update_state_text(f.state)));
    if let Some((sent, total)) = f.progress {
        let filled = (sent * 50).checked_div(total).unwrap_or(0) as usize;
        s.push_str(&format!(
            "Progress : {sent}/{total}\r\nTime (s) : {}\r\n\r\n[{:<50}]",
            f.secs,
            "=".repeat(filled)
        ));
    }
    s
}
