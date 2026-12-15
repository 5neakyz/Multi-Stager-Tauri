//! The device actor: a dedicated OS thread that exclusively owns one port.
//!
//! Loop: handle one pending command → read for ≤20 ms → ingest bytes →
//! housekeeping (batched terminal emit, throttled parse, settle detection).
//!
//! Writes with a key gap keep reading during the gap ([`Actor::pump`]), so the
//! terminal never stalls while a menu sequence is typed.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::debug_lines::DebugLineMatcher;
use super::history::ClearHomeFilter;
use super::{DeviceCmd, DeviceEvents, DeviceShared, ProgressFn};
use crate::devlog::{self, Kind, ScreenDiffer};
use crate::parsing::dvr::{self, DvrSnapshot};
use crate::parsing::fields::{self, ScreenFields};
use crate::protocol::markers::DOWNLOAD_PROMPT_LOWER;
use crate::protocol::timing::*;
use crate::protocol::xmodem::{self, ChecksumMode, NAK, XmodemConfig};
use crate::serial::transport::Transport;

const ESC: u8 = 0x1B;

pub struct Actor {
    port: String,
    transport: Box<dyn Transport>,
    rx: Receiver<DeviceCmd>,
    shared: Arc<Mutex<DeviceShared>>,
    events: Arc<dyn DeviceEvents>,
    buf: Vec<u8>,
    // terminal batching
    pending: Vec<u8>,
    clear_home: ClearHomeFilter,
    pending_offset: u64,
    last_emit: Instant,
    // parsing / settle detection
    seen_gen: u64,
    parsed_gen: u64,
    settled_gen: u64,
    last_change: Instant,
    last_parse: Instant,
    last_fields: ScreenFields,
    /// Last DVR Commissioning frame reported (full equality, counter included)
    /// and when: an unchanged frame is re-reported at most once a second, so
    /// the monitor can tell a live screen from a silent one.
    last_dvr: Option<DvrSnapshot>,
    last_dvr_at: Instant,
    /// Dev log: records screen changes only.
    differ: ScreenDiffer,
    /// Spots debug lines for auto stage (`DeviceShared::last_debug_rx`).
    debug_lines: DebugLineMatcher,
}

impl Actor {
    pub fn new(
        port: &str,
        transport: Box<dyn Transport>,
        rx: Receiver<DeviceCmd>,
        shared: Arc<Mutex<DeviceShared>>,
        events: Arc<dyn DeviceEvents>,
    ) -> Self {
        let now = Instant::now();
        Self {
            port: port.to_string(),
            transport,
            rx,
            shared,
            events,
            buf: vec![0u8; 4096],
            pending: Vec::new(),
            clear_home: ClearHomeFilter::default(),
            pending_offset: 0,
            last_emit: now,
            seen_gen: 0,
            parsed_gen: 0,
            settled_gen: 0,
            last_change: now,
            last_parse: now,
            last_fields: ScreenFields::default(),
            last_dvr: None,
            last_dvr_at: now,
            differ: ScreenDiffer::default(),
            debug_lines: DebugLineMatcher::default(),
        }
    }

    pub fn run(mut self) {
        loop {
            match self.rx.try_recv() {
                Ok(DeviceCmd::Shutdown) => break,
                Ok(cmd) => self.handle(cmd),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => break,
            }
            if let Err(e) = self.read_once(READ_SLICE) {
                self.housekeeping(true);
                self.events.link_lost(&self.port, &e);
                return;
            }
            self.housekeeping(false);
        }
        self.housekeeping(true);
    }

    fn handle(&mut self, cmd: DeviceCmd) {
        match cmd {
            DeviceCmd::Write { bytes, gap, reply } => {
                let r = self.write_keys(&bytes, gap);
                if let Some(reply) = reply {
                    let _ = reply.send(r);
                }
            }
            DeviceCmd::Push {
                data,
                cancel,
                progress,
                reply,
            } => {
                let r = self.push(&data, &cancel, progress);
                let _ = reply.send(r);
            }
            DeviceCmd::Shutdown => {}
        }
    }

    /// Read once; ingest whatever arrived. Errors are fatal (port lost).
    fn read_once(&mut self, timeout: Duration) -> Result<usize, String> {
        let mut buf = std::mem::take(&mut self.buf);
        let r = self.transport.read(&mut buf, timeout);
        let out = match r {
            Ok(n) => {
                if n > 0 {
                    self.ingest(&buf[..n]);
                }
                Ok(n)
            }
            Err(e) => Err(format!("serial read failed: {e}")),
        };
        self.buf = buf;
        out
    }

    /// Keep reading for `dur` (used for key gaps).
    fn pump(&mut self, dur: Duration) -> Result<(), String> {
        let deadline = Instant::now() + dur;
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Ok(());
            }
            self.read_once((deadline - now).min(READ_SLICE))?;
            self.housekeeping(false);
        }
    }

    fn write_keys(&mut self, bytes: &[u8], gap: Duration) -> Result<(), String> {
        devlog::tx(&self.port, bytes, gap);
        if gap.is_zero() {
            return self
                .transport
                .write_all(bytes)
                .map_err(|e| format!("{}: write failed: {e}", self.port));
        }
        for &b in bytes {
            self.transport
                .write_all(&[b])
                .map_err(|e| format!("{}: write failed: {e}", self.port))?;
            self.pump(gap)?;
        }
        Ok(())
    }

    fn ingest(&mut self, bytes: &[u8]) {
        // Screen model/parsing get the raw bytes; the terminal display stream
        // gets cursor-home after each clear (see ClearHomeFilter).
        for screen in self.differ.feed(bytes, devlog::enabled()) {
            devlog::record(Kind::Rx, None, &self.port, screen);
        }
        let display = self.clear_home.apply(bytes);
        let debug = self.debug_lines.feed(bytes);
        let offset = {
            let mut s = self.shared.lock().unwrap();
            let now = Instant::now();
            if !bytes.is_empty() {
                s.last_rx = now;
            }
            if debug.debug {
                s.last_debug_rx = Some(now);
            }
            if debug.ready {
                s.last_ready_rx = Some(now);
            }
            s.screen.feed(bytes);
            s.history.push(&display)
        };
        if self.pending.is_empty() {
            self.pending_offset = offset;
        }
        self.pending.extend_from_slice(&display);
    }

    fn housekeeping(&mut self, force: bool) {
        let now = Instant::now();
        if !self.pending.is_empty()
            && (force || now.duration_since(self.last_emit) >= TERMINAL_EMIT_INTERVAL)
        {
            self.events
                .terminal(&self.port, self.pending_offset, &self.pending);
            self.pending.clear();
            self.last_emit = now;
        }

        let screen = if force {
            if devlog::enabled() {
                self.differ.finish()
            } else {
                None
            }
        } else {
            self.differ
                .poll(now, devlog::SCREEN_QUIET, devlog::enabled())
        };
        if let Some(screen) = screen {
            devlog::record(Kind::Rx, None, &self.port, screen);
        }

        let generation = self.shared.lock().unwrap().screen.generation();
        if generation != self.seen_gen {
            self.seen_gen = generation;
            self.last_change = now;
        }

        if generation != self.parsed_gen
            && (force || now.duration_since(self.last_parse) >= SCREEN_PARSE_INTERVAL)
        {
            let text = self.shared.lock().unwrap().screen.text();
            let parsed = fields::parse(&text);
            // DVR monitor: a complete DVR Commissioning frame (cheap check first).
            if dvr::is_dvr_frame(&text)
                && let Some(snap) = dvr::parse(&text)
                && (self.last_dvr.as_ref() != Some(&snap)
                    || now.duration_since(self.last_dvr_at) >= DVR_EMIT_INTERVAL)
            {
                self.events.dvr_screen(&self.port, &snap, &text);
                self.last_dvr = Some(snap);
                self.last_dvr_at = now;
            }
            let (changed, learned) = {
                let mut s = self.shared.lock().unwrap();
                let before = devlog::enabled().then(|| s.fields.clone());
                let changed = s.fields.merge_from(&parsed);
                let learned = before
                    .filter(|_| changed)
                    .map(|b| devlog::field_changes(&b, &s.fields));
                (changed, learned)
            };
            if let Some(learned) = learned {
                devlog::record(Kind::Parse, None, &self.port, learned.join("\n"));
            }
            self.parsed_gen = generation;
            self.last_parse = now;
            self.last_fields = parsed;
            if changed {
                self.events.fields_changed(&self.port);
            }
        }

        if generation == self.parsed_gen
            && generation != self.settled_gen
            && now.duration_since(self.last_change) >= TRACKER_SETTLE
        {
            self.settled_gen = generation;
            if self.last_fields.imei.is_some() {
                self.events.screen_settled(&self.port, &self.last_fields);
            }
        }
    }

    /// File push (doc 02 §6) — steps 2–4. Step 1 (alive) and 6–7 (install
    /// checker, responsive) are done by the staging runner.
    fn push(
        &mut self,
        data: &[u8],
        cancel: &AtomicBool,
        mut progress: ProgressFn,
    ) -> Result<u64, String> {
        // 2. Download menu.
        self.write_keys(&[ESC, b'6'], KEY_GAP)?;

        // 3. Wait for the receiver's first 'C' (CRC) or NAK (checksum). Output
        //    before it is normal terminal text ("Firmware or Config via 1K Xmodem:").
        let start = Instant::now();
        let mut window: VecDeque<u8> = VecDeque::with_capacity(DOWNLOAD_PROMPT_LOWER.len());
        let mut prompt_seen = false;
        let mut buf = vec![0u8; 1024];
        let mode = 'wait: loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            if start.elapsed() > DOWNLOAD_START_TIMEOUT {
                return Err("unit did not start the XMODEM receive (no 'C' after ESC 6)".into());
            }
            let n = self
                .transport
                .read(&mut buf, READ_SLICE)
                .map_err(|e| format!("serial read failed: {e}"))?;
            for i in 0..n {
                let b = buf[i];
                let accept = prompt_seen || start.elapsed() > DOWNLOAD_MARKER_GRACE;
                if accept && (b == b'C' || b == NAK) {
                    self.ingest(&buf[..i]);
                    self.housekeeping(true);
                    break 'wait if b == b'C' {
                        ChecksumMode::Crc16
                    } else {
                        ChecksumMode::Sum8
                    };
                }
                if window.len() == DOWNLOAD_PROMPT_LOWER.len() {
                    window.pop_front();
                }
                window.push_back(b.to_ascii_lowercase());
                if window.iter().eq(DOWNLOAD_PROMPT_LOWER.iter()) {
                    prompt_seen = true;
                }
            }
            self.ingest(&buf[..n]);
            self.housekeeping(false);
        };

        // 4. XMODEM-1K. The actor owns the port, so nothing else can read the ACKs.
        let started = Instant::now();
        devlog::record(
            Kind::Tx,
            None,
            &self.port,
            format!(
                "XMODEM-1K send: {} bytes, {} (receiver ready after {} ms)",
                data.len(),
                if mode == ChecksumMode::Crc16 {
                    "CRC-16, unit sent 'C'"
                } else {
                    "checksum, unit sent NAK"
                },
                start.elapsed().as_millis()
            ),
        );
        let cfg = XmodemConfig {
            ack_timeout: XMODEM_ACK_TIMEOUT,
            retries: XMODEM_RETRIES,
        };
        let result = xmodem::send(
            self.transport.as_mut(),
            data,
            mode,
            &cfg,
            cancel,
            &mut *progress,
        );

        devlog::record(
            Kind::Tx,
            None,
            &self.port,
            match &result {
                Ok(n) => format!(
                    "XMODEM-1K done: {n} bytes in {} ms",
                    started.elapsed().as_millis()
                ),
                Err(e) => format!(
                    "XMODEM-1K failed after {} ms: {e}",
                    started.elapsed().as_millis()
                ),
            },
        );
        // Only post-transfer output may satisfy the install checker.
        self.shared.lock().unwrap().screen.reset();
        result.map_err(|e| e.to_string())
    }
}
