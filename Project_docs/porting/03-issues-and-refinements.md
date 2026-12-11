# 03 — Issues, Risks & Refinement Backlog

Findings from reviewing the Python code. Each item notes whether it should be fixed in
the Python app now (**Py**), only designed out in the port (**Port**), or both.
Severity: **H** = wrong result / stuck device / crash, **M** = misleading or fragile,
**L** = tidy-up.

## A. Device / protocol layer

| ID | Sev | Where | Problem | Fix |
|----|-----|-------|---------|-----|
| D-1 | H | [device.py:87](../../src/device.py#L87) | If `open(path)` fails the exception is logged but execution continues → `NameError` on `stream`. The file handle is also never closed on any path. | `with open(...)`; return failure on error. **Py+Port** |
| D-2 | H | [device.py:104](../../src/device.py#L104) | On XMODEM failure `push` returns before `listener.continue_read()` → that device's terminal goes silent for the rest of the session and later `is_alive` checks can never succeed. | `try/finally` around the paused section. **Py**; port uses an exclusive port owner (no pause). |
| D-3 | H | [device.py:123-149](../../src/device.py#L123-L149) | `install_checker` loops 60× but the `if not lines: continue` and `Ctrl X` branches skip the 500 ms sleep. Once the "Ctrl X" prompt is in the buffer it re-sends `^X` every pass (~50 ms each), exhausting the budget in ~3 s instead of ~30 s → false "CHECKER TIMEOUT" on units that take longer to flash. | Deadline-based loop (`while now < deadline`), always sleep, send `^X` once. **Py+Port** |
| D-4 | H | [listener.py:48](../../src/listener.py#L48) / [serial_port_manager.py:18-24](../../src/serial_port_manager.py#L18-L24) | If the port fails to open, `Device` still starts a listener that calls `None.readline()` (thread dies) and `disconnect()` calls `None.close()` → `AttributeError`, which aborts the disconnect loop and leaves later ports open. | Don't create listener when not connected; guard `disconnect`. **Py+Port** |
| D-5 | M | [listener.py](../../src/listener.py) / [device.py:96](../../src/device.py#L96) | Pause/resume is cooperative and timing-based (`sleep(1)`, `sleep(0.5)`); the reader may be mid-`readline()` and swallow the unit's first `C`. | Single owner of the port with explicit modes (Terminal ⇄ Transfer). **Port** |
| D-6 | M | [listener.py:50-55](../../src/listener.py#L50-L55) | Escape sequences split across reads leak `[2` / `J` into the text; `:`→`: ` rewriting mutates device output. | Proper incremental ANSI handling (or xterm.js in the port). **Port** |
| D-7 | M | [device.py:58](../../src/device.py#L58) | `getc` ignores its `timeout` argument (fixed ~4 s). | Honour timeout. **Port** |
| D-8 | L | [device.py:69](../../src/device.py#L69) | Progress counts retransmitted blocks; relies on `len(data) > 1000` heuristic. | Count on ACK per block sequence. **Port** |
| D-9 | L | [device.py:147](../../src/device.py#L147) | `write_commands(chr(24))` passes a str, not a list (works by accident). | `[chr(24)]`. **Py** |
| D-10 | L | serial_port_manager | Errors logged as bare "CANNOT CONNECT" without port name/reason; class name typo `SerialPortManger`. | Include port + exception; surface reason in UI ("Access denied — port in use?"). **Py+Port** |

## B. Orchestration / state

| ID | Sev | Where | Problem | Fix |
|----|-----|-------|---------|-----|
| S-1 | H | GUI-wide | Tk widgets updated from worker threads (`DisplayHandler.handler`, footer loop, `ConnectBar.display_results`, `run_btn.configure`). Tk isn't thread-safe → random glitches. | Marshal via `after()` / a queue. **Py**; port is event-driven. |
| S-2 | M | [connect_bar.py:66-72](../../src/gui/connect_bar.py#L66-L72) | Button flips to "Disconnect" before checking a port is selected → label out of sync with reality. | Flip only on success. **Py** |
| S-3 | M | [connect_bar.py:87-89](../../src/gui/connect_bar.py#L87-L89) | Re-connecting only *adds* devices; deselected ports stay connected; failed `Device`s stay in the list. | Reconcile selection vs connected set. **Py+Port** |
| S-4 | M | [connect_bar.py:95](../../src/gui/connect_bar.py#L95) | Run is enabled only if **every** unit is alive — one bad unit blocks the whole bench. | Allow running on the alive subset (with confirmation). **Port** (UX decision — see open questions) |
| S-5 | M | [beryllium.py:380-384](../../src/gui/beryllium.py#L380-L384) | `tracker_pushed_files` is global: if any device passed, failed devices also get firmware/personality names recorded in the CSV. | Track pushed files per device. **Py+Port** |
| S-6 | M | Stager | No cancel. A stuck unit holds the run for minutes. | Cancellation token per device + "Abort run". **Port** |
| S-7 | M | Stager | Pool size = min(32, CPU+4) → on a 4-core PC only 8 units stage concurrently; others silently queue. | One task per device (async). **Port** |
| S-8 | L | [stager.py:176](../../src/stager.py#L176) | Legacy unordered `_stage` path + `print(results)` are dead/debug code. | Delete. **Py** |
| S-9 | L | [display_devices.py:244](../../src/gui/display_devices.py#L244) | Display threads are non-daemon. | daemon=True. **Py** |

## C. UI / UX

| ID | Sev | Problem | Fix |
|----|-----|---------|-----|
| U-1 | M | "Disconnect All" in port selection only clears checkboxes. | Rename to "Clear selection" or make it disconnect. |
| U-2 | M | Device view isn't live (snapshot per button press, per root README); it's a re-render of a text buffer every 100 ms. | Real terminal (xterm.js) per device. **Port** |
| U-3 | M | Logs tab re-reads the whole log file (up to 30 MB limit) every 250 ms; tracker tab re-reads CSV every 250 ms. | Stream log events to the UI; tracker as a table fed by events. **Port** |
| U-4 | M | Pass/fail is shown only as text colour inside the terminal; easy to miss. | Per-device status card (IMEI, FW ✓/✗, server ✓/✗, GPRS, GPS) next to the terminal. **Port** |
| U-5 | L | No persistence: file selections, order, theme, view mode reset every launch. | Persist settings + last-used files (store plugin). **Port** |
| U-6 | L | Custom file rows can't be removed; reordering via "Position" dropdown. | Drag-to-reorder + remove. **Port** |
| U-7 | L | Disabled "Other Options" (Reset BLE, Clear logs 9HY/9IY) are shown but non-functional. | Implement as optional command steps in the sequence, or remove. |
| U-8 | L | Version strings disagree: window "Alpha-v3.0.0", help "v2.0.0", exe "v2.1.0". | Single version source (Cargo/package.json). |
| U-9 | L | Help is a hard-coded ttk window (`help_menu.py`) and `doc.html` — not reachable from Beryllium. | In-app Help page. |
| U-10 | L | Legacy menus send `"g "` (with space) for System Info. | Use the command table from [02 §4](02-device-protocol.md#4-keystroke-commands). |

## D. Logging

| ID | Sev | Problem | Fix |
|----|-----|---------|-----|
| L-1 | M | `run_beryllium.py` uses `basicConfig(filemode="w")` → log truncated on every launch, no rotation; `log_handler.configure_logging` (rotating) is used only by Tungsten. | Use one configured logger. **Py**; port uses `tauri-plugin-log` with rotation. |
| L-2 | L | Log and tracker CSV are written next to the exe; fails under `Program Files`. | App data dir by default, configurable "export folder". **Port** |

## E. Repository hygiene (do first — cheap, affects everything)

- Add `.gitignore` (`__pycache__/`, `*.pyc`, `.venv/`, `*.log`, `tracker_log.csv`,
  `output/`, `sim_state/`) and `git rm --cached` the 71 `.pyc` files, the log, and
  `pymodoro.db` (check it is unrelated first).
- Stop committing built `.exe`s — use GitHub Releases.
- `playground/ml_sim/Example firmware/` holds a real firmware image and a customer
  personality (APN, server IPs). Decide whether these belong in the repo; if they're needed
  as fixtures, move to `fixtures/` and confirm they're OK to keep in version control.
- `tests/test_get_personality_server_ips.py` hard-codes a personal OneDrive path — convert to
  a fixture-based test.
- Rename `assests/` → `assets/` (only if the Python app keeps living).
- Delete or archive Tungsten (`run_tungsten.py`, `tungsten_gui.py`, `menu_bar.py`,
  `custom_menu_bar.py`, `help_menu.py`, Forest theme) once confirmed unused.
- `src/README.md` claims `port_selection.py` adds fake `COM30–39`; the code no longer does.

## F. Recommended Python "upgrade & refine" scope

Goal: make the Python app a **correct, tested reference implementation** for the port —
*not* to polish the Tk UI, which is being replaced.

1. Hygiene (section E).
2. Fix H-severity bugs: D-1, D-2, D-3, D-4, S-1, S-5. Each is small and local.
3. Extract pure logic out of the GUI into a `core/` package with no Tk imports:
   - `core/protocol.py` — command table, timeouts, markers (single source of truth)
   - `core/parsing.py` — screen field regexes, personality IP parser, FW-from-filename
   - `core/tracker.py` — CSV schema + upsert rules (take `pushed_files` per device)
   - `core/keyboard.py` — key → bytes mapping
4. Tests for `core/*` with fixture transcripts (pytest), so the same fixtures and expected
   outputs can be replayed against the Rust implementation (**golden tests**).
5. Record real transcripts (see [06 Phase 2](06-roadmap.md)).
6. Optionally add a `--simulate` path / com0com recipe so anyone can run the app without
   hardware.
