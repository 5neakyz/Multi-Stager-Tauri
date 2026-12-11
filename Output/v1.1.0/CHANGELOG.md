# Changelog

All notable changes to Multi-Stager. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versions follow [Semantic Versioning](https://semver.org/) — **major** for
breaking changes to files or workflow, **minor** for new features, **patch**
for fixes.

Add new entries under **[Unreleased]**; `npm run app-version -- <patch|minor|major>`
turns them into a dated release section. This file is also shown in the app
(Help → Changelog).

## [Unreleased]

## [1.1.0] - 2026-12-11

### Added
- **After staging** tasks in Setup, run on every unit once its files are
  done: Reset Bluetooth name (`ESC 9 d w b ^A`), Erase Reports (`ESC 9 i y`),
  Erase DataStore (`ESC 9 j y`) and Erase Debugs (`ESC 9 k b`). A run can also
  be just these tasks, with no files.
- Choose the screen units go to when a run finishes: Production Test Screen
  (default, as before), Status screen, System Info, or nothing.
- Settings → Log file: change the log folder, or open it in Explorer.
- GitHub link in Settings → About.

### Changed
- The log file now lives in a shared folder, `C:\ProgramData\Multi-Stager\logs`,
  so every Windows user on the PC writes to the same log. If that folder can't
  be used, the log falls back to the app data folder.

### Fixed
- The tracker CSV path shown in Settings and the Tracker view now updates
  straight away after "Change…" / "Use default" (previously only after a
  restart).

## [1.0.1] - 2026-12-11

### Changed
- New, crisp app icon: the ML unit redrawn as clean artwork, with a simplified
  version for small sizes (taskbar, title bar).

### Fixed
- The log file can no longer grow without limit: it rotates at 5 MiB, keeping
  two older files (15 MiB at most).
- The tracker CSV stays a manageable size: past 5,000 units the oldest rows
  are moved to a dated `tracker_log_archive_….csv` beside it (nothing is deleted).

## [1.0.0] - 2026-12-11

First release of the Tauri desktop app, replacing the Python Multi-ML 1.0 tool.

### Added
- Stage several units in parallel over serial (115200 8N1, XMODEM-1K):
  certificate, firmware, personality, BLE and custom files, in any order.
- Per-unit live terminal, with input broadcast to all units or a single one;
  grid and tab layouts.
- Unit info row: IMEI and ICCID with copy buttons, FW version, server IP and
  connection, GPRS, GPS fix and Bluetooth name, with pass/fail colours.
- Bluetooth name turns green when its last 6 digits match the IMEI's last 6.
- Connect check: a unit is only Ready once it draws its main menu; a powered
  but unresponsive unit (e.g. low-current supply) is flagged red.
- Abort the whole run or a single unit; Ctrl X prompts are confirmed automatically.
- Tracker CSV with one row per IMEI, upgraded as the unit connects
  (same columns as Multi-ML 1.0).
- Maintenance commands (erase config, reset Bluetooth name, factory reset, …).
- Logs view, Settings, in-app Help and this changelog.
- Built-in simulator (Settings → Simulator) for use without hardware.
- VS Code-style interface with dark and light themes.
- Versioning: `npm run app-version` keeps package.json, Cargo.toml and
  tauri.conf.json in step; `npm run release` builds into `Output/v<version>/`.

### Changed (compared with Multi-ML 1.0)
- All state lives in the Rust core: switching views never loses terminal
  output, results or progress.
- Clear-screen redraws (e.g. the 1 s Status screen) no longer grow the
  terminal's scroll area; scrolling up holds its position across redraws.
- Settings, log and tracker are kept in the app data folder (tracker location
  configurable).
