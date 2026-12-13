# 05 — Built-in simulator

`src-tauri/src/serial/sim.rs` is a Rust port of
`Multi-ML-1.0/playground/ml_sim/sim_device.py`, running **in-process** behind the
same `Transport` trait as a real COM port. Enable it in **Settings → Dev → Simulator**;
one `SIMn` port per simulated device appears in Setup.

## Simulated devices

Settings → Dev lists the devices, one row each (up to 16), stored in
`settings.json` as `simulatedDevices`:

| Field | Options |
|---|---|
| **Type** | `SG14`, or `ML30 (MTU4)`. Sets the family the unit prints: boot banner (`Hello from … init`), Status screen, System Info, and BT name (`<family>-<last 6 of IMEI>`). |
| **Behaviour** | **Normal**. **Needs Ctrl X (ML30 3.17)**: after a firmware download prints the `'Ctrl X' to stop waiting` prompt; installs on Ctrl X or after 10 s; Esc aborts (`Abort:`). **Unresponsive (low voltage)**: never answers, so it stays red / Unresponsive. **Never connects to server**: GPRS connects, but the server stays `Not Connected`. **Never gets GPS**: `GPSFix FALSE`, 0 satellites. Both stage normally; use them to see a unit stay orange (Staged: awaiting connection) in auto stage. |
| **IMEI** | 15 digits. **Randomise** gives a new random IMEI with a valid Luhn check digit (`35…`). ICCID, IMSI and IP still derive from the port number. |

**Add** creates a Normal SG14 with a random IMEI on the lowest free `SIMn`
number. **Delete** removes the port, deselects it in Setup, and forgets its
"flash" so a later device on that number starts fresh. Changes take effect the
next time the port connects; editing is refused during a run.

The default list (new installs) is the original fixed layout: `SIM1`–`SIM4`,
with `SIM2` an ML30 that needs Ctrl X and `SIM4` unresponsive, IMEIs
`3500000000000NN`. Settings files from before this change stored only
`simulatorCount`; that becomes the same layout with that many devices. Tests
that open a `SIMn` nobody configured also get this layout.

What it emulates:

- **Main menu** on ESC; `3` View Config, `4` Status screen (redraw every 1 s; same 28-line layout as a real MTU4
  capture, incl. `BT name : <family>-<last 6 of IMEI>`),
  `6` Download, `f` Production Test Screen (every 2 s), `g` System Info,
  `9` Advanced menu (`h y` erase config, `i y`, `j y`, `k a`, `k b`, `l` reset,
  `v y` factory reset, `d w b ^A`).
- **XMODEM-1K receiver**: sends `C` each second until the first block, verifies
  sequence + CRC-16, ACK/NAK, ~15 ms per block so progress is visible.
- **Install**: a file starting with `CONFIG` is a personality (HostIP /
  PersonalityVer stored); anything else is "firmware" — the first `a.b.c[.d]`
  string inside the image becomes the unit's FW version. Then `Hello from … init`
  and a reboot.
- **Link state** after (re)boot: GPS fix after 6 s, GPRS Connected after 8 s,
  server Connected after 12 s — so tracker upgrades can be seen.
- Each port's "flash" (FW version, server IP, personality) survives
  disconnect/reconnect for the life of the app.
- **Pull unit / Insert new unit** (for auto stage; buttons on the device card
  of a connected `SIMn` while Settings → Dev → Enable auto stage is on). Pull:
  the port stays open, the unit stops answering and printing. Insert: a new
  unit with a random IMEI and factory flash prints a ~30 s debug boot burst
  (`dd/mm/yy,hh:mm:ss …` lines, IMEI after ~2.6 s, gaps of up to 7 s) and
  ignores keys for its first 4 s. The burst stops if a download starts. The
  requests reach the running sim through a per-port queue (`sim::pull_unit` /
  `insert_unit`); the inserted IMEI is not written to settings.

> The Production Test Screen layout is **invented** (`(simulated layout)`): no
> real transcript exists yet (porting doc 02 §9 gap / roadmap Phase 2).

The simulator is also what the Rust end-to-end tests run against
(`staging::runner::tests`, `protocol::xmodem::tests`).

For testing the **real serial path** without hardware, the original Python
simulator still works over a com0com virtual pair:
`python playground/ml_sim/run.py COM11` and connect the app to `COM10`.
