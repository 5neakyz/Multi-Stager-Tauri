# 06 — Feature parity status

Against `Project_docs/porting/05-feature-parity.md`.
✅ implemented and exercised (unit/e2e test or live run against the simulator) ·
🟡 implemented, needs real-hardware confirmation.

## Must have (v1.0 parity)

| # | Feature | Where | Status |
|---|---|---|---|
| P-1 | List COM ports, numeric sort, refresh | `serial/ports.rs`, Setup | ✅ |
| P-2 | Multi-select ports | Setup | ✅ |
| P-3 | Connect 115200 8N1, alive check, green/red | `connection.rs`, `DeviceHandle::is_alive` | ✅ sim · 🟡 hardware |
| P-4 | Disconnect, close ports on exit | `DeviceManager::close_all`, `RunEvent::Exit` | ✅ |
| P-5 | Built-in steps Cert/Firm/Pers/BLE | `settings.rs` | ✅ |
| P-6 | Custom file steps (unlimited) | `add_custom_step` | ✅ |
| P-7 | Reorder; staging follows display order | Setup drag/↑↓, `plan.rs` | ✅ |
| P-8 | Erase config once before first Firm/Pers | `runner.rs` | ✅ |
| P-9 | Validate files before touching units | `plan.rs` | ✅ |
| P-10 | Parallel staging | `run.rs` (thread per device) | ✅ |
| P-11 | XMODEM-1K via `ESC 6` | `device/actor.rs`, `protocol/xmodem.rs` | ✅ sim · 🟡 hardware |
| P-12 | Install checker (Hello / Debug on PORTA / install failed / Abort / Ctrl X) | `runner::install_check` | ✅ sim · 🟡 hardware |
| P-13 | Post-install responsiveness | `runner::responsive` | ✅ |
| P-14 | Per-device result with colours | DevicePanel, StatusBar | ✅ |
| P-15 | Progress sent/total, %, elapsed | StatusBar, DevicePanel | ✅ |
| P-16 | `ESC f` after a run | `run.rs` | ✅ |
| P-17 | Live output, split grid | DevicesView grid | ✅ |
| P-18 | One tab per device | DevicesView tabs | ✅ |
| P-19 | Quick commands | Devices toolbar (from Rust table) | ✅ |
| P-20 | Maintenance commands | Maintenance view | ✅ |
| P-21 | Keyboard passthrough to all devices | xterm → `send_input` → `keyboard.rs` | ✅ · 🟡 Backspace 0x08 on hardware |
| P-22 | Keyboard input log | Logs (level "Keyboard input") | ✅ |
| P-23 | Pass/fail colouring | `parsing/verdicts.rs` → verdict chips | ✅ · 🟡 needs a real Prod Test Screen transcript |
| P-24 | Tracker CSV upsert | `tracker.rs`, Tracker view | ✅ (Python tests ported) |
| P-25 | Post-run (≤5 s) + continuous capture | `run.rs::capture_after_run`, settled-screen hook | ✅ |
| P-26 | Clear tracker | Tracker view | ✅ |
| P-27 | Log view, open, clear | Logs view | ✅ |
| P-28 | Light / Dark / System | Settings, `app.css` | ✅ |
| P-29 | Copy selected text | Ctrl+C in terminals; selectable tables/logs | ✅ |
| P-30 | App icon | `src-tauri/icons` from `mlunitblack.png` | ✅ |

## Should add

| # | Feature | Status |
|---|---|---|
| N-1 | Abort run (all / per device) | ✅ |
| N-2 | Run on the Ready subset (with confirmation) | ✅ |
| N-3 | Per-device status card | ✅ |
| N-4 | Per-device progress + phase | ✅ |
| N-5 | Persist files/order/theme/view/window | ✅ (window size: OS default per launch) |
| N-6 | Remove custom rows; drag reorder | ✅ |
| N-7 | Saved profiles | ☐ not yet |
| N-8 | Personality summary on file choice | ✅ |
| N-9 | Confirm destructive maintenance | ✅ |
| N-10 | Port descriptions | ✅ |
| N-11 | Single instance | ✅ |
| N-12 | Installer (NSIS/MSI) | ✅ configured (`npm run tauri build`) |
| N-13 | Sortable tracker + export | ✅ |

## Bugs from the review designed out

D-1 (file handle) · D-2 / D-5 (listener pause) · D-3 (install timeout) · D-4
(failed open) · D-6 (split escape) · D-7 (timeouts) · D-8 (progress on ACK) ·
D-10 (error text) · S-2 / S-3 (connect reconcile) · S-4 (subset run) · S-5
(per-device files) · S-6 (cancel) · S-7 (no pool limit) · U-1…U-10 · L-1 / L-2.

## Open items

- Capture real transcripts (roadmap Phase 2), especially the **Production Test
  Screen**, and confirm the GPS/FW regexes and install markers on SG14, MTU4, ML30.
- Confirm Backspace (`0x08`) on hardware.
- Saved step profiles (N-7); remembering window size/position (`tauri-plugin-window-state`).
- Open questions in `Project_docs/porting/06-roadmap.md` (unit families, tracker
  CSV consumers, distribution).
