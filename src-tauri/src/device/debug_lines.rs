//! Spots the unit's debug output in the raw byte stream.
//!
//! Nearly every debug line starts with the unit's own timestamp,
//! `dd/mm/yy,hh:mm:ss ` (`15/05/23,15:06:49 GSM: ConnID 1 ready`). The match
//! runs on the raw text, one line at a time (split on CR / LF), and the stamp
//! must be at the **start** of the line: the status screen shows the same date
//! format mid-line (`SG14 Time\t:16/07/24,13:46:49`), which must not count.
//!
//! Lines can arrive split across reads, so the start of the current line is
//! kept between calls.
//!
//! It also spots the **ready lines**: the debug lines a unit prints when its
//! main loop starts and it begins answering keys (dev logs, 2026-12-14):
//! `Starting Main Loop` (ML12, SG14, ~2 s after `Hello`) and
//! `Debug on PORTA!!!`. Auto stage checks in on these at once instead of
//! waiting for the boot chatter to go quiet.

/// `dd/mm/yy,hh:mm:ss ` — 18 bytes, ending with a space.
const STAMP_LEN: usize = 18;

/// Text of a debug line that means "the unit now answers keys".
const READY_MARKERS: [&[u8]; 2] = [b"Starting Main Loop", b"Debug on PORTA"];
/// Only this much of a debug line is kept to look for a ready marker.
const LINE_KEEP: usize = STAMP_LEN + 40;

/// What one [`DebugLineMatcher::feed`] call saw.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DebugSeen {
    /// A debug line started.
    pub debug: bool,
    /// A ready line (`Starting Main Loop`, `Debug on PORTA`) was printed.
    pub ready: bool,
}

#[derive(Debug, Default)]
pub struct DebugLineMatcher {
    /// The current line so far (at most [`LINE_KEEP`] bytes).
    head: Vec<u8>,
    /// The stamp has been judged (the line is at least `STAMP_LEN` long).
    decided: bool,
    /// The current line is a debug line.
    is_debug: bool,
    /// The current line's ready marker has been reported.
    ready_done: bool,
}

impl DebugLineMatcher {
    /// Feed raw bytes; reports debug lines and ready lines seen in them.
    pub fn feed(&mut self, bytes: &[u8]) -> DebugSeen {
        let mut seen = DebugSeen::default();
        for &b in bytes {
            if b == b'\r' || b == b'\n' {
                self.head.clear();
                self.decided = false;
                self.is_debug = false;
                self.ready_done = false;
                continue;
            }
            if self.decided && (!self.is_debug || self.ready_done) {
                continue;
            }
            if self.head.len() < LINE_KEEP {
                self.head.push(b);
            }
            if !self.decided {
                if self.head.len() == STAMP_LEN {
                    self.decided = true;
                    self.is_debug = is_stamp(&self.head);
                    seen.debug |= self.is_debug;
                }
                continue;
            }
            let text = &self.head[STAMP_LEN..];
            if READY_MARKERS.iter().any(|m| text.ends_with(m)) {
                seen.ready = true;
                self.ready_done = true;
            }
        }
        seen
    }
}

fn is_stamp(s: &[u8]) -> bool {
    // dd/mm/yy,hh:mm:ss<space>
    const PATTERN: &[u8; STAMP_LEN] = b"00/00/00,00:00:00 ";
    s.len() == STAMP_LEN
        && s.iter().zip(PATTERN).all(|(&c, &p)| {
            if p == b'0' {
                c.is_ascii_digit()
            } else {
                c == p
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(text: &str) -> bool {
        DebugLineMatcher::default().feed(text.as_bytes()).debug
    }

    fn ready(text: &str) -> bool {
        DebugLineMatcher::default().feed(text.as_bytes()).ready
    }

    #[test]
    fn ready_lines_from_the_dev_logs() {
        // ML12 / SG14: main loop started.
        assert!(ready("14/12/26,09:39:21 Starting Main Loop\r\n"));
        assert!(ready("GETVER,F\r\n14/12/26,07:34:01 Debug on PORTA!!!\r\n"));
        // Seen as soon as the marker is complete, before the line ends.
        assert!(ready("14/12/26,09:39:21 Starting Main Loop"));
        // Ordinary boot lines and screens are not ready lines.
        assert!(!ready("14/12/26,09:38:48 Hello from ML12\r\n"));
        assert!(!ready("14/12/26,09:39:21 Function timer initialised\r\n"));
        assert!(!ready("Starting Main Loop\r\n"), "unstamped");
        assert!(!ready("\t\t  1 - Debugs\r\n"));
    }

    /// `GETVER,F` must never count as a sign of anything: not debug, not ready.
    #[test]
    fn getver_is_ignored() {
        assert!(!matches("GETVER,F\r\n"));
        assert!(!ready("GETVER,F\r\n"));
        assert!(!matches("\r\nGETVER,F"));
    }

    #[test]
    fn ready_line_split_across_reads() {
        let mut m = DebugLineMatcher::default();
        assert!(!m.feed(b"14/12/26,12:38:40 Starting Ma").ready);
        assert!(m.feed(b"in Loop\r\n").ready);
        // Reported once per line.
        let mut m = DebugLineMatcher::default();
        assert!(m.feed(b"14/12/26,07:34:01 Debug on PORTA").ready);
        assert!(!m.feed(b"!!!   ").ready);
    }

    #[test]
    fn lines_from_the_example_logs_match() {
        assert!(matches("15/05/23,15:06:49 GSM: ConnID 1 ready\r\n"));
        assert!(matches("05/10/26,11:51:46 Hello from SG14\r\n"));
        assert!(matches(
            "Resetting in two seconds...\r\n01/06/26,11:31:10 Debug on PORTA!!!   \r\n"
        ));
        // The stamp alone, before the rest of the line has arrived.
        assert!(matches("01/06/26,11:31:18 "));
    }

    #[test]
    fn status_screen_time_line_does_not_match() {
        assert!(!matches(
            "SG14 Time\t:16/07/24,13:46:49 \tUptime: 00:01:02\r\n"
        ));
        assert!(!matches(
            "\x1b[2J\r\t\t\tStatus Screen\r\n\r\nSG14 Time\t:16/07/24,13:46:49 \r\nIMEI\t\t:350000000000001\r\n"
        ));
        assert!(!matches(
            "Resetting in two seconds...\r\nRestore state, sz 137\r\n"
        ));
        // No trailing space: not the debug format.
        assert!(!matches("15/05/23,15:06:49\r\n"));
    }

    #[test]
    fn line_split_across_reads_still_matches() {
        let mut m = DebugLineMatcher::default();
        assert!(!m.feed(b"junk\r\n15/05/2").debug);
        assert!(m.feed(b"3,15:06:49 GSM: New net\r\n").debug);
        // A stamp that is not at the start of its line, split the same way.
        let mut m = DebugLineMatcher::default();
        assert!(!m.feed(b"Time\t:16/07/2").debug);
        assert!(!m.feed(b"4,13:46:49 \r\n").debug);
    }
}
