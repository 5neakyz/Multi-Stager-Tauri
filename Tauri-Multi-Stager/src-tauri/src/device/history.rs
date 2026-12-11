//! Raw terminal scrollback per device, kept in Rust.
//!
//! This is what makes tab switching lossless: when the Devices view (and its
//! xterm.js instances) is destroyed and recreated, each terminal asks for
//! [`TerminalHistory::snapshot`] and replays it, then continues with live
//! `terminal://data` chunks.
//!
//! Every byte has an absolute **offset** (monotonic for the life of the
//! device). Live chunks carry their start offset, so the UI can drop the part
//! of a chunk it already received in the snapshot — no gaps, no duplicates,
//! regardless of the order the snapshot reply and live events arrive.

use std::collections::VecDeque;

use crate::protocol::timing::TERMINAL_HISTORY_BYTES;

#[derive(Debug)]
pub struct TerminalHistory {
    buf: VecDeque<u8>,
    /// Absolute offset of the byte *after* the last one stored.
    end: u64,
    cap: usize,
}

impl Default for TerminalHistory {
    fn default() -> Self {
        Self::with_capacity(TERMINAL_HISTORY_BYTES)
    }
}

impl TerminalHistory {
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            buf: VecDeque::with_capacity(cap.min(64 * 1024)),
            end: 0,
            cap,
        }
    }

    /// Append bytes; returns the absolute offset of the first appended byte.
    pub fn push(&mut self, data: &[u8]) -> u64 {
        let start = self.end;
        self.buf.extend(data);
        if self.buf.len() > self.cap {
            let excess = self.buf.len() - self.cap;
            self.buf.drain(..excess);
        }
        self.end += data.len() as u64;
        start
    }

    /// All retained bytes and the end offset they reach.
    pub fn snapshot(&self) -> (Vec<u8>, u64) {
        let (a, b) = self.buf.as_slices();
        let mut v = Vec::with_capacity(a.len() + b.len());
        v.extend_from_slice(a);
        v.extend_from_slice(b);
        (v, self.end)
    }

    /// Drop the scrollback (offsets keep counting).
    pub fn clear(&mut self) {
        self.buf.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_are_monotonic_and_capped() {
        let mut h = TerminalHistory::with_capacity(8);
        assert_eq!(h.push(b"hello"), 0);
        assert_eq!(h.push(b"world!"), 5);
        let (bytes, end) = h.snapshot();
        assert_eq!(end, 11);
        assert_eq!(bytes, b"loworld!");
        h.clear();
        assert_eq!(h.push(b"x"), 11);
    }
}
