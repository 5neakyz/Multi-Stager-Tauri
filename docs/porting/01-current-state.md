# 01 — Current State Review (Python, branch `customtkinter`)

Snapshot reviewed 2026-12-11 at commit `8484048`.

## 1. What the application does

Multi-Stager is a Windows desktop tool for bench technicians that stages several ML
telematics units at once over serial:

1. Pick COM ports → **Connect** (a port is green only if the unit draws its main menu).
2. Choose files (certificate, firmware, personality, BLE, any number of custom files) and
   their order.
3. **Run** → every unit is staged in parallel over XMODEM-1K; config is erased automatically
   before the first firmware/personality push.
4. Watch each unit's terminal output live, with pass/fail colouring of the Production Test
   Screen (firmware version, server IP, server connection, GPRS, GPS).
5. Results are appended to `tracker_log.csv` (one row per IMEI, upgraded as the unit
   connects) and to `multi-stager-logger.log`.

It also exposes quick menu buttons, maintenance commands (erase, reset, factory reset…)
and raw keyboard passthrough to all connected units.

## 2. Repository map

```
Multi-ML-1.0/
├── README.MD                  # end-user notes (exe usage, colours, caveats)
├── output/*.exe               # committed PyInstaller builds (v2.1.0, PROTOTYPE)
├── multi-stager-logger.log    # runtime log (committed by accident)
├── pymodoro.db                # unrelated file (committed by accident?)
├── playground/                # experiments; contains the valuable bits below
│   ├── ml_sim/                # ML unit SIMULATOR (tk GUI) — reusable for port testing
│   ├── ml_sim/Example firmware/  # real firmware .bin + personality .txt samples
│   ├── info.txt, run1.txt     # raw serial captures (status/config/download screens)
│   └── response byte logs/
├── src/
│   ├── run_beryllium.py       # entry point — CURRENT UI (CustomTkinter)
│   ├── run_tungsten.py        # entry point — LEGACY UI (ttk), feature subset
│   ├── serial_port_manager.py # opens port (115200, 0.1 s / 0.2 s timeouts)
│   ├── device.py              # Device(SerialPortManger): commands, alive, erase, push, install check
│   ├── listener.py            # background reader thread → text buffer (reset on ESC)
│   ├── stager.py              # parallel staging (ThreadPoolExecutor), ordered steps
│   ├── log_handler.py         # app dir + rotating file logging (only used by Tungsten)
│   ├── gui/
│   │   ├── beryllium.py       # main window + tracker CSV + log tabs + keyboard (859 lines)
│   │   ├── connect_bar.py     # Connect/Disconnect/Run
│   │   ├── port_selection.py  # COM port checkboxes
│   │   ├── option_selection.py# ordered file-step rows + custom files
│   │   ├── display_devices.py # split/tabbed terminal views + DisplayHandler + colouring
│   │   ├── footer.py          # progress, %, elapsed, per-device result chips
│   │   ├── custom_menu_bar.py, menu_bar.py, help_menu.py, tungsten_gui.py  # legacy/unused
│   ├── utils/                 # Pb_data (progress), Calc_sent_bytes, custom_menu, examples
│   ├── themes/*.json          # CustomTkinter themes (lavender is active)
│   └── assests/               # icons, doc.html, vendored Forest ttk theme (Tungsten only)
└── tests/
    ├── test_tracker_log.py    # real unittest suite for CSV upsert rules
    └── test_get_personality_server_ips.py  # manual script, hard-coded personal path
```

Size: ~3,200 lines of application Python; ~1,900 of those are GUI.

Dependencies ([src/requirements.txt](../../src/requirements.txt)): `customtkinter==5.2.2`,
`pyserial==3.5`, `xmodem==0.5.0`. Packaged with PyInstaller `--onefile` (slow start-up
because it unpacks on every launch).

## 3. Layered view (as it is, not as it should be)

```
┌───────────────────────────── Beryllium (ctk.CTk) ─────────────────────────────┐
│ owns: devices[], Pb_data, tracker CSV logic, log tailing, keyboard mapping    │
│                                                                               │
│ ConnectBar ── creates Device objects, runs Stager, posts results             │
│ PortSelection ── list_ports → selected_comports                              │
│ OptionSelection ── rows[] → get_ordered_tasks()/get_tasks()/get_path()       │
│ Fixed/TabbedDeviceDisplay ── DisplayHandler (1 thread per device, polls 10 Hz)│
│ Footer ── polls Pb_data 5 Hz                                                  │
└───────────────────────────────────────────────────────────────────────────────┘
          │ direct attribute access both ways (`self.parent.devices`, …)
┌─────────▼──────────┐    ┌────────────────────────────┐
│ Stager             │───►│ Device (is-a SerialPortManger)
│ ThreadPoolExecutor │    │   Listener thread (readline loop → buffer_txt)
└────────────────────┘    │   XMODEM via xmodem lib (getc/putc on same port)
                          └────────────────────────────┘
```

Domain logic that belongs to the core lives in GUI classes:
- tracker parsing + CSV upsert → `Beryllium`
- Production-test colouring rules + personality IP parsing → `display_devices.py`
- keyboard → byte mapping → `Beryllium.send_keyboard_key`
- maintenance command table → duplicated in 4 GUI files

## 4. Threading model

| Thread | Count | Lifetime | Touches Tk? |
|--------|-------|----------|-------------|
| Tk main loop | 1 | app | yes |
| `Listener._listening` | 1 per device (daemon) | connect → disconnect | no |
| `DisplayHandler.handler` | 1 per device (**non-daemon**) | display rebuild | **yes — from a worker thread** |
| Footer info loop | 1 during run | run | **yes (`StringVar.set`)** |
| Stager pool | min(32, CPU+4) workers | run | no |
| Connect / Run / command button handlers | 1 per click | short | **yes (`configure`, widget creation)** |
| Stager-log tail loop | 1 | app | via `after(0)` ✔ |
| Tracker loop | 1 | app | reads CSV in thread, UI via `after(0)` ✔ |

Tkinter is not thread-safe; several paths update widgets off the main thread. This is the
most likely source of intermittent glitches/freezes and is a key reason to move to an
event-driven architecture in the port.

Shared mutable state without locks: `Listener.buffer_txt` (string reassignment — safe-ish
under the GIL), `Pb_data._progress += n` from N transfer threads, `Beryllium.devices` list
mutated by connect/disconnect while display/tracker threads iterate it.

## 5. Key runtime flows

**Connect** ([connect_bar.py](../../src/gui/connect_bar.py)): flip button text → for each
selected port without an existing `Device`, construct one (opens port + starts listener) →
`is_alive` all in parallel → paint green/red chips → enable Run only if **all** alive →
rebuild display.

**Run**: clear results → compute progress total → `Stager(order=...)`.start() (blocks the
click thread) → snapshot buffers → send `ESC f` to all → stop footer loop → paint results,
write stager log lines, record tracker rows (waits ≤5 s/device for an IMEI screen) →
re-enable Run.

**Display**: per device, poll `listener.get_buffer()` every 100 ms; on change, clear the
text box, insert `COMx` + whole buffer, re-apply colour tags.

**Logs tab**: every 250 ms re-read the *entire* log file and replace textbox content if
changed. **Tracker tab**: every 250 ms re-read the entire CSV, and feed any changed device
screen through the tracker upsert.

## 6. UI inventory (Beryllium)

| Area | Contents |
|------|----------|
| Window | "Multi-Stager-Alpha-v3.0.0", 800×600, lavender theme, dark mode |
| Tab **Device Display** | Split-screen grid (2 columns) or one tab per device; footer row: view toggle, keyboard capture field, quick buttons Main / Config / Status / Prod TS / Sys Info |
| Tab **Connection & Options** | Port checkboxes (6 per row) + Refresh + "Disconnect All" (only clears selection); staging rows: `N.` ☐ label [Select File] filename Position ▾; "Add Custom File"; disabled "Other Options" (Reset Bluetooth, Clear logs 9HY/9IY) |
| Tab **Settings** | Appearance Light/Dark/System; 8 maintenance command buttons |
| Tab **Stager Logs** | full log file view, Open / Clear buttons |
| Tab **Tracker Logs** | CSV as text, keyboard input log, Clear |
| Connect bar (bottom) | "Com Ports Selected: [...]" / result chips, Connect⇄Disconnect, Run |
| Footer (bottom) | per-device result chips (green `#217346` / red `#b40d1b`), `sent/total`, `%`, `HH:MM:SS` |
| Global | double-click copies the selected text |

## 7. Tests and tooling

- `tests/test_tracker_log.py` — 6 good unit tests, but must import the whole GUI class
  (`Beryllium.__new__`) because the logic lives there.
- No CI, no linting, no type checking, no `.gitignore` (71 `__pycache__` files tracked).
- The simulator in `playground/ml_sim/` emulates main menu / config / status loop /
  XMODEM receive with persisted state. Pair it with a virtual null-modem (com0com) to
  exercise the real app without hardware — this is the best asset for regression-testing
  the port.

## 8. Strengths worth preserving

- Simple mental model for operators: select → connect → run → green/red.
- Ordered, user-configurable step list with custom files.
- Safety rule: erase config once before firmware/personality.
- Tracker CSV upsert semantics (already tested).
- Byte-accurate progress (last-block padding accounted for).
- Simulator + raw transcripts as protocol documentation.
