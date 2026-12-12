# 01 — Architecture

## The one rule: Rust owns the state

Svelte components are created and destroyed constantly. Switching from the
**Devices** view to **Setup** and back destroys every terminal, card and toolbar
on the Devices page. If any information lived only inside a component (terminal
scrollback, run progress, the step list, the last results), it would be lost on
every tab switch.

So **all state and all behaviour live in Rust**. The UI is a view:

```
┌──────────────────────────── Webview (Svelte 5) ────────────────────────────┐
│  components (mount/unmount freely)                                          │
│        │ read                                     │ user action              │
│        ▼                                          ▼                          │
│  lib/state/app.svelte.ts  ── a MIRROR ──   lib/api.ts  (typed invoke)       │
│        ▲  replaced on every state://* event       │                          │
└────────┼──────────────────────────────────────────┼─────────────────────────┘
         │ get_snapshot (once) + events             │ invoke(command)
┌────────┴──────────────────────────────────────────▼─────────────────────────┐
│ Rust: AppState (state.rs)                                                   │
│   settings + steps (persisted)   ports   DeviceManager   run   tracker  log │
│                                                                             │
│   DeviceHandle ──mpsc──► DeviceActor thread (owns the port EXCLUSIVELY)     │
│                           terminal history · screen buffer · XMODEM        │
└─────────────────────────────────────────────────────────────────────────────┘
```

### How a component gets its data

1. On app start `+layout.svelte` calls `initApp()` once. It subscribes to every
   `state://*` event **first**, then calls `get_snapshot` and fills the mirror.
2. Each `state://*` event carries the **complete** value of its slice
   (`state://devices` = all devices, `state://run` = the whole run, …). The
   mirror replaces the slice; nothing is merged, so it cannot drift.
3. Components only *read* the mirror and *call commands*. A command never
   returns state for the component to keep; the change comes back as an event.

Because the mirror is module-level and Rust is the source of truth, a component
that mounts later (tab switch) renders the current state immediately, and a
full webview reload rebuilds everything from `get_snapshot`.

### Terminals (the hard case)

A terminal's content is a byte stream, not a value. Rust keeps the last 512 KiB
of raw output per device (`device/history.rs`) with an **absolute byte offset**.

- Live output is emitted as `terminal://data { port, offset, data(base64) }`,
  batched every ~30 ms.
- When a terminal mounts it subscribes, then calls `get_terminal_history(port)`
  → `{ data, end }`, writes that, and from then on writes only bytes with
  offset ≥ `end` (trimming a chunk that straddles `end`).

Result: no gap and no duplicate, regardless of which arrives first. Switching
away from Devices and back shows exactly the same scrollback.

What is **not** in Rust: purely presentational, momentary state — a hovered
row, an open confirm dialog, a drag in progress. Losing those on a tab switch is
correct behaviour.

## Threads

| Thread | Count | Lifetime | Job |
|---|---|---|---|
| Tauri main / IPC | — | app | command handlers (all short) |
| `device-COMx` actor | 1 per open port | connect → disconnect | owns the port; read → history/screen → events; XMODEM push |
| connect / probe worker | 1 per click (+1 per device while probing) | seconds | open ports, alive checks |
| `run-N` coordinator | 1 per run | run | spawns device workers, post-run screen (ESC f by default) + tracker capture |
| run device worker | 1 per target device | run | `staging::runner::stage_device` |

No thread touches the UI; everything reaches the webview through `emit`.

### Exactly one owner per port

The Python app paused its listener thread around an XMODEM transfer
(`pause_read` → `sleep` → transfer → `continue_read`). That raced with the
unit's first `C` (D-5) and, on failure, left the listener paused forever (D-2).

Here the **actor** owns the port. A push is a message to the actor; the actor
itself sends `ESC 6`, watches for the `…Xmodem:` prompt and the receiver's `C`,
runs XMODEM, and goes back to terminal mode — there is nothing to pause.

Other threads talk to a device through `DeviceHandle`:

| Call | Blocking? | Used by |
|---|---|---|
| `write(bytes, gap)` | waits for the write | runner (erase, Ctrl X), alive check |
| `write_nowait(bytes, gap)` | no | keyboard, quick/maintenance commands, post-run screen |
| `push(data, cancel, progress)` | until transfer ends | runner |
| `is_alive(cancel)` | ≤ 2.5 s | connect, runner |
| `screen_text()` / `screen_contains()` | lock only | runner, tracker |

## Persistence

| What | Where | Written |
|---|---|---|
| Settings + step list (+ selected ports, theme, active view…) | `<app data>/settings.json` | every change (write-then-rename) |
| Log | `<log folder>/multi-stager.log`, rotated each launch and at 5 MiB → `.log.1` → `.log.2` (max 15 MiB total) | every line |
| Tracker | `<app data>/tracker_log.csv` or a chosen path; past 5,000 rows the oldest move to `tracker_log_archive_<stamp>.csv` (4,000 kept) | every qualifying upsert |
| Dev log (opt-in) | `<log folder>/multi-stager-dev.log`, new file each time recording starts, rotated at 10 MiB, 3 backups (max 40 MiB) | TX, screen changes, parsed fields, log lines |

Everything else is bounded in memory: terminal history 512 KiB per device,
log buffer 5,000 entries (Logs view renders the last 2,000), dev log buffer
3,000 entries (Dev Log view renders the last 1,500).

`<app data>` on Windows is `%APPDATA%\com.sneak.tauri-multi-stager` (per user).
Settings → General → *Data folder* opens it.

`<log folder>` defaults to `C:\ProgramData\Multi-Stager\logs`, shared by every
Windows user of the PC; Settings → General → *Log file* can move it. When the app creates
that folder it grants `BUILTIN\Users` Modify (`icacls … (OI)(CI)M`), because
ProgramData files are otherwise read-only to everyone but their creator. If the
log can't be opened at launch, it falls back to `<app data>`.

## Safety rules carried over or added

- Erase config once before the first Firmware/Personality step (P-8) — toggle in Setup.
- Every enabled step is validated (file exists, not empty) before any unit is touched (P-9).
- Keyboard and command input is **not** sent to devices that are staging
  (an `Esc` during an ML30 install cancels it).
- Destructive maintenance commands require confirmation (N-9).
- Single instance (N-11). Ports are closed on exit (P-4).
