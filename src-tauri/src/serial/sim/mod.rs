//! Built-in simulated units (`SIMn` ports).
//!
//! Started as a Rust port of `Multi-ML-1.0/playground/ml_sim/sim_device.py`;
//! since 1.5 it follows real dev-log captures of real units
//! (`docs/example_logs/`, compared in `docs/simulator-review.md`). It runs
//! in-process behind the [`Transport`] trait so the full app — connect, alive
//! check, erase, XMODEM, install checker, tracker, auto stage — can be
//! exercised without hardware.
//!
//! Each `SIMn` port is configured in Settings → Dev (see
//! `docs/building/05-simulator.md`): a device type (family texts and timings,
//! [`profile`]), a behaviour and an IMEI. Behaviours:
//! * `Normal`       – standard unit.
//! * `NeedsCtrlX`   – ML30-3.17-like: after a firmware download it waits for
//!   `Ctrl X` (or 10 s) before installing; `Esc` aborts the install.
//! * `Unresponsive` – models a low-voltage unit: never draws a menu.
//! * `NoServer`     – GPRS connects but the server never does (`Not Connected`).
//! * `NoGps`        – never gets a GPS fix (`GPSFix FALSE`, 0 satellites).
//! * `OnBattery`    – asleep when the port opens, wakes a
//!   few seconds after the first key, shuts GPRS down and sleeps again after
//!   a minute without keys.
//!
//! What real units do and the sim copies: every (re)boot prints a boot log
//! with `dd/mm/yy,hh:mm:ss` stamps and the unit ignores keys until
//! `Starting Main Loop`; boot chatter stops once a key opens a menu; firmware
//! installs take 16–30 s (family-specific); the network comes up over
//! 12–60 s with fields blank until known.
//!
//! Timings are realistic milliseconds scaled by the simulator speed
//! ([`set_speed`]: Realistic × 1, Fast × 0.2; unit tests × 0.02). The
//! *Insert new unit* debug burst is always real-time: auto stage's silence
//! detection is what it exists to test.
//!
//! The settings list is pushed here with [`configure`]. A port that isn't
//! configured (tests) falls back to the original fixed layout: `SIM2` needs
//! Ctrl X, `SIM4` is unresponsive, the rest are standard SG14s.
//!
//! DVR: every family has the DVR Commissioning screen (`ESC 9 e o`). After a
//! boot the DVR follows the timeline of the real bench logs
//! (`docs/example_logs/dvr_test_*`, see [`SimTransport::dvr_state`]):
//! identified at ~33 s, `Connected` at ~36 s, storage then (4000GB ~107 s
//! later), cameras' UIDs and models one by one, all cameras OK by ~100 s. The
//! device's [`SimDvr`] option can make one camera fault or leave the DVR out;
//! [`SimStorage`] picks the drive size or none.
//!
//! DVR firmware update: a pushed `.deb` (an `ar` archive) is stored and the
//! unit restarts, like a real tracker. `ESC 9 e u` opens the DVR Firmware
//! Update screen, which follows the real state sequence (0 no package, 1
//! validating, 3 stored, `u` → 5 waiting for the DVR → 7/8 sending at
//! ~6 KB/s → 9 DVR validating → 10 sent; `c` resets). A DVR that isn't
//! connected never answers (state 5 forever, like the failed bench run).
//! Every simulated unit starts with a package stored (version
//! [`profile::DVR_FW_UPDATE`]), so `9 e u` shows state 3 straight away. On
//! state 10 the DVR reboots (its timeline restarts) and then reports the
//! package's `Version:` (from its control file, else [`profile::DVR_FW_UPDATE`]).
//!
//! Bench power: switching the simulated supply (`SIMPSU`) ON / OFF powers
//! the simulated mains units ([`set_bench_power`]): OFF goes silent, ON
//! cold-boots them, so a power cycle looks like the real bench.
//!
//! Persistent "flash" (firmware, server IP, personality, root key) is kept per
//! port for the lifetime of the app, so reconnecting shows staged values. The
//! Production Test Screen layout is **invented** (no capture exists yet).

mod profile;

use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use self::profile::{BootInfo, BootKind, CamSim, DvrSim, FirmwareInstall, Gprs, StatusInfo};
use super::transport::Transport;
use crate::parsing::{dvr_update, personality};
use crate::protocol::xmodem::{self, ACK, CAN, EOT, NAK, PAD, SOH, STX};

const ESC: u8 = 0x1B;
const CTRL_X: u8 = 0x18;

/// Most simulated devices at once.
pub const MAX_DEVICES: usize = 16;

/// Device type: family texts, menus, status layout and timings ([`profile`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SimModel {
    Sg14,
    Ml12,
    Sg301,
    Ml30,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SimBehaviour {
    Normal,
    NeedsCtrlX,
    Unresponsive,
    NoServer,
    NoGps,
    OnBattery,
}

/// The simulated unit's DVR (Settings → Dev, per device).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SimDvr {
    /// DVR with four IP cameras that come up after each boot.
    #[default]
    Fitted,
    /// As `Fitted`, but the Right camera stays at `01`/`02` (fault 200).
    CameraFault,
    /// No DVR: the screen draws without `Connected` and with no cameras.
    None,
}

/// The simulated DVR's storage drive (Settings → Dev, per device).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SimStorage {
    /// `1000GB`, reported as the DVR connects.
    #[default]
    Gb1000,
    /// `4000GB`, reported about 107 s after it connects (as on the bench).
    Gb4000,
    /// Never reported (`Not reported by DVR`): the production check fails.
    None,
}

/// Simulated bench supply output (`SIMPSU`) and a change counter. `None`
/// until it is first switched: units are powered.
static BENCH_POWER: Mutex<(Option<bool>, u64)> = Mutex::new((None, 0));

/// The simulated supply switched its output: mains units power down / boot.
// Only called by the simulated supply outside unit tests.
#[cfg_attr(test, allow(dead_code))]
pub fn set_bench_power(on: bool) {
    let mut p = BENCH_POWER.lock().unwrap();
    if p.0 != Some(on) {
        *p = (Some(on), p.1 + 1);
    }
}

fn bench_power() -> (Option<bool>, u64) {
    *BENCH_POWER.lock().unwrap()
}

/// How fast simulated units run (Settings → Dev).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SimSpeed {
    /// Real-unit timings (XMODEM at wire speed, 16–30 s installs, …).
    #[default]
    Realistic,
    /// Every wait × 0.2.
    Fast,
}

impl SimSpeed {
    fn scale(self) -> f64 {
        match self {
            SimSpeed::Realistic => 1.0,
            SimSpeed::Fast => 0.2,
        }
    }
}

/// Current time scale. Unit tests run the same sequences at × 0.02.
static SCALE: Mutex<f64> = Mutex::new(if cfg!(test) { 0.02 } else { 1.0 });

/// Set the simulator speed; applies to ports opened from now on.
pub fn set_speed(speed: SimSpeed) {
    *SCALE.lock().unwrap() = speed.scale();
}

/// One simulated unit, port `SIM{id}`. Persisted in settings.json.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimDevice {
    pub id: u32,
    pub model: SimModel,
    pub behaviour: SimBehaviour,
    pub imei: String,
    /// Older settings files have no DVR option: fitted.
    #[serde(default)]
    pub dvr: SimDvr,
    /// The DVR's storage drive (older settings files: 1000GB).
    #[serde(default)]
    pub dvr_storage: SimStorage,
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
            dvr: SimDvr::Fitted,
            dvr_storage: SimStorage::Gb1000,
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

/// Tests: add one device without replacing the list (tests run in parallel).
#[cfg(test)]
pub fn add_for_test(device: SimDevice) {
    forget(&device.port());
    DEVICES.lock().unwrap().insert(device.id, device);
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
        SimBehaviour::OnBattery => " · on battery (sleeps)",
    };
    let mut b = match d.dvr {
        SimDvr::Fitted => b.to_string(),
        SimDvr::CameraFault => format!("{b} · DVR camera fault"),
        SimDvr::None => format!("{b} · no DVR"),
    };
    if d.dvr != SimDvr::None {
        match d.dvr_storage {
            SimStorage::Gb1000 => {}
            SimStorage::Gb4000 => b.push_str(" · DVR 4000GB"),
            SimStorage::None => b.push_str(" · DVR no storage"),
        }
    }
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
    /// Family the flash belongs to: a type change in Settings starts fresh.
    model: SimModel,
    fw_version: String,
    fw_size: usize,
    fw_crc: u16,
    host_ip: String,
    personality_ver: Option<String>,
    config_text: Option<String>,
    /// `Root Key Hash`, set by a certificate push.
    root_key: Option<String>,
    /// The DVR's `F/W Version` (the DVR is part of the bench unit).
    dvr_fw: String,
    /// A stored DVR package: its version and size.
    dvr_package: Option<(String, usize)>,
}

impl Flash {
    fn factory(model: SimModel) -> Self {
        let (ver, size, crc) = model.factory_firmware();
        Self {
            model,
            fw_version: ver.into(),
            fw_size: size,
            fw_crc: crc,
            host_ip: "172.17.144.97".into(),
            personality_ver: None,
            config_text: None,
            root_key: None,
            dvr_fw: profile::DVR_FW.into(),
            // Units leave the factory with a DVR package already stored, so
            // `9 e u` opens at state 3 without a push first.
            dvr_package: Some((profile::DVR_FW_UPDATE.into(), profile::DVR_PACKAGE_SIZE)),
        }
    }
}

static FLASH: LazyLock<Mutex<HashMap<String, Flash>>> = LazyLock::new(Default::default);

/// A non-`CONFIG` image this small with no version string is a certificate.
const CERT_MAX: usize = 8 * 1024;

/// A unit that is already running when the port opens has been up this long.
const ALREADY_UP: Duration = Duration::from_secs(300);

/// Battery only: no keys for this long → GPRS shuts down / the unit sleeps
/// (realistic ms).
const BATTERY_GPRS_OFF_MS: u64 = 33_000;
const BATTERY_SLEEP_MS: u64 = 60_000;
/// Battery only: from the first key to the wake-up boot.
const WAKE_MS: u64 = 6_000;
/// How often the sim prints a bare `GETVER,F`: noise the app must tolerate.
/// Nothing in the app may rely on it.
const GETVER_EVERY_MS: u64 = 10_000;
/// DVR after a boot (realistic ms, from `docs/example_logs/dvr_test_3`):
/// type / MAC / F/W read, cameras detected without UIDs; then `Connected`.
const DVR_IDENTIFY_MS: u64 = 33_000;
const DVR_CONNECT_MS: u64 = 36_000;
/// Battery: `Fault/Standby` until it starts charging; +25 mV per step.
const DVR_CHARGING_MS: u64 = 41_000;
const DVR_BATTERY_STEP_MS: u64 = 180_000;
/// 4000GB drives were reported this long after `Connected` (1000GB at once).
const DVR_STORAGE_4TB_MS: u64 = 107_000;
/// Blank analog hub line from identification until this long after boot.
const DVR_HUB_BLANK_UNTIL_MS: u64 = 280_000;
/// Per camera (Front, Right, Rear, Left): STATUS 01 at, UID read at, full
/// model at, OK (03/00) at. Test 3 / test 2 timings, all ending OK.
const DVR_CAMERA_TIMES: [(u64, u64, u64, u64); 4] = [
    (68_000, 65_000, 65_000, 78_000),
    (51_000, 55_000, 60_000, 100_000),
    (46_000, 44_000, 44_000, 92_000),
    (51_000, 55_000, 60_000, 100_000),
];
/// Camera-fault option: the Right camera never reaches 03 and reports ERR 02
/// (fault 200) from this point, like test 1's Front camera.
const DVR_CAMERA_ERR_MS: u64 = 120_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Status,
    Production,
    Dvr,
    DvrUpdate,
}

/// Bytes a second the tracker sends a package to the DVR (488688 B in 84 s).
const DVR_SEND_RATE: u64 = 5_800;

/// The DVR Firmware Update state machine (runs whatever screen is showing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DvrUpdateSim {
    state: u32,
    /// When `state` was entered.
    since: Instant,
}

enum Mode {
    /// After boot: prints debug output, ignores every key but ESC.
    Idle,
    Menu,
    Advanced(Vec<u8>),
    Download(Download),
    AwaitCtrlX {
        deadline: Instant,
        version: String,
        size: usize,
        crc: u16,
    },
    /// On the DVR Commissioning screen: its action keys are not simulated
    /// (they are live DVR commands on a real unit); ESC leaves.
    Dvr,
    /// On the DVR Firmware Update screen: `u` and `c` work; ESC leaves.
    DvrUpdate,
    /// Battery unit asleep. The first key starts the wake-up.
    Asleep {
        waking: bool,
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
    /// Debug output; dropped when a menu opens or a download starts (real
    /// units stop their debug chatter then).
    Debug(Vec<u8>),
    Boot(BootKind),
    /// Redraw the main menu (after an erase), if still at the menu.
    MainMenu,
}

/// Link state at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Link {
    sim_ready: bool,
    bt_ready: bool,
    sats: u32,
    fix_count: u32,
    gprs: Gprs,
    server: bool,
    gps_fix: bool,
}

pub struct SimTransport {
    name: String,
    kind: SimBehaviour,
    model: SimModel,
    imei: String,
    iccid: String,
    imsi: String,
    ip: String,
    out: VecDeque<u8>,
    scheduled: Vec<(Instant, SimEvent)>,
    mode: Mode,
    rx: Vec<u8>,
    boot: Instant,
    /// Last key received or boot (battery shutdown countdown).
    last_activity: Instant,
    refresh: Option<(Screen, Instant)>,
    flash: Flash,
    /// Time scale for this port (see [`set_speed`]).
    scale: f64,
    ack_delay: Duration,
    last_received: Vec<u8>,
    /// False after Pull: silent, ignores keys.
    present: bool,
    /// Booting / installing: keys are ignored until then.
    deaf_until: Option<Instant>,
    /// Next stray `GETVER,F`.
    next_noise: Option<Instant>,
    dvr: SimDvr,
    dvr_storage: SimStorage,
    /// Last [`bench_power`] change this unit has followed.
    power_gen: u64,
    /// The DVR rebooted after a firmware update: its timeline restarts here.
    dvr_boot: Option<Instant>,
    dvr_update: Option<DvrUpdateSim>,
}

impl SimTransport {
    pub fn new(name: &str, index: u32) -> Self {
        let dev = device_for(index);
        let flash = {
            let mut map = FLASH.lock().unwrap();
            let f = map
                .entry(name.to_string())
                .or_insert_with(|| Flash::factory(dev.model));
            if f.model != dev.model {
                *f = Flash::factory(dev.model);
            }
            f.clone()
        };
        let scale = *SCALE.lock().unwrap();
        let now = Instant::now();
        let mut sim = Self {
            name: name.to_string(),
            kind: dev.behaviour,
            model: dev.model,
            imei: dev.imei.clone(),
            iccid: format!("8944000000000{index:07}"),
            imsi: format!("20404718021{index:04}"),
            ip: format!("10.24.10.{index}"),
            out: VecDeque::new(),
            scheduled: Vec::new(),
            mode: Mode::Idle,
            rx: Vec::new(),
            // Already running when the port opens (the link is up).
            boot: now.checked_sub(ALREADY_UP).unwrap_or(now),
            last_activity: now,
            refresh: None,
            flash,
            scale,
            // One 1 KiB block at 115200 baud is ~90 ms on the wire.
            ack_delay: Duration::from_secs_f64(0.090 * scale),
            last_received: Vec::new(),
            present: true,
            deaf_until: None,
            next_noise: None,
            dvr: dev.dvr,
            dvr_storage: dev.dvr_storage,
            power_gen: bench_power().1,
            dvr_boot: None,
            dvr_update: None,
        };
        if sim.kind == SimBehaviour::OnBattery {
            sim.mode = Mode::Asleep { waking: false };
        } else if bench_power().0 == Some(false) {
            // Plugged in but the bench supply is OFF: silent until power ON.
            sim.present = false;
        }
        if sim.model == SimModel::Sg301 {
            sim.next_noise = Some(now + sim.t(GETVER_EVERY_MS));
        }
        sim.registered()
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

    /// A realistic duration in ms, scaled by the simulator speed.
    fn t(&self, ms: u64) -> Duration {
        Duration::from_secs_f64(ms as f64 * self.scale / 1000.0)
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

    fn drop_debug(&mut self) {
        self.scheduled
            .retain(|(_, ev)| !matches!(ev, SimEvent::Debug(_)));
    }

    fn is_deaf(&self) -> bool {
        self.deaf_until.is_some_and(|t| Instant::now() < t)
    }

    /// The unit's time stamp `after` from now: `dd/mm/yy,hh:mm:ss`.
    fn stamp_in(after: Duration) -> String {
        let at = chrono::Local::now()
            + chrono::Duration::from_std(after).unwrap_or_else(|_| chrono::Duration::zero());
        at.format("%d/%m/%y,%H:%M:%S").to_string()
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
        let (power, generation) = bench_power();
        if generation != self.power_gen {
            self.power_gen = generation;
            self.apply_bench_power(power);
        }

        let now = Instant::now();

        // Scheduled events, earliest first (events may schedule more).
        loop {
            let next = self
                .scheduled
                .iter()
                .enumerate()
                .min_by_key(|(_, (t, _))| *t)
                .map(|(i, (t, _))| (i, *t));
            let Some((i, t)) = next else { break };
            if t > now {
                break;
            }
            let (_, ev) = self.scheduled.remove(i);
            match ev {
                SimEvent::Out(bytes) | SimEvent::Debug(bytes) => self.out.extend(bytes),
                SimEvent::Boot(kind) => self.boot_now(kind),
                SimEvent::MainMenu => {
                    if matches!(self.mode, Mode::Menu) {
                        let menu = self.model.main_menu();
                        self.emit(&menu);
                    }
                }
            }
        }

        // Download: send 'C' until the first block, ACK after the "flash write".
        let c_gap = self.t(2_000);
        let mut abort_msg = None;
        if let Mode::Download(dl) = &mut self.mode {
            if !dl.started && now >= dl.next_c {
                self.out.push_back(b'C');
                dl.next_c = now + c_gap;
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

        // Battery: sleep after a minute without keys (not mid-download / boot).
        if self.kind == SimBehaviour::OnBattery
            && self.present
            && matches!(
                self.mode,
                Mode::Idle | Mode::Menu | Mode::Advanced(_) | Mode::Dvr | Mode::DvrUpdate
            )
            && !self.is_deaf()
            && now.saturating_duration_since(self.last_activity) >= self.t(BATTERY_SLEEP_MS)
        {
            self.sleep();
        }

        // Stray `GETVER,F` on whatever screen is showing.
        if let Some(t) = self.next_noise
            && now >= t
        {
            self.next_noise = Some(now + self.t(GETVER_EVERY_MS));
            let quiet = matches!(
                self.mode,
                Mode::Download(_) | Mode::AwaitCtrlX { .. } | Mode::Asleep { .. }
            );
            if self.present && !quiet && !self.is_deaf() {
                self.emit("\r\nGETVER,F");
            }
        }

        self.advance_dvr_update(now);

        // Live screens (real-time cadence).
        if let Some((screen, next)) = self.refresh
            && now >= next
        {
            let period = match screen {
                Screen::Status => Duration::from_secs(1),
                Screen::Production => Duration::from_secs(2),
                Screen::Dvr | Screen::DvrUpdate => Duration::from_secs(1),
            };
            self.refresh = Some((screen, now + period));
            match screen {
                Screen::Status => self.draw_status(),
                Screen::Production => self.draw_production(),
                Screen::Dvr => self.draw_dvr(),
                Screen::DvrUpdate => self.draw_dvr_update(),
            }
        }
    }

    // ---- boot / sleep / pull / insert -------------------------------------------

    fn boot_info(&self) -> BootInfo<'_> {
        BootInfo {
            imei: &self.imei,
            imsi: &self.imsi,
            iccid: &self.iccid,
            fw_version: &self.flash.fw_version,
            fw_size: self.flash.fw_size,
            fw_crc: self.flash.fw_crc,
            supply: self.supply(),
        }
    }

    fn supply(&self) -> Option<f32> {
        (self.kind != SimBehaviour::OnBattery).then_some(14.30)
    }

    /// The unit (re)starts now: boot log, deaf until its main loop runs.
    fn boot_now(&mut self, kind: BootKind) {
        let now = Instant::now();
        self.boot = now;
        self.last_activity = now;
        self.mode = Mode::Idle;
        self.refresh = None;
        self.drop_debug();
        let cold = kind == BootKind::Cold;
        // Power-on chatter is real-time (it exercises auto stage's silence logic).
        let scale = if cold { 1.0 } else { self.scale };
        let at = move |ms: u64| Duration::from_secs_f64(ms as f64 * scale / 1000.0);
        let script = self.model.boot_log(&self.boot_info(), kind);
        let mut events = Vec::new();
        for (ms, stamped, text) in &script.lines {
            let line = if !stamped {
                format!("{text}\r\n")
            } else if cold && *ms < 1_000 {
                // RTC not set yet after power-up (SG14 log: `01/01/70`).
                format!("01/01/70,00:00:00 {text}\r\n")
            } else {
                format!("{} {text}\r\n", Self::stamp_in(at(*ms)))
            };
            events.push((at(*ms), SimEvent::Debug(line.into_bytes())));
        }
        if cold {
            for (ms, text) in self.network_chatter() {
                let line = format!("{} {text}\r\n", Self::stamp_in(at(ms)));
                events.push((at(ms), SimEvent::Debug(line.into_bytes())));
            }
        }
        for (after, ev) in events {
            self.schedule(after, ev);
        }
        self.deaf_until = Some(match script.ready_ms {
            // Until `Starting Main Loop`: real units answer ESC straight after.
            Some(ms) => now + at(ms),
            // Stays deaf until the next scheduled boot.
            None => now + Duration::from_secs(3_600),
        });
    }

    /// After power-on: modem and server log-on, gaps of up to 7 s (longer
    /// than the default 5 s auto stage silence).
    fn network_chatter(&self) -> Vec<(u64, String)> {
        vec![
            (3_000, "APN: Correct APN in use".into()),
            (9_500, "GSM: New net: 23415".into()),
            (10_000, format!("MY IP: {}", self.ip)),
            (10_500, "GSM: GPRS ready ConnID 1 open pending".into()),
            (17_500, "GSM: ConnID 1 ready".into()),
            (18_000, " CT_TRY_LOGON".into()),
            (24_000, "Logged on MDLC...got NEW time".into()),
            (24_500, "modem: No asset change".into()),
            (30_000, "FillCRCBlock type 0x53, size 4".into()),
        ]
    }

    /// Stop answering until a scheduled boot (reboot countdown, install).
    fn go_busy(&mut self) {
        self.mode = Mode::Idle;
        self.refresh = None;
        self.deaf_until = Some(Instant::now() + Duration::from_secs(3_600));
    }

    /// `Resetting in two seconds...`, then a normal boot.
    fn reboot_in_two_seconds(&mut self) {
        self.go_busy();
        let d = self.t(2_000);
        self.schedule(d, SimEvent::Boot(BootKind::Normal));
    }

    /// Battery: go to sleep (silent until a key wakes it).
    fn sleep(&mut self) {
        self.mode = Mode::Asleep { waking: false };
        self.refresh = None;
        self.drop_debug();
        self.deaf_until = None;
    }

    fn pull(&mut self) {
        self.present = false;
        self.out.clear();
        self.scheduled.clear();
        self.refresh = None;
        self.mode = Mode::Idle;
        self.rx.clear();
        self.deaf_until = None;
    }

    /// The bench supply switched: mains units go silent (OFF) or cold-boot
    /// (ON). A pulled unit stays out; battery units don't care.
    fn apply_bench_power(&mut self, power: Option<bool>) {
        if self.kind == SimBehaviour::OnBattery {
            return;
        }
        match power {
            Some(false) => self.pull(),
            Some(true) if unit_present(&self.name) => {
                self.present = true;
                self.boot_now(BootKind::Cold);
            }
            _ => {}
        }
    }

    /// A new unit: random IMEI, factory flash, power-on boot log.
    fn insert(&mut self) {
        self.pull();
        self.present = true;
        self.imei = random_imei();
        self.flash = Flash::factory(self.model);
        self.save_flash();
        self.boot_now(BootKind::Cold);
    }

    // ---- key handling -----------------------------------------------------------

    fn on_byte(&mut self, b: u8) {
        if self.kind == SimBehaviour::Unresponsive || !self.present {
            return;
        }
        if let Mode::Asleep { waking } = self.mode {
            // Serial activity wakes the unit; it boots a few seconds later.
            if !waking {
                self.mode = Mode::Asleep { waking: true };
                let d = self.t(WAKE_MS);
                self.schedule(d, SimEvent::Boot(BootKind::Wake));
            }
            return;
        }
        if self.is_deaf() {
            return;
        }
        self.last_activity = Instant::now();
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
            self.drop_debug();
            let menu = self.model.main_menu();
            self.emit(&menu);
            return;
        }
        if matches!(self.mode, Mode::DvrUpdate) {
            self.on_dvr_update_key(b);
            return;
        }
        if matches!(self.mode, Mode::Menu) {
            if !self.model.main_keys().contains(&b) {
                return;
            }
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
                    let menu = self.model.advanced_menu();
                    self.emit(&menu);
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
        let erase_title = |k: u8| match k {
            b'h' => Some("Erase Config"),
            b'i' => Some("Erase Reports"),
            b'j' => Some("Erase DataStore"),
            b'k' => Some("Erase Debugs"),
            b'v' => Some("Factory Reset"),
            _ => None,
        };
        match keys {
            // First key of a confirm-style entry: its screen and the prompt.
            [k] if erase_title(*k).is_some() => {
                let title = erase_title(*k).unwrap_or_default();
                self.emit(&format!(
                    "\x1b[2J\r\t\t\t{title}\r\n\r\n\r\n\r\n{title}? Y/N?\r\n"
                ));
            }
            [b'v', b'y'] => {
                self.flash = Flash::factory(self.model);
                self.save_flash();
                self.emit(
                    "\r\nFactory Reset? Y/N?\r\n\r\nStarting reboot sequence...\r\n\r\nResetting in two seconds...\r\n",
                );
                self.reboot_in_two_seconds();
            }
            // `y` confirms; `k a` / `k b` are the app's erase BlockStore / debugs.
            [k, b'y'] | [k @ b'k', b'a' | b'b'] if erase_title(*k).is_some() => {
                if *k == b'h' {
                    self.flash.host_ip = "0.0.0.0".into();
                    self.flash.personality_ver = None;
                    self.flash.config_text = None;
                    self.save_flash();
                }
                let title = erase_title(*k).unwrap_or_default();
                self.emit(&format!(
                    "\r\n{title}? Y/N?\r\n\r\nEraseing...\r\n\r\n{title} done...\r\n"
                ));
                // Back at the main menu; the unit redraws it shortly after.
                self.mode = Mode::Menu;
                let d = self.t(300);
                self.schedule(d, SimEvent::MainMenu);
            }
            [_, _] if erase_title(keys[0]).is_some() => {
                // Anything but yes: back to the main menu.
                self.mode = Mode::Menu;
                let menu = self.model.main_menu();
                self.emit(&menu);
            }
            b"l" => {
                self.emit(
                    "\x1b[2J\r\t\t\tImmediate Reset\r\n\r\n\r\n\r\nStarting reboot sequence...\r\n\r\nResetting in two seconds...\r\n",
                );
                self.reboot_in_two_seconds();
            }
            [b'd', b'w', b'b', 0x01] => {
                self.emit("\r\nBT name reset\r\n");
                self.mode = Mode::Menu;
            }
            b"d" | b"dw" | b"dwb" => {}
            // Device Info → DVR Commissioning. Lowercase only: `E` / `O`
            // fall through to "ignore".
            b"e" => {
                let menu = profile::device_info_menu();
                self.emit(&menu);
            }
            b"eo" => {
                self.mode = Mode::Dvr;
                self.draw_dvr();
                self.refresh = Some((Screen::Dvr, Instant::now() + Duration::from_secs(1)));
            }
            b"eu" => {
                self.mode = Mode::DvrUpdate;
                if self.dvr_update.is_none() {
                    let state = if self.flash.dvr_package.is_some() {
                        dvr_update::state::STORED
                    } else {
                        dvr_update::state::NO_PACKAGE
                    };
                    self.set_dvr_update(state, Instant::now());
                }
                self.draw_dvr_update();
                self.refresh = Some((Screen::DvrUpdate, Instant::now() + Duration::from_secs(1)));
            }
            // Screens the sim doesn't have: ignore the key.
            _ => self.mode = Mode::Advanced(Vec::new()),
        }
    }

    // ---- XMODEM receiver --------------------------------------------------------

    fn start_download(&mut self) {
        self.drop_debug();
        self.emit("\x1b[2J\r\t\t\tDownload\r\n\r\n\r\nFirmware or Config via 1K Xmodem:\r\n");
        let now = Instant::now();
        self.mode = Mode::Download(Download {
            data: Vec::new(),
            expected_seq: 1,
            started: false,
            next_c: now + self.t(400),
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
                        let menu = self.model.main_menu();
                        self.emit(&menu);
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

        // A DVR package (`.deb`): stored for `9 e u`, then the unit restarts.
        if payload.starts_with(b"!<arch>\n") {
            let version = dvr_update::version_in_deb(&payload)
                .unwrap_or_else(|| profile::DVR_FW_UPDATE.to_string());
            self.flash.dvr_package = Some((version, payload.len()));
            self.save_flash();
            self.dvr_update = None;
            self.emit("\r\nStarting reboot sequence...\r\n\r\nResetting in two seconds...\r\n");
            self.reboot_in_two_seconds();
            return;
        }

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
            self.emit("\r\nStarting reboot sequence...\r\n\r\nResetting in two seconds...\r\n");
            self.reboot_in_two_seconds();
            return;
        }

        let version = find_version(&payload);
        if version.is_none() && payload.len() <= CERT_MAX {
            self.flash.root_key = Some(key_hash(&payload));
            self.save_flash();
            self.emit(
                "PIRC: New root certificate\r\n\r\nStarting reboot sequence...\r\n\r\nResetting in two seconds...\r\n",
            );
            self.reboot_in_two_seconds();
            return;
        }

        let version = version.unwrap_or_else(|| self.flash.fw_version.clone());
        let size = payload.len();
        let crc = xmodem::crc16(&payload);
        if self.kind == SimBehaviour::NeedsCtrlX {
            self.emit(&format!(
                "Firmware: V {version} Size={size} replacing..\r\n10 secs to press 'Esc' and quit serial download and fake OTA. 'Ctrl X' to stop waiting...\r\n"
            ));
            self.mode = Mode::AwaitCtrlX {
                deadline: Instant::now() + self.t(10_000),
                version,
                size,
                crc,
            };
            return;
        }

        self.emit(&format!(
            "PI: New firmware ver {version}\r\nPI: Image size {size} downloaded {padded}\r\n\r\nStarting reboot sequence...\r\n\r\nResetting in two seconds...\r\n"
        ));
        self.commit_firmware(version, size, crc);
        self.go_busy();
        match self.model.firmware_install() {
            FirmwareInstall::Silent { ms } => {
                let d = self.t(2_000 + ms);
                self.schedule(d, SimEvent::Boot(BootKind::Normal));
            }
            FirmwareInstall::BootThenReplace { replace_ms } => {
                // ML12 log: boot → `PI: Replacing..` → deaf → POR → boot.
                let first = self.t(2_000);
                self.schedule(first, SimEvent::Boot(BootKind::PreInstall));
                let por = self.t(2_000 + 2_150 + replace_ms);
                let fam = self.model.family();
                let lines = [
                    format!("Hello from {fam}"),
                    format!("{fam} POR: Supply check"),
                    format!("{fam} POR: OK"),
                    "OptionReg current fffaae0 target fff55ec".to_string(),
                ];
                for (i, text) in lines.iter().enumerate() {
                    let at = por + self.t(300 * i as u64);
                    let line = format!("{} {text}\r\n", Self::stamp_in(at));
                    self.schedule(at, SimEvent::Out(line.into_bytes()));
                }
                let second = por + self.t(1_200);
                self.schedule(second, SimEvent::Boot(BootKind::Normal));
            }
        }
    }

    fn commit_firmware(&mut self, version: String, size: usize, crc: u16) {
        self.flash.fw_version = version;
        self.flash.fw_size = size;
        self.flash.fw_crc = crc;
        self.save_flash();
    }

    fn install_firmware_after_confirm(&mut self) {
        let Mode::AwaitCtrlX {
            version, size, crc, ..
        } = std::mem::replace(&mut self.mode, Mode::Idle)
        else {
            return;
        };
        self.emit(&format!(
            "size {size}, calc crc 0x{crc:04x}, img crc 0x{crc:04x}\r\nCRC OK, Writing firmware.........."
        ));
        self.commit_firmware(version, size, crc);
        self.go_busy();
        let d = self.t(3_000);
        self.schedule(d, SimEvent::Boot(BootKind::Normal));
    }

    // ---- screens ------------------------------------------------------------------

    fn link(&self) -> Link {
        let up = self.boot.elapsed();
        let lt = self.model.link_times();
        let at = |ms: u64| up >= self.t(ms);
        let mut gprs = if at(lt.gprs) {
            Gprs::Connected
        } else {
            Gprs::Trying
        };
        let mut server = at(lt.server) && self.kind != SimBehaviour::NoServer;
        let no_gps = self.kind == SimBehaviour::NoGps;
        let gps_fix = at(lt.gps_fix) && !no_gps;
        let sats = match (no_gps, at(lt.sats) || gps_fix) {
            (true, _) | (false, false) => 0,
            (false, true) if self.model == SimModel::Ml12 => 11,
            (false, true) => 9,
        };
        // `FC` climbs once a second (in unit time) after the first satellites.
        let fix_count = if sats > 0 {
            let since = up.saturating_sub(self.t(lt.sats)).as_secs_f64();
            ((since / self.scale) as u32).min(25)
        } else {
            0
        };
        if self.kind == SimBehaviour::OnBattery
            && gprs == Gprs::Connected
            && self.last_activity.elapsed() >= self.t(BATTERY_GPRS_OFF_MS)
        {
            gprs = Gprs::Disabled;
            server = false;
        }
        Link {
            sim_ready: at(lt.sim),
            bt_ready: at(lt.bt),
            sats,
            fix_count,
            gprs,
            server,
            gps_fix,
        }
    }

    fn draw_status(&mut self) {
        let link = self.link();
        let shutdown_left = (self.kind == SimBehaviour::OnBattery).then(|| {
            let gone = self.last_activity.elapsed().as_secs_f64() / self.scale;
            (BATTERY_SLEEP_MS / 1000).saturating_sub(gone as u64)
        });
        let info = StatusInfo {
            now: chrono::Local::now().format("%d/%m/%y,%H:%M:%S").to_string(),
            uptime: self.boot.elapsed().as_secs(),
            imei: &self.imei,
            imsi: &self.imsi,
            iccid: &self.iccid,
            ip: &self.ip,
            fw_version: &self.flash.fw_version,
            fw_size: self.flash.fw_size,
            fw_crc: self.flash.fw_crc,
            host_ip: &self.flash.host_ip,
            root_key: self.flash.root_key.as_deref(),
            sim_ready: link.sim_ready,
            bt_ready: link.bt_ready,
            gprs: link.gprs,
            server: link.server,
            gps_fix: link.gps_fix,
            sats: link.sats,
            fix_count: link.fix_count,
            supply: self.supply(),
            shutdown_left,
            port: &self.name,
        };
        let s = self.model.status_screen(&info);
        self.emit(&s);
    }

    /// The DVR's MAC, fixed per port (`BA27EBFFFE` + 6 hex digits).
    fn dvr_mac(&self) -> String {
        let n = self
            .name
            .bytes()
            .fold(0x5D8D73u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
        format!("BA27EBFFFE{:06X}", n & 0xFF_FFFF)
    }

    /// What the DVR shows now, from the time since the unit booted
    /// (timeline: the `DVR_*_MS` constants, from the real bench logs).
    fn dvr_state(&self) -> DvrSim {
        // After an update the DVR reboots on its own; a tracker boot restarts it too.
        let up = match self.dvr_boot {
            Some(t) => t.elapsed().min(self.boot.elapsed()),
            None => self.boot.elapsed(),
        };
        let at = |ms: u64| up >= self.t(ms);
        if self.dvr == SimDvr::None || !at(DVR_IDENTIFY_MS) {
            return DvrSim::absent();
        }
        let connected = at(DVR_CONNECT_MS);
        let faulty_cam = self.dvr == SimDvr::CameraFault;
        let mut cameras = [CamSim::NotDetected; 4];
        for (i, cam) in cameras.iter_mut().enumerate() {
            let (s01, uid, model, ok) = DVR_CAMERA_TIMES[i];
            let status = if at(s01) && connected { "01" } else { "00" };
            *cam = if !at(uid) || !connected {
                CamSim::Unknown { status }
            } else if faulty_cam && i == 1 {
                CamSim::Known {
                    status,
                    err: if at(DVR_CAMERA_ERR_MS) { "02" } else { "00" },
                    full_model: at(model),
                }
            } else {
                CamSim::Known {
                    status: if at(ok) { "03" } else { status },
                    err: "00",
                    full_model: at(model),
                }
            };
        }
        let battery = if !connected {
            (0, 0, "Test")
        } else if !at(DVR_CHARGING_MS) {
            (3, 3712, "Fault/Standby")
        } else {
            let steps = up.saturating_sub(self.t(DVR_CHARGING_MS)).as_secs_f64()
                / self.t(DVR_BATTERY_STEP_MS).as_secs_f64().max(f64::EPSILON);
            (1, (3764 + 25 * steps as u32).min(4100), "Charging")
        };
        let storage = match self.dvr_storage {
            _ if !connected => None,
            SimStorage::Gb1000 => Some("1000GB"),
            SimStorage::Gb4000 => at(DVR_CONNECT_MS + DVR_STORAGE_4TB_MS).then_some("4000GB"),
            SimStorage::None => None,
        };
        let fault = if faulty_cam && connected && at(DVR_CAMERA_ERR_MS) { 200 } else { 0 };
        DvrSim {
            identified: true,
            connected,
            fw: self.flash.dvr_fw.clone(),
            mac: self.dvr_mac(),
            battery,
            fault,
            analog_hub: if at(DVR_HUB_BLANK_UNTIL_MS) { "Not found" } else { "" },
            storage,
            cameras,
        }
    }

    fn draw_dvr(&mut self) {
        let s = profile::dvr_screen(&self.dvr_state());
        self.emit(&s);
    }

    // ---- DVR firmware update (`ESC 9 e u`) ------------------------------------------

    fn set_dvr_update(&mut self, state: u32, since: Instant) {
        self.dvr_update = Some(DvrUpdateSim { state, since });
    }

    /// How long the tracker takes to send the stored package to the DVR.
    fn dvr_send_time(&self) -> Duration {
        let size = self.flash.dvr_package.as_ref().map_or(0, |p| p.1) as u64;
        self.t(size * 1000 / DVR_SEND_RATE)
    }

    /// Time-driven update states.
    fn advance_dvr_update(&mut self, now: Instant) {
        use dvr_update::state::*;
        let Some(u) = self.dvr_update else { return };
        let after = |ms: u64| now.saturating_duration_since(u.since) >= self.t(ms);
        match u.state {
            VALIDATING if after(1_000) => {
                let next = if self.flash.dvr_package.is_some() { STORED } else { NO_PACKAGE };
                self.set_dvr_update(next, now);
            }
            // The DVR answers once it is connected; a missing DVR never does.
            WAITING_FOR_DVR if after(1_400) && self.dvr_state().connected => {
                self.set_dvr_update(SENDING, now);
            }
            SENDING if now.saturating_duration_since(u.since) >= self.dvr_send_time() => {
                self.set_dvr_update(SENDING_LAST, now);
            }
            SENDING_LAST if after(1_000) => self.set_dvr_update(DVR_VALIDATING, now),
            DVR_VALIDATING if after(1_000) => {
                // Sent: the DVR reboots into the new firmware.
                if let Some((version, _)) = &self.flash.dvr_package {
                    self.flash.dvr_fw = format!("1.0.1_{version}");
                    self.save_flash();
                }
                self.dvr_boot = Some(now);
                self.set_dvr_update(SENT, now);
            }
            _ => {}
        }
    }

    fn on_dvr_update_key(&mut self, b: u8) {
        use dvr_update::state::*;
        let now = Instant::now();
        match (b, self.dvr_update.map(|u| u.state)) {
            (b'u', Some(STORED)) => self.set_dvr_update(WAITING_FOR_DVR, now),
            // After "update sent" the package is gone.
            (b'c', Some(SENT)) => {
                self.flash.dvr_package = None;
                self.save_flash();
                self.set_dvr_update(NO_PACKAGE, now);
            }
            (b'c', _) => self.set_dvr_update(VALIDATING, now),
            _ => return,
        }
        self.draw_dvr_update();
    }

    fn draw_dvr_update(&mut self) {
        use dvr_update::state::*;
        let Some(u) = self.dvr_update else { return };
        let dvr = self.dvr_state();
        let size = self.flash.dvr_package.as_ref().map_or(0, |p| p.1) as u64;
        let sending = match u.state {
            SENDING => {
                let total = self.dvr_send_time().as_secs_f64().max(f64::EPSILON);
                let part = (u.since.elapsed().as_secs_f64() / total).min(1.0);
                Some(((size as f64 * part) as u64).min(size.saturating_sub(32)))
            }
            SENDING_LAST => Some(size.saturating_sub(32)),
            _ => None,
        };
        let s = profile::dvr_update_screen(&profile::DvrUpdateFrame {
            version: dvr.identified.then_some(dvr.fw.as_str()),
            state: u.state,
            progress: sending.map(|n| (n, size)),
            secs: u.since.elapsed().as_secs() + 1,
        });
        self.emit(&s);
    }

    fn draw_production(&mut self) {
        let link = self.link();
        let gprs = match link.gprs {
            Gprs::Trying => "Trying",
            Gprs::Connected => "Connected",
            Gprs::Disabled => "Disabled",
        };
        let srvr = if link.server {
            "Connected"
        } else {
            "Not Connected"
        };
        let gps = if link.gps_fix { "TRUE" } else { "FALSE" };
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
        let mut s = String::from("\x1b[2J\r\t\t\tView Config\r\n\r\n\r\nCONFIG\r\n\r\n");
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
            "\x1b[2J\r\t\t\tSystem Info Screen\r\n\r\n\r\n\
Model\t\t: {fam} (simulated)\r\n\
Firmware\t: {ver}\r\n\
Personality\t: {pv}\r\n\
Port\t\t: {name}\r\n",
            fam = self.model.family(),
            ver = self.flash.fw_version,
            pv = self.flash.personality_ver.as_deref().unwrap_or("-"),
            name = self.name,
        );
        self.emit(&s);
    }
}

/// First `a.b.c[.d…]` version-looking string in a binary image, with one
/// trailing capital letter if the unit has one (`26.9.3.3F`).
fn find_version(data: &[u8]) -> Option<String> {
    static RE: LazyLock<regex::bytes::Regex> =
        LazyLock::new(|| regex::bytes::Regex::new(r"[0-9]+(?:\.[0-9]+){2,}").unwrap());
    for m in RE.find_iter(data) {
        let before = m.start().checked_sub(1).map(|i| data[i]);
        if matches!(before, Some(c) if c.is_ascii_digit() || c == b'.') {
            continue;
        }
        let mut end = m.end();
        if let Some(&c) = data.get(end)
            && c.is_ascii_uppercase()
            && !data.get(end + 1).is_some_and(|n| n.is_ascii_alphanumeric())
        {
            end += 1;
        }
        return Some(String::from_utf8_lossy(&data[m.start()..end]).into_owned());
    }
    None
}

/// A 40-hex-digit `Root Key Hash` for a certificate image. Deterministic, but
/// not a real SHA-1: the sim only needs it to change from `Not installed`.
fn key_hash(data: &[u8]) -> String {
    let mut out = String::new();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for round in 0u64..3 {
        for &b in data {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h ^= round;
        out.push_str(&format!("{h:016x}"));
    }
    out.truncate(40);
    out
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
mod tests;
