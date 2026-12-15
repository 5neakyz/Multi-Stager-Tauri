//! Pure text parsing — no I/O except reading a personality file.
//!
//! * [`dvr`]         – the DVR Commissioning screen (`ESC 9 e o`) for the DVR monitor
//! * [`fields`]      – IMEI / ICCID / SRVR / GPRS / GPS / FW from the current screen (doc 02 §9)
//! * [`firmware`]    – expected firmware version from a file name
//! * [`personality`] – `HostIP`/`DVRHostIP` and `PersonalityVer` from a personality file (doc 02 §10)
//! * [`verdicts`]    – pass/fail/warn rules used by the device cards (doc 02 §9)

pub mod dvr;
pub mod fields;
pub mod firmware;
pub mod personality;
pub mod verdicts;
