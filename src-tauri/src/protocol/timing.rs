//! All protocol timings in one place (doc 02 §1, §4–§7, §11).
//!
//! Values marked "Python parity" reproduce the original app; values marked
//! "fix" deliberately differ to correct a bug listed in doc 03.

use std::time::Duration;

/// Serial link: 115200 8N1, no flow control (doc 02 §1).
pub const BAUD_RATE: u32 = 115_200;

/// Gap between characters of a menu command sequence (Python parity: 50 ms).
pub const KEY_GAP: Duration = Duration::from_millis(50);

/// How long one actor read call blocks. Small, so commands are picked up quickly.
pub const READ_SLICE: Duration = Duration::from_millis(20);

/// Liveness check: up to N × (ESC, wait) looking for "Main Menu" (Python parity).
pub const ALIVE_ATTEMPTS: u32 = 5;
pub const ALIVE_WAIT: Duration = Duration::from_millis(500);

/// Erase config: wait after `ESC 9 h y` (Python parity).
pub const ERASE_SETTLE: Duration = Duration::from_millis(500);

/// Download (`ESC 6`): how long to wait for the receiver's first `C`/NAK.
pub const DOWNLOAD_START_TIMEOUT: Duration = Duration::from_secs(30);
/// If the "…Xmodem:" prompt has not been seen after this long, accept any `C`/NAK.
pub const DOWNLOAD_MARKER_GRACE: Duration = Duration::from_secs(2);

/// XMODEM: time to wait for ACK/NAK per block, and retries per block.
pub const XMODEM_ACK_TIMEOUT: Duration = Duration::from_secs(10);
pub const XMODEM_RETRIES: u32 = 16;

/// Install checker (fix D-3): a real deadline, always sleeping between polls.
pub const INSTALL_TIMEOUT: Duration = Duration::from_secs(30);
pub const INSTALL_POLL: Duration = Duration::from_millis(500);

/// Post-install responsiveness: up to N alive checks with a gap (Python parity).
pub const RESPONSIVE_ATTEMPTS: u32 = 30;
pub const RESPONSIVE_GAP: Duration = Duration::from_millis(500);

/// After a run: wait up to this long per device for a screen with an IMEI.
pub const TRACKER_POST_RUN_WAIT: Duration = Duration::from_secs(5);
/// A screen must be unchanged for this long before the tracker reads it
/// (avoids recording half-drawn screens).
pub const TRACKER_SETTLE: Duration = Duration::from_millis(250);

/// Auto stage: after a unit's first output, wait at least this long before
/// the first check-in. Boot output has gaps of 6–7 s, longer than the default
/// silence period, so silence alone would check in mid-boot.
pub const AUTO_MIN_BOOT: Duration = Duration::from_secs(10);
/// Auto stage: check in this long after a ready line (`Starting Main Loop`,
/// `Debug on PORTA`). Units answer ESC straight after it (dev logs); the
/// margin lets the line's neighbours arrive first.
pub const AUTO_READY_GRACE: Duration = Duration::from_millis(500);
/// Auto stage: a finished unit that stops answering may be asleep (battery
/// units sleep a minute after the last key; the check-in's ESC wakes them
/// a few seconds later). Watch this long for it to wake before
/// calling it removed.
pub const AUTO_WAKE_WAIT: Duration = Duration::from_secs(9);
/// Auto stage check-in: how long to wait for the status screen to show an IMEI.
pub const AUTO_STATUS_WAIT: Duration = Duration::from_secs(3);
/// Auto stage: how often each slot looks at its port.
pub const AUTO_POLL: Duration = Duration::from_millis(100);

/// DVR monitor: after `9 e o`, wait this long for a DVR screen frame.
pub const DVR_ENTER_WAIT: Duration = Duration::from_secs(3);
/// DVR monitor: entry attempts (the first plus two retries).
pub const DVR_ENTER_ATTEMPTS: u32 = 3;
/// DVR monitor: wait for the IMEI on the status screen before opening the
/// DVR screen, when it isn't known yet.
pub const DVR_IMEI_WAIT: Duration = Duration::from_secs(6);
/// DVR monitor: no frame for this long (≈3 missed 1 s redraws) → "stale" (amber).
pub const DVR_STALE: Duration = Duration::from_secs(3);
/// DVR monitor: no frame for this long with the power ON → re-enter the screen.
pub const DVR_REENTER: Duration = Duration::from_secs(10);
/// DVR monitor: after a failed re-entry, wait this long before the next try
/// (then every last value): 10 s, 30 s, 60 s, 60 s…
pub const DVR_REENTER_RETRY: [Duration; 2] = [Duration::from_secs(30), Duration::from_secs(60)];
/// DVR monitor: a silence with the power ON longer than this is marked red.
pub const DVR_GAP_ALARM: Duration = Duration::from_secs(5 * 60);
/// DVR monitor: after POWER ON (or monitoring start), the checks must pass within this.
pub const DVR_PASS_WINDOW: Duration = Duration::from_secs(10 * 60);
/// DVR monitor: `state://dvr` at most this often per port, and an unchanged
/// DVR frame is re-reported by the actor this often (the screen redraws every 1 s).
pub const DVR_EMIT_INTERVAL: Duration = Duration::from_secs(1);

/// DVR update: after the tracker restarts, wait this long for the DVR to
/// show `Connected` on the DVR Commissioning screen before pressing `u`
/// (the bench DVR took ~36 s after a tracker boot).
pub const DVR_UPDATE_CONNECT_WAIT: Duration = Duration::from_secs(3 * 60);
/// DVR update: state 0 (no package stored) this long after the push → fail.
pub const DVR_UPDATE_NO_PACKAGE: Duration = Duration::from_secs(15);
/// DVR update: still state 3 (package stored) this long after `u` → press again.
pub const DVR_UPDATE_PRESS_RETRY: Duration = Duration::from_secs(10);
/// DVR update: `u` presses before giving up on state 3.
pub const DVR_UPDATE_PRESSES: u32 = 3;
/// DVR update: state 5 (waiting for DVR response) this long → fail. Real
/// units leave it within ~2 s; the failed bench run sat there for minutes.
pub const DVR_UPDATE_RESPONSE_TIMEOUT: Duration = Duration::from_secs(90);
/// DVR update: no `Progress` change this long while sending (states 7/8) → fail.
/// A 488 KB package takes ~84 s at ~6 KB/s.
pub const DVR_UPDATE_STALL: Duration = Duration::from_secs(60);
/// DVR update: any other state (validating…) this long → fail.
pub const DVR_UPDATE_STATE_TIMEOUT: Duration = Duration::from_secs(120);
/// DVR update: no update screen frame for this long → re-open it once.
pub const DVR_UPDATE_FRAME_GAP: Duration = Duration::from_secs(10);
/// DVR update: the whole update screen phase, from opening it to state 10.
pub const DVR_UPDATE_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// DVR update: after state 10, wait this long for the DVR Commissioning
/// screen to show the new F/W (the bench DVR took ~90 s).
pub const DVR_UPDATE_VERIFY_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Terminal bytes are batched and emitted to the UI at most this often.
pub const TERMINAL_EMIT_INTERVAL: Duration = Duration::from_millis(30);
/// Screen text is re-parsed for fields at most this often.
pub const SCREEN_PARSE_INTERVAL: Duration = Duration::from_millis(100);
/// Run progress events are throttled to this interval (≤10 Hz).
pub const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(100);

/// Raw terminal scrollback kept per device in Rust (replayed when a view remounts).
pub const TERMINAL_HISTORY_BYTES: usize = 512 * 1024;
/// Upper bound for the "current screen" text used for parsing.
pub const SCREEN_TEXT_LIMIT: usize = 64 * 1024;
