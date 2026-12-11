//! Staging: validate a plan, then stage every target device in parallel.
//!
//! * [`plan`]     – step validation + file loading (P-9)
//! * [`runner`]   – per-device step loop: erase-once rule, push, install
//!   checker, responsiveness (P-8, P-11…P-13)
//! * [`progress`] – `RunView` (what the UI shows) + throttled notifications
//!
//! The run coordinator (threads, post-run ESC f, tracker capture) lives in
//! `crate::run` because it needs the Tauri app state.

pub mod plan;
pub mod progress;
pub mod runner;
