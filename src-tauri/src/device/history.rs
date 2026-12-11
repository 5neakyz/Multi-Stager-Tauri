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

/// Makes the unit's clear-screen start a fresh page in xterm.js.
///
/// The firmware starts each redraw with `ESC [2J` (erase display) but never
/// homes the cursor (old ANSI.SYS-style terminals did that implicitly). In
/// xterm.js the erase leaves the cursor on the bottom row, so every redraw
/// scrolled the previous one into scrollback: on the 1 s Status screen the
/// scrollback grew forever and the scrollbar shrank.
///
/// After each `ESC [2J` we add `ESC [H` (cursor home) and `ESC [3J` (erase
/// scrollback). A screen taller than the panel (the Status screen is 28
/// lines) still overflows, but only by its own height: the scrollable area
/// is exactly one screen and stays constant across redraws. Earlier screens
/// are not kept — on the unit they were cleared too.
///
/// Streaming-safe: the sequence may be split across serial reads. Only the
/// display stream (history + `terminal://data`) is filtered; parsing still
/// sees the raw bytes.
#[derive(Debug, Default)]
pub struct ClearHomeFilter {
    matched: usize,
}

impl ClearHomeFilter {
    const SEQ: &'static [u8] = b"\x1b[2J";
    const HOME: &'static [u8] = b"\x1b[H\x1b[3J";

    pub fn apply(&mut self, input: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(input.len() + 8);
        for &b in input {
            out.push(b);
            if b == Self::SEQ[self.matched] {
                self.matched += 1;
                if self.matched == Self::SEQ.len() {
                    out.extend_from_slice(Self::HOME);
                    self.matched = 0;
                }
            } else {
                self.matched = usize::from(b == Self::SEQ[0]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_screen_gets_cursor_home() {
        let mut f = ClearHomeFilter::default();
        assert_eq!(f.apply(b"a\x1b[2J\rX"), b"a\x1b[2J\x1b[H\x1b[3J\rX");
        // split across reads
        assert_eq!(f.apply(b"\x1b["), b"\x1b[");
        assert_eq!(f.apply(b"2J!"), b"2J\x1b[H\x1b[3J!");
        // other sequences untouched; ESC ESC [2J still matches
        assert_eq!(
            f.apply(b"\x1b[2K\x1b\x1b[2J"),
            b"\x1b[2K\x1b\x1b[2J\x1b[H\x1b[3J"
        );
    }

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
