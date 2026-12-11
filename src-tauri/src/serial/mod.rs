//! Serial layer: port enumeration, the `Transport` trait, the real serial
//! transport and the built-in simulated unit.

pub mod ports;
pub mod sim;
pub mod transport;

use transport::{SerialTransport, Transport};

/// Open a port by name: `SIMn` → simulated unit, anything else → real serial port.
pub fn open(name: &str) -> Result<Box<dyn Transport>, String> {
    if let Some(index) = sim::sim_index(name) {
        Ok(Box::new(sim::SimTransport::new(name, index)))
    } else {
        Ok(Box::new(SerialTransport::open(name)?))
    }
}
