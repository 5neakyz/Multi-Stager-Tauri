//! `Transport` abstracts "a serial port" so the device actor, XMODEM and the
//! staging runner work identically against real hardware ([`SerialTransport`])
//! and the built-in simulator ([`super::sim::SimTransport`]).

use std::io::{self, Read, Write};
use std::time::Duration;

use crate::protocol::timing::BAUD_RATE;

pub trait Transport: Send {
    /// Read whatever is available, waiting at most `timeout`. `Ok(0)` = timed out.
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize>;
    /// Write all bytes (blocking).
    fn write_all(&mut self, data: &[u8]) -> io::Result<()>;
}

/// A real COM port opened 115200 8N1, no flow control (doc 02 §1).
pub struct SerialTransport {
    port: Box<dyn serialport::SerialPort>,
    current_timeout: Duration,
}

const WRITE_TIMEOUT: Duration = Duration::from_millis(1000);

impl SerialTransport {
    pub fn open(name: &str) -> Result<Self, String> {
        let port = serialport::new(name, BAUD_RATE)
            .data_bits(serialport::DataBits::Eight)
            .parity(serialport::Parity::None)
            .stop_bits(serialport::StopBits::One)
            .flow_control(serialport::FlowControl::None)
            .timeout(Duration::from_millis(100))
            .open()
            .map_err(|e| describe_open_error(name, &e))?;
        Ok(Self {
            port,
            current_timeout: Duration::from_millis(100),
        })
    }

    fn set_timeout(&mut self, timeout: Duration) -> io::Result<()> {
        if self.current_timeout != timeout {
            self.port
                .set_timeout(timeout)
                .map_err(|e| io::Error::other(e.to_string()))?;
            self.current_timeout = timeout;
        }
        Ok(())
    }
}

/// Fix D-10: name the port and the reason; translate the common Windows
/// "Access is denied" into something a technician can act on.
fn describe_open_error(name: &str, e: &serialport::Error) -> String {
    let text = e.to_string();
    let lower = text.to_lowercase();
    if lower.contains("access is denied") || lower.contains("busy") || lower.contains("in use") {
        format!("{name}: port in use by another application (Tera Term / PuTTY?)")
    } else if matches!(e.kind(), serialport::ErrorKind::NoDevice) || lower.contains("cannot find") {
        format!("{name}: device not found (unplugged?)")
    } else {
        format!("{name}: cannot open port — {text}")
    }
}

impl Transport for SerialTransport {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        self.set_timeout(timeout)?;
        match self.port.read(buf) {
            Ok(n) => Ok(n),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => Ok(0),
            Err(e) => Err(e),
        }
    }

    fn write_all(&mut self, data: &[u8]) -> io::Result<()> {
        self.set_timeout(WRITE_TIMEOUT)?;
        self.port.write_all(data)?;
        self.port.flush()
    }
}
