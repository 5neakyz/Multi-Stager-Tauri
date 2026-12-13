# 02 — Rust core (`src-tauri/src`)

Implementation notes per module. Behaviour follows
`Project_docs/porting/02-device-protocol.md` ("the contract"); deliberate
differences are listed at the end.

```
lib.rs          builder, plugins (single-instance, dialog, opener), setup, exit handler
state.rs        AppState, AppSnapshot, emitters, tracker hook, actor callbacks
commands.rs     IPC commands (thin)
connection.rs   connect (reconcile) / probe / disconnect
run.rs          run coordinator, post-run screen + tracker capture, cancel
auto.rs         auto stage: one watcher per slot, swap detection, slot state machine
events.rs       event names + TerminalChunk payload
settings.rs     persisted Settings, Step list, StepView (file info)
logger.rs       ring buffer + file + log://entry
devlog.rs       opt-in dev log: TX, screen changes, parsed fields + devlog://entry
tracker.rs      tracker CSV + upsert rules
protocol/       timing · markers · commands (key table) · keyboard · xmodem
serial/         ports · transport (Transport trait, SerialTransport) · sim
device/         mod (types, DeviceHandle) · actor · manager · screen · history · debug_lines
parsing/        fields · firmware · personality · verdicts
staging/        plan · runner · progress
```

## protocol/

| File | What |
|---|---|
| `timing.rs` | Every timeout/retry/gap as a named constant. Change behaviour here, not inline. |
| `markers.rs` | `Main Menu`, `…xmodem:`, install markers and `evaluate_install()` (order: install failed → Abort → Hello → Debug on PORTA → Ctrl X). |
| `commands.rs` | The single key-sequence table (quick, maintenance, internal). The UI renders its buttons from `list()`. Fixes U-10 (`"g "` stray space). |
| `keyboard.rs` | xterm `onData` → unit bytes. Backspace `0x7F→0x08`, Delete `ESC[3~→0x7F`, arrows/F-keys dropped (Python never sent them; forwarding would send a bare ESC = main menu). Returns key names for the input log. |
| `xmodem.rs` | XMODEM-1K sender: 1024-byte STX blocks, final block padded `0x1A`, CRC-16 (receiver `C`) or 8-bit sum (receiver NAK), 16 retries, 10 s per ACK, `CAN CAN CAN` on cancel. Progress is reported **on ACK** with the real payload bytes (fixes D-8; equals file size exactly, like `Calc_sent_bytes`). Responses are read **one byte at a time** so text the unit prints right after the last ACK (e.g. the ML30 `'Ctrl X'` prompt) stays for the terminal/install checker. |

## serial/

- `Transport` trait: `read(buf, timeout) -> Ok(0) on timeout`, `write_all`.
- `SerialTransport`: 115200 8N1, no flow control. Read timeout is set per call
  (cached); writes use a 1 s timeout. Open errors name the port and translate
  "Access is denied" into *port in use by another application (Tera Term /
  PuTTY?)* (D-10).
- `ports.rs`: `serialport::available_ports()` + USB product/serial number
  (N-10), sorted `COM2 < COM10`, plus `SIM1..n` when the simulator is enabled.
- `sim.rs`: the simulated unit — see [05-simulator.md](05-simulator.md).

## device/

- **`actor.rs`** — the loop: one pending command → read ≤20 ms → ingest →
  housekeeping. Ingest appends to `history` (display copy, see below) and
  `screen` (raw parse copy).
  Housekeeping: emit batched terminal bytes (≤30 ms), re-parse fields (≤100 ms,
  merge into last-known `fields`, emit `state://devices` only on change), and
  detect a **settled** screen (unchanged 250 ms) for the tracker.
  Writes with a key gap keep reading during the gap.
  **Push**: `ESC 6` → keep feeding the terminal until `…xmodem:` was seen, then
  the next `C`/NAK starts XMODEM (after 2 s without the prompt any `C`/NAK is
  accepted) → XMODEM → reset the screen buffer so only post-transfer output can
  satisfy the install checker.
  A read error (unplugged adapter) ends the actor and marks the device `Error`.
- **`screen.rs`** — incremental `ESC`/CSI state machine: every ESC resets the
  "current screen" (Python parity); split `ESC [2` | `J` sequences are handled
  (fixes D-6); `\r`→`\n`; capped at 64 KiB. The raw stream is never rewritten.
- **`history.rs`** — 512 KiB ring with absolute offsets (see architecture doc).
  Also `ClearHomeFilter`: the unit clears with `ESC [2J` but never homes the
  cursor, so in xterm.js each redraw scrolled the last one into scrollback
  (the 1 s Status screen grew the scroll area forever). After every `ESC [2J`
  the display stream gets `ESC [H ESC [3J` (home + erase scrollback): each
  clear starts a fresh page, and the scrollable area is at most one screen.
  Split-safe across reads; the screen parser still sees raw bytes.
- **`manager.rs`** — port → actor + shared state. Ports that fail to open stay
  as `Error` entries with the reason (D-4), retried on the next Connect.
- **`mod.rs`** — `DeviceState` (`probing / ready / unresponsive / staging /
  error`), `DeviceShared`, `DeviceView`, `DeviceHandle` (incl. `is_alive`:
  clear screen, ESC, poll ≤500 ms for "Main Menu", × 5).

## parsing/

- `fields.rs` — IMEI, ICCID, SRVR IP + state, GPRS, GPS, FW version, family,
  BT name (Status screen `BT name : SG14-221780`).
- `firmware.rs` — expected version from the firmware **file name**. The Python
  look-around regex is replaced by the plain pattern; the tests document why
  that is equivalent.
- `personality.rs` — `HostIP`/`DVRHostIP` IPv4s (dedup, order kept) and
  `PersonalityVer`.
- `verdicts.rs` — pass/fail/warn/neutral per field. FW and server-IP checks only
  apply when that step is **enabled** (Python parity). BT name: pass when its
  last 6 digits equal the IMEI's last 6, fail otherwise (needs an IMEI).

## staging/ + run.rs

- `plan.rs` — enabled steps in display order; each must have an existing,
  non-empty file. Files are read once and shared (`Arc<Vec<u8>>`).
- `runner.rs` — per device:
  erase-once rule → alive → push → install checker → responsive; then the
  after-staging tasks (Reset BT name, erase reports / datastore / debugs —
  `commands::POST_STAGING` order): responsive → keys → settle, and one final
  responsive check.
  Install checker fix (D-3): 30 s **deadline**, always sleeps 500 ms between
  polls, sends `Ctrl X` **once**. All waits honour the device's cancel flag.
- `progress.rs` — `RunView` + `RunTracker` (≤10 Hz throttle; phase changes
  and results are always emitted). The last run is kept after it finishes.
- `run.rs` — targets = devices in `Ready` (others listed as *skipped*, N-2);
  one thread per device (S-7); after all finish: record pushed files **per
  device** (S-5), set back to Ready, send the chosen after-run screen (`ESC f` by default;
  `ESC 4`, `ESC g` or none) to every connected device, wait ≤5 s per device
  for a new settled screen with an IMEI → tracker (skipped when no screen is
  sent), then enable continuous capture. The per-device part is
  `finish_device()` (record result + pushed files, after-run screen, tracker
  row), shared with auto stage.
- `auto.rs` — an auto session is one long run (`run_active`, `RunView.auto`)
  until Stop / Abort. Plan built once at start. One thread per connected slot
  (Unresponsive = empty slot; Error ports skipped). `SlotLogic` is the pure
  state machine (unit-tested with made-up timestamps): output wakes an empty
  slot, the first check-in waits `AUTO_MIN_BOOT` (10 s) from the first debug
  line, then silence (`autoSilenceSecs`) triggers a check-in — `is_alive`,
  then `ESC 4` and the IMEI. Done slots check in after silence (or 10 s after
  a debug line: the unit rebooted); not alive → empty, same IMEI → stays done,
  new IMEI → staged. A first failure is restaged once; Retry bypasses the
  IMEI guard. Each staging gets a fresh cancel flag in `AppState::cancels`.
  A unit that staged OK counts as passed (`verified`, `units_passed`) only
  once `unmet_checks()` is empty: FW / server IP (when the plan stages them),
  server connected, GPS. FW, server and link readings are cleared after
  staging, so only post-staging screens count. Leaving the slot first
  counts it in `units_unverified`.
- `device/debug_lines.rs` — `dd/mm/yy,hh:mm:ss ` at the start of a raw line
  (CR/LF split, survives split reads) = debug output. The actor records
  `last_rx` / `last_debug_rx` in `DeviceShared`.

## tracker.rs

Header and CRLF line endings are byte-identical to the Python file. `upsert()`
is a direct port of `_record_tracker_state`; the six Python test cases are
ported as Rust tests (plus header and dedupe tests). Continuous capture: every
*settled* screen with an IMEI goes through the upsert rules (identical
consecutive screens are skipped before touching the file).

**Size cap**: each update rewrites the whole file and the Tracker view lists
every row, so when the file passes `MAX_ROWS` (5,000) the oldest rows are
moved (not deleted) to `<name>_archive_<YYYYMMDD-HHMMSS>.csv` in the same
folder, leaving `KEEP_ROWS` (4,000). The archive is written first; if that
fails the live file is untouched. A unit whose row was archived gets a fresh
row if seen again.

## logger.rs

Ring buffer (5,000 entries) + file + `log://entry`. The file rotates on every
launch and whenever it reaches `MAX_LOG_BYTES` (5 MiB) — keystroke logging in
an app left open for days would otherwise grow it without limit:
`.log` → `.log.1` → `.log.2`, oldest dropped (`LOG_BACKUPS` = 2).

## devlog.rs

Settings → Dev → *Enable dev log* (`Settings.devLog`, persisted) shows the Dev
Log view; its Record / Stop button (`set_dev_log_recording`) starts and stops
recording. Recording is runtime-only, off after every launch; every hook checks
one atomic flag first. One timeline in
`multi-stager-dev.log` (same folder as the main log, follows it when the log
folder moves; a new file each time recording starts, rotated at 10 MiB, 3
backups), a 3,000-entry ring buffer and `devlog://entry`:

| Kind | Source | What |
|---|---|---|
| `app` | `logger::log` | every normal log line, mirrored |
| `tx` | `Actor::write_keys`, `Actor::push` | bytes sent, control bytes spelled out (`<ESC>6`, `<^X>`); XMODEM start/result (not the blocks) |
| `rx` | `ScreenDiffer` in the actor | screen **changes** only |
| `parse` | actor housekeeping | merged `ScreenFields` values that changed (`imei: – → 3560…`) |

`ScreenDiffer` works on the raw bytes (not the parser's `ScreenBuffer`), so it
shows what the unit really sent. Output is split into frames at each `ESC [2J`
(split across reads is handled). A frame is rendered to lines (`\r` → column
0, tabs every 8, other control bytes spelled out) and recorded once the next
clear arrives or the unit has been quiet for 300 ms. Compared with the last
frame recorded: identical → nothing (the 1 s status refresh); same title and
at most half the lines different → only those lines (`L5 - old` / `+ new`);
otherwise the whole frame. A frame that differs only in dates, times or
uptimes (`12/12/26`, `08:42:11`, `123:04:05`) is not recorded and does not
replace the baseline, so the clock line appears with the next real change.
When recording starts, the screen currently shown is recorded in full.

## settings.rs

`Settings` is persisted to `settings.json`. Built-in steps (cert, firm, pers,
ble) can be reordered/enabled but not removed; custom steps can be added,
renamed, removed. `StepView` adds file name/size/existence and a *detail* line:
expected firmware version, or personality server IPs + `PersonalityVer` (N-8).

## Deliberate differences from the Python app

| Area | Python | Here | Why |
|---|---|---|---|
| Install checker | ~3 s effective timeout, re-sends ^X every pass | 30 s deadline, ^X once | D-3 |
| XMODEM failure | listener left paused | no pause exists | D-2/D-5 |
| Tracker file columns | global "pushed" set | per device | S-5 |
| Run gating | all devices must be green | runs on the Ready subset, lists skipped | S-4 / N-2 |
| Abort | none | whole run or one device | S-6 / N-1 |
| GPS regex | required `GPS Fix` (space) | also matches `GPSFix` (status screen) | doc 02 §9 "verify" |
| BT name | not read | parsed + checked against the IMEI | new: wrong BT name → Maintenance → Reset Bluetooth Name |
| FW version | `FW Version` only | falls back to status `Ver :` | card shows FW from Status screen too |
| Alive check | stale "Main Menu" could pass | screen cleared before each ESC | correctness |
| Input during run | sent to all devices | not sent to staging devices | Esc cancels ML30 install |
| Log | truncated each launch, re-read every 250 ms | rotated per launch and at 5 MiB (2 backups), streamed as events | L-1, U-3 |
| Files location | next to the exe | app data dir (tracker path configurable) | L-2 |

## Tests

`cargo test` (45 tests, ~11 s) covers parsing against a real SG14 capture,
tracker rules, XMODEM against the simulated receiver (exact progress, cancel),
the screen state machine, key mapping, settings, plan validation, and three
**end-to-end staging runs** against the simulator: standard unit
(firmware + personality, erase rule, progress = file sizes), ML30-style unit
(Ctrl X confirmation), and an unresponsive unit with abort.
