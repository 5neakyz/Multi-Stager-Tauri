//! Keyboard passthrough: xterm.js `onData` strings → bytes for the unit (doc 02 §4,
//! doc 04 §8).
//!
//! Python mapping (kept): Escape→0x1B, Enter→`\r`, Tab→`\t`, Backspace→`\b`,
//! Delete→0x7F, Ctrl+letter→0x01..0x1A, printable as-is.
//!
//! xterm.js differences handled here:
//! * Backspace arrives as 0x7F → sent as 0x08 (what the unit expects today).
//! * Delete arrives as `ESC [ 3 ~` → sent as 0x7F.
//! * Other escape sequences (arrows, F-keys, Home/End…) are dropped — the Python
//!   app never sent them, and forwarding them would send a bare ESC (= main menu).

#[derive(Debug, Default, PartialEq, Eq)]
pub struct KeyInput {
    /// Bytes to write to the device(s).
    pub bytes: Vec<u8>,
    /// Human-readable names for the input log, e.g. `ESC`, `CTRL+X`, `A`.
    pub names: Vec<String>,
}

pub fn translate(data: &str) -> KeyInput {
    let mut out = KeyInput::default();
    let chars: Vec<char> = data.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\u{1b}' => {
                // Escape sequence (CSI `ESC [` or SS3 `ESC O`) vs a lone Escape key.
                if let Some(&next) = chars.get(i + 1)
                    && (next == '[' || next == 'O')
                {
                    let start = i;
                    i += 2;
                    // CSI parameters until a final byte in 0x40..=0x7E.
                    while i < chars.len() && !('\u{40}'..='\u{7e}').contains(&chars[i]) {
                        i += 1;
                    }
                    let seq: String = chars[start..(i + 1).min(chars.len())].iter().collect();
                    if seq == "\u{1b}[3~" {
                        out.bytes.push(0x7F);
                        out.names.push("DELETE".into());
                    } else {
                        out.names
                            .push(format!("{} (ignored)", describe_sequence(&seq)));
                    }
                    i += 1;
                    continue;
                }
                out.bytes.push(0x1B);
                out.names.push("ESC".into());
            }
            '\r' | '\n' => {
                out.bytes.push(b'\r');
                out.names.push("ENTER".into());
            }
            '\t' => {
                out.bytes.push(b'\t');
                out.names.push("TAB".into());
            }
            '\u{7f}' | '\u{8}' => {
                out.bytes.push(0x08);
                out.names.push("BACKSPACE".into());
            }
            '\u{1}'..='\u{1a}' => {
                let b = c as u8;
                out.bytes.push(b);
                out.names.push(format!("CTRL+{}", (b'@' + b) as char));
            }
            ' ' => {
                out.bytes.push(b' ');
                out.names.push("SPACE".into());
            }
            c if !c.is_control() => {
                let mut buf = [0u8; 4];
                out.bytes
                    .extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                out.names.push(c.to_uppercase().collect());
            }
            _ => {
                out.names.push(format!("0x{:02X} (ignored)", c as u32));
            }
        }
        i += 1;
    }
    out
}

fn describe_sequence(seq: &str) -> &'static str {
    match seq {
        "\u{1b}[A" | "\u{1b}OA" => "UP",
        "\u{1b}[B" | "\u{1b}OB" => "DOWN",
        "\u{1b}[C" | "\u{1b}OC" => "RIGHT",
        "\u{1b}[D" | "\u{1b}OD" => "LEFT",
        "\u{1b}[H" | "\u{1b}OH" | "\u{1b}[1~" => "HOME",
        "\u{1b}[F" | "\u{1b}OF" | "\u{1b}[4~" => "END",
        _ => "SPECIAL KEY",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_like_python() {
        let k = translate("\u{1b}");
        assert_eq!(k.bytes, vec![0x1B]);
        assert_eq!(k.names, vec!["ESC"]);

        assert_eq!(translate("\r").bytes, vec![b'\r']);
        assert_eq!(translate("\t").bytes, vec![b'\t']);
        assert_eq!(translate("\u{7f}").bytes, vec![0x08]); // xterm Backspace
        assert_eq!(translate("\u{1b}[3~").bytes, vec![0x7F]); // xterm Delete
        let ctrl_x = translate("\u{18}");
        assert_eq!(ctrl_x.bytes, vec![0x18]);
        assert_eq!(ctrl_x.names, vec!["CTRL+X"]);
        assert_eq!(translate("9hy").bytes, b"9hy".to_vec());
    }

    #[test]
    fn drops_arrow_keys() {
        let k = translate("\u{1b}[A");
        assert!(k.bytes.is_empty());
        assert_eq!(k.names, vec!["UP (ignored)"]);
    }
}
