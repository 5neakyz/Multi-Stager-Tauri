//! Bench IO board (Power view): a Devantech / Robot Electronics
//! USB-OPTO-RLY88 — 8 relays and 8 opto inputs on a USB virtual COM port —
//! as used by the DVR production test jig (`ButtonIOConnect`, `ButtonCh1..8`,
//! `ButtonAllOff`).
//!
//! Protocol (robot-electronics.co.uk/htm/usb_opto_rly88tech.htm): single
//! command bytes, the port's baud rate etc. are ignored (full-speed USB).
//!
//! | byte        | meaning                                   | reply  |
//! |-------------|-------------------------------------------|--------|
//! | `0x5A`      | software version                          | 2 bytes: module ID (12), version |
//! | `0x5B`      | relay states                              | 1 byte, bit set = relay powered |
//! | `0x64`      | all relays on                             | none   |
//! | `0x65–0x6C` | relay 1–8 on                              | none   |
//! | `0x6E`      | all relays off                            | none   |
//! | `0x6F–0x76` | relay 1–8 off                             | none   |
//!
//! Relay 1 is bit 0 of the state byte (Devantech convention; the page shows
//! all-on as 255 but doesn't name the bit order).
//!
//! Unlike the power supply, the port stays open between Connect and
//! Disconnect, as in the original test tool. Every switch is read back with
//! `0x5B`, so the view always shows what the board reports. Relays keep their
//! state when the port is closed; Disconnect doesn't change them.
//!
//! `SIMIO` is a built-in simulated board (shown while the simulator is on).
//!
//! Rust owns the state; the UI follows `state://io` ([`IoView`]).

use std::io::{Read, Write};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::events;
use crate::logger;
use crate::state::AppState;

/// Port name of the simulated board.
pub const SIM_PORT: &str = "SIMIO";
pub const CHANNELS: u8 = 8;
/// Module ID the board sends first in its version reply.
pub const MODULE_ID: u8 = 12;

const CMD_VERSION: u8 = 0x5A;
const CMD_GET_RELAYS: u8 = 0x5B;
const CMD_ALL_OFF: u8 = 0x6E;
const CMD_RELAY_ON: u8 = 0x65; // + channel - 1
const CMD_RELAY_OFF: u8 = 0x6F; // + channel - 1

/// Ignored by the board, but the port needs some settings.
const BAUD_RATE: u32 = 19200;
const READ_TIMEOUT: Duration = Duration::from_millis(500);

// ---- link: real serial port or the simulated board -----------------------------------

pub trait Link: Send {
    fn write(&mut self, data: &[u8]) -> Result<(), String>;
    /// Clear pending input, send one command byte and read exactly `len` bytes.
    fn query(&mut self, command: u8, len: usize) -> Result<Vec<u8>, String>;
}

struct SerialLink {
    port: Box<dyn serialport::SerialPort>,
    name: String,
}

impl SerialLink {
    fn open(name: &str) -> Result<Self, String> {
        let port = serialport::new(name, BAUD_RATE)
            .data_bits(serialport::DataBits::Eight)
            .parity(serialport::Parity::None)
            .stop_bits(serialport::StopBits::Two)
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
                    format!("{name}: IO board not found (unplugged?)")
                } else {
                    format!("{name}: cannot open port — {text}")
                }
            })?;
        Ok(Self {
            port,
            name: name.to_string(),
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

    fn query(&mut self, command: u8, len: usize) -> Result<Vec<u8>, String> {
        let _ = self.port.clear(serialport::ClearBuffer::Input);
        self.write(&[command])?;
        let mut out = vec![0u8; len];
        let mut got = 0;
        while got < len {
            match self.port.read(&mut out[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => break,
                Err(e) => return Err(format!("{}: read failed — {e}", self.name)),
            }
        }
        if got < len {
            return Err(format!(
                "The IO board on {} did not reply to command 0x{command:02X}",
                self.name
            ));
        }
        Ok(out)
    }
}

/// The simulated board: its relays survive between connections, like the real one.
static SIM_RELAYS: Mutex<u8> = Mutex::new(0);

struct SimLink;

impl Link for SimLink {
    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let mut r = SIM_RELAYS.lock().unwrap();
        for &b in data {
            match b {
                0x64 => *r = 0xFF,
                CMD_ALL_OFF => *r = 0,
                0x65..=0x6C => *r |= 1 << (b - CMD_RELAY_ON),
                0x6F..=0x76 => *r &= !(1 << (b - CMD_RELAY_OFF)),
                _ => {}
            }
        }
        Ok(())
    }

    fn query(&mut self, command: u8, len: usize) -> Result<Vec<u8>, String> {
        let reply = match command {
            CMD_VERSION => vec![MODULE_ID, 1],
            CMD_GET_RELAYS => vec![*SIM_RELAYS.lock().unwrap()],
            _ => vec![],
        };
        if reply.len() != len {
            return Err(format!("The simulated IO board did not reply to 0x{command:02X}"));
        }
        Ok(reply)
    }
}

fn open(port: &str) -> Result<Box<dyn Link>, String> {
    if port.eq_ignore_ascii_case(SIM_PORT) {
        Ok(Box::new(SimLink))
    } else {
        Ok(Box::new(SerialLink::open(port)?))
    }
}

// ---- protocol ------------------------------------------------------------------------

/// Check the board answers as a USB-OPTO-RLY88. Returns its software version.
pub fn identify(link: &mut dyn Link) -> Result<u8, String> {
    let r = link.query(CMD_VERSION, 2)?;
    if r[0] != MODULE_ID {
        return Err(format!(
            "The device answered with module ID {} — not a USB-OPTO-RLY88 (expected {MODULE_ID})",
            r[0]
        ));
    }
    Ok(r[1])
}

/// Relay states, bit 0 = channel 1.
pub fn read_relays(link: &mut dyn Link) -> Result<u8, String> {
    Ok(link.query(CMD_GET_RELAYS, 1)?[0])
}

/// Switch one channel (1–8) and return the states the board reports afterwards.
pub fn set_relay(link: &mut dyn Link, channel: u8, on: bool) -> Result<u8, String> {
    check_channel(channel)?;
    let base = if on { CMD_RELAY_ON } else { CMD_RELAY_OFF };
    link.write(&[base + channel - 1])?;
    let states = read_relays(link)?;
    if (states & bit(channel) != 0) != on {
        return Err(format!(
            "Channel {channel} did not switch {} (the board reports it {})",
            on_off(on),
            on_off(!on)
        ));
    }
    Ok(states)
}

/// All relays off; returns the reported states (0 when it worked).
pub fn all_off(link: &mut dyn Link) -> Result<u8, String> {
    link.write(&[CMD_ALL_OFF])?;
    let states = read_relays(link)?;
    if states != 0 {
        return Err("Not every channel switched off".into());
    }
    Ok(states)
}

fn check_channel(channel: u8) -> Result<(), String> {
    if (1..=CHANNELS).contains(&channel) {
        Ok(())
    } else {
        Err(format!("Channel must be 1 to {CHANNELS}"))
    }
}

fn bit(channel: u8) -> u8 {
    1 << (channel - 1)
}

fn on_off(on: bool) -> &'static str {
    if on { "ON" } else { "OFF" }
}

/// `[true, false, …]` for channels 1–8.
fn channels(states: u8) -> Vec<bool> {
    (1..=CHANNELS).map(|c| states & bit(c) != 0).collect()
}

// ---- view state (state://io) -----------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IoView {
    pub connected: bool,
    /// Port while connected (or of the last attempt).
    pub port: Option<String>,
    /// Board software version, while connected.
    pub version: Option<u8>,
    /// Channels 1–8; empty until read.
    pub channels: Vec<bool>,
    pub message: String,
    pub error: bool,
}

impl Default for IoView {
    fn default() -> Self {
        Self {
            connected: false,
            port: None,
            version: None,
            channels: Vec::new(),
            message: "Not connected".into(),
            error: false,
        }
    }
}

#[derive(Default)]
pub struct IoBoard {
    view: Mutex<IoView>,
    /// The open board, while connected. Held during each exchange, so commands
    /// never interleave.
    link: Mutex<Option<Box<dyn Link>>>,
}

impl IoBoard {
    pub fn view(&self) -> IoView {
        self.view.lock().unwrap().clone()
    }

    /// The port currently held open, if any.
    pub fn connected_port(&self) -> Option<String> {
        let v = self.view.lock().unwrap();
        v.connected.then(|| v.port.clone()).flatten()
    }

    fn update(&self, app: &AppHandle, f: impl FnOnce(&mut IoView)) {
        let v = {
            let mut v = self.view.lock().unwrap();
            f(&mut v);
            v.clone()
        };
        let _ = app.emit(events::IO, v);
    }

    /// Close the port (relays keep their state).
    pub fn disconnect(&self, app: &AppHandle) {
        let was = self.link.lock().unwrap().take().is_some();
        if was {
            let port = self.view().port.unwrap_or_default();
            logger::info("io", format!("{port}: IO board disconnected"));
        }
        self.update(app, |v| {
            v.connected = false;
            v.version = None;
            v.channels.clear();
            v.message = "Disconnected".into();
            v.error = false;
        });
    }

    /// App exit: just close the port.
    pub fn shutdown(&self) {
        self.link.lock().unwrap().take();
    }
}

// ---- operations (called from commands) -------------------------------------------------

fn check_port(app: &AppHandle, port: &str) -> Result<String, String> {
    let port = port.trim();
    if port.is_empty() {
        return Err("Choose the IO board's serial port.".into());
    }
    let st = app.state::<AppState>();
    if st.devices.shared(port).is_some() {
        return Err(format!(
            "{port} is connected as a unit. Disconnect it or choose the IO board's port."
        ));
    }
    if st
        .settings
        .lock()
        .unwrap()
        .power
        .port
        .as_deref()
        .is_some_and(|p| p.eq_ignore_ascii_case(port))
    {
        return Err(format!("{port} is the power supply's port."));
    }
    if port.eq_ignore_ascii_case(SIM_PORT) {
        if !st.settings.lock().unwrap().simulator_enabled {
            return Err("Enable the simulator in Settings → Dev to use the simulated IO board.".into());
        }
        return Ok(SIM_PORT.to_string());
    }
    Ok(port.to_string())
}

/// Open the port, check it is a USB-OPTO-RLY88 and read the relays.
pub fn connect(app: &AppHandle, port: &str) -> Result<(), String> {
    let port = check_port(app, port)?;
    let st = app.state::<AppState>();
    let mut slot = st.io.link.lock().unwrap();
    // Reconnecting: close the old port first (it may be the same one).
    slot.take();
    let result = open(&port).and_then(|mut link| {
        let version = identify(link.as_mut())?;
        let states = read_relays(link.as_mut())?;
        Ok((link, version, states))
    });
    match result {
        Ok((link, version, states)) => {
            *slot = Some(link);
            drop(slot);
            logger::info("io", format!("{port}: IO board connected (version {version})"));
            st.io.update(app, |v| {
                v.connected = true;
                v.port = Some(port.clone());
                v.version = Some(version);
                v.channels = channels(states);
                v.message = "Connected and present".into();
                v.error = false;
            });
            Ok(())
        }
        Err(e) => {
            drop(slot);
            logger::error("io", format!("{port}: {e}"));
            st.io.update(app, |v| {
                v.connected = false;
                v.port = Some(port.clone());
                v.version = None;
                v.channels.clear();
                v.message = format!("Error: {e}");
                v.error = true;
            });
            Err(e)
        }
    }
}

/// Run `op` on the open board and show the relay states it returns. A failed
/// exchange closes the port (the board was most likely unplugged).
fn with_link(
    app: &AppHandle,
    op: impl FnOnce(&mut dyn Link) -> Result<u8, String>,
    done: impl FnOnce(&str) -> String,
) -> Result<(), String> {
    let st = app.state::<AppState>();
    let mut slot = st.io.link.lock().unwrap();
    let Some(link) = slot.as_mut() else {
        return Err("Connect the IO board first.".into());
    };
    let port = st.io.view().port.unwrap_or_default();
    match op(link.as_mut()) {
        Ok(states) => {
            drop(slot);
            let message = done(&port);
            logger::info("io", format!("{port}: {message}"));
            st.io.update(app, |v| {
                v.channels = channels(states);
                v.message = message;
                v.error = false;
            });
            Ok(())
        }
        Err(e) => {
            // Re-read to show the true state; if even that fails, let go of the port.
            let states = read_relays(link.as_mut());
            let lost = states.is_err();
            if lost {
                slot.take();
            }
            drop(slot);
            logger::error("io", format!("{port}: {e}"));
            st.io.update(app, |v| {
                if let Ok(s) = states {
                    v.channels = channels(s);
                }
                if lost {
                    v.connected = false;
                    v.version = None;
                    v.channels.clear();
                    v.message = format!("Error: {e}. Disconnected.");
                } else {
                    v.message = format!("Error: {e}");
                }
                v.error = true;
            });
            Err(e)
        }
    }
}

pub fn set_channel(app: &AppHandle, channel: u8, on: bool) -> Result<(), String> {
    check_channel(channel)?;
    with_link(
        app,
        |link| set_relay(link, channel, on),
        |_| format!("Channel {channel} {}", on_off(on)),
    )
}

pub fn switch_all_off(app: &AppHandle) -> Result<(), String> {
    with_link(app, all_off, |_| "All channels OFF".into())
}

/// Re-read the relay states (e.g. after switching on the board elsewhere).
pub fn refresh(app: &AppHandle) -> Result<(), String> {
    with_link(app, read_relays, |_| "Channel states read".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test drives the shared simulated board, so parallel tests can't race.
    #[test]
    fn simulated_board_protocol() {
        let mut link = open(SIM_PORT).unwrap();
        assert_eq!(identify(link.as_mut()), Ok(1));
        assert_eq!(all_off(link.as_mut()), Ok(0));
        assert_eq!(set_relay(link.as_mut(), 1, true), Ok(0b0000_0001));
        assert_eq!(set_relay(link.as_mut(), 8, true), Ok(0b1000_0001));
        assert_eq!(set_relay(link.as_mut(), 1, false), Ok(0b1000_0000));
        assert_eq!(read_relays(link.as_mut()), Ok(0b1000_0000));
        assert!(set_relay(link.as_mut(), 0, true).is_err());
        assert!(set_relay(link.as_mut(), 9, true).is_err());
        assert_eq!(all_off(link.as_mut()), Ok(0));
    }

    #[test]
    fn command_bytes() {
        // Channel 1 → 0x65 / 0x6F, channel 8 → 0x6C / 0x76.
        assert_eq!(CMD_RELAY_ON + CHANNELS - 1, 0x6C);
        assert_eq!(CMD_RELAY_OFF + CHANNELS - 1, 0x76);
        assert_eq!(
            channels(0b1000_0101),
            vec![true, false, true, false, false, false, false, true]
        );
    }
}
