//! Built-in simulated ML unit (`SIMn` ports).
//!
//! Rust port of `Multi-ML-1.0/playground/ml_sim/sim_device.py`, run in-process
//! behind the [`Transport`] trait so the full app — connect, alive check,
//! erase, XMODEM, install checker, tracker — can be exercised without hardware.
//!
//! Each `SIMn` port is configured in Settings → Dev (see `docs/05-simulator.md`):
//! a device type (the model banner / BT-name family), a behaviour and an IMEI.
//! Behaviours:
//! * `Normal`       – standard unit.
//! * `NeedsCtrlX`   – ML30-3.17-like: after a firmware download it waits for
//!   `Ctrl X` (or 10 s) before installing; `Esc` aborts the install.
//! * `Unresponsive` – models a low-voltage unit: never draws a menu.
//! * `NoServer`     – GPRS connects but the server never does (`Not Connected`).
//! * `NoGps`        – never gets a GPS fix (`GPSFix FALSE`, 0 satellites).
//!
//! The settings list is pushed here with [`configure`]. A port that isn't
//! configured (tests) falls back to the original fixed layout: `SIM2` needs
//! Ctrl X, `SIM4` is unresponsive, the rest are standard SG14s.
//!
//! For auto stage testing, a unit can be **pulled** (the port stays open but
//! goes silent) and a **new unit inserted** ([`pull_unit`] / [`insert_unit`]):
//! the new unit has a random IMEI and factory flash, prints a ~30 s debug boot
//! burst (gaps of up to 7 s, IMEI early on) and ignores keys for its first
//! few seconds, like a real unit getting power.
//!
//! Persistent "flash" (firmware version, server IP, personality version) is kept
//! per port for the lifetime of the app, so reconnecting shows staged values.
//! The Production Test Screen layout is **invented** (no real transcript exists
//! yet — doc 02 §9 gap); it carries the fields our parser expects.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::transport::Transport;
use crate::parsing::personality;
use crate::protocol::xmodem::{self, ACK, CAN, EOT, NAK, PAD, SOH, STX};

const ESC: u8 = 0x1B;
const CTRL_X: u8 = 0x18;

/// Most simulated devices at once.
pub const MAX_DEVICES: usize = 16;

/// Device type: decides the model banner and the BT-name family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SimModel {
    Sg14,
    Ml30,
}

impl SimModel {
    /// Family string the unit prints (banner, Status screen, BT name).
    pub fn family(self) -> &'static str {
        match self {
            SimModel::Sg14 => "SG14",
            SimModel::Ml30 => "MTU4",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            SimModel::Sg14 => "SG14",
            SimModel::Ml30 => "ML30 (MTU4)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SimBehaviour {
    Normal,
    NeedsCtrlX,
    Unresponsive,
    NoServer,
    NoGps,
}

/// One simulated unit, port `SIM{id}`. Persisted in settings.json.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimDevice {
    pub id: u32,
    pub model: SimModel,
    pub behaviour: SimBehaviour,
    pub imei: String,
}

impl SimDevice {
    pub fn port(&self) -> String {
        format!("SIM{}", self.id)
    }

    /// The original fixed layout for `SIM{id}`: SIM2 an ML30 needing Ctrl X,
    /// SIM4 unresponsive, the rest standard SG14s; IMEI `3500000000{id:05}`.
    pub fn legacy(id: u32) -> Self {
        let (model, behaviour) = match id {
            2 => (SimModel::Ml30, SimBehaviour::NeedsCtrlX),
            4 => (SimModel::Sg14, SimBehaviour::Unresponsive),
            _ => (SimModel::Sg14, SimBehaviour::Normal),
        };
        Self {
            id,
            model,
            behaviour,
            imei: format!("3500000000{id:05}"),
        }
    }
}

/// Default list: `SIM1..SIM{n}` in the original layout.
pub fn default_devices(n: u8) -> Vec<SimDevice> {
    (1..=n.min(MAX_DEVICES as u8) as u32)
        .map(SimDevice::legacy)
        .collect()
}

/// A fresh 15-digit IMEI with a valid Luhn check digit (TAC prefix `35`).
pub fn random_imei() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut digits = String::from("35");
    while digits.len() < 14 {
        // RandomState is randomly keyed per instance: a cheap, dependency-free
        // source that is plenty for simulated serial numbers.
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        for c in h.finish().to_string().chars().rev() {
            if digits.len() < 14 {
                digits.push(c);
            }
        }
    }
    let check = luhn_check_digit(&digits);
    digits.push(char::from(b'0' + check));
    digits
}

/// Luhn check digit for a string of decimal digits.
pub fn luhn_check_digit(digits: &str) -> u8 {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, b)| {
            let d = (b - b'0') as u32;
            if i % 2 == 0 {
                let x = d * 2;
                if x > 9 { x - 9 } else { x }
            } else {
                d
            }
        })
        .sum();
    ((10 - sum % 10) % 10) as u8
}

pub fn valid_imei(imei: &str) -> bool {
    imei.len() == 15 && imei.bytes().all(|b| b.is_ascii_digit())
}

/// Current Settings → Dev list, keyed by id. Read when a port opens.
static DEVICES: LazyLock<Mutex<HashMap<u32, SimDevice>>> = LazyLock::new(Default::default);

/// Replace the configured simulated devices (called on load and every change).
pub fn configure(devices: &[SimDevice]) {
    let mut map = DEVICES.lock().unwrap();
    map.clear();
    map.extend(devices.iter().map(|d| (d.id, d.clone())));
}

fn device_for(id: u32) -> SimDevice {
    DEVICES
        .lock()
        .unwrap()
        .get(&id)
        .cloned()
        .unwrap_or_else(|| SimDevice::legacy(id))
}

/// Drop a removed device's "flash", so a later device on the same port
/// starts factory-fresh.
pub fn forget(port: &str) {
    FLASH.lock().unwrap().remove(port);
}

pub fn sim_index(name: &str) -> Option<u32> {
    name.strip_prefix("SIM")?.parse().ok()
}

/// Port-list description, e.g. `Simulated SG14 · needs Ctrl X`.
pub fn describe(d: &SimDevice) -> String {
    let b = match d.behaviour {
        SimBehaviour::Normal => "",
        SimBehaviour::NeedsCtrlX => " · needs Ctrl X",
        SimBehaviour::Unresponsive => " · unresponsive (low voltage)",
        SimBehaviour::NoServer => " · never connects to server",
        SimBehaviour::NoGps => " · never gets GPS",
    };
    format!(
        "Simulated {}{b} · IMEI …{}",
        d.model.label(),
        &d.imei[d.imei.len().saturating_sub(6)..]
    )
}

/// Pull / insert requests for open ports, picked up by the port's transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Pull,
    Insert,
}

static CONTROL: LazyLock<Mutex<HashMap<String, Vec<Control>>>> = LazyLock::new(Default::default);
/// Whether a unit is plugged in, per open port (absent = not open).
static PRESENT: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Default::default);

/// A newly inserted unit ignores keys this long after power-on.
const INSERT_DEAF: Duration = Duration::from_secs(4);

fn send_control(port: &str, c: Control) -> Result<(), String> {
    if !PRESENT.lock().unwrap().contains_key(port) {
        return Err(format!("{port} is not connected"));
    }
    CONTROL
        .lock()
        .unwrap()
        .entry(port.to_string())
        .or_default()
        .push(c);
    // Reflect it at once, so the device card updates before the next read.
    PRESENT
        .lock()
        .unwrap()
        .insert(port.to_string(), c == Control::Insert);
    Ok(())
}

/// Pull the unit out of a connected simulated port: the port stays open but
/// the unit stops answering and printing.
pub fn pull_unit(port: &str) -> Result<(), String> {
    send_control(port, Control::Pull)
}

/// Plug a new unit into a connected simulated port: random IMEI, factory
/// flash, debug boot burst.
pub fn insert_unit(port: &str) -> Result<(), String> {
    send_control(port, Control::Insert)
}

/// Whether a unit is plugged into the simulated port (true when not open).
pub fn unit_present(port: &str) -> bool {
    PRESENT.lock().unwrap().get(port).copied().unwrap_or(true)
}

/// What survives a disconnect/reconnect ("flash memory").
#[derive(Debug, Clone)]
struct Flash {
    fw_version: String,
    fw_size: usize,
    host_ip: String,
    personality_ver: Option<String>,
    config_text: Option<String>,
}

impl Default for Flash {
    fn default() -> Self {
        Self {
            fw_version: "3.90.2".into(),
            fw_size: 545_436,
            host_ip: "172.17.144.97".into(),
            personality_ver: None,
            config_text: None,
        }
    }
}

static FLASH: LazyLock<Mutex<HashMap<String, Flash>>> = LazyLock::new(Default::default);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Status,
    Production,
}

enum Mode {
    /// After boot / install: ignores keys until ESC.
    Idle,
    Menu,
    Advanced(Vec<u8>),
    Download(Download),
    AwaitCtrlX {
        deadline: Instant,
        version: String,
        size: usize,
    },
}

struct Download {
    data: Vec<u8>,
    expected_seq: u8,
    started: bool,
    next_c: Instant,
    give_up: Instant,
    pending_ack: Option<Instant>,
}

enum SimEvent {
    Out(Vec<u8>),
    /// Boot-burst debug output; dropped when a download starts (a real unit
    /// in XMODEM receive doesn't print debug).
    Debug(Vec<u8>),
    Reboot,
}

pub struct SimTransport {
    name: String,
    index: u32,
    kind: SimBehaviour,
    family: &'static str,
    imei: String,
    iccid: String,
    out: VecDeque<u8>,
    scheduled: Vec<(Instant, SimEvent)>,
    mode: Mode,
    rx: Vec<u8>,
    boot: Instant,
    refresh: Option<(Screen, Instant)>,
    flash: Flash,
    ack_delay: Duration,
    last_received: Vec<u8>,
    /// False after Pull: silent, ignores keys.
    present: bool,
    /// A newly inserted unit ignores keys until then.
    deaf_until: Option<Instant>,
}

impl SimTransport {
    pub fn new(name: &str, index: u32) -> Self {
        let dev = device_for(index);
        let flash = FLASH
            .lock()
            .unwrap()
            .entry(name.to_string())
            .or_default()
            .clone();
        Self {
            name: name.to_string(),
            index,
            kind: dev.behaviour,
            family: dev.model.family(),
            imei: dev.imei.clone(),
            iccid: format!("8944000000000{index:07}"),
            out: VecDeque::new(),
            scheduled: Vec::new(),
            mode: Mode::Idle,
            rx: Vec::new(),
            boot: Instant::now(),
            refresh: None,
            flash,
            // ~1 KiB block "written to flash" per ACK: keeps progress visible.
            ack_delay: Duration::from_millis(15),
            last_received: Vec::new(),
            present: true,
            deaf_until: None,
        }
        .registered()
    }

    /// Mark the port open (unit present) and drop stale pull / insert requests.
    fn registered(self) -> Self {
        CONTROL.lock().unwrap().remove(&self.name);
        PRESENT.lock().unwrap().insert(self.name.clone(), true);
        self
    }

    #[cfg(test)]
    pub fn new_for_test(name: &str) -> Self {
        let mut s = Self::new(name, 1);
        s.ack_delay = Duration::ZERO;
        s
    }

    #[cfg(test)]
    pub fn enter_download_for_test(&mut self) {
        self.mode = Mode::Download(Download {
            data: Vec::new(),
            expected_seq: 1,
            started: true,
            next_c: Instant::now() + Duration::from_secs(3600),
            give_up: Instant::now() + Duration::from_secs(3600),
            pending_ack: None,
        });
    }

    #[cfg(test)]
    pub fn received_for_test(&self) -> Vec<u8> {
        self.last_received.clone()
    }

    fn save_flash(&self) {
        FLASH
            .lock()
            .unwrap()
            .insert(self.name.clone(), self.flash.clone());
    }

    fn emit(&mut self, s: &str) {
        self.out.extend(s.as_bytes());
    }

    fn schedule(&mut self, after: Duration, ev: SimEvent) {
        self.scheduled.push((Instant::now() + after, ev));
    }

    fn uptime(&self) -> u64 {
        self.boot.elapsed().as_secs()
    }

    // ---- time-driven behaviour --------------------------------------------------

    fn tick(&mut self) {
        let controls = CONTROL.lock().unwrap().remove(&self.name);
        for c in controls.into_iter().flatten() {
            match c {
                Control::Pull => self.pull(),
                Control::Insert => self.insert(),
            }
        }

        let now = Instant::now();

        // Scheduled output, in order.
        if !self.scheduled.is_empty() {
            self.scheduled.sort_by_key(|(t, _)| *t);
            while let Some((t, _)) = self.scheduled.first() {
                if *t > now {
                    break;
                }
                let (_, ev) = self.scheduled.remove(0);
                match ev {
                    SimEvent::Out(bytes) | SimEvent::Debug(bytes) => self.out.extend(bytes),
                    SimEvent::Reboot => {
                        self.boot = Instant::now();
                        self.mode = Mode::Idle;
                        self.refresh = None;
                    }
                }
            }
        }

        // Download: send 'C' until the first block, ACK after the "flash write".
        let mut abort_msg = None;
        if let Mode::Download(dl) = &mut self.mode {
            if !dl.started && now >= dl.next_c {
                self.out.push_back(b'C');
                dl.next_c = now + Duration::from_secs(1);
            }
            if let Some(t) = dl.pending_ack
                && now >= t
            {
                self.out.push_back(ACK);
                dl.pending_ack = None;
            }
            if !dl.started && now >= dl.give_up {
                abort_msg = Some("\r\nDownload timeout\r\n");
            }
        }
        if let Some(msg) = abort_msg {
            self.mode = Mode::Menu;
            self.emit(msg);
        }

        // ML30: installs on its own after 10 s without Ctrl X.
        let install_due =
            matches!(&self.mode, Mode::AwaitCtrlX { deadline, .. } if now >= *deadline);
        if install_due {
            self.install_firmware_after_confirm();
        }

        // Live screens.
        if let Some((screen, next)) = self.refresh
            && now >= next
        {
            let period = match screen {
                Screen::Status => Duration::from_secs(1),
                Screen::Production => Duration::from_secs(2),
            };
            self.refresh = Some((screen, now + period));
            match screen {
                Screen::Status => self.draw_status(),
                Screen::Production => self.draw_production(),
            }
        }
    }

    // ---- pull / insert ----------------------------------------------------------

    fn pull(&mut self) {
        self.present = false;
        self.out.clear();
        self.scheduled.clear();
        self.refresh = None;
        self.mode = Mode::Idle;
        self.rx.clear();
        self.deaf_until = None;
    }

    /// A new unit: random IMEI, factory flash, power-on debug burst.
    fn insert(&mut self) {
        self.pull();
        self.present = true;
        self.imei = random_imei();
        self.flash = Flash::default();
        self.save_flash();
        let now = Instant::now();
        self.boot = now;
        self.deaf_until = Some(now + INSERT_DEAF);
        self.schedule_boot_burst();
    }

    /// About 30 s of debug lines, like a real unit getting power: IMEI early,
    /// gaps of up to 7 s (longer than the default 5 s auto stage silence).
    fn schedule_boot_burst(&mut self) {
        let lines: [(u64, String); 17] = [
            (0, "Debug on PORTA!!!".into()),
            (100, format!("Hello from {} init...", self.family)),
            (300, "Supply is 24.68, state In 24v Range".into()),
            (500, "DFU: No new Firmware".into()),
            (1_000, "EG91x: Modem boot".into()),
            (2_000, "SIM: PIN OK".into()),
            (2_500, "Quectel: Requesting IMEI".into()),
            (2_600, format!("IMEI: {}", self.imei)),
            (3_000, "APN: Correct APN in use".into()),
            (9_500, "GSM: New net: 23415".into()),
            (10_000, format!("MY IP: 10.24.10.{}", self.index)),
            (10_500, "GSM: GPRS ready ConnID 1 open pending".into()),
            (17_500, "GSM: ConnID 1 ready".into()),
            (18_000, " CT_TRY_LOGON".into()),
            (24_000, "Logged on MDLC...got NEW time".into()),
            (24_500, "modem: No asset change".into()),
            (30_000, "FillCRCBlock type 0x53, size 4".into()),
        ];
        let start = chrono::Local::now();
        for (ms, text) in lines {
            let stamp =
                (start + chrono::Duration::milliseconds(ms as i64)).format("%d/%m/%y,%H:%M:%S");
            self.schedule(
                Duration::from_millis(ms),
                SimEvent::Debug(format!("{stamp} {text}\r\n").into_bytes()),
            );
        }
    }

    // ---- key handling -----------------------------------------------------------

    fn on_byte(&mut self, b: u8) {
        if self.kind == SimBehaviour::Unresponsive || !self.present {
            return;
        }
        if self.deaf_until.is_some_and(|t| Instant::now() < t) {
            return;
        }
        if matches!(self.mode, Mode::Download(_)) {
            self.on_download_byte(b);
            return;
        }
        if let Mode::AwaitCtrlX { .. } = self.mode {
            match b {
                CTRL_X => self.install_firmware_after_confirm(),
                ESC => {
                    self.mode = Mode::Idle;
                    self.emit("\r\nAbort: install cancelled by Esc\r\n");
                }
                _ => {}
            }
            return;
        }
        if b == ESC {
            self.refresh = None;
            self.mode = Mode::Menu;
            self.draw_main_menu();
            return;
        }
        if matches!(self.mode, Mode::Menu) {
            match b {
                b'3' => self.draw_config(),
                b'4' => {
                    self.draw_status();
                    self.refresh = Some((Screen::Status, Instant::now() + Duration::from_secs(1)));
                }
                b'6' => self.start_download(),
                b'f' => {
                    self.draw_production();
                    self.refresh =
                        Some((Screen::Production, Instant::now() + Duration::from_secs(2)));
                }
                b'g' => self.draw_sysinfo(),
                b'9' => {
                    self.mode = Mode::Advanced(Vec::new());
                    self.draw_advanced();
                }
                _ => {}
            }
            return;
        }
        let advanced_keys = if let Mode::Advanced(keys) = &mut self.mode {
            keys.push(b);
            Some(keys.clone())
        } else {
            None
        };
        if let Some(keys) = advanced_keys {
            self.on_advanced(&keys);
        }
    }

    fn on_advanced(&mut self, keys: &[u8]) {
        let done = |s: &mut Self, msg: &str| {
            s.emit(msg);
            s.mode = Mode::Menu;
        };
        match keys {
            b"hy" => {
                self.flash.host_ip = "0.0.0.0".into();
                self.flash.personality_ver = None;
                self.flash.config_text = None;
                self.save_flash();
                done(self, "\r\nConfig erased\r\n");
            }
            b"iy" => done(self, "\r\nReports erased\r\n"),
            b"jy" => done(self, "\r\nDataStore erased\r\n"),
            b"ka" => done(self, "\r\nBlockStore erased\r\n"),
            b"kb" => done(self, "\r\nDebugs erased\r\n"),
            b"vy" => {
                self.flash = Flash::default();
                self.save_flash();
                done(self, "\r\nFactory reset\r\n");
                self.reboot_after(Duration::from_secs(2));
            }
            b"l" => {
                done(self, "\r\nResetting...\r\n");
                self.reboot_after(Duration::from_secs(2));
            }
            [b'd', b'w', b'b', 0x01] => done(self, "\r\nBT name reset\r\n"),
            b"h" | b"i" | b"j" | b"k" | b"v" | b"d" | b"dw" | b"dwb" => {}
            _ => done(self, "\r\nUnknown option\r\n"),
        }
    }

    fn reboot_after(&mut self, after: Duration) {
        let banner = format!(
            "\r\n01/01/00,00:00:00 Hello from {} init...\r\nDebug on PORTA\r\n",
            self.family
        );
        self.schedule(after, SimEvent::Out(banner.into_bytes()));
        self.schedule(after, SimEvent::Reboot);
    }

    // ---- XMODEM receiver --------------------------------------------------------

    fn start_download(&mut self) {
        self.scheduled
            .retain(|(_, ev)| !matches!(ev, SimEvent::Debug(_)));
        self.emit("\x1b[2J\r\t\t\tDownload\r\r\n\r\n\nFirmware or Config via  1K Xmodem:\r\n");
        let now = Instant::now();
        self.mode = Mode::Download(Download {
            data: Vec::new(),
            expected_seq: 1,
            started: false,
            next_c: now + Duration::from_millis(300),
            give_up: now + Duration::from_secs(60),
            pending_ack: None,
        });
    }

    fn on_download_byte(&mut self, b: u8) {
        self.rx.push(b);
        loop {
            let Some(&head) = self.rx.first() else { return };
            match head {
                STX | SOH => {
                    let size = if head == STX { 1024 } else { 128 };
                    let total = 3 + size + 2;
                    if self.rx.len() < total {
                        return;
                    }
                    let packet: Vec<u8> = self.rx.drain(..total).collect();
                    self.on_packet(&packet, size);
                }
                EOT => {
                    self.rx.drain(..1);
                    self.out.push_back(ACK);
                    self.finish_download();
                    return;
                }
                CAN => {
                    self.rx.clear();
                    self.mode = Mode::Menu;
                    self.emit("\r\nDownload cancelled\r\n");
                    return;
                }
                ESC => {
                    let started = matches!(&self.mode, Mode::Download(d) if d.started);
                    self.rx.drain(..1);
                    if !started {
                        self.rx.clear();
                        self.mode = Mode::Menu;
                        self.draw_main_menu();
                        return;
                    }
                }
                _ => {
                    self.rx.drain(..1);
                }
            }
        }
    }

    fn on_packet(&mut self, p: &[u8], size: usize) {
        let ack_delay = self.ack_delay;
        let Mode::Download(dl) = &mut self.mode else {
            return;
        };
        let seq = p[1];
        let ok_seq = p[2] == 255 - seq;
        let data = &p[3..3 + size];
        let crc = ((p[3 + size] as u16) << 8) | p[4 + size] as u16;
        if !ok_seq || crc != xmodem::crc16(data) {
            self.out.push_back(NAK);
            return;
        }
        if seq == dl.expected_seq {
            dl.data.extend_from_slice(data);
            dl.expected_seq = dl.expected_seq.wrapping_add(1);
            dl.started = true;
            if ack_delay.is_zero() {
                self.out.push_back(ACK);
            } else {
                dl.pending_ack = Some(Instant::now() + ack_delay);
            }
        } else if seq == dl.expected_seq.wrapping_sub(1) {
            self.out.push_back(ACK); // duplicate
        } else {
            self.out.push_back(NAK);
        }
    }

    fn finish_download(&mut self) {
        let Mode::Download(dl) = std::mem::replace(&mut self.mode, Mode::Idle) else {
            return;
        };
        let mut payload = dl.data;
        let padded = payload.len();
        while payload.last() == Some(&PAD) {
            payload.pop();
        }
        self.last_received = payload.clone();

        let text = String::from_utf8_lossy(&payload);
        let trimmed = text.trim_start_matches('\u{feff}').trim_start();
        if trimmed.starts_with("CONFIG") {
            let info = personality::parse_text(&text);
            if let Some(ip) = info.server_ips.first() {
                self.flash.host_ip = ip.clone();
            }
            self.flash.personality_ver = info.personality_ver;
            self.flash.config_text = Some(text.to_string());
            self.save_flash();
            self.emit(&format!("PI: Config received, {} bytes\r\n", payload.len()));
            self.reboot_after(Duration::from_millis(1500));
            return;
        }

        let version = find_version(&payload).unwrap_or_else(|| self.flash.fw_version.clone());
        let size = payload.len();
        if self.kind == SimBehaviour::NeedsCtrlX {
            self.emit(&format!(
                "Firmware: V {version} Size={size} replacing..\r\n10 secs to press 'Esc' and quit serial download and fake OTA. 'Ctrl X' to stop waiting...\r\n"
            ));
            self.mode = Mode::AwaitCtrlX {
                deadline: Instant::now() + Duration::from_secs(10),
                version,
                size,
            };
        } else {
            self.emit(&format!(
                "PI: New firmware ver {version}\r\nPI: Image size {size} downloaded {padded}\r\n"
            ));
            self.flash.fw_version = version;
            self.flash.fw_size = size;
            self.save_flash();
            self.reboot_after(Duration::from_secs(3));
        }
    }

    fn install_firmware_after_confirm(&mut self) {
        let Mode::AwaitCtrlX { version, size, .. } = std::mem::replace(&mut self.mode, Mode::Idle)
        else {
            return;
        };
        self.emit(&format!(
            "size {size}, calc crc 0x96c0, img crc 0x96c0\r\nCRC OK, Writing firmware.........."
        ));
        self.flash.fw_version = version;
        self.flash.fw_size = size;
        self.save_flash();
        self.reboot_after(Duration::from_secs(3));
    }

    // ---- screens ------------------------------------------------------------------

    fn draw_main_menu(&mut self) {
        self.emit(concat!(
            "\x1b[2J\r\t\t\tMain Menu\r\r\n\r\n\n",
            "\t\t  1 - Debugs\r\n",
            "\t\t  2 - Logs\r\n",
            "\t\t  3 - View Config\r\n",
            "\t\t  4 - Status Screen\r\n",
            "\t\t  5 - Configure\r\n",
            "\t\t  6 - Download\r\n",
            "\t\t  7 - Telematic Event Data\r\n",
            "\t\t  8 - Telematic Summary Data\r\n",
            "\t\t  9 - Advanced Menu\r\n",
            "\t\t  b - Performance Counters Screen\r\n",
            "\t\t  c - Commissioning Menu\r\n",
            "\t\t  f - Production Test Screen\r\n",
            "\t\t  g - System Info Screen\r\n",
            "\r\n\r\n Enter option >"
        ));
    }

    fn draw_advanced(&mut self) {
        self.emit(concat!(
            "\x1b[2J\r\t\t\tAdvanced Menu\r\r\n\r\n",
            "\t\t  d - Bluetooth\r\n",
            "\t\t  h - Erase Config\r\n",
            "\t\t  i - Erase Reports\r\n",
            "\t\t  j - Erase DataStore\r\n",
            "\t\t  k - Erase Block/Debug store\r\n",
            "\t\t  l - Immediate Reset\r\n",
            "\t\t  v - Factory Reset\r\n",
            "\r\n Enter option >"
        ));
    }

    fn link_state(&self) -> (&'static str, &'static str, &'static str) {
        let t = self.uptime();
        let gprs = if t < 8 { "Trying" } else { "Connected" };
        let srvr = if t < 12 || self.kind == SimBehaviour::NoServer {
            "Not Connected"
        } else {
            "Connected"
        };
        let gps = if t < 6 || self.kind == SimBehaviour::NoGps {
            "FALSE"
        } else {
            "TRUE"
        };
        (gprs, srvr, gps)
    }

    /// Status screen, laid out like a real MTU4 capture
    /// (Multi-ML-1.0/playground/info.txt): 28 lines, one `\r\n` each, no
    /// blank line between rows. Redrawn every second while it is open.
    fn draw_status(&mut self) {
        let (gprs, srvr, gps) = self.link_state();
        let t = self.uptime();
        let now = chrono::Local::now().format("%d/%m/%y,%H:%M:%S");
        let sig = if gprs == "Connected" {
            "18 = 58 Percent"
        } else {
            "255 = 0 Percent"
        };
        let srvr = if srvr == "Connected" {
            "Connected    "
        } else {
            "Not Connected "
        };
        let sats = if gps == "TRUE" { 8 } else { 0 };
        let bt_tail = &self.imei[self.imei.len().saturating_sub(6)..];
        let s = format!(
            "\x1b[2J\r\t\t\tStatus Screen\r\n\
\r\n\
{fam} Time\t:{now} \tUptime: {h:02}:{m:02}:{s:02}\r\n\
IMEI\t\t:{imei}\tSimulated modem: SIM{idx}\r\n\
Ver\t\t:{ver}\tcrc 0x96c0 size:{size}\r\n\
Sig Q\t\t:{sig} \r\n\
GPRS\t\t:{gprs}\r\n\
IP\t\t:10.24.10.{idx}\r\n\
IMSI\t\t:20404718021{idx:04}\r\n\
ICCID\t\t:{iccid}\r\n\
SRVR\t\t:{ip}\t\t{srvr}\t5432\r\n\
Power Retain\t:7200\tSleep: 43200=0\tRe-try: 6 \r\n\
VIN\t\t:                 \tDriverId :Unknown\r\n\
VRN\t\t:               \r\n\
\r\n\
GPSVer\t\t:HW:00040007\tSW:7.03 (45969)\r\n\
Latitude\t: 53.03206634\tPower\t\t:On (24.79v)\r\n\
Longitude\t: -1.46555531\tIgnition\t:On\r\n\
GPSFix\t\t:{gps} FC 25  \tCh1 'Camera'\t:Low\t(DPD)\r\n\
Num Sats\t:{sats}\t\tCh2 'Unknown'\t:High\t(DPU)\r\n\
Speed\t\t:  0.385215\tCh3 'Unknown'\t:High\t(DPU)\r\n\
Course\t\t:  0.000000\tCh4 'PTO'\t:High\t(DPU)\r\n\
Distance\t:0000010301\tShut Down\t:7200s\r\n\
GPS Antenna\t:0\t\tBatt Capacity\t:unknown (3.78v)\r\n\
GPS err (fHacc)\t:6.50\t\tCharge State\t:Fault\r\n\
GPS AvCNO\t:22.54\t\tBT name\t\t:{fam}-{bt_tail}\r\n\
GPS err (HDOP)\t:0.96\r\n\
Commissioning field: \r\n",
            fam = self.family,
            h = t / 3600,
            m = (t / 60) % 60,
            s = t % 60,
            imei = self.imei,
            idx = self.index,
            ver = self.flash.fw_version,
            size = self.flash.fw_size,
            iccid = self.iccid,
            ip = self.flash.host_ip,
        );
        self.emit(&s);
    }

    fn draw_production(&mut self) {
        let (gprs, srvr, gps) = self.link_state();
        let s = format!(
            "\x1b[2J\r\t\t\tProduction Test Screen\r\r\n\r\n\
FW Version\t: {ver}\r\n\
IMEI\t\t: {imei}\r\n\
ICCID\t\t: {iccid}\r\n\
SRVR\t\t: {ip}\t\t{srvr}\r\n\
GPRS\t\t: {gprs}\r\n\
GPS Fix\t\t: {gps}\r\n\
\r\n(simulated layout)\r\n",
            ver = self.flash.fw_version,
            imei = self.imei,
            iccid = self.iccid,
            ip = self.flash.host_ip,
        );
        self.emit(&s);
    }

    fn draw_config(&mut self) {
        let mut s = String::from("\x1b[2J\r\t\t\tView Config\r\r\n\r\n\nCONFIG\r\n\r\n");
        match &self.flash.config_text {
            Some(text) => {
                for line in text
                    .lines()
                    .skip_while(|l| l.trim().is_empty() || l.trim() == "CONFIG")
                {
                    s.push_str(line.trim_end_matches('\r'));
                    s.push_str("\r\n");
                }
            }
            None => {
                s.push_str(&format!(
                    "HostIP              {}\r\nHostPort            5432\r\nAPN                 simulated.apn\r\n",
                    self.flash.host_ip
                ));
            }
        }
        self.emit(&s);
    }

    fn draw_sysinfo(&mut self) {
        let s = format!(
            "\x1b[2J\r\t\t\tSystem Info Screen\r\r\n\r\n\
Model\t\t: {fam} (simulated)\r\n\
Firmware\t: {ver}\r\n\
Personality\t: {pv}\r\n\
Port\t\t: {name}\r\n",
            fam = self.family,
            ver = self.flash.fw_version,
            pv = self.flash.personality_ver.as_deref().unwrap_or("-"),
            name = self.name,
        );
        self.emit(&s);
    }
}

/// First `a.b.c[.d…]` version-looking string in a binary image (sim parity).
fn find_version(data: &[u8]) -> Option<String> {
    static RE: LazyLock<regex::bytes::Regex> =
        LazyLock::new(|| regex::bytes::Regex::new(r"[0-9]+(?:\.[0-9]+){2,}").unwrap());
    for m in RE.find_iter(data) {
        let before = m.start().checked_sub(1).map(|i| data[i]);
        let after = data.get(m.end()).copied();
        let bad = |c: Option<u8>| matches!(c, Some(c) if c.is_ascii_digit() || c == b'.');
        if !bad(before) && !bad(after) {
            return Some(String::from_utf8_lossy(m.as_bytes()).into_owned());
        }
    }
    None
}

impl Drop for SimTransport {
    fn drop(&mut self) {
        PRESENT.lock().unwrap().remove(&self.name);
        CONTROL.lock().unwrap().remove(&self.name);
    }
}

impl Transport for SimTransport {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        let deadline = Instant::now() + timeout;
        loop {
            self.tick();
            if !self.out.is_empty() {
                let n = buf.len().min(self.out.len());
                for (i, b) in self.out.drain(..n).enumerate() {
                    buf[i] = b;
                }
                return Ok(n);
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(0);
            }
            std::thread::sleep((deadline - now).min(Duration::from_millis(2)));
        }
    }

    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        for &b in data {
            self.on_byte(b);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(sim: &mut SimTransport, wait: Duration) -> String {
        let mut out = Vec::new();
        let deadline = Instant::now() + wait;
        let mut buf = [0u8; 4096];
        while Instant::now() < deadline {
            let n = sim.read(&mut buf, Duration::from_millis(10)).unwrap();
            out.extend_from_slice(&buf[..n]);
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn draws_main_menu_on_escape() {
        let mut sim = SimTransport::new_for_test("SIMT1");
        sim.write_all(&[ESC]).unwrap();
        assert!(drain(&mut sim, Duration::from_millis(30)).contains("Main Menu"));
    }

    #[test]
    fn unresponsive_unit_stays_silent() {
        let mut sim = SimTransport::new("SIMT4", 4);
        sim.write_all(&[ESC]).unwrap();
        assert!(drain(&mut sim, Duration::from_millis(30)).is_empty());
    }

    #[test]
    fn luhn_and_random_imei() {
        // Well-known example IMEI 49015420323751-8.
        assert_eq!(luhn_check_digit("49015420323751"), 8);
        for _ in 0..50 {
            let imei = random_imei();
            assert!(valid_imei(&imei), "{imei}");
            assert!(imei.starts_with("35"));
            assert_eq!(luhn_check_digit(&imei[..14]), imei.as_bytes()[14] - b'0');
        }
        assert_ne!(random_imei(), random_imei());
    }

    #[test]
    fn configured_device_sets_type_behaviour_and_imei() {
        // Id 77 is not used by any other test (they rely on the legacy fallback).
        configure(&[SimDevice {
            id: 77,
            model: SimModel::Ml30,
            behaviour: SimBehaviour::Normal,
            imei: "351234567890128".into(),
        }]);
        let mut sim = SimTransport::new("SIM77", 77);
        assert_eq!(sim.family, "MTU4");
        assert_eq!(sim.kind, SimBehaviour::Normal);
        sim.write_all(&[ESC, b'4']).unwrap();
        let out = drain(&mut sim, Duration::from_millis(60));
        assert!(out.contains("351234567890128"), "{out}");
        assert!(out.contains("MTU4-890128"), "{out}");
        // Unconfigured ids keep the original layout.
        assert_eq!(
            SimTransport::new("SIM4", 4).kind,
            SimBehaviour::Unresponsive
        );
    }

    #[test]
    fn pulled_unit_is_silent_and_inserted_unit_boots_with_new_imei() {
        let mut sim = SimTransport::new_for_test("SIMT5");
        let old_imei = sim.imei.clone();
        assert!(unit_present("SIMT5"));
        pull_unit("SIMT5").unwrap();
        assert!(!unit_present("SIMT5"));
        sim.write_all(&[ESC]).unwrap(); // not seen yet: the pull lands on the next read
        let _ = drain(&mut sim, Duration::from_millis(30));
        sim.write_all(&[ESC]).unwrap();
        assert!(drain(&mut sim, Duration::from_millis(30)).is_empty());

        insert_unit("SIMT5").unwrap();
        let boot = drain(&mut sim, Duration::from_millis(150));
        assert!(boot.contains("Debug on PORTA"), "{boot}");
        assert_ne!(sim.imei, old_imei);
        // Deaf for the first seconds after power-on.
        sim.write_all(&[ESC]).unwrap();
        assert!(!drain(&mut sim, Duration::from_millis(30)).contains("Main Menu"));
        sim.deaf_until = None;
        sim.write_all(&[ESC, b'4']).unwrap();
        let status = drain(&mut sim, Duration::from_millis(60));
        assert!(status.contains(&sim.imei.clone()), "{status}");
        // Not connected: refused.
        assert!(pull_unit("SIMT-none").is_err());
        drop(sim);
        assert!(insert_unit("SIMT5").is_err());
    }

    #[test]
    fn no_server_and_no_gps_units_never_get_there() {
        configure(&[
            SimDevice {
                id: 78,
                model: SimModel::Sg14,
                behaviour: SimBehaviour::NoServer,
                imei: "351234567890136".into(),
            },
            SimDevice {
                id: 79,
                model: SimModel::Sg14,
                behaviour: SimBehaviour::NoGps,
                imei: "351234567890144".into(),
            },
        ]);
        // Long after boot: everyone else would be connected with a fix.
        let mut no_server = SimTransport::new("SIM78", 78);
        no_server.boot = Instant::now() - Duration::from_secs(60);
        assert_eq!(
            no_server.link_state(),
            ("Connected", "Not Connected", "TRUE")
        );
        let mut no_gps = SimTransport::new("SIM79", 79);
        no_gps.boot = Instant::now() - Duration::from_secs(60);
        assert_eq!(no_gps.link_state(), ("Connected", "Connected", "FALSE"));
    }

    #[test]
    fn finds_version_in_image() {
        assert_eq!(
            find_version(b"\x00\x01SG14 V 24.5.2.1\x00"),
            Some("24.5.2.1".into())
        );
        assert_eq!(find_version(b"no version 1.2 here"), None);
    }
}
