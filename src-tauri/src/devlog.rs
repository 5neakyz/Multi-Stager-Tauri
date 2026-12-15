//! Dev log (Settings → Dev → "Record dev log"): a diagnostic trace of what the
//! app does *and* what each unit sends, for checking behaviour on real
//! hardware. Off by default; nothing here runs unless it is enabled.
//!
//! One timeline, four kinds of entry:
//! * `app`   – every normal log line ([`crate::logger`]) mirrored here.
//! * `tx`    – every byte sequence written to a unit, control bytes spelled
//!   out (`<ESC>6`, `<^X>`).
//! * `rx`    – the unit's screens, **changes only** ([`ScreenDiffer`]). The
//!   firmware redraws some screens every second; a redraw identical to the
//!   last one recorded is skipped, a partly changed one records only the
//!   changed lines, and a different screen is recorded in full.
//! * `parse` – fields the app learned from a screen (IMEI, FW version…),
//!   only when a value changes.
//!
//! Written to `multi-stager-dev.log` next to the main log (rotated each time
//! it is enabled and at [`MAX_BYTES`]), kept in a ring buffer for the Dev Log
//! view and streamed as `devlog://entry`.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use regex::Regex;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::logger::{self, Level};

pub const FILE_NAME: &str = "multi-stager-dev.log";
/// Rotate the dev log file when it reaches this size.
pub const MAX_BYTES: u64 = 10 * 1024 * 1024;
/// Rotated files kept (`.log.1` … `.log.N`): at most 40 MiB on disk.
pub const BACKUPS: usize = 3;
const CAPACITY: usize = 3000;
pub const EVENT_ENTRY: &str = "devlog://entry";
pub const EVENT_CLEARED: &str = "devlog://cleared";

/// A screen is recorded once the unit has been quiet this long (or the next
/// clear-screen arrives), so a frame is never logged half drawn.
pub const SCREEN_QUIET: Duration = Duration::from_millis(300);
/// A frame with no clear-screen this large is recorded and started afresh.
const FRAME_LIMIT: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    App,
    Tx,
    Rx,
    Parse,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevLogEntry {
    pub seq: u64,
    pub time: String,
    pub kind: Kind,
    /// Only for `app` entries.
    pub level: Option<Level>,
    /// A port name, or the app log source (`app`, `stager`…).
    pub source: String,
    /// May span several lines (a recorded screen).
    pub message: String,
}

struct DevLog {
    enabled: AtomicBool,
    buffer: Mutex<VecDeque<DevLogEntry>>,
    file: Mutex<Option<(File, u64)>>,
    path: Mutex<Option<PathBuf>>,
    app: OnceLock<AppHandle>,
    seq: AtomicU64,
}

static DEVLOG: OnceLock<DevLog> = OnceLock::new();

fn devlog() -> &'static DevLog {
    DEVLOG.get_or_init(|| DevLog {
        enabled: AtomicBool::new(false),
        buffer: Mutex::new(VecDeque::with_capacity(CAPACITY)),
        file: Mutex::new(None),
        path: Mutex::new(None),
        app: OnceLock::new(),
        seq: AtomicU64::new(1),
    })
}

pub fn init(app: AppHandle) {
    let _ = devlog().app.set(app);
}

/// Cheap check used on every serial read/write.
pub fn enabled() -> bool {
    devlog().enabled.load(Ordering::Relaxed)
}

/// Start recording into `dir` (a fresh file; the previous one becomes
/// `.log.1`), or stop. `version` goes in the session header.
pub fn set_enabled(on: bool, dir: &Path, version: &str) -> Result<(), String> {
    let d = devlog();
    if on {
        if enabled() {
            return Ok(());
        }
        open_in(dir)?;
        d.enabled.store(true, Ordering::Relaxed);
        record(
            Kind::App,
            None,
            "devlog",
            format!(
                "Dev log started: Multi-Stager {version} on {} ({})",
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        );
    } else if enabled() {
        record(Kind::App, None, "devlog", "Dev log stopped");
        d.enabled.store(false, Ordering::Relaxed);
        *d.file.lock().unwrap() = None;
    }
    Ok(())
}

/// The log folder moved: continue in a new file there.
pub fn set_dir(dir: &Path) -> Result<(), String> {
    if !enabled() {
        return Ok(());
    }
    open_in(dir)?;
    record(
        Kind::App,
        None,
        "devlog",
        format!("Dev log continued in {}", dir.display()),
    );
    Ok(())
}

fn open_in(dir: &Path) -> Result<(), String> {
    let path = dir.join(FILE_NAME);
    let d = devlog();
    let mut file = d.file.lock().unwrap();
    *file = None; // close before rotating (Windows)
    *file = Some(
        logger::rotate_and_open(&path, BACKUPS)
            .ok_or_else(|| format!("Cannot open dev log file {}", path.display()))?,
    );
    *d.path.lock().unwrap() = Some(path);
    Ok(())
}

/// Recording state for the Dev Log view (`state://devlog`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevLogStatus {
    pub recording: bool,
    /// The file being written; `None` while not recording.
    pub path: Option<String>,
}

pub fn status() -> DevLogStatus {
    DevLogStatus {
        recording: enabled(),
        path: path().map(|p| p.to_string_lossy().into_owned()),
    }
}

pub fn path() -> Option<PathBuf> {
    if enabled() {
        devlog().path.lock().unwrap().clone()
    } else {
        None
    }
}

pub fn recent() -> Vec<DevLogEntry> {
    devlog().buffer.lock().unwrap().iter().cloned().collect()
}

/// Clear the view and truncate the current file.
pub fn clear() {
    let d = devlog();
    d.buffer.lock().unwrap().clear();
    if let Some((f, n)) = d.file.lock().unwrap().as_mut()
        && f.set_len(0).is_ok()
    {
        *n = 0;
    }
    if let Some(app) = d.app.get() {
        let _ = app.emit(EVENT_CLEARED, ());
    }
}

pub fn record(kind: Kind, level: Option<Level>, source: &str, message: impl Into<String>) {
    if !enabled() {
        return;
    }
    let d = devlog();
    let now = chrono::Local::now();
    let entry = DevLogEntry {
        seq: d.seq.fetch_add(1, Ordering::Relaxed),
        time: now.format("%H:%M:%S%.3f").to_string(),
        kind,
        level,
        source: source.to_string(),
        message: message.into(),
    };
    {
        let mut file = d.file.lock().unwrap();
        if file.as_ref().is_some_and(|(_, n)| *n >= MAX_BYTES)
            && let Some(path) = d.path.lock().unwrap().clone()
        {
            *file = None;
            *file = logger::rotate_and_open(&path, BACKUPS);
        }
        if let Some((f, n)) = file.as_mut() {
            let line = file_line(&now.format("%Y-%m-%d %H:%M:%S%.3f").to_string(), &entry);
            if f.write_all(line.as_bytes()).is_ok() {
                *n += line.len() as u64;
            }
        }
    }
    {
        let mut b = d.buffer.lock().unwrap();
        if b.len() == CAPACITY {
            b.pop_front();
        }
        b.push_back(entry.clone());
    }
    if let Some(app) = d.app.get() {
        let _ = app.emit(EVENT_ENTRY, &entry);
    }
}

/// `2026-12-12 10:00:00.123 RX    [COM3] first line` with continuation lines
/// indented under a `|` so the file stays greppable by timestamp.
fn file_line(stamp: &str, e: &DevLogEntry) -> String {
    let tag = match (e.kind, e.level) {
        (Kind::App, Some(Level::Warn)) => "WARN",
        (Kind::App, Some(Level::Error)) => "ERROR",
        (Kind::App, Some(Level::Input)) => "INPUT",
        (Kind::App, _) => "APP",
        (Kind::Tx, _) => "TX",
        (Kind::Rx, _) => "RX",
        (Kind::Parse, _) => "PARSE",
    };
    let mut out = String::new();
    let mut lines = e.message.lines();
    out.push_str(&format!(
        "{stamp} {tag:5} [{}] {}\n",
        e.source,
        lines.next().unwrap_or("")
    ));
    for l in lines {
        out.push_str("    | ");
        out.push_str(l);
        out.push('\n');
    }
    out
}

// ---- convenience recorders -------------------------------------------------------------

/// Mirror of a normal log line (called by [`crate::logger::log`]).
pub fn app_line(level: Level, source: &str, message: &str) {
    record(Kind::App, Some(level), source, message);
}

/// Bytes written to a unit.
pub fn tx(port: &str, bytes: &[u8], gap: Duration) {
    if !enabled() {
        return;
    }
    let gap = if gap.is_zero() || bytes.len() < 2 {
        String::new()
    } else {
        format!("   ({} ms between keys)", gap.as_millis())
    };
    record(
        Kind::Tx,
        None,
        port,
        format!("{}{gap}", escape_bytes(bytes)),
    );
}

/// Spell out control and non-ASCII bytes: `ESC 6` → `<ESC>6`, Ctrl X → `<^X>`.
pub fn escape_bytes(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            0x1B => s.push_str("<ESC>"),
            b'\r' => s.push_str("<CR>"),
            b'\n' => s.push_str("<LF>"),
            b'\t' => s.push_str("<TAB>"),
            0x08 => s.push_str("<BS>"),
            0x7F => s.push_str("<DEL>"),
            0x00 => s.push_str("<NUL>"),
            0x01..=0x1A => s.push_str(&format!("<^{}>", (b'@' + b) as char)),
            0x20..=0x7E => s.push(b as char),
            _ => s.push_str(&format!("<{b:02X}>")),
        }
    }
    s
}

/// `name: old → new` for every field whose value changed (JSON objects).
pub fn field_changes(before: &impl Serialize, after: &impl Serialize) -> Vec<String> {
    let (Ok(serde_json::Value::Object(a)), Ok(serde_json::Value::Object(b))) =
        (serde_json::to_value(before), serde_json::to_value(after))
    else {
        return Vec::new();
    };
    let show = |v: Option<&serde_json::Value>| match v {
        None | Some(serde_json::Value::Null) => "–".to_string(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    };
    b.iter()
        .filter(|(k, v)| a.get(*k) != Some(*v))
        .map(|(k, v)| format!("{k}: {} → {}", show(a.get(k)), show(Some(v))))
        .collect()
}

// ---- screen change detection ----------------------------------------------------------

const CLEAR: &[u8] = b"\x1b[2J";

/// Turns a unit's raw output into "what changed on screen" entries.
///
/// The firmware starts every redraw with `ESC [2J`, so output is split into
/// frames at each clear. A frame is rendered to text lines (`\r` returns to
/// column 0, tabs every 8 columns, other control bytes spelled out) and
/// compared with the last frame recorded:
/// * identical → nothing (the once-a-second status refresh),
/// * same screen, a few lines different → only those lines, `-` old / `+` new,
/// * a different screen (other title, or most lines changed) → the whole frame.
///
/// It sees the raw bytes, independent of the parser's screen model, so it
/// shows what the unit really sent.
#[derive(Debug)]
pub struct ScreenDiffer {
    frame: Vec<u8>,
    /// Bytes matching a prefix of `ESC [2J`, held until we know.
    esc: Vec<u8>,
    /// Frame has bytes not yet compared.
    dirty: bool,
    last_feed: Instant,
    /// The last frame recorded, as lines.
    logged: Vec<String>,
}

impl Default for ScreenDiffer {
    fn default() -> Self {
        Self {
            frame: Vec::new(),
            esc: Vec::new(),
            dirty: false,
            last_feed: Instant::now(),
            logged: Vec::new(),
        }
    }
}

impl ScreenDiffer {
    /// Add raw bytes from the unit. With `record` off this only tracks the
    /// current frame (so it can be recorded in full once recording starts).
    /// Returns entries for frames completed by a clear-screen.
    pub fn feed(&mut self, bytes: &[u8], record: bool) -> Vec<String> {
        let mut out = Vec::new();
        if bytes.is_empty() {
            return out;
        }
        self.last_feed = Instant::now();
        for &b in bytes {
            if b == CLEAR[self.esc.len()] {
                self.esc.push(b);
                if self.esc.len() == CLEAR.len() {
                    self.esc.clear();
                    out.extend(self.end_frame(record));
                }
                continue;
            }
            if !self.esc.is_empty() {
                self.frame.append(&mut self.esc);
                self.dirty = true;
                if b == CLEAR[0] {
                    self.esc.push(b);
                    continue;
                }
            }
            self.frame.push(b);
            self.dirty = true;
            if self.frame.len() >= FRAME_LIMIT {
                out.extend(self.end_frame(record));
            }
        }
        out
    }

    /// Record the current frame once the unit has been quiet for `quiet`.
    pub fn poll(&mut self, now: Instant, quiet: Duration, record: bool) -> Option<String> {
        if !record {
            self.logged.clear();
            return None;
        }
        if self.dirty && now.duration_since(self.last_feed) >= quiet {
            self.flush()
        } else {
            None
        }
    }

    /// Record whatever is pending now (port closing).
    pub fn finish(&mut self) -> Option<String> {
        self.flush()
    }

    fn end_frame(&mut self, record: bool) -> Option<String> {
        let out = if record { self.flush() } else { None };
        if !record {
            self.logged.clear();
        }
        self.frame.clear();
        self.dirty = false;
        out
    }

    fn flush(&mut self) -> Option<String> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        let lines = render(&self.frame);
        if lines.is_empty() || lines == self.logged || only_clock_changed(&self.logged, &lines) {
            // `logged` keeps the older clock, so the next real change also
            // shows the time line as it is then.
            return None;
        }
        let msg = describe(&self.logged, &lines);
        self.logged = lines;
        Some(msg)
    }
}

/// Dates (`12/12/26`), times / uptimes (`08:42:11`, `123:04:05`) and the DVR
/// screen's `DVR Last Server Connection  88s` counter.
static CLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b\d{1,4}[/.-]\d{1,2}[/.-]\d{1,4}\b|\b\d{1,5}:\d{2}(:\d{2})?(\.\d+)?\b|Last Server Connection:?\s+\d+\s*s\b",
    )
    .unwrap()
});

/// True when the screens differ only in dates, times and uptimes (the live
/// screens tick every second): not worth an entry on their own.
fn only_clock_changed(old: &[String], new: &[String]) -> bool {
    old.len() == new.len()
        && old
            .iter()
            .zip(new)
            .all(|(o, n)| o == n || CLOCK.replace_all(o, "#") == CLOCK.replace_all(n, "#"))
}

/// Bytes of one frame → screen lines (trailing spaces and blank lines trimmed).
fn render(frame: &[u8]) -> Vec<String> {
    fn put(cur: &mut Vec<char>, col: &mut usize, c: char) {
        if *col < cur.len() {
            cur[*col] = c;
        } else {
            cur.resize(*col, ' ');
            cur.push(c);
        }
        *col += 1;
    }
    fn finish(cur: &[char]) -> String {
        cur.iter().collect::<String>().trim_end().to_string()
    }
    let mut lines = Vec::new();
    let mut cur: Vec<char> = Vec::new();
    let mut col = 0usize;
    for ch in String::from_utf8_lossy(frame).chars() {
        match ch {
            '\n' => {
                lines.push(finish(&cur));
                cur.clear();
                col = 0;
            }
            '\r' => col = 0,
            '\t' => col = (col / 8 + 1) * 8,
            '\x08' => col = col.saturating_sub(1),
            '\0' => {}
            c if c.is_control() => {
                let mut buf = [0u8; 4];
                let s = if (c as u32) < 0x80 {
                    escape_bytes(&[c as u8])
                } else {
                    escape_bytes(c.encode_utf8(&mut buf).as_bytes())
                };
                for x in s.chars() {
                    put(&mut cur, &mut col, x);
                }
            }
            c => put(&mut cur, &mut col, c),
        }
    }
    if !cur.is_empty() {
        lines.push(finish(&cur));
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
}

fn title(lines: &[String]) -> &str {
    lines
        .iter()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("")
}

/// Entry text for a new frame, given the last one recorded.
fn describe(old: &[String], new: &[String]) -> String {
    let name = title(new);
    let full = |head: String| {
        let mut s = head;
        for l in new {
            s.push('\n');
            s.push_str(l);
        }
        s
    };
    if old.is_empty() || title(old) != name {
        return full(format!("Screen \"{name}\" ({} lines)", new.len()));
    }
    let n = old.len().max(new.len());
    let changed: Vec<usize> = (0..n).filter(|&i| old.get(i) != new.get(i)).collect();
    if changed.len() > 3 && changed.len() * 2 > new.len() {
        return full(format!("Screen \"{name}\" redrawn ({} lines)", new.len()));
    }
    let mut s = format!(
        "\"{name}\": {} line{} changed",
        changed.len(),
        if changed.len() == 1 { "" } else { "s" }
    );
    for i in changed {
        if let Some(o) = old.get(i) {
            s.push_str(&format!("\nL{:<3} - {o}", i + 1));
        }
        if let Some(nw) = new.get(i) {
            let lead = if old.get(i).is_some() {
                "    "
            } else {
                &format!("L{:<3}", i + 1)
            };
            s.push_str(&format!("\n{lead} + {nw}"));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS_A: &[u8] = b"\x1b[2J\r\t\t\tStatus Screen\r\n\r\nIMEI: 356000000000001\r\nGPSFix : No\r\nTime : 10:00:01\r\n";
    const STATUS_B: &[u8] = b"\x1b[2J\r\t\t\tStatus Screen\r\n\r\nIMEI: 356000000000001\r\nGPSFix : No\r\nTime : 10:00:02\r\n";
    const STATUS_C: &[u8] = b"\x1b[2J\r\t\t\tStatus Screen\r\n\r\nIMEI: 356000000000001\r\nGPSFix : Yes\r\nTime : 10:00:03\r\n";
    const MENU: &[u8] = b"\x1b[2J\r\t\t\tMain Menu\r\r\n\r\n\n1) Status\r\n Enter option >";

    #[test]
    fn identical_redraws_are_skipped() {
        let mut d = ScreenDiffer::default();
        assert!(d.feed(STATUS_A, true).is_empty()); // frame still open
        let first = d.feed(STATUS_A, true); // the clear completes frame 1
        assert_eq!(first.len(), 1);
        assert!(first[0].starts_with("Screen \"Status Screen\" (5 lines)"));
        for _ in 0..10 {
            assert!(d.feed(STATUS_A, true).is_empty());
        }
    }

    #[test]
    fn dvr_counter_redraws_are_not_recorded() {
        let frame = |secs: u32| {
            let text = include_str!("../tests/fixtures/dvr_standard.txt")
                .replace("88s", &format!("{secs}s"))
                .replace('\n', "\r\n");
            format!("\x1b[2J{text}").into_bytes()
        };
        let mut d = ScreenDiffer::default();
        d.feed(&frame(88), true);
        assert_eq!(d.feed(&frame(89), true).len(), 1, "first frame recorded");
        for secs in 90..95 {
            assert!(d.feed(&frame(secs), true).is_empty(), "counter tick at {secs}s");
        }
    }

    #[test]
    fn clock_only_changes_wait_for_a_real_change() {
        let mut d = ScreenDiffer::default();
        d.feed(STATUS_A, true);
        d.feed(STATUS_B, true); // records A
        // B differs from A only in the time: held back
        assert!(d.feed(STATUS_C, true).is_empty());
        // C changes GPSFix: recorded, with the time line as it is now
        let out = d.feed(STATUS_A, true);
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0],
            "\"Status Screen\": 2 lines changed\n\
             L4   - GPSFix : No\n     + GPSFix : Yes\n\
             L5   - Time : 10:00:01\n     + Time : 10:00:03"
        );
    }

    #[test]
    fn clock_detection() {
        let l = |s: &str| vec![s.to_string()];
        assert!(only_clock_changed(
            &l("SG14 Time :12/12/26,08:42:11  Uptime: 00:00:00"),
            &l("SG14 Time :12/12/26,08:42:12  Uptime: 00:00:01")
        ));
        assert!(only_clock_changed(
            &l("Uptime: 99:59:59"),
            &l("Uptime: 100:00:00")
        ));
        assert!(!only_clock_changed(&l("Num Sats :0"), &l("Num Sats :4")));
        // Two consecutive DVR screen frames: only the counter ticks.
        assert!(only_clock_changed(
            &l("DVR Last Server Connection  88s"),
            &l("DVR Last Server Connection  89s")
        ));
        assert!(!only_clock_changed(
            &l("Fault Code   200    (One or more cameras in fault)"),
            &l("Fault Code   0      (No fault)")
        ));
        assert!(!only_clock_changed(
            &l("Power :On (24.79v)"),
            &l("Power :On (24.80v)")
        ));
    }

    #[test]
    fn new_screen_is_recorded_in_full() {
        let mut d = ScreenDiffer::default();
        d.feed(STATUS_A, true);
        d.feed(MENU, true);
        let out = d
            .poll(Instant::now() + SCREEN_QUIET, SCREEN_QUIET, true)
            .unwrap();
        assert!(out.starts_with("Screen \"Main Menu\""), "{out}");
        assert!(out.contains("Enter option >"));
        // typing echo on the same screen: just that line
        d.feed(b"1", true);
        let out = d
            .poll(Instant::now() + SCREEN_QUIET, SCREEN_QUIET, true)
            .unwrap();
        assert!(out.starts_with("\"Main Menu\": 1 line changed"), "{out}");
        assert!(out.ends_with("+  Enter option >1"), "{out}");
    }

    #[test]
    fn clear_split_across_reads_and_double_clear() {
        let mut d = ScreenDiffer::default();
        d.feed(b"\x1b[2J\x1b[2J\rA\r\n\x1b[", true);
        let out = d.feed(b"2JB\r\n", true);
        assert_eq!(out, vec!["Screen \"A\" (1 lines)\nA".to_string()]);
    }

    #[test]
    fn current_screen_recorded_when_recording_starts() {
        let mut d = ScreenDiffer::default();
        d.feed(MENU, false);
        assert!(
            d.poll(Instant::now() + SCREEN_QUIET, SCREEN_QUIET, false)
                .is_none()
        );
        let out = d.poll(Instant::now() + SCREEN_QUIET, SCREEN_QUIET, true);
        assert!(out.unwrap().starts_with("Screen \"Main Menu\""));
    }

    #[test]
    fn render_handles_cr_tabs_and_controls() {
        assert_eq!(
            render(b"\r\t\tX\r\r\nabc\rZ\x07\r\n\r\n"),
            vec!["                X".to_string(), "Z<^G>".to_string(),]
        );
    }

    /// Real actor + simulated unit: the 1 s status refresh must not flood the log.
    #[test]
    fn simulated_status_screen_records_changes_only() {
        use crate::device::DeviceEvents;
        use crate::device::manager::DeviceManager;
        use crate::parsing::fields::ScreenFields;
        use std::sync::Arc;
        struct Null;
        impl DeviceEvents for Null {
            fn terminal(&self, _: &str, _: u64, _: &[u8]) {}
            fn fields_changed(&self, _: &str) {}
            fn screen_settled(&self, _: &str, _: &ScreenFields) {}
            fn link_lost(&self, _: &str, _: &str) {}
        }
        let dir = tempfile::tempdir().unwrap();
        set_enabled(true, dir.path(), "test").unwrap();
        let devices = DeviceManager::default();
        // A port name no other test uses, so parallel tests don't mix in.
        let h = devices.open("SIM9", Arc::new(Null)).unwrap();
        h.write(b"\x1b4", Duration::from_millis(50)).unwrap(); // Status screen
        std::thread::sleep(Duration::from_millis(4500)); // ~4 redraws
        devices.close_all();
        std::thread::sleep(Duration::from_millis(200));
        let mine: Vec<DevLogEntry> = recent()
            .into_iter()
            .filter(|e| e.source == "SIM9")
            .collect();
        let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
        set_enabled(false, dir.path(), "test").unwrap();
        let full_status = mine
            .iter()
            .filter(|e| e.kind == Kind::Rx && e.message.starts_with("Screen \"Status Screen\""))
            .count();
        assert_eq!(
            full_status, 1,
            "status screen recorded in full once:\n{text}"
        );
        // Only the clock ticks on the simulated status screen: nothing more.
        assert!(
            !mine
                .iter()
                .any(|e| e.kind == Kind::Rx && e.message.contains("changed")),
            "clock-only redraws are not recorded:\n{text}"
        );
        assert!(
            mine.iter()
                .any(|e| e.kind == Kind::Tx && e.message.starts_with("<ESC>4"))
        );
        assert!(
            mine.iter()
                .any(|e| e.kind == Kind::Parse && e.message.contains("imei"))
        );
    }

    #[test]
    fn escapes() {
        assert_eq!(escape_bytes(b"\x1b6\x18a\xff"), "<ESC>6<^X>a<FF>");
    }

    #[test]
    fn field_diff() {
        #[derive(Serialize)]
        struct F {
            imei: Option<&'static str>,
            gps: Option<&'static str>,
        }
        let a = F {
            imei: None,
            gps: Some("No"),
        };
        let b = F {
            imei: Some("1"),
            gps: Some("No"),
        };
        assert_eq!(field_changes(&a, &b), vec!["imei: – → 1".to_string()]);
    }
}
