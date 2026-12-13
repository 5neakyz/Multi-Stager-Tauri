# Plan: Auto stage (per slot)

Status: implemented (2026-12-13), not yet tried on a real bench. Thresholds
(`AUTO_MIN_BOOT`, `AUTO_STATUS_WAIT`) are constants in `protocol/timing.rs`.

Decisions so far:
- **Swap detection:** each bench slot has a fixed USB-serial adapter. The COM
  port stays open; only the unit behind it changes.
- **Run model:** each slot stages on its own, as soon as its new unit is ready.
- **Power supply:** not used by Auto stage in the first version.
- **UI:** Settings → Dev toggle plus a button in the Devices toolbar.
- **Detection:** output means a unit is there; after N seconds of silence
  (Dev setting, default 5) check in: alive check, then open the status screen.
- **Failures:** retry once automatically, then show Failed with a Retry button.

## What it does

Settings → Dev → **Enable auto stage** adds an **Auto** button to the Devices
toolbar. Once the ports are connected, pressing Auto starts an auto session.
From then on, every connected slot repeats this cycle by itself:

```
Empty ──unit plugged in──► Detecting ──menu + IMEI read──► Staging ──► Done (pass/fail)
  ▲                                                                       │
  └──────────────────────────── unit removed ◄────────────────────────────┘
```

The tech swaps units and doesn't have to press Run. Each slot runs on its own
timeline, so slot 3 can be transferring while slot 1 waits for a new unit.

## Key design decisions

### 1. An auto session is one long run, not many runs

Today a run is fixed when it starts: one `RunView`, one device list, and
`coordinate()` in `src-tauri/src/run.rs` waits for every device before showing
the after-run screen and capturing the tracker row. Allowing several runs at
once would touch everything that relies on `run_active`. Instead, the auto
session stays active (`run_active = true`) until it is stopped:

- The plan (step files) is checked and loaded **once at start**, so every unit
  in the session gets the same files. Setup changes are blocked for the whole
  session, the same as during a run today.
- Each new unit replaces its slot's entry in `RunView.devices`, with an IMEI
  and a running count of passed/failed units.
- `RunView` gets `auto: true` so the UI can tell an auto session from a normal
  run.

### 2. Split the per-device finish out of the coordinator

A refactor done first, with no change in behaviour. The end-of-run work for one
device moves into a single `finish_device(port)` function: record the result,
remember the pushed files, send the after-run screen and capture the tracker
row. The normal run and the auto slots both call it, so the tracker and log
behave the same in both modes.

### 3. Detecting swaps when the port stays open

What the units do (confirmed on hardware, see "Answered questions" below):
- Status screens and the Production Test screen redraw every second.
- Menu screens draw once and then stay silent.
- A unit getting power for the first time prints its debug log, but a unit can
  otherwise stay silent until it gets a key.

So detection uses one rule: **output means a unit is there. After a period of
silence, check in.** The silence period is a setting, **Settings → Dev → Auto
stage check-in after N s of silence** (`autoSilenceSecs`, default 5, range
2–60).

A **check-in** is: the normal `is_alive` check (ESC, look for the main menu),
then, if alive, open the status screen (`ESC 4`) and read the IMEI. The status
screen redraws every second, so from then on silence again means something
changed.

#### Recognising debug output

Nearly every debug line starts with the unit's own timestamp,
`dd/mm/yy,hh:mm:ss ` (for example `15/05/23,15:06:49 GSM: ConnID 1 ready`):

```
^\d{2}/\d{2}/\d{2},\d{2}:\d{2}:\d{2} 
```

(The pattern ends with a space.) The evidence for this, and why the status
screen is a catch, is in "Findings from the example logs".

Rules for the matcher:
- Match on the **raw text from the port, one line at a time** (split on CR/LF),
  not on the rendered screen.
- The stamp must be at the **start of the line**. The status screen shows a
  date in the same format in the middle of a line (`SG14 Time\t:16/07/24,13:46:49`),
  and that must not count as debug output.
- The actor records when it last saw a debug line (`last_debug_rx`), next to
  `last_rx` for any output.

How Auto stage uses it:
- **Empty:** the minimum boot time counts from the first debug line, the
  clearest sign that a unit has just powered up. Any output still wakes the
  slot.
- **Done:** a debug line means the unit has left the after-run screen
  (rebooted or dropped into debug output), so silence no longer means
  "removed". The slot checks in after the minimum boot time instead of waiting
  for silence.
- **Staging:** the matcher isn't used. Staging works as it does today.

A new `auto.rs` runs one watcher thread per slot:

- **Empty:** wait for output (a newly powered unit prints its debug log) or for
  the silence period to pass.
  - On first output, wait a **minimum boot time** (10 s, constant) before the
    first check-in. Boot output has gaps of 6–7 s (see "Findings from the
    example logs"), so the silence rule alone would set off a check-in
    mid-boot.
  - After that, check in at the next silence period. Not alive → stay Empty
    and check in again after the next silence period. Alive → read the IMEI
    and go to Staging.
  - With no output at all, check in after every silence period. An idle unit
    can stay quiet for many minutes, so a unit that was plugged in without
    printing is still found.
- **Staging:** the normal staging steps, then `finish_device` (after-run screen,
  tracker row). Silence is ignored while staging, so a reboot during install
  can't look like a swap.
- **Done (passed, or failed after its retry):** the after-run screen redraws
  every second, so nothing is sent while output keeps coming. After the silence
  period, check in:
  - not alive → the unit was removed → **Empty**;
  - alive, **same IMEI** → the unit is still there (for example it dropped back
    to a menu) → stay Done, with the status screen now open;
  - alive, **different IMEI** → a unit was swapped within the silence window →
    **Staging**.
- **IMEI guard:** a slot never restages the IMEI it last staged unless the tech
  presses Retry. A unit that shows no IMEI on the status screen is not staged;
  the slot shows "No IMEI: check unit" and checks in again after the next
  silence period.

The other thresholds (minimum boot time, how long to wait for the status
screen) start as constants in `src-tauri/src/protocol/timing.rs`.

### 3a. Failures: retry once, then a Retry button

When a unit fails staging in an auto session, its slot restages it **once**
automatically. If it fails again, the slot shows **Failed** on its device card
with a **Retry** button and goes to Done (so pulling the unit still empties the
slot). Retry restages the unit in that slot, IMEI guard or not, using the
session's plan. Cancelled units (Abort) are not retried.

Ports that are Unresponsive when the session starts count as empty slots, so a
session can start with an empty bench. Ports in Error are left out.

### 4. Stopping

The Auto button becomes **Stop auto**. Stopping takes no new units, lets slots
that are already staging finish, and then ends the session. The existing
**Abort** still cancels everything immediately with the per-device cancel flags.

### 5. Simulator support

Needed to test without a bench. Simulated devices get **Pull unit / Insert new
unit**: the sim goes silent, then comes back with a new random IMEI and boots.
The sim transport is created when the port opens, so this needs a channel into
the running sim. That's the main unknown in this phase.

## Phases

1. **Refactor:** pull `finish_device` out of `coordinate()`. Existing tests must
   still pass.
2. **Simulator and actor:** add pull/insert per simulated device. In the
   device actor, track `last_rx` and `last_debug_rx`, using the debug-line
   matcher (with unit tests: lines from the example logs match, the status
   screen's `Time\t:` line doesn't, a line split across two reads still
   matches). An inserted sim unit prints a boot burst like the real
   ones (about 30 s of debug lines with gaps of up to 7 s, IMEI early on) and
   ignores ESC for its first few seconds, so the minimum boot time and
   check-in retries get tested.
3. **Rust auto session:** the `autoStage` and `autoSilenceSecs` settings, the
   `start_auto` / `stop_auto` / `auto_retry(port)` commands, the slot state
   machine, the new `RunView` fields, and unit tests for the state machine (a
   reboot during staging isn't a swap, the same IMEI isn't staged again, a
   different IMEI after a check-in is staged, a failure retries once).
4. **UI:** the Dev toggle and check-in setting, the Auto / Stop auto button,
   and each slot's state on its device card (Waiting for unit / Checking /
   Staging / Retrying / Passed: swap unit / Failed + Retry button) with a
   units-done counter.
5. **Docs:** update the IPC contract (`docs/building/03-ipc-contract.md`), the
   simulator doc (`docs/building/05-simulator.md`), the Help guide and the
   CHANGELOG, and remove "Auto mode" from `docs/ToDo.md`.

## Answered questions

1. **How do we tell a finished unit was removed?** Status screens and the
   Production Test screen redraw every second; menu screens draw once. Use
   silence, with a fallback check-in after a configurable time (default 5 s):
   check it's alive and open the status screen. See section 3.
2. **Does a newly plugged-in unit print anything?** On first power it prints
   its debug log, but it can stay silent otherwise. Use the same rule: check in
   after N seconds of silence. See section 3.
3. **What happens when a unit fails?** Retry once automatically, then show
   Failed with a Retry button. See section 3a.

## Findings from the example logs

Source: the debug-mode captures in `docs/example-logs/`.

### Debug lines start with the unit's timestamp

Nearly every debug line starts with `dd/mm/yy,hh:mm:ss ` followed by the
message, for example:

```
15/05/23,15:06:49 GSM: ConnID 1 ready
05/10/26,11:51:46 Hello from SG14
```

- It starts 219 of 220, 237 of 242 and 1313 of 1316 non-empty lines in the
  three logs. The few lines without it are the reset banner ("Resetting in two
  seconds...") and lines such as `Restore state, sz 137`.
- It is on the very first boot line, so a booting unit is spotted within about
  2 s of power-on.
- It doesn't depend on the model, firmware, SIM or network. Particular messages
  do: the only ones common to every log (`GSM: ConnID … sending`,
  `FillCRCBlock …`) are network traffic, which a unit with no SIM, no signal or
  no server won't print.
- The simulator's boot output already uses the same format
  (`src-tauri/src/serial/sim.rs`), so the check can be tested without hardware.

### Catch: the status screen shows the same date format

The status screen also shows a date in this format, but **in the middle of a
line**: `SG14 Time\t:16/07/24,13:46:49` (the test string in
`src-tauri/src/parsing/fields.rs`). So:

- The match has to require the stamp **at the start of a line**, or a status
  screen would count as debug output.
- The check has to run on the **raw text from the port, line by line**, not on
  the rendered screen, where cursor moves and redraws change what counts as
  the start of a line.

### Timing, as far as it affects the design

- Boot output has gaps of 6–7 s, longer than the default 5 s silence period,
  hence the minimum boot time before the first check-in (section 3).
- None of the logs shows the main menu or a key press, so they can't tell when
  the unit first answers ESC (see "Still to confirm").

