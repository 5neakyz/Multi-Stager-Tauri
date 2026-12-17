# Changelog

All notable changes to Multi-Stager. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versions follow [Semantic Versioning](https://semver.org/) — **major** for
breaking changes to files or workflow, **minor** for new features, **patch**
for fixes.

Add new entries under **[Unreleased]**; `npm run app-version -- <patch|minor|major>`
turns them into a dated release section. This file is also shown in the app
(Help → Changelog).

## [Unreleased]

## [1.8.0] - 2026-12-17

### Added
- **DVR firmware update.** Choose the latest DVR firmware package (`.deb`) in
  the new **DVR update** section at the bottom of Setup's staging steps. It is
  never pushed by a run. The DVR Monitor then shows each DVR's F/W in green
  ("latest") when it matches that version and in red ("outdated") when it
  doesn't. The new **Update** button on a card pushes the package to the
  tracker, waits for the DVR to connect, starts the update on the tracker's DVR
  Firmware Update screen (`ESC 9 e u`), follows the transfer to the DVR, and
  waits for the DVR to report the new version after it reboots. The card shows
  each stage, the progress and the result. If the DVR doesn't respond, the
  transfer stalls, or the new version never appears, the update fails with the
  reason and is cancelled on the tracker. **Cancel update** stops it the same
  way. Simulated units support it too: they start with a package stored, so
  their `ESC 9 e u` screen shows "package stored" straight away.
- **Skip alive check on connect** (Settings → Devices). When ticked, Connect
  just opens the selected ports and marks them ready, without waiting for a
  unit's main menu, so you can open a port with nothing (or something other
  than a unit) attached. Probe still runs the alive check when you press it.
- **IO board controls** in the Power tab, for the test jig's USB-OPTO-RLY88
  relay board. Choose its COM port and press Connect (the app checks that the
  board answers, then shows "Connected and present"). Click Ch1–Ch8 to switch
  each relay on or off, or press All off. Every switch is read back from the
  board, so the buttons show the relays' real state. Disconnect closes the port
  and leaves the relays as they are. While the simulator is on, `SIMIO` is a
  simulated board you can try without hardware.
- **Connect / Disconnect for the power supply** in the Power tab. Choose the
  supply's port and press Connect: the app checks that the supply answers and
  shows its output state and setpoint. Set voltage, the output switch, Read
  status and the power cycle need the supply connected. Disconnect frees the
  port; it isn't available while a cycle is running.
- **Interrupt** for a running power cycle. It ends the cycle straight away and
  leaves the output as it is (ON or OFF), unlike **Stop**, which ends the cycle
  with the output switched OFF. While an interrupt is finishing you can still
  press Stop to switch the output OFF.

### Changed
- **Maintenance commands moved to the Devices tab.** A **Maintenance** drop-down
  next to the screen buttons lists every device maintenance command (Reset
  Bluetooth Name, erase reports, and the rest). They go to every connected
  device that isn't staging, and destructive ones still ask for confirmation
  first. It opens like a menu-bar menu, floating over the view without moving
  anything, and works with the arrow keys, Enter and Esc. It is greyed out
  while no device is idle.
- The power supply's live voltage and current (Power tab and DVR Monitor) are
  read only while the supply is connected, instead of whenever a port is
  chosen. The supply starts disconnected each time the app opens.

### Removed
- The **Maintenance** view and its **Show Maintenance** setting. Its commands
  are in the Devices tab's Maintenance drop-down, and its screen buttons were
  already in the Devices toolbar.

## [1.7.0] - 2026-12-16

### Added
- **Back up records to a network folder** (Settings → Files → Backups). The
  tracker and DVR results CSVs, with their archives, are copied to a network
  share about a minute after launch and then every 4 hours, only when they
  changed, or straight away with **Back up now**. Never when the app closes.
  Each PC gets its own `bench-1`, `bench-2`, … folder holding three files:
  the latest `tracker_records.csv` and `dvr_records.csv` (open them in Excel)
  and `records-backup.zip` with the previous copy and the archive files.
  Records are always saved on this PC first, and staging never waits for the
  network: if the share is down, the backup retries after 5, 10, 20, then
  every 30 minutes. If the records got smaller (e.g. after Database → Clear),
  the zip on the share is kept so the larger copy survives. Settings shows
  the bench folder (with **Change…**, to let a replacement PC take over an
  old one's folder), **Test**, and the last backup, last error and next run.
  The settings are stored in the records folder, so every Windows user on
  the PC backs up to the same bench.
- A **Backup** warning in the status bar when the last 3 backups failed or
  there has been no successful backup for 24 hours; click it to open
  Settings → Files. Help has a new **Backups** section.
- Settings → Files warns when the records folder itself is on a network
  drive, and suggests keeping it local and using Backups instead.
- **Live voltage and current** in the Power Supply view: the supply's
  measured output voltage and current draw are read about once a second
  (Measured / Current), as long as the power supply is enabled and its port
  is chosen. If the output is switched on the supply itself, the view and
  the log follow.
- The **DVR Monitor** shows the bench supply's live voltage and current next
  to the bench power state, and the supply reading at each PASS is recorded.
- **Storage** on the DVR Monitor cards: green once the DVR reports a size
  (such as 1000GB or 4000GB), amber while it shows "Not reported by DVR".
- **Unlock keys while monitoring**: a **Keys locked / Keys unlocked** button
  on each monitored unit. Unlocked, keys typed in the terminal go to the DVR
  Commissioning screen without stopping the monitor, so cameras or an analog
  hub can be commissioned or decommissioned mid-test. Typed keys are written
  to the DVR monitor log; the monitor sends no keys of its own while unlocked.
  Unlocking asks first, and every session starts locked.
- **"Keys locked" banner** on a unit's terminal when you type to it while
  the DVR monitor has its keys locked, with **Unlock…** and **DVR Monitor**
  buttons. Broadcast typing that skips locked units says which ones.
- The **Tracker** view is now the **Database** view, with two tabs:
  **Tracker** (the tracker CSV, as before) and **DVR** (`dvr_records.csv`, one
  row per passed DVR). The DVR tab sorts, filters, exports, opens or clears
  its file like the tracker, and updates as soon as a DVR passes. Settings →
  General → Show Tracker is now **Show Database**.
- The **Logs** view now has tabs: **App** (the log, as before), **Dev** (the
  dev log, which no longer has its own activity bar item; shown while the
  dev log is enabled), **DVR monitor** (`dvr-monitor.log`, shown while the
  DVR monitor is enabled) and **Power** (`power-state.log`, shown while the
  power supply is enabled). Logs stays in the activity bar while any of
  these is on, even with Show Logs off.
- **Every log's three files can be opened in the Logs view.** Each tab has
  **Live** (the current file, kept up to date as it is written) and buttons
  for the two older files, `.log.1` and `.log.2`, each with when it was last
  written, so earlier launches can be read without leaving the app. App and
  Dev show Live as before (the Dev tab shows the last recording's file until
  you record this launch). A file has a source / port filter and a text
  filter, and its lines are coloured (warnings, errors, PASS / FAIL, screen
  changes…).
- Log lines are shown in a **centred column**, easier to read on a wide
  window.
- Simulated units have a **DVR storage** option (1000GB, 4000GB, or not
  reported) for trying the DVR production check.
- The simulated supply (`SIMPSU`) now powers the simulated units: switching
  its output OFF silences them, ON cold-boots them, so power cycles can be
  tried with the simulator alone. A unit opened while it is OFF stays silent
  until power ON.
- **`dvr_records.csv`** in the records folder: one row per passed DVR (by its MAC)
  with the date, IMEI, DVR type, F/W, storage, analog hub, battery, fault
  code, cameras OK, supply voltage and current, time to pass and port.
  Testing the same DVR again updates its row only if its F/W, storage, type
  or IMEI changed.

- **Five new tracker columns**, after the existing ones (so tools that read
  the old columns keep working), also shown in Database → Tracker:
  - **FW Version** and **BT Name**, read from the unit (the Firmware column
    is still the file that was pushed);
  - **Num Sats**, the satellite count when the row was written;
  - **Stage Result**: *Staged* when staging finishes, *Passed* once all
    checks are green, or *Failed* / *Cancelled*; *N/A* for a unit that
    wasn't staged since the app started;
  - **Time To Pass**: seconds from the start of staging (the first attempt,
    for an auto stage retry) to all checks green.

  A unit's row is now also updated the moment it passes. Rows written by
  older versions show these columns empty until they are next updated.

### Changed
- **Record files renamed** so they aren't mistaken for log files:
  `tracker_log.csv` is now **`tracker_records.csv`** and `dvr_log.csv` is now
  **`dvr_records.csv`** (archives likewise, e.g. `tracker_records.1.csv`).
  Existing files are renamed automatically the first time this version
  starts. Anything else that reads the tracker CSV by name needs the new
  name.
- The **tracker CSV now holds up to 50,000 units** (about 10 MB) before the
  oldest rows are archived, up from 5,000; 40,000 are kept after archiving.
- The **DVR results CSV** (`dvr_records.csv`) likewise holds up to 60,000 DVRs
  (about 10 MB) before archiving, up from 5,000; 48,000 are kept.
- **Record archives rotate like the log files**: archived rows go to
  `tracker_records.1.csv` (or `dvr_records.1.csv`). When it's full it becomes
  `.2.csv` and the old `.2.csv` is deleted, so each record keeps just the
  live file and two archives instead of a new archive file every time.
  Archive files from earlier versions (`…_archive_<date>.csv`) are left
  as they are.
- The **Database** tables draw only the rows on screen, so the Tracker and
  DVR tabs stay smooth with tens of thousands of rows. Sorting, filtering and
  export still cover every row, and sorting is faster.
- **Files** has its own tab in Settings, next to General, split into
  **Settings**, **Records** and **Logs** sub-headings, plus **Backups**.
- The **records folder** can now be moved, like the log folder: Settings →
  Files → Records folder has **Change…** and **Use default**, and
  the tracker CSV and DVR results (`dvr_records.csv`) are both written there.
  This replaces the separate Tracker CSV location. If you had chosen a custom
  tracker CSV, its folder becomes the records folder, and a file not named
  `tracker_records.csv` is copied in under that name.
- The DVR Monitor's pass check is now the **production test**: a power-on
  passes when the DVR is connected and reports its storage size, with no
  storage or hardware fault (10, 41, 240, 254). Cameras are still shown but
  no longer decide the pass, since they are tested in service; a camera
  still being identified (UID all zeros) shows amber instead of red.
- Typing in a DVR-monitored unit's own terminal no longer stops the monitor
  silently: while its keys are locked nothing is sent and the terminal says
  so. Toolbar commands and Stop still stop the monitor.
- The simulated DVR screen now matches the real bench units: it follows the
  boot timeline from the bench logs (identified, then connected with
  storage, battery from Fault/Standby to Charging, camera UIDs and models
  read one by one), uses the real screen layout (`0 (Unknown)` before the DVR
  answers, `Never` for the server connection) and the bench's cameras. With
  the DVR fitted, all cameras end up OK.
- The DVR Monitor reads the unit's IMEI from its status screen before
  opening the DVR screen when it isn't known yet, so its log and results
  carry the IMEI instead of the port name.

- **Logs and records are now kept apart.** Logs (`.log`) stay in
  `C:\ProgramData\Multi-Stager\logs`; record-keeping CSVs (the tracker CSV,
  `dvr_records.csv` and their archives) are now in
  `C:\ProgramData\Multi-Stager\records`. Existing records are moved there
  automatically at the first launch, without overwriting anything. A tracker
  CSV with its own path stays where it is. Settings → General has a
  **Records folder** entry, and the log entry has an **Open folder** button.
- **Every log is now kept the same way**: a new file at each launch and at
  10 MB, with three files kept (`.log`, `.log.1`, `.log.2`), so no log grows
  past about 30 MB. This changes:
  - the app log: new file at 10 MB instead of 5 MB;
  - the dev log: three files instead of four, and a new file only at the
    first recording of a launch (later recordings in the same launch are
    added to it, each with its own header);
  - `power-state.log`: now rotated; it used to grow forever.
- **The DVR Monitor writes one log**, `dvr-monitor.log` in the logs folder,
  for every port and session, instead of one file per session in the `dvr`
  folder (those files grew without limit). Every line names its port and
  each session starts with a header line. Old session files in `logs\dvr`
  are left as they are and can be deleted. The DVR Monitor's folder button
  is now **Show log file**.

### Removed
- The DVR Monitor's per-session CSV (one row per change). The DVR monitor
  log keeps every change; passes go to `dvr_records.csv`.

### Fixed
- Settings → Dev: the simulated device rows no longer spill past the edge
  of the list; their fields wrap onto a second line when there isn't room.
- A blank entry in the DVR status flags (shown as `Requests; ` or `+ ,`):
  real units print two backspaces before the closing bracket.

## [1.6.0] - 2026-12-15

### Added
- **Bench dashboard** layout in the Devices view, next to split and tab view
  (dashboard button in the toolbar). Each slot gets one large tile: its name
  and how long it has been in its current status, then the unit's IMEI and
  ICCID (each with a copy button), then FW version, server IP, server
  connection, GPRS, GPS and BT name with their check colours, and at the
  bottom a big status colour and text (Passed, Failed, Staging, Waiting for
  unit…) with, in auto stage, the slot's passed / unverified / failed unit
  counts. It can be read from across the bench. The **Terminal** button at
  the bottom right of a tile opens that slot's terminal.
- **DVR monitor** (Settings → Dev → Enable DVR monitor), for testing DVR
  firmware. The new **DVR Monitor** view opens a unit's DVR Commissioning
  screen (`ESC 9 e o`) and watches it: DVR status, battery, fault code (with
  its meaning) and the eight camera slots as green / red / grey tiles, or
  "No DVR connected". Every change is listed on the unit's card and written
  to a CSV and a log per session in the `dvr` folder next to the normal log.
  With the Power Supply cycling, each power-on is marked in the files and
  checked: within 10 minutes the DVR must be connected, show fault 0 and have
  every camera at STATUS 03 / ERR 00. A PASS or FAIL line with the reason
  and the boot timings is written for each cycle. If the screen stops
  arriving with the power on, the app opens it again by itself. **Capture
  once** records a single snapshot. The view never sends the DVR screen's own
  action keys, typing to a monitored unit stops its monitor first, and
  broadcast typing skips it.
- Simulated devices have a **DVR** option (fitted, fitted with a camera fault,
  or not fitted), and every simulated unit now has a DVR Commissioning
  screen whose cameras come up one by one after a boot.
- **Show Maintenance**, **Show Tracker** and **Show Logs** (Settings →
  General → Views) hide or show those views in the activity bar. All are on
  by default. Hiding a view doesn't stop the work behind it: post-staging
  steps still run, units are still recorded in the tracker CSV, and the log
  file is still written.

### Changed
- The window now has its own **title bar** in the app's theme instead of the
  standard Windows one. It shows the app name and the open view; drag it to
  move the window, double-click it to maximise or restore, and use the
  minimise, maximise and close buttons on the right. Resizing from the window
  edges and snapping to screen edges work as before.

## [1.5.0] - 2026-12-14

### Added
- Two new simulated device types in Settings → Dev, **ML12** and **SG301S**,
  each with its real menus, status screen, boot output and timings.
- New simulated behaviour **On battery (sleeps)**: the unit is asleep when the
  port opens and wakes a few seconds after the first key. After 33 s without
  keys its GPRS shows Disabled, and after a minute it goes back to sleep.
- **Simulator speed** setting in Settings → Dev: **Realistic** (default) or
  **Fast** (every wait at 1/5).
- Settings → Files → Tracker CSV has **Open file** and **Show in folder**
  buttons, like the log file.

### Changed
- Settings → Dev shows **Simulator speed** and the **Simulated devices** list
  only while **Enable simulated units** is ticked.
- The Help guide is rewritten: tips now come first, and auto stage carries a
  warning about connecting units with live power (especially SG14s). The
  "What a run does per unit" section is removed.
- The tracker CSV is now kept beside the log in
  `C:\ProgramData\Multi-Stager\logs`, so every Windows user on the PC
  shares one tracker. An existing tracker (and its archives) in the old app
  data folder is moved there on the first launch. A custom tracker location
  set in Settings is not affected. The app data folder now only holds
  settings.
- A normal run now shows each unit's result the same way as auto stage:
  **red** if staging failed, **orange "Staged: awaiting connection"** once
  it staged OK, and **green "Passed"** only when FW, server IP, server
  connection and GPS are all green (FW and server IP only when those steps
  were staged). Hover the orange result to see what it is still waiting for.
  Readings from before staging no longer count, and the status bar shows
  how many units are still awaiting connection.
- Disconnecting a port clears its result from the last run, so units
  connected there next start grey instead of showing the old red, orange or
  green. When every port of the run is disconnected the run summary in the
  status bar is cleared too.
- Auto stage finds a freshly plugged-in unit much sooner. Units print
  `Starting Main Loop` (or `Debug on PORTA` on SG301S) as soon as they start
  answering. The slot now checks in half a second after that line, instead of
  waiting for the boot output to go quiet, which took 11–47 s on an SG14.
  Units that don't print it are still found the old way.
- Auto stage no longer counts a finished unit as removed when it has only gone
  to sleep (battery units sleep a minute after the last key). It waits a few
  seconds for the unit to wake and answer before deciding.
- Simulated units now behave like the real units in recorded logs:
  - Firmware installs take as long as on hardware: SG14 18 s, SG301S 16 s. An
    ML12 reboots, replaces its firmware for about 28 s, then boots twice.
  - Every reboot prints the family's boot log, and the unit ignores keys until
    it has finished booting.
  - The network takes 12–60 s to connect after a boot. IP, ICCID and BT name
    stay blank until known.
  - Transfers run at real serial speed (about 90 ms per 1 KB block).
  - Personality, certificate, erase and reset screens print the same text as
    real units. A certificate push fills in the Root Key Hash.

### Fixed
- A blank **BT name** on the status screen (as for the first 15–20 s after a
  boot) was read as "GPS", and the card showed a red BT verdict for it.
- SG301S units: the family was not read from the status screen, and their BLE
  name was not checked against the IMEI.

## [1.4.0] - 2026-12-13

### Added
- Auto stage. Settings → Dev → Enable auto stage adds an **Auto** button to
  the Devices toolbar. Connect the ports, press Auto, and from then on you only
  swap units: each slot stages every new unit by itself as soon as it is
  plugged in, on its own timeline, with the steps that were set when you
  pressed Auto.
  - Each device card shows what its slot is doing: Waiting for unit, Unit
    detected (booting), Checking, Staging or Retrying, plus how many units
    passed, failed and left without going all green in that slot. When a unit
    is finished the card shows:
    - red **Failed: staging unsuccessful** (hover for the reason);
    - orange **Staged: awaiting connection** while FW, server IP, server
      connection or GPS are not all green yet (hover for what is missing).
      FW and server IP only count when the session has a Firmware /
      Personality step;
    - green **Passed: swap unit** once they have all been green.

    Only green units count as passed. A unit that staged but was pulled
    before going all green is counted separately (orange), and logged.
  - A slot finds a new unit from its output. After a quiet spell it checks in:
    is the unit answering, and what IMEI does its status screen show. The
    quiet time is set in Settings → Dev (default 5 seconds).
  - A unit that fails is retried once automatically. If it fails again, the
    card shows Failed with a **Retry** button. A unit is never staged twice in
    a row unless you press Retry. A unit with no IMEI on its status screen is
    not staged ("No IMEI: check unit").
  - The after-run screen and tracker row work as in a normal run.
  - **Stop auto** takes no new units and lets units already staging finish.
    **Abort** cancels everything at once.
  - With the simulator, simulated device cards get **Pull unit** and **Insert
    new unit** buttons (a new unit gets a random IMEI and boots like a real
    one), so auto stage can be tried without hardware.
- Two new simulated device behaviours in Settings → Dev: **Never connects to
  server** (GPRS connects, the server never does) and **Never gets GPS**. Both
  stage normally but never go all green.
- Bench power supply control. Settings → Dev → Enable power supply adds a
  Power Supply view to the activity bar for a Tenma 72-2535 / 72-2550 supply
  on its own serial port (9600 8N1). From it you can:
  - pick the port and read the supply's status (output on or off, and the
    voltage setpoint);
  - set the voltage (0–30 V, up to two decimal places);
  - switch the output on or off;
  - run a power cycle for soak testing: output ON for N minutes, OFF for M
    minutes, repeated until you press Stop. The view shows the current phase,
    time left and the number of cycles done.

  Stopping a cycle, an error, turning the setting off or closing the app
  always leaves the output OFF. The port is opened only for each operation, so
  it is free in between, and ports already connected as units are flagged.
  Output changes go to the normal log and to `power-state.log` next to it. The
  last port, voltage and ON / OFF times are remembered. With the simulator
  enabled, a simulated supply (`SIMPSU`) is offered, so the view can be tried
  without hardware.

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
