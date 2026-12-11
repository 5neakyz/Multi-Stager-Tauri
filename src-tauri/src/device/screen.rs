//! "Current screen" text used for parsing and protocol checks (doc 02 §3).
//!
//! The unit starts every redraw with `ESC [2J`. Like the Python listener, the
//! screen text is reset on every ESC, so checks such as "contains Main Menu"
//! only see the latest screen. Unlike Python (D-6) this is an incremental state
//! machine, so an escape sequence split across reads (`ESC [2` | `J…`) is
//! handled, and the device output is not otherwise rewritten — the raw bytes go
//! to the terminal view untouched; only this parsing copy is normalised:
//! CSI sequences dropped, `\r` → `\n`.

use crate::protocol::timing::SCREEN_TEXT_LIMIT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Esc {
    Normal,
    /// Saw ESC.
    Escape,
    /// Inside `ESC [ … final`.
    Csi,
}

#[derive(Debug)]
pub struct ScreenBuffer {
    bytes: Vec<u8>,
    state: Esc,
    /// Incremented on every change; lets observers detect new output cheaply.
    generation: u64,
}

impl Default for ScreenBuffer {
    fn default() -> Self {
        Self {
            bytes: Vec::with_capacity(4096),
            state: Esc::Normal,
            generation: 0,
        }
    }
}

impl ScreenBuffer {
    pub fn feed(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        for &b in data {
            match self.state {
                Esc::Normal => match b {
                    0x1B => {
                        self.bytes.clear();
                        self.state = Esc::Escape;
                    }
                    b'\r' => self.bytes.push(b'\n'),
                    0x00 => {}
                    _ => self.bytes.push(b),
                },
                Esc::Escape => {
                    if b == b'[' {
                        self.state = Esc::Csi;
                    } else {
                        // Two-byte escape or a bare ESC: keep the byte, like Python.
                        self.state = Esc::Normal;
                        if b != 0x1B {
                            self.bytes.push(b);
                        } else {
                            self.state = Esc::Escape;
                        }
                    }
                }
                Esc::Csi => {
                    if (0x40..=0x7E).contains(&b) {
                        self.state = Esc::Normal;
                    }
                }
            }
        }
        if self.bytes.len() > SCREEN_TEXT_LIMIT {
            let cut = self.bytes.len() - SCREEN_TEXT_LIMIT / 2;
            self.bytes.drain(..cut);
        }
        self.generation += 1;
    }

    /// Forget the current screen (used before an alive check and after a
    /// transfer, so stale text can't satisfy a check).
    pub fn reset(&mut self) {
        self.bytes.clear();
        self.generation += 1;
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }

    pub fn contains(&self, needle: &str) -> bool {
        let n = needle.as_bytes();
        !n.is_empty() && self.bytes.windows(n.len()).any(|w| w == n)
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resets_on_clear_screen_split_across_reads() {
        let mut s = ScreenBuffer::default();
        s.feed(b"old screen\r\n");
        s.feed(b"\x1b[2");
        s.feed(b"J\r\t\t\tStatus Screen\r\n");
        assert_eq!(s.text(), "\n\t\t\tStatus Screen\n\n");
    }

    #[test]
    fn keeps_text_after_last_escape() {
        let mut s = ScreenBuffer::default();
        s.feed(b" Enter option >\x1b[2J\x1b[2J\r\t\t\tView Config\r\r\n");
        assert!(s.contains("View Config"));
        assert!(!s.contains("Enter option"));
    }

    #[test]
    fn contains_and_reset() {
        let mut s = ScreenBuffer::default();
        s.feed(b"\x1b[2J\r\t\t\tMain Menu\r\r\n");
        assert!(s.contains("Main Menu"));
        s.reset();
        assert!(!s.contains("Main Menu"));
    }
}
