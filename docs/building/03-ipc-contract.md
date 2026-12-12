# 03 — IPC contract

TypeScript types for everything below are in `src/lib/types.ts`; the typed
wrappers are in `src/lib/api.ts`. All commands return `Promise<T>` and reject
with a plain string message.

## Commands (UI → Rust)

| Command | Args | Returns | Notes |
|---|---|---|---|
| `get_snapshot` | – | `AppSnapshot` | Everything; called once on start (and after a reload). |
| `refresh_ports` | – | `PortInfo[]` | Also emits `state://ports`. |
| `set_selected_ports` | `ports: string[]` | – | Persisted. |
| `connect` | – | – | Reconciles open ports with the selection, then alive-checks. Async via events. |
| `disconnect` | `ports?: string[]` | – | All when omitted. |
| `probe` | `ports?: string[]` | – | Re-run the alive check. |
| `send_input` | `data: string, port?: string` | `number` (devices reached) | Raw xterm data. Broadcast setting decides the targets. Staging devices excluded. |
| `run_command` | `id: CommandId, ports?: string[]` | `number` | Quick / maintenance commands from the Rust table. |
| `get_terminal_history` | `port` | `{ data: base64, end: number }` | Replay on terminal mount. |
| `clear_terminal` | `port` | – | Emits `terminal://cleared`. |
| `set_steps` | `steps: Step[]` | – | Reorder / enable / rename / remove custom. Validated in Rust. |
| `add_custom_step` | – | `string` (id) | |
| `reset_steps` | – | – | Clear all: built-in steps only, default order, unticked, no files. Refused during a run. |
| `set_step_path` | `id, path: string \| null` | – | Setting a path enables the step. |
| `pick_step_file` | `id` | – | Native picker in Rust; result arrives as `state://steps`. |
| `update_settings` | `patch: SettingsPatch` | – | theme (`dark` \| `light` \| `system` \| `defaultrunner` \| `greenrunner` \| `purplerunner` \| `redrunner` \| `invertedrunner` \| `pinkrunner`), viewMode, activeView, activeDevice, broadcast, eraseBeforeFirmOrPers, postStaging, afterRunScreen, simulatorEnabled, devLog (shows the Dev Log view; turning it off stops recording and, if the Dev Log view is open, switches to Settings) |
| `set_sim_devices` | `devices: SimDevice[]` | – | Edit / remove simulated devices (whole list). Unknown ids and IMEIs that aren't 15 digits are rejected; removed ports are deselected and their sim "flash" forgotten. Refused during a run. |
| `add_sim_device` | – | `number` (id) | Standard SG14 on the lowest free `SIMn`, random IMEI. Max 16. |
| `randomize_sim_imei` | `id: number` | – | New random, Luhn-valid IMEI. |
| `start_run` | – | `number` (run id) | Validates plan, runs on Ready devices. |
| `cancel_run` | `port?: string` | – | All devices when omitted. |
| `clear_tracker` | – | – | |
| `export_tracker` | – | – | Save dialog in Rust. |
| `choose_tracker_location` / `reset_tracker_location` | – | – | Where the live CSV is written. |
| `choose_log_folder` / `reset_log_folder` | – | – | Folder picker in Rust; default is the shared `C:\ProgramData\Multi-Stager\logs`. |
| `open_path` / `reveal_path` | `which: 'data' \| 'log' \| 'tracker' \| 'devlog'` | – | Opener plugin. `devlog` fails while the dev log is off. |
| `clear_logs` | – | – | Buffer + file. |
| `clear_dev_log` | – | – | Dev log buffer + current file; recording continues. |
| `set_dev_log_recording` | `on: boolean` | – | Dev Log view Record / Stop. Starting opens a new file and needs `settings.devLog`. Not persisted. |
| `list_commands` | – | `CommandView[]` | Also in the snapshot. |

## Events (Rust → UI)

Every `state://*` payload is the **complete** current value — replace, don't merge.

| Event | Payload | When |
|---|---|---|
| `state://settings` | `Settings` | any settings change |
| `state://steps` | `StepView[]` | step list or a step file changed |
| `state://ports` | `PortInfo[]` | port refresh |
| `state://devices` | `DeviceView[]` | connect/disconnect, state change, parsed fields change |
| `state://connecting` | `boolean` | connect/probe start/end |
| `state://paths` | `{ logPath, trackerPath }` | log folder or tracker location changed |
| `state://run` | `RunView \| null` | run start, phase changes, progress (≤10 Hz), results, finish |
| `state://tracker` | `TrackerRow[]` | tracker file changed |
| `terminal://data` | `{ port, offset, data }` | device output, batched ~30 ms |
| `terminal://cleared` | `port` | scrollback cleared |
| `log://entry` | `LogEntry` | every log line |
| `log://cleared` | – | logs cleared |
| `state://devlog` | `{ recording, path }` | dev log recording started/stopped, or its file moved |
| `devlog://entry` | `DevLogEntry` (`kind`: app \| tx \| rx \| parse) | every dev log entry, only while recording |
| `devlog://cleared` | – | dev log cleared |

## Key types (abridged)

```ts
type DeviceState = 'probing' | 'ready' | 'unresponsive' | 'staging' | 'error';
type Verdict = 'pass' | 'fail' | 'warn' | 'neutral';
type Phase = 'queued' | 'erasingConfig' | 'enteringDownload' | 'transferring'
           | 'installing' | 'awaitingResponsive' | 'stepDone' | 'postStaging'
           | 'passed' | 'failed' | 'cancelled';

interface DeviceView {
  port: string; simulated: boolean; state: DeviceState; detail: string | null;
  fields: { imei, iccid, serverIp, serverConnection, gprs, gps, fwVersion, family, btName };
  verdicts: { fwVersion, serverIp, serverConnection, gprs, gps, btName };   // Verdict | null
  pushedFirmware: string | null; pushedPersonality: string | null;
}

interface RunView {
  id: number; running: boolean; startedAt: number; finishedAt: number | null;
  steps: { id, kind, label, fileName, size }[];
  devices: { port, phase, stepIndex, sent, total, ok, message, failedStepId, action }[];
  skipped: string[]; sent: number; total: number;
}
```
