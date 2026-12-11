//! COM port enumeration (P-1, N-10): numeric sort (`COM2` before `COM10`) and
//! USB descriptions so technicians can tell adapters apart.

use serde::Serialize;

use super::sim;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PortInfo {
    pub name: String,
    pub description: String,
    pub simulated: bool,
    pub usb_vid: Option<u16>,
    pub usb_pid: Option<u16>,
    pub serial_number: Option<String>,
}

/// Sort key: alphabetic prefix, then the trailing number numerically.
pub fn sort_key(name: &str) -> (String, u64, String) {
    let digits_at = name
        .rfind(|c: char| !c.is_ascii_digit())
        .map(|i| i + 1)
        .unwrap_or(0);
    let (prefix, digits) = name.split_at(digits_at);
    let number = digits.parse::<u64>().unwrap_or(u64::MAX);
    (prefix.to_uppercase(), number, name.to_string())
}

pub fn sort_names(names: &mut [String]) {
    names.sort_by_key(|n| sort_key(n));
}

/// Enumerate real ports, plus `SIM1..SIMn` when the simulator is enabled.
pub fn list(sim_count: u8) -> Result<Vec<PortInfo>, String> {
    let mut out: Vec<PortInfo> = serialport::available_ports()
        .map_err(|e| format!("cannot list serial ports: {e}"))?
        .into_iter()
        .map(|p| {
            let (description, vid, pid, sn) = match p.port_type {
                serialport::SerialPortType::UsbPort(usb) => {
                    let mut d = usb
                        .product
                        .clone()
                        .or(usb.manufacturer.clone())
                        .unwrap_or_else(|| "USB serial".into());
                    if let Some(sn) = &usb.serial_number {
                        d = format!("{d} · SN {sn}");
                    }
                    (d, Some(usb.vid), Some(usb.pid), usb.serial_number)
                }
                serialport::SerialPortType::BluetoothPort => ("Bluetooth".into(), None, None, None),
                serialport::SerialPortType::PciPort => ("PCI serial".into(), None, None, None),
                serialport::SerialPortType::Unknown => ("Serial port".into(), None, None, None),
            };
            PortInfo {
                name: p.port_name,
                description,
                simulated: false,
                usb_vid: vid,
                usb_pid: pid,
                serial_number: sn,
            }
        })
        .collect();

    for i in 1..=sim_count as u32 {
        out.push(PortInfo {
            name: format!("SIM{i}"),
            description: sim::describe(i),
            simulated: true,
            usb_vid: None,
            usb_pid: None,
            serial_number: None,
        });
    }

    out.sort_by_key(|p| sort_key(&p.name));
    out.dedup_by(|a, b| a.name == b.name);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn com_ports_sort_numerically() {
        let mut v: Vec<String> = ["COM10", "COM2", "COM1", "SIM2", "COM3", "SIM10", "SIM1"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        sort_names(&mut v);
        assert_eq!(
            v,
            ["COM1", "COM2", "COM3", "COM10", "SIM1", "SIM2", "SIM10"]
        );
    }
}
