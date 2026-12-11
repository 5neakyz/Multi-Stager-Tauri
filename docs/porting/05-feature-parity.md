# 05 — Feature Parity Checklist

Tick these off during the port. "Source" points to where the behaviour lives today;
"Target" is the planned home (see [04](04-target-architecture.md)).

## Must have (v1.0 parity)

| # | Feature | Source | Target | Done |
|---|---------|--------|--------|------|
| P-1 | List COM ports, numeric sort, refresh | `gui/port_selection.py` | `serial/ports.rs`, `PortPicker.svelte` | ☐ |
| P-2 | Multi-select ports | `port_selection.py` | `PortPicker.svelte` | ☐ |
| P-3 | Connect: open port 115200 8N1, alive check (5 × ESC / "Main Menu"), green/red chips | `connect_bar.py`, `device.is_alive` | `DeviceActor`, `RunBar.svelte` | ☐ |
| P-4 | Disconnect all, cleanly close ports on exit | `connect_bar.py`, `beryllium.close_window` | `DeviceManager`, window close handler | ☐ |
| P-5 | Built-in steps: Certificate, Firmware, Personality, BLE | `option_selection.py` | `StepList.svelte` | ☐ |
| P-6 | Custom file steps (unlimited) | `option_selection.add_custom_file` | `StepList.svelte` | ☐ |
| P-7 | Reorder steps; staging follows display order | `option_selection._move_row` | drag-reorder | ☐ |
| P-8 | Erase config once before first firmware/personality step | `stager._stage_ordered` | `staging/runner.rs` | ☐ |
| P-9 | Validate every enabled step has an existing file before touching units | `stager._stage_ordered` | `staging/plan.rs` | ☐ |
| P-10 | Parallel staging of all units | `stager.start` | tokio task per device | ☐ |
| P-11 | XMODEM-1K push via Download menu (`ESC 6`) | `device.push` | `protocol/xmodem.rs` | ☐ |
| P-12 | Install checker: Hello / Debug on PORTA / install failed / Abort / Ctrl X auto-confirm | `device.install_checker` | `staging/runner.rs` + `markers.rs` | ☐ |
| P-13 | Post-install responsiveness (≤30 alive checks) | `device.responsive` | runner | ☐ |
| P-14 | Per-device result `{device, pass/fail, message}` with colours | `footer.display_results` | `RunBar`/`DeviceCard` | ☐ |
| P-15 | Progress: bytes sent / total, %, elapsed timer | `footer.py`, `Pb_data`, `Calc_sent_bytes` | `ProgressFooter.svelte` | ☐ |
| P-16 | Auto-send `ESC f` (Production Test Screen) after a run | `connect_bar.run_btn_press` | runner (end of run) | ☐ |
| P-17 | Live device output, split-grid view | `FixedDeviceDisplay` | `DeviceGrid` + `DeviceTerminal` | ☐ |
| P-18 | Device output, one-tab-per-device view | `TabbedDeviceDisplay` | `DeviceGrid` (tabs mode) | ☐ |
| P-19 | Quick commands: Main, Config, Status, Prod TS, Sys Info | `beryllium._setup_display_tab` | `QuickCommands.svelte` | ☐ |
| P-20 | Maintenance commands: erase config/reports/datastore/blockstore/debugs, immediate reset, factory reset, reset BT name | `beryllium._setup_settings_tab` | `MaintenancePanel.svelte` (+ confirm dialogs) | ☐ |
| P-21 | Keyboard passthrough to all devices (ESC, Enter, Tab, Backspace, Delete, Ctrl+A–Z, printable) | `beryllium.send_keyboard_key` | xterm `onData` + broadcast | ☐ |
| P-22 | Keyboard input log | `beryllium.append_keyboard_log` | `LogView` (input category) | ☐ |
| P-23 | Pass/fail colouring: FW version vs file name, server IP vs personality, server connected, GPRS, GPS | `DisplayHandler._apply_production_colours` | `parsing/verdicts.rs` → `DeviceCard` (+ optional xterm decorations) | ☐ |
| P-24 | Tracker CSV with IMEI upsert rules | `beryllium._record_tracker_state` | `tracker/csv_store.rs`, `TrackerTable.svelte` | ☐ |
| P-25 | Post-run tracker capture (≤5 s wait per device) + continuous upgrade capture | `_record_tracker_states_after_run`, `_update_tracker_log_loop` | runner + snapshot listener | ☐ |
| P-26 | Clear tracker log | `clear_tracker_logs` | `clear_tracker` | ☐ |
| P-27 | Stager log view, open log file, clear log | `_setup_log_tabs` | `LogView.svelte` | ☐ |
| P-28 | Light / Dark / System appearance | `_setup_settings_tab` | settings store + CSS vars | ☐ |
| P-29 | Copy selected text | `copy_on_double_click` | native (xterm selection + Ctrl+C) | ☐ |
| P-30 | App icon | `assests/mlunitblack.ico` | `src-tauri/icons/` (`tauri icon`) | ☐ |

## Should add (refinements enabled by the port)

| # | Feature | Why |
|---|---------|-----|
| N-1 | **Abort run** (all or per device) | Stuck units currently block until timeouts (S-6) |
| N-2 | Run on the alive subset instead of requiring all green | One bad unit blocks the bench (S-4) |
| N-3 | Per-device status card (IMEI, FW, server, GPRS, GPS, last result) | Verdicts visible at a glance (U-4) |
| N-4 | Per-device progress bars + current phase ("Erasing config", "Transferring 43 %", "Installing…") | Explains the 95 % stall |
| N-5 | Persist step files/order, theme, view mode, window size | U-5 |
| N-6 | Remove custom rows; drag reorder | U-6 |
| N-7 | Saved "profiles" (named step lists, e.g. "SG14 Microlise stock") | Common bench presets |
| N-8 | Show personality summary (server IPs, `PersonalityVer`) when a file is chosen | Catch wrong file before running |
| N-9 | Confirm dialogs for destructive maintenance (factory reset, erase) | Safety |
| N-10 | Port descriptions (USB adapter name/serial) in the picker | Identify the right cable |
| N-11 | Single-instance guard | Two instances fighting over COM ports |
| N-12 | Proper installer (NSIS/MSI), no onefile unpack delay | Startup time |
| N-13 | Tracker as a sortable table + "export to…" | Usability |

## Could add later

- Re-run only failed devices.
- Per-step retries (e.g. retry XMODEM once).
- `PersonalityVer` verification against `View Config` output.
- Session report export (HTML/PDF) per run.
- Auto-update channel.
- Built-in simulator mode (Rust `MockTransport` exposed behind a dev flag) for demos/training.

## Explicitly dropped

- Tungsten (legacy ttk UI), `menu_bar.py`, `custom_menu_bar.py`, `help_menu.py`, Forest theme.
- `ScrollableDeviceDisplay` (unused).
- Legacy unordered `Stager._stage` path and the `tasks`/`paths` dict API.
- Disabled "Other Options" checkboxes — unless turned into real command steps (open question).
