//! Device protocol: everything that is "knowledge about the ML unit" lives here.
//!
//! See `Project_docs/porting/02-device-protocol.md` — this module is the Rust
//! implementation of that contract.
//!
//! * [`timing`]   – every timeout / retry / gap as a named constant
//! * [`markers`]  – text markers the unit prints (Main Menu, Hello, install failed…)
//! * [`commands`] – the key-sequence table (quick + maintenance commands)
//! * [`keyboard`] – xterm.js key data → bytes the unit expects
//! * [`xmodem`]   – XMODEM-1K sender with per-block progress and cancellation

pub mod commands;
pub mod keyboard;
pub mod markers;
pub mod timing;
pub mod xmodem;
