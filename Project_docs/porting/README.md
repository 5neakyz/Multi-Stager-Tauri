# Multi-Stager → Tauri + Svelte: Porting Plan

Planning documentation for upgrading the Python Multi-Stager, then porting it to a
Tauri v2 desktop app with a Rust core and a Svelte 5 UI.

Written 2026-12-11 against branch `customtkinter` @ `8484048`.

## Reading order

| Doc | What it's for |
|-----|---------------|
| [01-current-state.md](01-current-state.md) | What the app does today, module map, threading model, runtime flows, UI inventory |
| [02-device-protocol.md](02-device-protocol.md) | **The contract.** Serial settings, key commands, alive check, XMODEM push, install markers, screen parsing, personality format, tracker CSV rules |
| [03-issues-and-refinements.md](03-issues-and-refinements.md) | Bugs and risks found in review (with file/line links), and the scope of the Python "upgrade & refine" pass |
| [04-target-architecture.md](04-target-architecture.md) | Tauri/Svelte design: stack, device-actor model, IPC commands/events, crate and component layout, porting gotchas |
| [05-feature-parity.md](05-feature-parity.md) | Checklist of every current feature → its new home, plus new features |
| [06-roadmap.md](06-roadmap.md) | Phased plan with exit criteria, testing strategy, risks, open questions |

## Summary

- **Keep the domain, replace the plumbing.** The valuable part of the app is the protocol
  knowledge (doc 02) and the staging/tracker rules. The Tk GUI, polling threads, and
  listener pause/resume are the weak parts.
- **Fix before porting.** Several high-severity bugs (03: D-1…D-4, S-1, S-5) would otherwise
  be carried into the port as "expected behaviour". Notable: the install checker can time
  out in ~3 s instead of ~30 s, and a failed XMODEM transfer leaves the device's reader
  paused for the rest of the session.
- **Capture ground truth.** No Production Test Screen transcript exists in the repo, yet
  pass/fail colouring and the tracker depend on it. Record transcripts per unit family
  (roadmap Phase 2) and use them as shared golden fixtures for Python and Rust.
- **Recommended architecture:** Rust-native core with one actor thread exclusively owning
  each serial port, typed IPC to a Svelte 5 UI, xterm.js for live terminals, structured
  per-device status cards for verdicts.
- **Test without hardware:** a `MockTransport` simulated unit in Rust, plus the existing
  Python simulator (`playground/ml_sim`) over com0com virtual port pairs for end-to-end runs.

## Rough effort

| Phase | Effort |
|-------|--------|
| 0 Hygiene | ½ day |
| 1 Python refine + core extraction | 2–4 days |
| 2 Transcript capture | 1–2 days (hardware) |
| 3 Tauri skeleton + CI | 1 day |
| 4 Rust core | 1–2 weeks |
| 5 Svelte UI | 1–2 weeks |
| 6 Parity + release | 3–5 days |
