# 02 — Device Protocol Specification

> Language-agnostic description of how Multi-Stager talks to ML units, reverse-engineered
> from the Python source and the captured transcripts in `playground/`. The Rust port should
> treat this document as the contract. Where behaviour is inferred rather than confirmed,
> it is marked **(unconfirmed)**.

## 1. Physical / link layer

| Setting        | Value                         | Source |
|----------------|-------------------------------|--------|
| Baud           | 115200                        | [serial_port_manager.py](../../src/serial_port_manager.py) |
| Framing        | 8N1 (pyserial default)        | pyserial defaults |
| Flow control   | none                          | pyserial defaults |
| Read timeout   | 100 ms                        | `timeout=0.1` |
| Write timeout  | 200 ms                        | `write_timeout=0.2` |
| Port naming    | Windows `COMn`, sorted numerically (`COM2` before `COM10`) | [port_selection.py](../../src/gui/port_selection.py) |

Units are typically attached through USB-serial adapters; one port = one unit.

## 2. Unit families seen in the code / captures

| Family | Banner prefix on status screen | Notes |
|--------|-------------------------------|-------|
| SG14   | `SG14 Time` | Quectel EC25 modem, has BLE + ESP32 versions on status screen |
| MTU4   | `MTU4 Time` | Telit 864 modem; prints `Hello from MTU4 init...` after firmware install |
| ML30 (fw 3.17.x) | — | Requires `Ctrl X` (or 10 s wait) to confirm a firmware install; `Esc` **cancels** it |

## 3. Terminal output model

The unit runs a text menu UI over serial. Important properties:

- **Screen redraws start with `ESC [2J`** (clear screen). The Python listener treats any
  `0x1B` in a line as "new screen" and discards the accumulated buffer, keeping only the
  text after the last `ESC`.
- Lines end with `\r\n`; some headings use bare `\r` (`\r\t\t\tMain Menu\r\r\n`).
- Tabs are used for column alignment (`IMEI\t\t:867...`).
- The `ESC [2J` sequence **can be split across reads** (observed: `b'\x1b[2'` then
  `b'J\r\t\t\tStatus Screen'`). A robust parser must buffer partial escape sequences.
- The status screen (`4`) **auto-refreshes about once per second**; other screens are
  one-shot snapshots.
- Output is mostly ASCII; occasionally contains invalid UTF-8 (decode with replacement).

### Python's text normalisation (for parity)

[listener.py:55](../../src/listener.py#L55) applies, in order: `\r`→space, drop `ESC`,
drop `[2J`, `:`→`: `, `\t`→two spaces, then UTF-8 decode with replacement. All the parsing
regexes downstream tolerate this (they use `\s*[:：]?\s*`). The port should **not** mangle the
text this way: keep the raw stream for the terminal view and parse from a cleaned copy.

## 4. Keystroke commands

Commands are sent **one character at a time with a 50 ms gap** (`time.sleep(0.05)` in
[device.py](../../src/device.py)). `esc` is the symbolic name for `0x1B`, which returns to the
main menu from anywhere.

### Main menu (after `ESC`)

```
1 - Debugs                 7 - Telematic Event Data
2 - Logs                   8 - Telematic Summary Data
3 - View Config            9 - Advanced Menu
4 - Status Screen          b - Performance Counters Screen
5 - Configure              c - Commissioning Menu
6 - Download               f - Production Test Screen
                           g - System Info Screen
 Enter option >
```

### Command sequences used by the app

| Name                 | Keys                          | Used by |
|----------------------|-------------------------------|---------|
| Main menu            | `ESC`                         | quick button, alive check |
| View config          | `ESC 3`                       | quick button |
| Status screen        | `ESC 4`                       | quick button (live-refreshing) |
| Download (XMODEM)    | `ESC 6`                       | file push |
| Production test      | `ESC f`                       | quick button; sent automatically after every run |
| System info          | `ESC g`                       | quick button (legacy menus send `"g "` with a stray space) |
| Erase config         | `ESC 9 h y`                   | maintenance; **automatic before first firmware/personality push** |
| Erase reports        | `ESC 9 i y`                   | maintenance |
| Erase datastore      | `ESC 9 j y`                   | maintenance |
| Erase blockstore     | `ESC 9 k a`                   | maintenance |
| Erase debugs         | `ESC 9 k b`                   | maintenance |
| Immediate reset      | `ESC 9 l`                     | maintenance |
| Factory reset        | `ESC 9 v y`                   | maintenance |
| Reset Bluetooth name | `ESC 9 d w b ^A` (`0x01`)     | maintenance |
| Confirm install      | `^X` (`0x18`)                 | install checker (ML30 3.17) |

### Raw keyboard passthrough

The display tab forwards keystrokes to **all connected devices**:
`Escape→0x1B`, `Enter→\r`, `Tab→\t`, `Backspace→\b`, `Delete→0x7F`,
`Ctrl+<letter>→0x01..0x1A`, printable characters as-is. Modifier-only presses are not sent.

## 5. Liveness check (`is_alive`)

```
repeat up to 5 times:
    send ESC
    wait 500 ms
    if output buffer contains "Main Menu": return ALIVE
return NOT ALIVE
```

A unit is "connected" (green) **only if it draws the main menu**. A unit with a low-voltage
fault can be electrically fine but still fail this check (see root README).

## 6. File push (firmware / personality / certificate / BLE / custom)

All file types use the same path — the unit decides what the file is from its content.

```
1. is_alive()                      -> fail: "Not Alive"
2. send ESC 6                      (Download menu)
   unit prints: "Firmware or Config via 1K Xmodem:" then starts sending 'C' (CRC mode)
3. wait 1 s, stop the terminal reader, wait 0.5 s   (reader must not eat the 'C')
4. XMODEM-1K send (CRC-16, 1024-byte blocks, final block padded with 0x1A)
5. resume terminal reader
6. install_checker()   (see §7)
7. responsive():  up to 30 × is_alive() with 500 ms gaps
```

### XMODEM details (from `xmodem==0.5.0`, mode `xmodem1k`)

- Receiver initiates with `C` (CRC-16) — NAK/checksum fallback is supported by the library.
- Block: `STX(0x02) | seq | ~seq | 1024 data | CRC16-hi | CRC16-lo`.
- Final block padded with `0x1A` (SUB). Unit reports the real image size afterwards, e.g.
  `PI: Image size 772292 downloaded 773120` (difference = padding).
- End: `EOT`, expect `ACK`.
- Library defaults: 16 retries per packet. `getc` in the app polls up to 20 × (100 ms read
  timeout + 100 ms sleep) ≈ 4 s before reporting "no data".
- Progress is counted on every `putc` larger than 1000 bytes, using `Calc_sent_bytes` to
  report the real payload size for the last block (so progress == file size exactly).
  Retransmitted blocks are counted twice (minor inaccuracy).

### Typical download screen transcripts

ML30 3.17 → newer (requires confirmation):
```
Firmware or Config via 1K Xmodem:
C
Firmware: V 3.90.2 Size=545438 replacing..
10 secs to press 'Esc' and quit serial download and fake OTA. 'Ctrl X' to stop waiting...
size 545438, calc crc 0x96c0, img crc 0x96c0
CRC OK, Writing firmware.......... 01/01/00,00:00:00 Hello from MTU4 init...
```

MTU4 3.90 → other (no confirmation):
```
Firmware or Config via  1K Xmodem:
CPI: New firmware ver 3.17.5
PI: Image size 772292 downloaded 773120
01/01/00,00:00:00 Hello from MTU4 init...
```

Note the double space in `via  1K` on some firmware — don't match on exact whitespace.

## 7. Install checker (post-transfer verdict)

Evaluated against the accumulated terminal text, up to 60 polls (nominally 500 ms apart):

| Marker in output            | Verdict |
|-----------------------------|---------|
| `install failed`            | FAIL |
| `Abort`                     | FAIL |
| `Hello`                     | PASS (unit rebooted) |
| `Debug on PORTA`            | PASS (unit rebooted, no Hello) **(unconfirmed: which family)** |
| `Ctrl X`                    | send `0x18`, keep polling |
| nothing after 60 polls      | FAIL "CHECKER TIMEOUT" |

Order matters: `Hello` must be checked before `Ctrl X` because the `Ctrl X` prompt text stays
in the buffer after confirmation. See issue D-3 in [03](03-issues-and-refinements.md) — the
Python loop doesn't sleep on the `Ctrl X` and "empty buffer" branches, so the real timeout
is much shorter than the nominal 30 s.

Personality / certificate / BLE pushes presumably also end with `Hello` or a reboot banner
**(unconfirmed — capture transcripts, see roadmap Phase 2)**.

## 8. Staging workflow (per device, devices run in parallel)

Input: ordered list of enabled steps `{key, label, path}`. Built-in keys: `push_cert`,
`push_firm`, `push_pers`, `push_BLE`; custom rows: `push_custom_N`.

```
validate: every step has a path and the file exists      -> else fail before touching the unit
config_erased = false
for step in order:
    if step.key in (push_firm, push_pers) and not config_erased:
        erase_config()   (up to 5 × is_alive, then ESC 9 h y, wait 500 ms)
        config_erased = true
    push(step.path)       -> first failure stops this device: "failed to push <label>"
result = {device, result: bool, message}
```

Rationale for erase-config (from the help text): firmware and personality may be
incompatible with the existing config and lock the unit up.

After **all** devices finish, the app sends `ESC f` (Production Test Screen) to every
device and starts tracker capture (§10).

## 9. Screen parsing rules

All regexes are case-insensitive. Fields are taken from the **current screen** buffer.

| Field | Regex (Python) | Example |
|-------|----------------|---------|
| IMEI  | `\bIMEI\s*[:：]?\s*(\d{15,17})` | `IMEI\t\t:867624064221780` |
| ICCID | `\bICCID\s*[:：]?\s*(\d{18,20})` | `ICCID\t\t:89314404001316738334` |
| Server IP + state | `\bSRVR\s*[:：]?\s*((?:\d{1,3}\.){3}\d{1,3})(?:\s+(Connected\|Not\s+Connected\|Trying\|Disabled))?` | `SRVR\t\t:172.17.168.157\t\tConnected\t5432` |
| GPRS  | `\bGPRS\s*[:：]?\s*(Connected\|Trying\|Disabled\|Not\s+Connected)` | `GPRS\t\t:Connected` |
| GPS fix | `\bGPS(?:\s+Fix)?\s*[:：]?\s*(TRUE\|FALSE)` | `GPSFix\t\t:TRUE FC 5` — **note:** status screen prints `GPSFix` (no space); the regex requires `\s+` so it only matches the Production Test Screen form `GPS Fix` **(verify)** |
| FW version | `FW\s+Version\s*:?\s*([0-9]+(?:\.[0-9]+)+)` | Production Test Screen only |
| Expected FW from file name | `(?<!\d)(\d+(?:\.\d+){2,})(?!\d)` on the basename | `SG14_V_24.5.2.1.M1_DF81.bin` → `24.5.2.1` |

Status screen also exposes (not currently parsed, useful for the port): `Ver` + crc + size,
`Sig Q`, `IP`, `IMSI`, `Power` voltage, `Ignition`, `Num Sats`, `Batt Capacity`, `BT name`,
`BLEVer`, `ESP32Ver`, `Root Key Hash`.

> **Gap:** there is no captured Production Test Screen (`ESC f`) transcript in the repo, yet
> the colouring and tracker logic depend on it. Capture one per unit family before porting.

### Colour verdicts on the device view

| Field | Pass (green `#2ecc71`) | Fail (red `#ff4d4d`) | Other |
|-------|------------------------|----------------------|-------|
| FW Version (only if firmware step enabled) | equals version parsed from firmware file name | otherwise | — |
| Server IP (only if personality step enabled) | in personality `HostIP`/`DVRHostIP` set | otherwise | — |
| Server connection | `Connected` | anything else | — |
| GPRS | `Connected` | — | `Trying` → amber `#f1c40f`; else grey `#95a5a6` |
| GPS fix | `TRUE` | `FALSE` | — |

Colouring only runs when the screen matches `Production Test Screen|FW Version|SRVR|GPRS|GPS Fix`.

## 10. Personality file format

Plain text, first line `CONFIG`, then `Key<whitespace>Value...` lines, blank lines and
`#` banners allowed:

```
CONFIG

HostIP              172.17.168.157
HostPort            5432
APN                 microlise.lte1.gdsp
PersonalityVer      SG14_NO_CAN_MICROLISE_STOCK_Rev_1
...
```

Expected server IPs = every valid IPv4 on a `HostIP` or `DVRHostIP` line
(`^\s*(?:HostIP|DVRHostIP)\s+(\d{1,3}(?:\.\d{1,3}){3})\s*$`), de-duplicated, order kept.
`PersonalityVer` is a good candidate for a future "expected personality" check against
`View Config` output.

## 11. Tracker CSV (`tracker_log.csv`, next to the executable)

Header (keep byte-compatible if other tools read it — **open question**):

```
Date Time,IMEI,ICCID,Firmware,Personality,Server IP,Server Connection,GPRS,GPS
```

- `Date Time`: `YYYY-MM-DD HH:MM:SS` local time.
- `Firmware` / `Personality`: basename of the selected file **if that step was part of a
  successful run this session**, else `N/A`.
- Missing fields are `N/A`.

**Upsert rules** (per IMEI, from [beryllium.py `_record_tracker_state`](../../src/gui/beryllium.py#L570)):

1. No row for this IMEI → append.
2. Row exists → overwrite it **only if** any of:
   - Server Connection or GPRS went from not-`Connected` to `Connected`;
   - GPS went from not-`TRUE` to `TRUE`;
   - ICCID changed (SIM swap);
   - Firmware or Personality file name changed.
3. Duplicate rows for the same IMEI are collapsed to the latest.

**When rows are written:**
- After a run: wait up to 5 s per device for a *new* screen containing an IMEI, record it.
- After that, every 250 ms any changed screen containing an IMEI is fed through the upsert
  rules (so a unit that connects to the server a minute later gets its row upgraded).

These rules are covered by [tests/test_tracker_log.py](../../tests/test_tracker_log.py) —
port those cases verbatim as Rust unit tests.

## 12. Progress & timing

- Total = Σ(size of every enabled step's file) × number of connected devices.
- Progress = bytes acknowledged-sent across all devices (shared counter).
- UI shows `sent/total`, percentage (clamped to 100 %), and elapsed `HH:MM:SS`.
- Expect a visible stall near 95 %: the unit spends 10–20 s writing flash, then
  personality and final checks run.
