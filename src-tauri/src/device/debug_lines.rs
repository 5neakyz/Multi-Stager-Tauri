//! Spots the unit's debug output in the raw byte stream.
//!
//! Nearly every debug line starts with the unit's own timestamp,
//! `dd/mm/yy,hh:mm:ss ` (`15/05/23,15:06:49 GSM: ConnID 1 ready`). The match
//! runs on the raw text, one line at a time (split on CR / LF), and the stamp
//! must be at the **start** of the line: the status screen shows the same date
//! format mid-line (`SG14 Time\t:16/07/24,13:46:49`), which must not count.
//!
//! Lines can arrive split across reads, so the start of the current line is
//! kept between calls. Only the first [`STAMP_LEN`] bytes of a line matter.

/// `dd/mm/yy,hh:mm:ss ` — 18 bytes, ending with a space.
const STAMP_LEN: usize = 18;

#[derive(Debug, Default)]
pub struct DebugLineMatcher {
    /// Start of the current line (at most `STAMP_LEN` bytes).
    head: Vec<u8>,
    /// The current line has already been judged.
    decided: bool,
}

impl DebugLineMatcher {
    /// Feed raw bytes; true if a debug line started in them.
    pub fn feed(&mut self, bytes: &[u8]) -> bool {
        let mut found = false;
        for &b in bytes {
            if b == b'\r' || b == b'\n' {
                self.head.clear();
                self.decided = false;
                continue;
            }
            if self.decided {
                continue;
            }
            self.head.push(b);
            if self.head.len() == STAMP_LEN {
                found |= is_stamp(&self.head);
                self.decided = true;
            }
        }
        found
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
        DebugLineMatcher::default().feed(text.as_bytes())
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
        assert!(!m.feed(b"junk\r\n15/05/2"));
        assert!(m.feed(b"3,15:06:49 GSM: New net\r\n"));
        // A stamp that is not at the start of its line, split the same way.
        let mut m = DebugLineMatcher::default();
        assert!(!m.feed(b"Time\t:16/07/2"));
        assert!(!m.feed(b"4,13:46:49 \r\n"));
    }
}
