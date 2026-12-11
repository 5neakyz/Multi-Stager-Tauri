# 04 — Target Architecture: Tauri v2 + Svelte 5

## 1. Approach decision

| Option | Summary | Verdict |
|--------|---------|---------|
| **A. Rust-native core** | Serial, XMODEM, staging, parsing, tracker all in `src-tauri`; Svelte is a pure view. | **Recommended.** Small, fast-starting single binary; real concurrency without the GIL; strong typing at the protocol boundary; the domain is small (~1,000 lines of real logic). |
| B. Python sidecar | Keep `core/` Python, bundle with PyInstaller as a Tauri sidecar, talk JSON-RPC over stdio. | Viable *stepping stone* if you want the new UI before the Rust core is ready. Costs: two runtimes, slow sidecar start (onefile unpack), harder packaging/AV false positives. |
| C. JS-side serial plugin | Community serial plugin, logic in TypeScript. | Not recommended: protocol timing and XMODEM in the webview is fragile; business logic ends up in UI code again. |

The rest of this document assumes **A**. If you go via B first, keep the IPC contract in §5
identical so the Svelte UI doesn't change when the sidecar is swapped for Rust.

## 2. Tech stack

| Concern | Choice | Notes |
|---------|--------|-------|
| Shell | Tauri **v2** | capabilities/permissions model; NSIS/MSI installers |
| Frontend | Svelte **5** (runes) + TypeScript + Vite | Single window, tabs → no router needed. (SvelteKit + `adapter-static` also fine if you prefer file routing.) |
| Terminal view | `@xterm/xterm` + `@xterm/addon-fit` | Native ANSI handling (fixes the `ESC[2J` split problem and gives a live view) |
| Styling | CSS variables (port the lavender palette) — Tailwind optional | Light/Dark/System via `prefers-color-scheme` + override |
| Serial | `serialport` crate (blocking, one thread per device) | Matches XMODEM's blocking nature; simpler than async serial |
| Async orchestration | `tokio` (bundled with Tauri) | Staging runner, timers, cancellation |
| XMODEM-1K | Own module (~250 LOC) — or evaluate the `xmodem` crate | Owning it gives per-block progress, cancellation, and exact timeouts |
| Regex | `regex` crate | Python patterns port directly except look-behind — see §8 |
| CSV | `csv` crate | |
| Errors | `thiserror` (core) + serialisable error type at IPC boundary | |
| Logging | `tracing` + `tauri-plugin-log` (file rotation, webview target) | |
| Settings | `tauri-plugin-store` | theme, view mode, last files/order, export dir |
| File picker | `tauri-plugin-dialog` | |
| Open log / folder | `tauri-plugin-opener` | |
| One instance | `tauri-plugin-single-instance` | Two instances fighting over COM ports is a real hazard |
| Type-safe bindings | `tauri-specta` (optional) | Generates TS types for commands/events from Rust |
| Updates | `tauri-plugin-updater` (optional, later) | |

## 3. Process & thread model

```
┌──────────────────────── Webview (Svelte) ────────────────────────┐
│ stores (runes)  ◄── events / channels ──┐   invoke() ──┐         │
└─────────────────────────────────────────┼──────────────┼─────────┘
                                          │              ▼
┌──────────────────────── Rust (Tauri core) ───────────────────────┐
│ commands.rs ──► AppState                                         │
│                 ├─ DeviceManager: HashMap<PortName, DeviceHandle>│
│                 ├─ StagingRunner (tokio task per run, per device)│
│                 ├─ Tracker (CSV upsert, Mutex)                   │
│                 └─ Settings                                      │
│                                                                  │
│ DeviceHandle ──mpsc──► DeviceActor (dedicated OS thread)         │
│                         owns Box<dyn Transport> EXCLUSIVELY      │
│                         mode: Terminal | Transfer                │
│                         ├─ Terminal: read → ScreenBuffer → emit  │
│                         └─ Transfer: XMODEM send, progress emit  │
└──────────────────────────────────────────────────────────────────┘
```

Key rule: **exactly one owner per serial port.** The actor switches between Terminal and
Transfer mode internally, so there is no "pause the listener and hope" race (issue D-5).
Everything else talks to the actor through messages:

```rust
enum DeviceCmd {
    Write { bytes: Vec<u8>, gap_ms: u64, reply: oneshot::Sender<Result<()>> },
    WaitFor { any_of: Vec<Marker>, timeout: Duration, reply: oneshot::Sender<Result<MatchOutcome>> },
    IsAlive { reply: oneshot::Sender<bool> },
    Push { path: PathBuf, cancel: CancellationToken, reply: oneshot::Sender<Result<PushReport>> },
    Snapshot { reply: oneshot::Sender<ScreenSnapshot> },
    Shutdown,
}
```

`Transport` trait abstracts the port so tests use an in-memory simulated unit:

```rust
pub trait Transport: Send {
    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize>;
    fn write_all(&mut self, data: &[u8]) -> io::Result<()>;
    fn name(&self) -> &str;
}
```

## 4. Device state machine

```
Disconnected ─connect─► Opening ─ok─► Probing ─alive─► Ready ◄───────────┐
     ▲                    │              │                 │             │
     │                  error        not alive          run│             │
     │                    ▼              ▼                 ▼             │
     └──disconnect── Error(reason)   Unresponsive ──retry──► Staging ─done┘
                                                    (step i, phase)
```

Staging phases per step (emitted for the UI): `Validating → ErasingConfig → EnteringDownload
→ Transferring{sent,total} → Installing → AwaitingResponsive → StepDone`.

## 5. IPC contract

### Commands (`invoke`)

| Command | Args | Returns |
|---------|------|---------|
| `list_ports` | — | `PortInfo[]` (`name`, `description`, `usb_vid/pid`, `serial_number`) sorted COM-numerically |
| `connect` | `ports: string[]` | `ConnectResult[]` (`port`, `alive: bool`, `error?`) — reconciles: disconnects ports not in list |
| `disconnect` | `ports?: string[]` (all if omitted) | — |
| `probe` | `ports?: string[]` | `ConnectResult[]` (re-run alive check) |
| `send_keys` | `targets: string[] \| "all"`, `keys: KeySeq` | — |
| `run_command` | `targets`, `command: CommandId` (e.g. `"erase_config"`) | — |
| `start_run` | `plan: StagePlan` | `runId` |
| `cancel_run` | `runId`, `ports?` | — |
| `get_tracker_rows` | — | `TrackerRow[]` |
| `clear_tracker` | — | — |
| `export_tracker` | `path` | — |
| `read_personality` | `path` | `{ serverIps: string[], personalityVer?: string }` |
| `open_log_folder` | — | — |

```ts
type StagePlan = {
  steps: { id: string; kind: 'cert'|'firm'|'pers'|'ble'|'custom'; label: string; path: string }[];
  targets: string[];               // ports to stage (alive subset)
  eraseBeforeFirmOrPers: boolean;  // default true — current behaviour
};
type KeySeq = (string | { esc: true } | { ctrl: string } | { byte: number })[];
```

### Events / channels (Rust → UI)

| Name | Transport | Payload | Rate |
|------|-----------|---------|------|
| terminal data | `tauri::ipc::Channel<TerminalChunk>` opened by the UI | `{ port, bytes: number[] }` | batched every ~30–50 ms per port |
| `device://state` | `emit` | `{ port, state, detail? }` | on change |
| `device://snapshot` | `emit` | `{ port, fields: ScreenFields, verdicts: Verdicts }` | on parsed-field change |
| `run://progress` | `emit` | `{ runId, port, stepIndex, phase, sent, total }` + aggregate `{sent,total}` | ≤10 Hz |
| `run://device-result` | `emit` | `{ runId, port, ok, message, failedStepId? }` | once per device |
| `run://finished` | `emit` | `{ runId, results, elapsedMs }` | once |
| `tracker://updated` | `emit` | `TrackerRow` | on upsert |
| log lines | `tauri-plugin-log` webview target | — | — |

Use a `Channel` (not global events) for terminal bytes: it's ordered and designed for
high-throughput streams.

## 6. Rust crate layout (`src-tauri/src/`)

```
lib.rs                 # tauri::Builder, plugins, state, command registration
commands.rs            # thin #[tauri::command] wrappers → services
error.rs               # AppError (serde::Serialize) for IPC
state.rs               # AppState
serial/
  ports.rs             # enumerate + COM-numeric sort
  transport.rs         # Transport trait + SerialTransport + (cfg(test)) MockTransport
device/
  actor.rs             # DeviceActor thread loop, modes
  handle.rs            # DeviceHandle (async API over the channel)
  screen.rs            # ScreenBuffer: incremental ANSI-aware "current screen" text
protocol/
  commands.rs          # CommandId → key sequence table (single source of truth, from doc 02 §4)
  timing.rs            # all timeouts/retries as named constants
  markers.rs           # install markers, "Main Menu", etc.
  xmodem.rs            # XMODEM-1K sender with progress + cancel
  keyboard.rs          # UI key → bytes (if not using xterm onData directly)
staging/
  plan.rs              # validation (paths exist, at least one step)
  runner.rs            # per-device step loop, erase-once rule, cancellation
parsing/
  fields.rs            # IMEI/ICCID/SRVR/GPRS/GPS/FW regexes → ScreenFields
  verdicts.rs          # pass/fail/warn rules (doc 02 §9)
  personality.rs       # HostIP/DVRHostIP, PersonalityVer
  firmware.rs          # expected version from file name
tracker/
  csv_store.rs         # schema + upsert rules (doc 02 §11)
tests/
  fixtures/            # transcripts captured from real units + simulator
  golden_parsing.rs    # same fixtures/expectations as the Python core tests
  staging_sim.rs       # runner against MockTransport simulated unit
```

## 7. Svelte layout (`src/`)

```
App.svelte                     # shell: tabs + bottom RunBar + Footer
lib/ipc.ts                     # typed invoke wrappers + event/channel subscriptions
lib/state/devices.svelte.ts    # $state map port → {state, fields, verdicts, result}
lib/state/run.svelte.ts        # current run, progress, elapsed timer
lib/state/settings.svelte.ts   # persisted via store plugin
lib/components/
  PortPicker.svelte            # checkboxes, refresh, show USB description
  StepList.svelte              # drag-reorder rows, enable, pick file, remove custom
  DeviceGrid.svelte            # split view (auto columns) / tabs view
  DeviceTerminal.svelte        # xterm.js instance bound to the port's channel data
  DeviceCard.svelte            # IMEI, FW ✓/✗, server ✓/✗, GPRS, GPS, last result
  QuickCommands.svelte         # Main / Config / Status / Prod TS / Sys Info
  MaintenancePanel.svelte      # erase/reset commands (confirm destructive ones)
  RunBar.svelte                # Connect / Disconnect / Run / Abort, result chips
  ProgressFooter.svelte        # sent/total, %, elapsed, per-device mini bars
  TrackerTable.svelte          # sortable table, export, clear
  LogView.svelte               # streaming log lines, level filter, open folder
  Help.svelte                  # replaces help_menu.py / doc.html
```

Tabs: **Devices** (grid/tabs + quick commands), **Setup** (ports + steps),
**Maintenance**, **Tracker**, **Logs**, **Settings/Help**.

## 8. Porting notes & gotchas

- **Regex look-behind:** the Rust `regex` crate has no look-around. The firmware-from-filename
  pattern `(?<!\d)(\d+(?:\.\d+){2,})(?!\d)` must become a manual boundary check (or use
  `fancy-regex` for that one pattern). All other patterns port as-is (add `(?i)`).
- **Backspace:** Python sends `\b` (0x08); xterm.js `onData` sends `0x7F` for Backspace.
  Map it to `0x08` to keep current unit behaviour (verify which the unit expects).
- **Key gap:** keep the 50 ms inter-character delay for menu sequences; raw typing can be
  sent immediately.
- **Broadcast typing:** today every keystroke goes to *all* devices. Keep that as the
  default "broadcast" toggle; add per-terminal input when broadcast is off.
- **Windows COM ≥ 10:** `serialport` handles the `\\.\COM10` prefix — test with a high port.
- **Port-in-use errors:** surface `Access is denied` as "port in use by another app
  (Tera Term?)" in the UI.
- **Progress accounting:** count bytes on block ACK, last block counts only the real
  payload (replicates `Calc_sent_bytes`).
- **Where files live:** default tracker CSV + logs to the app data dir, with an
  "Open folder" button and optional custom export folder (fixes L-2). If other tools expect
  `tracker_log.csv` next to the exe, make the location a setting.
- **Capabilities:** add `dialog:allow-open`, `store:default`, `opener:allow-open-path`
  (scoped to the log/tracker folder), `log:default` to `capabilities/default.json`.
- **Window:** min size ~1000×650; remember size/position.
