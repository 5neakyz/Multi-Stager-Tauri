//! Bench power supply (Settings → Dev → Power supply): a Tenma 72-2535 /
//! 72-2550 on its own serial port, ported from the test bench's
//! `program-powersupply.py`.
//!
//! * Set the voltage setpoint (`VSET1:5.00`), read back with `VSET1?`.
//! * Toggle the output (`OUT1` / `OUT0`); the state is bit 6 of the first
//!   `STATUS?` byte.
//! * Connect / Disconnect: Connect checks that the supply answers on the
//!   chosen port and reserves it for the supply; every operation needs it.
//! * A power cycle: output ON for N minutes, OFF for M minutes, repeated until
//!   stopped. Stopping, failing or closing the app always ends with the
//!   output OFF. Interrupting ends the cycle and leaves the output as it is.
//! * A meter ([`start_meter`]) reads the output state, volts (`VOUT1?`) and
//!   amps (`IOUT1?`) about once a second while the supply is connected, so
//!   the current draw shows live (also on the DVR Monitor).
//!
//! Like the Python tool, every operation opens the port, talks, and closes it
//! again (9600 8N1), so the port is free between operations. A real port is
//! opened by one operation at a time ([`SERIAL_LOCK`]): Windows refuses a
//! second open, so a meter read must never collide with Set voltage or a
//! cycle switching. Output changes go to the normal log and to
//! `power-state.log` next to it (rotated like every log file:
//! [`logger::RotatingFile`]).
//!
//! `SIMPSU` is a built-in simulated supply (shown while the simulator is on),
//! so the view can be tried without hardware.
//!
//! Rust owns the state; the UI follows `state://power` ([`PowerView`]).

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::events;
use crate::logger;
use crate::state::AppState;

pub const BAUD_RATE: u32 = 9600;
/// Highest setpoint, in hundredths of a volt (30.00 V).
pub const MAX_CENTIVOLTS: u32 = 3000;
/// Port name of the simulated supply.
pub const SIM_PORT: &str = "SIMPSU";
pub const STATE_LOG_FILE: &str = "power-state.log";
/// Longest ON or OFF phase accepted (one week).
pub const MAX_MINUTES: u32 = 7 * 24 * 60;

/// Wait for the first reply byte, then for the reply to go quiet.
const READ_TIMEOUT: Duration = Duration::from_millis(500);
const READ_INTERVAL: Duration = Duration::from_millis(50);
const READ_BUFFER: usize = 64;
/// Settle time after a write before reading the result back (as the Python).
const SETTLE: Duration = Duration::from_millis(100);
/// Output state bit in the first `STATUS?` byte.
const STATUS_OUTPUT_BIT: u8 = 0x40;
/// Meter: time between readings, and after a failed one.
const METER_INTERVAL: Duration = Duration::from_secs(1);
const METER_RETRY: Duration = Duration::from_secs(5);
/// Gap between the meter's queries (the Tenma drops back-to-back commands).
const QUERY_GAP: Duration = Duration::from_millis(50);
/// A reading older than this isn't attached to DVR results.
pub const READING_FRESH: Duration = Duration::from_secs(5);

/// Held while a real serial port to the supply is open.
static SERIAL_LOCK: Mutex<()> = Mutex::new(());

// ---- persisted form values -----------------------------------------------------------

/// Last values used in the Power Supply view (part of `settings.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PowerConfig {
    pub port: Option<String>,
    /// As typed, e.g. `"5.00"`; validated when it is applied.
    pub voltage: String,
    pub on_minutes: u32,
    pub off_minutes: u32,
    /// The IO board's port (see `ioboard`).
    pub io_port: Option<String>,
}

impl Default for PowerConfig {
    fn default() -> Self {
        Self {
            port: None,
            voltage: "5.00".into(),
            on_minutes: 30,
            off_minutes: 10,
            io_port: None,
        }
    }
}

// ---- validation ----------------------------------------------------------------------

/// `"5"`, `"5.0"`, `"05.00"` → 500. 0–30 V, at most two decimals.
pub fn parse_voltage(text: &str) -> Result<u32, String> {
    let t = text.trim();
    let (whole, frac) = t.split_once('.').unwrap_or((t, ""));
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if whole.is_empty() && frac.is_empty() || !digits(whole) || !digits(frac) {
        return Err("Voltage must be a number, such as 5.00".into());
    }
    if frac.len() > 2 {
        return Err("Voltage must have at most two decimal places".into());
    }
    let whole: u32 = if whole.is_empty() {
        0
    } else {
        whole
            .parse()
            .map_err(|_| "Voltage must be between 0 and 30 volts".to_string())?
    };
    let frac: u32 = format!("{frac:0<2}").parse().unwrap_or(0);
    let cv = whole
        .checked_mul(100)
        .and_then(|w| w.checked_add(frac))
        .filter(|cv| *cv <= MAX_CENTIVOLTS)
        .ok_or("Voltage must be between 0 and 30 volts")?;
    Ok(cv)
}

/// 500 → `"5.00"`.
pub fn format_voltage(cv: u32) -> String {
    format!("{}.{:02}", cv / 100, cv % 100)
}

/// A decimal reply (`"0.412"`, `"14.98"`, possibly with trailing junk) →
/// thousandths (412, 14980).
fn parse_reply_milli(reply: &[u8]) -> Result<u32, String> {
    let text = String::from_utf8_lossy(reply);
    let t: String = text
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let (whole, frac) = t.split_once('.').unwrap_or((&t, ""));
    if whole.is_empty() && frac.is_empty() {
        return Err(format!("The power supply sent an unreadable value: {:?}", text.trim()));
    }
    let whole: u32 = if whole.is_empty() { 0 } else { whole.parse().map_err(|_| "unreadable value".to_string())? };
    let frac: u32 = format!("{:0<3}", &frac[..frac.len().min(3)]).parse().unwrap_or(0);
    whole
        .checked_mul(1000)
        .and_then(|w| w.checked_add(frac))
        .ok_or_else(|| "unreadable value".to_string())
}

/// A `VSET1?` reply (`"05.00"`, possibly with trailing junk/whitespace) → centivolts.
fn parse_reply_voltage(reply: &[u8]) -> Result<u32, String> {
    let text = String::from_utf8_lossy(reply);
    let t: String = text
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let (whole, frac) = t.split_once('.').unwrap_or((&t, ""));
    if whole.is_empty() {
        return Err(format!(
            "The power supply sent an unreadable voltage: {:?}",
            text.trim()
        ));
    }
    let whole: u32 = whole.parse().map_err(|_| "unreadable voltage".to_string())?;
    // Round to hundredths if the supply ever sends more digits.
    let frac3: u32 = format!("{:0<3}", &frac[..frac.len().min(3)])
        .parse()
        .unwrap_or(0);
    Ok(whole * 100 + (frac3 + 5) / 10)
}

pub fn validate_minutes(label: &str, minutes: u32) -> Result<u32, String> {
    if (1..=MAX_MINUTES).contains(&minutes) {
        Ok(minutes)
    } else {
        Err(format!(
            "{label} must be a whole number of minutes from 1 to {MAX_MINUTES}"
        ))
    }
}

// ---- link: real serial port or the simulated supply -----------------------------------

pub trait Link {
    fn write(&mut self, data: &[u8]) -> Result<(), String>;
    /// Clear pending input, send `command` and return the reply.
    fn query(&mut self, command: &[u8]) -> Result<Vec<u8>, String>;
}

struct SerialLink {
    port: Box<dyn serialport::SerialPort>,
    name: String,
    /// Dropped after `port` (fields drop in order), so the port is closed
    /// before the next operation may open it.
    _guard: MutexGuard<'static, ()>,
}

impl SerialLink {
    fn open(name: &str) -> Result<Self, String> {
        let guard = SERIAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let port = serialport::new(name, BAUD_RATE)
            .data_bits(serialport::DataBits::Eight)
            .parity(serialport::Parity::None)
            .stop_bits(serialport::StopBits::One)
            .flow_control(serialport::FlowControl::None)
            .timeout(READ_TIMEOUT)
            .open()
            .map_err(|e| {
                let text = e.to_string();
                let lower = text.to_lowercase();
                if lower.contains("access is denied") || lower.contains("busy") {
                    format!("{name}: port in use by another application")
                } else if matches!(e.kind(), serialport::ErrorKind::NoDevice)
                    || lower.contains("cannot find")
                {
                    format!("{name}: power supply not found (unplugged?)")
                } else {
                    format!("{name}: cannot open port — {text}")
                }
            })?;
        Ok(Self {
            port,
            name: name.to_string(),
            _guard: guard,
        })
    }
}

impl Link for SerialLink {
    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        self.port
            .write_all(data)
            .and_then(|_| self.port.flush())
            .map_err(|e| format!("{}: write failed — {e}", self.name))
    }

    fn query(&mut self, command: &[u8]) -> Result<Vec<u8>, String> {
        let _ = self.port.clear(serialport::ClearBuffer::Input);
        self.write(command)?;
        let mut out = Vec::new();
        let mut buf = [0u8; READ_BUFFER];
        let mut timeout = READ_TIMEOUT;
        while out.len() < READ_BUFFER {
            self.port
                .set_timeout(timeout)
                .map_err(|e| format!("{}: {e}", self.name))?;
            match self.port.read(&mut buf[..READ_BUFFER - out.len()]) {
                Ok(0) => break,
                Ok(n) => {
                    out.extend_from_slice(&buf[..n]);
                    timeout = READ_INTERVAL;
                }
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => break,
                Err(e) => return Err(format!("{}: read failed — {e}", self.name)),
            }
        }
        if out.is_empty() {
            return Err(format!(
                "The power supply on {} did not reply to {}",
                self.name,
                String::from_utf8_lossy(command)
            ));
        }
        Ok(out)
    }
}

/// The simulated Tenma: one shared instance, so its state survives between
/// operations (each operation opens a new link, as with the real port).
#[derive(Debug, Clone, Copy)]
struct SimSupply {
    centivolts: u32,
    output: bool,
}

static SIM: Mutex<SimSupply> = Mutex::new(SimSupply {
    centivolts: 500,
    output: false,
});

struct SimLink;

impl Link for SimLink {
    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let cmd = String::from_utf8_lossy(data);
        let mut s = SIM.lock().unwrap();
        if let Some(v) = cmd.strip_prefix("VSET1:") {
            if let Ok(cv) = parse_voltage(v) {
                s.centivolts = cv;
            }
        } else if cmd == "OUT1" || cmd == "OUT0" {
            s.output = cmd == "OUT1";
            // The simulated units are on this supply: they power down / boot.
            // (Not in unit tests: they run in parallel on shared sim state.)
            #[cfg(not(test))]
            crate::serial::sim::set_bench_power(s.output);
        }
        Ok(())
    }

    fn query(&mut self, command: &[u8]) -> Result<Vec<u8>, String> {
        let s = *SIM.lock().unwrap();
        match command {
            b"VSET1?" => Ok(format!("{:05.2}", s.centivolts as f64 / 100.0).into_bytes()),
            // Bit 0 = CH1 in CV mode, bit 6 = output on.
            b"STATUS?" => Ok(vec![0x01 | if s.output { STATUS_OUTPUT_BIT } else { 0 }]),
            b"VOUT1?" => {
                let cv = if s.output { s.centivolts } else { 0 };
                Ok(format!("{:05.2}", cv as f64 / 100.0).into_bytes())
            }
            // About 0.35 A while ON, with a little jitter like a real unit.
            b"IOUT1?" => {
                let jitter = (chrono::Local::now().timestamp_subsec_millis() / 50) % 20;
                let ma = if s.output { 340 + jitter } else { 0 };
                Ok(format!("{}.{:03}", ma / 1000, ma % 1000).into_bytes())
            }
            _ => Err(format!(
                "The simulated supply did not reply to {}",
                String::from_utf8_lossy(command)
            )),
        }
    }
}

pub fn open(port: &str) -> Result<Box<dyn Link>, String> {
    if port.eq_ignore_ascii_case(SIM_PORT) {
        Ok(Box::new(SimLink))
    } else {
        Ok(Box::new(SerialLink::open(port)?))
    }
}

// ---- protocol ------------------------------------------------------------------------

/// Write the setpoint and return what the supply reads back (centivolts).
pub fn set_voltage(link: &mut dyn Link, cv: u32) -> Result<u32, String> {
    link.write(format!("VSET1:{}", format_voltage(cv)).as_bytes())?;
    std::thread::sleep(SETTLE);
    let back = read_setpoint(link)?;
    if back.abs_diff(cv) > 1 {
        return Err(format!(
            "Requested {} V, but the supply reports {} V",
            format_voltage(cv),
            format_voltage(back)
        ));
    }
    Ok(back)
}

pub fn read_setpoint(link: &mut dyn Link) -> Result<u32, String> {
    parse_reply_voltage(&link.query(b"VSET1?")?)
}

/// Output state, measured volts and amps (thousandths) in one go.
pub fn read_meter(link: &mut dyn Link) -> Result<(bool, u32, u32), String> {
    let on = read_output(link)?;
    std::thread::sleep(QUERY_GAP);
    let mv = parse_reply_milli(&link.query(b"VOUT1?")?)?;
    std::thread::sleep(QUERY_GAP);
    let ma = parse_reply_milli(&link.query(b"IOUT1?")?)?;
    Ok((on, mv, ma))
}

/// True when the output is on.
pub fn read_output(link: &mut dyn Link) -> Result<bool, String> {
    let status = link.query(b"STATUS?")?;
    let first = status
        .first()
        .ok_or("The power supply returned an empty status response")?;
    Ok(first & STATUS_OUTPUT_BIT != 0)
}

/// Switch the output to `on` (only writing if it differs) and verify it.
/// Returns whether it changed.
pub fn set_output(link: &mut dyn Link, on: bool) -> Result<bool, String> {
    let before = read_output(link)?;
    if before == on {
        return Ok(false);
    }
    link.write(if on { b"OUT1" } else { b"OUT0" })?;
    std::thread::sleep(SETTLE);
    if read_output(link)? != on {
        return Err(format!(
            "The power supply did not report that its output is {}",
            on_off(on)
        ));
    }
    Ok(true)
}

/// Flip the output and verify it. Returns the new state.
pub fn toggle_output(link: &mut dyn Link) -> Result<bool, String> {
    let want = !read_output(link)?;
    link.write(if want { b"OUT1" } else { b"OUT0" })?;
    std::thread::sleep(SETTLE);
    if read_output(link)? != want {
        return Err(format!(
            "The power supply did not report that its output is {}",
            on_off(want)
        ));
    }
    Ok(want)
}

fn on_off(on: bool) -> &'static str {
    if on { "ON" } else { "OFF" }
}

// ---- view state (state://power) --------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CyclePhase {
    Starting,
    On,
    Off,
    Stopping,
    /// Ending the cycle without touching the output.
    Interrupting,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CycleView {
    pub phase: CyclePhase,
    /// When the current ON / OFF phase ends (Unix ms), for the countdown.
    pub phase_ends_at: Option<i64>,
    pub on_minutes: u32,
    pub off_minutes: u32,
    /// Full ON+OFF cycles finished.
    pub completed: u32,
}

/// What the supply measured (meter).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub millivolts: u32,
    pub milliamps: u32,
    /// Unix ms.
    pub at: i64,
}

impl Reading {
    /// `14.98 V`.
    pub fn volts(&self) -> String {
        format!("{}.{:02}", self.millivolts / 1000, (self.millivolts % 1000) / 10)
    }
    /// `0.412 A`.
    pub fn amps(&self) -> String {
        format!("{}.{:03}", self.milliamps / 1000, self.milliamps % 1000)
    }
    pub fn is_fresh(&self) -> bool {
        chrono::Local::now().timestamp_millis() - self.at <= READING_FRESH.as_millis() as i64
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PowerView {
    /// A one-off operation (connect, set voltage, toggle, read) is in progress.
    pub busy: bool,
    /// Connected: the meter runs and operations are allowed, on `port`.
    pub connected: bool,
    /// The connected port (or the one being connected).
    pub port: Option<String>,
    /// Last known output state; `None` until read.
    pub output: Option<bool>,
    /// Last known setpoint, e.g. `"5.00"`.
    pub setpoint: Option<String>,
    pub message: String,
    pub error: bool,
    pub cycle: Option<CycleView>,
    /// Latest meter reading; `None` when the meter isn't reading.
    pub reading: Option<Reading>,
    /// Why the last meter reading failed.
    pub reading_error: Option<String>,
}

impl Default for PowerView {
    fn default() -> Self {
        Self {
            busy: false,
            connected: false,
            port: None,
            output: None,
            setpoint: None,
            message: "Not connected".into(),
            error: false,
            cycle: None,
            reading: None,
            reading_error: None,
        }
    }
}

/// Stop signal a cycle waits on, so Stop takes effect at once.
#[derive(Default)]
struct StopFlag {
    stopped: Mutex<bool>,
    /// Interrupt: end the cycle without switching the output OFF.
    keep_output: AtomicBool,
    cv: Condvar,
}

impl StopFlag {
    fn stop(&self) {
        *self.stopped.lock().unwrap() = true;
        self.cv.notify_all();
    }
    /// Stop, leaving the output as it is. A later [`stop`](Self::stop) still
    /// turns it OFF.
    fn interrupt(&self) {
        self.keep_output.store(true, Ordering::Release);
        self.stop();
    }
    fn keeps_output(&self) -> bool {
        self.keep_output.load(Ordering::Acquire)
    }
    fn is_stopped(&self) -> bool {
        *self.stopped.lock().unwrap()
    }
    /// Wait up to `d`; true if stopped meanwhile.
    fn wait(&self, d: Duration) -> bool {
        let deadline = Instant::now() + d;
        let mut stopped = self.stopped.lock().unwrap();
        while !*stopped {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            stopped = self.cv.wait_timeout(stopped, deadline - now).unwrap().0;
        }
        *stopped
    }
}

#[derive(Default)]
pub struct PowerSupply {
    view: Mutex<PowerView>,
    /// Claimed by whichever operation or cycle is using the supply.
    in_use: AtomicBool,
    /// Bumped on every claim, so the meter can tell an operation ran meanwhile.
    claims: AtomicU64,
    meter_stop: AtomicBool,
    stop: Mutex<Option<Arc<StopFlag>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl PowerSupply {
    pub fn view(&self) -> PowerView {
        self.view.lock().unwrap().clone()
    }

    fn update(&self, app: &AppHandle, f: impl FnOnce(&mut PowerView)) {
        let v = {
            let mut v = self.view.lock().unwrap();
            f(&mut v);
            v.clone()
        };
        let _ = app.emit(events::POWER, v);
    }

    fn claim(&self) -> Result<(), String> {
        self.in_use
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| {
                self.claims.fetch_add(1, Ordering::AcqRel);
            })
            .map_err(|_| {
                if self.view.lock().unwrap().cycle.is_some() {
                    "A power cycle is running. Stop it first.".to_string()
                } else {
                    "The power supply is busy.".to_string()
                }
            })
    }

    /// Stop a running cycle (it turns the output off on its way out).
    pub fn stop_cycle(&self, app: &AppHandle) -> bool {
        let Some(flag) = self.stop.lock().unwrap().clone() else {
            return false;
        };
        flag.keep_output.store(false, Ordering::Release);
        flag.stop();
        self.update(app, |v| {
            if let Some(c) = v.cycle.as_mut() {
                c.phase = CyclePhase::Stopping;
                c.phase_ends_at = None;
            }
            v.message = "Stopping cycle and turning output off…".into();
            v.error = false;
        });
        true
    }

    /// End a running cycle, leaving the output as it is now.
    pub fn interrupt_cycle(&self, app: &AppHandle) -> bool {
        let Some(flag) = self.stop.lock().unwrap().clone() else {
            return false;
        };
        // Already stopping (output going OFF): let that finish.
        if flag.is_stopped() && !flag.keeps_output() {
            return true;
        }
        flag.interrupt();
        self.update(app, |v| {
            if let Some(c) = v.cycle.as_mut() {
                c.phase = CyclePhase::Interrupting;
                c.phase_ends_at = None;
            }
            v.message = "Interrupting cycle (output left as it is)…".into();
            v.error = false;
        });
        true
    }

    /// Forget the connection: the meter stops and the port is free.
    pub fn disconnect(&self, app: &AppHandle) -> Result<(), String> {
        {
            let v = self.view.lock().unwrap();
            if v.cycle.is_some() {
                return Err("A power cycle is running. Stop or interrupt it first.".into());
            }
            if v.busy {
                return Err("The power supply is busy.".into());
            }
            if !v.connected {
                return Ok(());
            }
        }
        let port = self.view().port.unwrap_or_default();
        logger::info("power", format!("{port}: disconnected"));
        self.update(app, |v| {
            v.connected = false;
            v.output = None;
            v.setpoint = None;
            v.reading = None;
            v.reading_error = None;
            v.message = format!("Disconnected from {port}");
            v.error = false;
        });
        Ok(())
    }

    /// The connected port, if any.
    pub fn connected_port(&self) -> Option<String> {
        let v = self.view.lock().unwrap();
        if v.connected { v.port.clone() } else { None }
    }

    /// Operations need the supply connected, on the port they name.
    fn require_connected(&self, port: &str) -> Result<(), String> {
        match self.connected_port() {
            Some(p) if p.eq_ignore_ascii_case(port) => Ok(()),
            Some(p) => Err(format!("The power supply is connected on {p}, not {port}.")),
            None => Err("Connect to the power supply first.".into()),
        }
    }

    /// App exit: stop a cycle and give it a few seconds to switch the output off.
    pub fn shutdown(&self, app: &AppHandle) {
        self.meter_stop.store(true, Ordering::Relaxed);
        if !self.stop_cycle(app) {
            return;
        }
        logger::info("power", "Stopping power cycle before exit");
        let handle = self.thread.lock().unwrap().take();
        if let Some(h) = handle {
            let until = Instant::now() + Duration::from_secs(5);
            while !h.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

// ---- operations (called from commands) -------------------------------------------------

fn check_port(app: &AppHandle, port: &str) -> Result<String, String> {
    let port = port.trim();
    if port.is_empty() {
        return Err("Choose the power supply's serial port.".into());
    }
    let st = app.state::<AppState>();
    if st.devices.shared(port).is_some() {
        return Err(format!(
            "{port} is connected as a unit. Disconnect it or choose the power supply's port."
        ));
    }
    if st
        .io
        .connected_port()
        .is_some_and(|p| p.eq_ignore_ascii_case(port))
    {
        return Err(format!("{port} is connected as the IO board."));
    }
    if port.eq_ignore_ascii_case(SIM_PORT) && !st.settings.lock().unwrap().simulator_enabled {
        return Err("Enable the simulator in Settings → Dev to use the simulated supply.".into());
    }
    Ok(if port.eq_ignore_ascii_case(SIM_PORT) {
        SIM_PORT.to_string()
    } else {
        port.to_string()
    })
}

/// Run `op` on a worker thread with the supply claimed; `op` returns the
/// status message and updates the view through `apply`.
fn spawn_op<T: Send + 'static>(
    app: AppHandle,
    port: String,
    busy_message: String,
    op: impl FnOnce(&mut dyn Link) -> Result<T, String> + Send + 'static,
    done: impl FnOnce(&mut PowerView, T) + Send + 'static,
) -> Result<(), String> {
    let st = app.state::<AppState>();
    st.power.claim()?;
    st.power.update(&app, |v| {
        v.busy = true;
        v.port = Some(port.clone());
        v.message = busy_message;
        v.error = false;
    });
    std::thread::spawn(move || {
        let st = app.state::<AppState>();
        let result = open(&port).and_then(|mut link| op(link.as_mut()));
        match result {
            Ok(value) => st.power.update(&app, |v| {
                v.busy = false;
                v.error = false;
                done(v, value);
            }),
            Err(e) => {
                logger::error("power", format!("{port}: {e}"));
                st.power.update(&app, |v| {
                    v.busy = false;
                    v.error = true;
                    v.message = format!("Error: {e}");
                });
            }
        }
        st.power.in_use.store(false, Ordering::Release);
    });
    Ok(())
}

pub fn set_voltage_op(app: AppHandle, port: &str, voltage: &str) -> Result<(), String> {
    let port = check_port(&app, port)?;
    app.state::<AppState>().power.require_connected(&port)?;
    let cv = parse_voltage(voltage)?;
    let p = port.clone();
    spawn_op(
        app,
        port.clone(),
        format!("Setting {} V on {port}…", format_voltage(cv)),
        move |link| set_voltage(link, cv),
        move |v, back| {
            logger::info("power", format!("{p}: voltage setpoint {} V", format_voltage(back)));
            v.setpoint = Some(format_voltage(back));
            v.message = format!("Voltage setpoint: {} V", format_voltage(back));
        },
    )
}

pub fn toggle_output_op(app: AppHandle, port: &str) -> Result<(), String> {
    let port = check_port(&app, port)?;
    app.state::<AppState>().power.require_connected(&port)?;
    let p = port.clone();
    let app2 = app.clone();
    spawn_op(
        app,
        port.clone(),
        format!("Checking output on {port}…"),
        toggle_output,
        move |v, on| {
            log_output_change(&app2, &p, on);
            v.output = Some(on);
            v.message = output_message(on);
            // DVR monitor: POWER ON / OFF marker (no cycle number).
            app2.state::<AppState>().dvr.power_phase(&app2, on, None);
        },
    )
}

/// Read the output state and setpoint (no change to the supply).
pub fn refresh_op(app: AppHandle, port: &str) -> Result<(), String> {
    let port = check_port(&app, port)?;
    app.state::<AppState>().power.require_connected(&port)?;
    spawn_op(
        app,
        port.clone(),
        format!("Reading {port}…"),
        |link| Ok((read_output(link)?, read_setpoint(link)?)),
        |v, (on, cv)| {
            v.output = Some(on);
            v.setpoint = Some(format_voltage(cv));
            v.message = format!(
                "Output is {}. Setpoint {} V.",
                on_off(on),
                format_voltage(cv)
            );
        },
    )
}

/// Check that the supply answers (output state and setpoint), then mark it
/// connected so the meter and the other operations can use it.
pub fn connect_op(app: AppHandle, port: &str) -> Result<(), String> {
    let port = check_port(&app, port)?;
    let st = app.state::<AppState>();
    if let Some(p) = st.power.connected_port() {
        return Err(format!("The power supply is already connected on {p}."));
    }
    let p = port.clone();
    spawn_op(
        app,
        port.clone(),
        format!("Connecting to {port}…"),
        |link| Ok((read_output(link)?, read_setpoint(link)?)),
        move |v, (on, cv)| {
            logger::info("power", format!("{p}: connected"));
            v.connected = true;
            v.output = Some(on);
            v.setpoint = Some(format_voltage(cv));
            v.reading_error = None;
            v.message = format!(
                "Connected. Output is {}. Setpoint {} V.",
                on_off(on),
                format_voltage(cv)
            );
        },
    )
}

fn output_message(on: bool) -> String {
    if on {
        "Output is ON. Power is being delivered.".into()
    } else {
        "Output is OFF. Power delivery is disabled.".into()
    }
}

/// `power-state.log`, opened at the first output change of the launch.
static STATE_LOG: Mutex<Option<logger::RotatingFile>> = Mutex::new(None);

/// Normal log + `power-state.log` next to it (the Python tool's state log).
fn log_output_change(app: &AppHandle, port: &str, on: bool) {
    logger::info("power", format!("{port}: output changed to {}", on_off(on)));
    let dir: PathBuf = logger::dir().unwrap_or_else(|| app.state::<AppState>().data_dir.clone());
    let line = format!(
        "{} [{port}] Power output changed to {}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
        on_off(on)
    );
    let mut log = STATE_LOG.lock().unwrap();
    // The log folder may have moved since the last write.
    let file = log.get_or_insert_with(Default::default);
    file.set_path(dir.join(STATE_LOG_FILE));
    let _ = file.write(&line);
}

// ---- meter --------------------------------------------------------------------------------

/// Read the supply about once a second while Settings → Dev → Power supply is
/// on and the supply is connected. Runs for the life of the app.
pub fn start_meter(app: AppHandle) {
    std::thread::spawn(move || {
        let mut warned: Option<String> = None;
        let mut delay = METER_INTERVAL;
        loop {
            std::thread::sleep(delay);
            delay = METER_INTERVAL;
            let st = app.state::<AppState>();
            if st.power.meter_stop.load(Ordering::Relaxed) {
                return;
            }
            let enabled = st.settings.lock().unwrap().power_supply;
            let port = match (enabled, st.power.connected_port()) {
                (true, Some(p)) => check_port(&app, &p).ok(),
                _ => None,
            };
            let Some(port) = port else {
                if st.power.view.lock().unwrap().reading.is_some() {
                    st.power.update(&app, |v| v.reading = None);
                }
                warned = None;
                continue;
            };
            let idle = |p: &PowerSupply| !p.in_use.load(Ordering::Acquire);
            let claims = st.power.claims.load(Ordering::Acquire);
            let idle_before = idle(&st.power);
            match open(&port).and_then(|mut link| read_meter(link.as_mut())) {
                Ok((on, mv, ma)) => {
                    warned = None;
                    // Only trust the output bit if no operation or cycle ran
                    // meanwhile (they report their own changes).
                    let quiet = idle_before
                        && idle(&st.power)
                        && st.power.claims.load(Ordering::Acquire) == claims;
                    let mut switched = false;
                    st.power.update(&app, |v| {
                        v.reading = Some(Reading {
                            millivolts: mv,
                            milliamps: ma,
                            at: chrono::Local::now().timestamp_millis(),
                        });
                        v.reading_error = None;
                        if quiet && v.cycle.is_none() && v.output != Some(on) {
                            switched = v.output.is_some();
                            v.output = Some(on);
                            if switched {
                                v.message = format!("{} (switched at the supply)", output_message(on));
                                v.error = false;
                            }
                        }
                    });
                    if switched {
                        log_output_change(&app, &port, on);
                        st.dvr.power_phase(&app, on, None);
                    }
                }
                Err(e) => {
                    if warned.as_ref() != Some(&e) {
                        logger::warn("power", format!("Meter: {e}"));
                        warned = Some(e.clone());
                    }
                    st.power.update(&app, |v| {
                        v.reading = None;
                        v.reading_error = Some(e);
                    });
                    delay = METER_RETRY;
                }
            }
        }
    });
}

// ---- power cycle -------------------------------------------------------------------------

/// What the cycle loop reports, so the loop itself can be tested without Tauri.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CycleEvent {
    /// Output switched (or confirmed) on/off; the phase lasts the given time.
    Phase { on: bool, changed: bool },
    /// One ON+OFF cycle finished.
    Completed,
}

/// ON for `on`, OFF for `off`, until stopped or an error. Tries to leave the
/// output OFF, unless the cycle was interrupted (then the output is left as
/// it is and the final result is `None`). Returns `(failure, final_off_result)`.
fn cycle_loop(
    opener: &dyn Fn() -> Result<Box<dyn Link>, String>,
    on: Duration,
    off: Duration,
    stop: &StopFlag,
    notify: &mut dyn FnMut(CycleEvent),
) -> (Option<String>, Option<Result<bool, String>>) {
    let switch = |want: bool| -> Result<bool, String> {
        let mut link = opener()?;
        set_output(link.as_mut(), want)
    };
    let mut failure = None;
    while !stop.is_stopped() {
        match switch(true) {
            Ok(changed) => notify(CycleEvent::Phase { on: true, changed }),
            Err(e) => {
                failure = Some(e);
                break;
            }
        }
        if stop.wait(on) {
            break;
        }
        match switch(false) {
            Ok(changed) => notify(CycleEvent::Phase { on: false, changed }),
            Err(e) => {
                failure = Some(e);
                break;
            }
        }
        if stop.wait(off) {
            break;
        }
        notify(CycleEvent::Completed);
    }
    // An error still switches OFF; an interrupt leaves the output alone.
    let last = if failure.is_none() && stop.keeps_output() {
        None
    } else {
        Some(switch(false))
    };
    (failure, last)
}

pub fn start_cycle(app: AppHandle, port: &str, on_minutes: u32, off_minutes: u32) -> Result<(), String> {
    let port = check_port(&app, port)?;
    validate_minutes("Power ON time", on_minutes)?;
    validate_minutes("Power OFF time", off_minutes)?;
    let st = app.state::<AppState>();
    st.power.require_connected(&port)?;
    st.power.claim()?;
    let flag = Arc::new(StopFlag::default());
    *st.power.stop.lock().unwrap() = Some(flag.clone());
    st.power.update(&app, |v| {
        v.port = Some(port.clone());
        v.message = "Starting cycle…".into();
        v.error = false;
        v.cycle = Some(CycleView {
            phase: CyclePhase::Starting,
            phase_ends_at: None,
            on_minutes,
            off_minutes,
            completed: 0,
        });
    });
    logger::info(
        "power",
        format!("{port}: power cycle started ({on_minutes} min ON / {off_minutes} min OFF)"),
    );

    let app2 = app.clone();
    let handle = std::thread::spawn(move || {
        let st = app2.state::<AppState>();
        let on = Duration::from_secs(on_minutes as u64 * 60);
        let off = Duration::from_secs(off_minutes as u64 * 60);
        let p = port.clone();
        let opener = move || open(&p);
        let mut notify = |ev: CycleEvent| match ev {
            CycleEvent::Phase { on: is_on, changed } => {
                if changed {
                    log_output_change(&app2, &port, is_on);
                }
                // DVR monitor: marker, and the ON phase opens a pass window.
                let cycle = st.power.view().cycle.map(|c| c.completed + 1);
                st.dvr.power_phase(&app2, is_on, cycle);
                // A stop that raced the switch keeps showing "Stopping".
                if flag.is_stopped() {
                    st.power.update(&app2, |v| v.output = Some(is_on));
                    return;
                }
                let minutes = if is_on { on_minutes } else { off_minutes };
                let ends = chrono::Local::now().timestamp_millis() + minutes as i64 * 60_000;
                st.power.update(&app2, |v| {
                    v.output = Some(is_on);
                    v.error = false;
                    v.message = format!("Output {} for {minutes} minute(s).", on_off(is_on));
                    if let Some(c) = v.cycle.as_mut() {
                        c.phase = if is_on { CyclePhase::On } else { CyclePhase::Off };
                        c.phase_ends_at = Some(ends);
                    }
                });
            }
            CycleEvent::Completed => st.power.update(&app2, |v| {
                if let Some(c) = v.cycle.as_mut() {
                    c.completed += 1;
                }
            }),
        };
        let (failure, last) = cycle_loop(&opener, on, off, &flag, &mut notify);

        let current = st.power.view().output;
        let (message, output, error) = match (&failure, last) {
            (None, None) => (
                match current {
                    Some(on) => format!("Cycle interrupted. Output left {}.", on_off(on)),
                    None => "Cycle interrupted. Output left as it was.".to_string(),
                },
                current,
                false,
            ),
            // Not reached: a failure always switches OFF.
            (Some(f), None) => (format!("Cycle failed: {f}"), current, true),
            (None, Some(Ok(changed))) => {
                if changed {
                    log_output_change(&app2, &port, false);
                    st.dvr.power_phase(&app2, false, None);
                }
                ("Cycle stopped. Output is OFF.".to_string(), Some(false), false)
            }
            (Some(f), Some(Ok(changed))) => {
                if changed {
                    log_output_change(&app2, &port, false);
                    st.dvr.power_phase(&app2, false, None);
                }
                (format!("Cycle failed: {f}. Output is OFF."), Some(false), true)
            }
            (None, Some(Err(e))) => (format!("Failed to turn output off: {e}"), None, true),
            (Some(f), Some(Err(e))) => (
                format!("Cycle failed: {f}. Failed to turn output off: {e}"),
                None,
                true,
            ),
        };
        if error {
            logger::error("power", format!("{port}: {message}"));
        } else {
            logger::info("power", format!("{port}: {message}"));
        }
        *st.power.stop.lock().unwrap() = None;
        st.power.update(&app2, |v| {
            v.cycle = None;
            v.output = output;
            v.message = message;
            v.error = error;
        });
        st.power.in_use.store(false, Ordering::Release);
    });
    *st.power.thread.lock().unwrap() = Some(handle);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voltage_parsing() {
        assert_eq!(parse_voltage("5"), Ok(500));
        assert_eq!(parse_voltage(" 5.0 "), Ok(500));
        assert_eq!(parse_voltage("05.00"), Ok(500));
        assert_eq!(parse_voltage("12.34"), Ok(1234));
        assert_eq!(parse_voltage(".5"), Ok(50));
        assert_eq!(parse_voltage("0"), Ok(0));
        assert_eq!(parse_voltage("30.00"), Ok(3000));
        assert!(parse_voltage("30.01").is_err());
        assert!(parse_voltage("5.123").is_err());
        assert!(parse_voltage("-1").is_err());
        assert!(parse_voltage("abc").is_err());
        assert!(parse_voltage("").is_err());
        assert!(parse_voltage(".").is_err());
        assert!(parse_voltage("99999999999").is_err());
        assert_eq!(format_voltage(500), "5.00");
        assert_eq!(format_voltage(1205), "12.05");
    }

    #[test]
    fn meter_reply_parsing() {
        assert_eq!(parse_reply_milli(b"0.412"), Ok(412));
        assert_eq!(parse_reply_milli(b"14.98\r\n"), Ok(14980));
        assert_eq!(parse_reply_milli(b"00.000"), Ok(0));
        assert_eq!(parse_reply_milli(b".5"), Ok(500));
        assert!(parse_reply_milli(b"\xff").is_err());
        let r = Reading { millivolts: 14980, milliamps: 412, at: 0 };
        assert_eq!((r.volts(), r.amps()), ("14.98".to_string(), "0.412".to_string()));
    }

    #[test]
    fn reply_parsing() {
        assert_eq!(parse_reply_voltage(b"05.00"), Ok(500));
        assert_eq!(parse_reply_voltage(b"12.34\r\n"), Ok(1234));
        assert_eq!(parse_reply_voltage(b"5.005"), Ok(501));
        assert!(parse_reply_voltage(b"\xff").is_err());
    }

    #[test]
    fn minutes() {
        assert!(validate_minutes("ON", 0).is_err());
        assert!(validate_minutes("ON", MAX_MINUTES + 1).is_err());
        assert_eq!(validate_minutes("ON", 30), Ok(30));
    }

    /// One test drives the shared simulated supply, so parallel tests can't race.
    #[test]
    fn simulated_supply_protocol_and_cycle() {
        let mut link = open(SIM_PORT).unwrap();
        assert_eq!(set_voltage(link.as_mut(), 1250).unwrap(), 1250);
        assert_eq!(read_setpoint(link.as_mut()).unwrap(), 1250);

        set_output(link.as_mut(), false).unwrap();
        assert!(!read_output(link.as_mut()).unwrap());
        assert_eq!(read_meter(link.as_mut()).unwrap(), (false, 0, 0));
        set_output(link.as_mut(), true).unwrap();
        let (on, mv, ma) = read_meter(link.as_mut()).unwrap();
        assert!(on);
        assert_eq!(mv, 12500);
        assert!((340..360).contains(&ma), "{ma} mA");
        set_output(link.as_mut(), false).unwrap();
        assert!(toggle_output(link.as_mut()).unwrap());
        assert!(read_output(link.as_mut()).unwrap());
        // Already on: no change.
        assert!(!set_output(link.as_mut(), true).unwrap());
        assert!(set_output(link.as_mut(), false).unwrap());

        // Cycle: several ON/OFF phases, then stop → output OFF.
        let stop = Arc::new(StopFlag::default());
        let s2 = stop.clone();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1100));
            s2.stop();
        });
        let mut events = Vec::new();
        let (failure, last) = cycle_loop(
            &|| open(SIM_PORT),
            Duration::from_millis(150),
            Duration::from_millis(150),
            &stop,
            &mut |e| events.push(e),
        );
        stopper.join().unwrap();
        assert!(failure.is_none());
        assert!(matches!(last, Some(Ok(_))));
        assert!(!read_output(link.as_mut()).unwrap(), "output left OFF");
        assert_eq!(events[0], CycleEvent::Phase { on: true, changed: true });
        assert_eq!(events[1], CycleEvent::Phase { on: false, changed: true });
        assert!(events.contains(&CycleEvent::Completed));

        // Interrupt during the ON phase: the output stays ON.
        let stop = Arc::new(StopFlag::default());
        let s2 = stop.clone();
        let interrupter = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            s2.interrupt();
        });
        let (failure, last) = cycle_loop(
            &|| open(SIM_PORT),
            Duration::from_secs(10),
            Duration::from_secs(10),
            &stop,
            &mut |_| {},
        );
        interrupter.join().unwrap();
        assert!(failure.is_none());
        assert!(last.is_none(), "interrupt doesn't switch");
        assert!(read_output(link.as_mut()).unwrap(), "output left ON");
        set_output(link.as_mut(), false).unwrap();
    }

    #[test]
    fn cycle_failure_still_reports() {
        let stop = StopFlag::default();
        let mut events = Vec::new();
        let (failure, last) = cycle_loop(
            &|| Err("unplugged".to_string()),
            Duration::from_millis(10),
            Duration::from_millis(10),
            &stop,
            &mut |e| events.push(e),
        );
        assert_eq!(failure.as_deref(), Some("unplugged"));
        assert!(matches!(last, Some(Err(_))));
        assert!(events.is_empty());
    }

    #[test]
    fn stop_flag_wakes_waiter() {
        let f = Arc::new(StopFlag::default());
        let f2 = f.clone();
        let t = Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            f2.stop();
        });
        assert!(f.wait(Duration::from_secs(10)));
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn config_defaults_match_python() {
        let c: PowerConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(c.voltage, "5.00");
        assert_eq!((c.on_minutes, c.off_minutes), (30, 10));
    }
}
