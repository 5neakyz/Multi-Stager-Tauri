# Changelog

All notable changes to Multi-Stager. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versions follow [Semantic Versioning](https://semver.org/) — **major** for
breaking changes to files or workflow, **minor** for new features, **patch**
for fixes.

Add new entries under **[Unreleased]**; `npm run app-version -- <patch|minor|major>`
turns them into a dated release section. This file is also shown in the app
(Help → Changelog).

## [Unreleased]

## [1.3.0] - 2026-12-12

### Added
- Setup → Staging steps: a Clear all button. After you confirm, it unticks
  every step, removes the selected files, deletes custom file steps and puts
  the steps back in their default order. The files themselves are not touched.

## [1.2.0] - 2026-12-12

### Added
- Six "Runner Terminal" colour themes: DefaultRunner, GreenRunner,
  PurpleRunner, RedRunner, InvertedRunner and PinkRunner. They are heavily
  inspired by the art direction of Bungie's Marathon and are not an original
  design (see README → Theme credit).
  They bring their own type (mono body text, wide display headings, pixel-font
  port names), segmented progress bars, a notched confirm dialog and a faint
  film grain. Fonts are bundled, so nothing is downloaded at runtime.
- Theme switcher in Settings → Appearance: preview cards for every theme,
  replacing the drop-down.
- Settings → Dev: manage each simulated device on its own row. Add or delete
  devices (up to 16), pick the device type (SG14 or ML30) and behaviour
  (normal, needs Ctrl X, unresponsive), and randomise the IMEI. This replaces
  the "number of simulated units" box; your existing count carries over.
- Resize grip in the bottom-right corner of the status bar: drag it to resize
  the window.
- Dev log, for checking behaviour on real devices. Settings → Dev → Enable dev
  log adds a Dev Log view to the activity bar, with a Record / Stop button.
  While recording, it writes every key sent to a unit (TX), each change to a
  unit's screen (RX), the values parsed from screens, and the normal log, all
  on one timeline in `multi-stager-dev.log` next to the normal log. A screen
  that redraws without changing is not recorded again, and when only some lines
  change only those lines are recorded. A change to just the date, time or
  uptime waits until something else on the screen changes, then appears with
  it. Recording is off each time the app starts; the status bar shows
  "Recording" while it is on.

### Changed
- New installs start with the DefaultRunner theme. Existing settings keep the
  theme already chosen; VS Code Dark / Light Modern and System are still available.
- Help is split into two tabs, Guide and Changelog, so the changelog no
  longer sits at the bottom of the guide.
- Settings is split into three tabs: General (device view, broadcast typing,
  files, about), Appearance (themes) and Dev (simulator).

### Fixed
- Setup → Staging steps: dragging a step by its grip now reorders it (it did
  nothing before). A line shows where it will land; the grip also responds to
  ↑ / ↓ when focused.
- Staging step rows line up: the label, file name and buttons sit in the same
  columns whether or not a file is selected, and for custom steps too.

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
