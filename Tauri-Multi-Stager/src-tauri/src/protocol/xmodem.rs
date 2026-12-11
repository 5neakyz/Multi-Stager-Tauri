//! XMODEM-1K sender (doc 02 §6).
//!
//! Replaces the Python `xmodem==0.5.0` library + `getc`/`putc` callbacks. Owning
//! the implementation gives us:
//! * progress counted on **ACK** with the real payload size of each block
//!   (fix D-8 — retransmissions are no longer double counted, and the last,
//!   padded block counts only its real bytes, like `Calc_sent_bytes`);
//! * honoured timeouts (fix D-7);
//! * cooperative cancellation (sends CAN CAN CAN).
//!
//! Framing: `STX | seq | 255-seq | 1024 data | CRC16 hi | CRC16 lo` (CRC mode) or
//! a one-byte arithmetic checksum when the receiver asked with NAK.
//! Every block is 1024 bytes; the final block is padded with 0x1A.
//!
//! The *start* handshake (waiting for the receiver's first `C`/NAK) is done by
//! the device actor, because it must keep feeding the download prompt text to
//! the terminal until the receiver starts. [`send`] begins with the first block.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::serial::transport::Transport;

pub const SOH: u8 = 0x01;
pub const STX: u8 = 0x02;
pub const EOT: u8 = 0x04;
pub const ACK: u8 = 0x06;
pub const NAK: u8 = 0x15;
pub const CAN: u8 = 0x18;
pub const CRC_REQUEST: u8 = b'C';
pub const PAD: u8 = 0x1A;
pub const BLOCK_SIZE: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumMode {
    /// Receiver started with `C`.
    Crc16,
    /// Receiver started with NAK.
    Sum8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmodemError {
    Cancelled,
    CancelledByReceiver,
    TooManyRetries { block: usize },
    NoEotAck,
    Io(String),
}

impl std::fmt::Display for XmodemError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            XmodemError::Cancelled => write!(f, "transfer cancelled"),
            XmodemError::CancelledByReceiver => write!(f, "receiver cancelled the transfer"),
            XmodemError::TooManyRetries { block } => {
                write!(f, "too many retries on block {block}")
            }
            XmodemError::NoEotAck => write!(f, "no ACK for end of transmission"),
            XmodemError::Io(e) => write!(f, "serial error: {e}"),
        }
    }
}

pub struct XmodemConfig {
    pub ack_timeout: Duration,
    pub retries: u32,
}

/// CRC-16/XMODEM (poly 0x1021, init 0).
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

pub fn build_block(seq: u8, chunk: &[u8], mode: ChecksumMode) -> Vec<u8> {
    let mut packet = Vec::with_capacity(3 + BLOCK_SIZE + 2);
    packet.push(STX);
    packet.push(seq);
    packet.push(255 - seq);
    let mut data = chunk.to_vec();
    data.resize(BLOCK_SIZE, PAD);
    packet.extend_from_slice(&data);
    match mode {
        ChecksumMode::Crc16 => {
            let crc = crc16(&data);
            packet.push((crc >> 8) as u8);
            packet.push((crc & 0xFF) as u8);
        }
        ChecksumMode::Sum8 => {
            let sum = data.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
            packet.push(sum);
        }
    }
    packet
}

enum Response {
    Ack,
    Nak,
    Cancel,
    Timeout,
}

/// Wait for ACK/NAK/CAN. Other bytes (stray `C`s, noise) are ignored, except a
/// `C` while the first block is outstanding, which the receiver uses as NAK.
fn wait_response(
    t: &mut dyn Transport,
    timeout: Duration,
    first_block: bool,
    cancel: &AtomicBool,
) -> Result<Response, XmodemError> {
    let deadline = Instant::now() + timeout;
    // One byte at a time (like the Python library's getc(1)): anything the unit
    // prints right after the final ACK — e.g. the ML30 "'Ctrl X' to stop
    // waiting" prompt — must stay unread for the terminal / install checker.
    let mut buf = [0u8; 1];
    let mut saw_can = false;
    while Instant::now() < deadline {
        if cancel.load(Ordering::Relaxed) {
            return Err(XmodemError::Cancelled);
        }
        let n = t
            .read(&mut buf, Duration::from_millis(50))
            .map_err(|e| XmodemError::Io(e.to_string()))?;
        for &b in &buf[..n] {
            match b {
                ACK => return Ok(Response::Ack),
                NAK => return Ok(Response::Nak),
                CRC_REQUEST if first_block => return Ok(Response::Nak),
                CAN => {
                    if saw_can {
                        return Ok(Response::Cancel);
                    }
                    saw_can = true;
                }
                _ => {}
            }
        }
    }
    if saw_can {
        return Ok(Response::Cancel);
    }
    Ok(Response::Timeout)
}

fn abort(t: &mut dyn Transport) {
    let _ = t.write_all(&[CAN, CAN, CAN]);
}

/// Send `data`. `progress(n)` is called after each ACKed block with the number
/// of **real** payload bytes in that block. Returns the total payload sent.
pub fn send(
    t: &mut dyn Transport,
    data: &[u8],
    mode: ChecksumMode,
    cfg: &XmodemConfig,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<u64, XmodemError> {
    let mut seq: u8 = 1;
    let mut sent: u64 = 0;

    for (index, chunk) in data.chunks(BLOCK_SIZE).enumerate() {
        let packet = build_block(seq, chunk, mode);
        let mut failures = 0;
        loop {
            if cancel.load(Ordering::Relaxed) {
                abort(t);
                return Err(XmodemError::Cancelled);
            }
            t.write_all(&packet)
                .map_err(|e| XmodemError::Io(e.to_string()))?;
            match wait_response(t, cfg.ack_timeout, index == 0, cancel) {
                Ok(Response::Ack) => {
                    sent += chunk.len() as u64;
                    progress(chunk.len() as u64);
                    break;
                }
                Ok(Response::Cancel) => return Err(XmodemError::CancelledByReceiver),
                Ok(Response::Nak) | Ok(Response::Timeout) => {
                    failures += 1;
                    if failures >= cfg.retries {
                        abort(t);
                        return Err(XmodemError::TooManyRetries { block: index + 1 });
                    }
                }
                Err(XmodemError::Cancelled) => {
                    abort(t);
                    return Err(XmodemError::Cancelled);
                }
                Err(e) => return Err(e),
            }
        }
        seq = seq.wrapping_add(1);
    }

    for _ in 0..cfg.retries {
        t.write_all(&[EOT])
            .map_err(|e| XmodemError::Io(e.to_string()))?;
        match wait_response(t, cfg.ack_timeout, false, cancel)? {
            Response::Ack => return Ok(sent),
            Response::Cancel => return Err(XmodemError::CancelledByReceiver),
            Response::Nak | Response::Timeout => continue,
        }
    }
    Err(XmodemError::NoEotAck)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serial::sim::SimTransport;

    #[test]
    fn crc16_xmodem_check_value() {
        // Standard check value for CRC-16/XMODEM over "123456789".
        assert_eq!(crc16(b"123456789"), 0x31C3);
    }

    #[test]
    fn block_layout_and_padding() {
        let b = build_block(1, b"abc", ChecksumMode::Crc16);
        assert_eq!(b.len(), 3 + 1024 + 2);
        assert_eq!(&b[..3], &[STX, 1, 254]);
        assert_eq!(&b[3..6], b"abc");
        assert!(b[6..1027].iter().all(|&x| x == PAD));
    }

    #[test]
    fn sends_file_to_simulated_receiver_with_exact_progress() {
        // 2.5 blocks of data: progress must equal the file size exactly.
        let data: Vec<u8> = (0..2560u32).map(|i| (i % 251) as u8).collect();
        let mut sim = SimTransport::new_for_test("SIMX");
        sim.enter_download_for_test();
        let cancel = AtomicBool::new(false);
        let mut progress_total = 0u64;
        let mut calls = 0;
        let cfg = XmodemConfig {
            ack_timeout: Duration::from_secs(2),
            retries: 5,
        };
        let sent = send(
            &mut sim,
            &data,
            ChecksumMode::Crc16,
            &cfg,
            &cancel,
            &mut |n| {
                progress_total += n;
                calls += 1;
            },
        )
        .expect("transfer succeeds");
        assert_eq!(sent, 2560);
        assert_eq!(progress_total, 2560);
        assert_eq!(calls, 3);
        assert_eq!(sim.received_for_test(), data);
    }

    #[test]
    fn cancel_aborts_transfer() {
        let data = vec![0u8; 4096];
        let mut sim = SimTransport::new_for_test("SIMX");
        sim.enter_download_for_test();
        let cancel = AtomicBool::new(true);
        let cfg = XmodemConfig {
            ack_timeout: Duration::from_secs(1),
            retries: 3,
        };
        let r = send(
            &mut sim,
            &data,
            ChecksumMode::Crc16,
            &cfg,
            &cancel,
            &mut |_| {},
        );
        assert_eq!(r, Err(XmodemError::Cancelled));
    }
}
