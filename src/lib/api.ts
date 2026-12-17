// Typed wrappers over Tauri commands. Components call these; they never keep
// the results as their own state — changes come back as `state://*` events
// into the mirror (lib/state/app.svelte.ts).

import { invoke } from '@tauri-apps/api/core';
import type {
  AppSnapshot,
  CommandId,
  DvrResults,
  LogFile,
  LogKind,
  DvrView,
  InputResult,
  PortInfo,
  PowerConfig,
  SettingsPatch,
  SimDevice,
  Step,
} from './types';
import { notifyError } from './state/notify.svelte';

type PathTarget =
  | 'data'
  | 'logs'
  | 'records'
  | 'log'
  | 'tracker'
  | 'devlog'
  | 'dvrLog'
  | 'dvrResults';

/** Invoke and surface failures as a notification (returns undefined on error). */
async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T | undefined> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    notifyError(String(e));
    return undefined;
  }
}

export const api = {
  getSnapshot: () => invoke<AppSnapshot>('get_snapshot'),

  refreshPorts: () => call<PortInfo[]>('refresh_ports'),
  setSelectedPorts: (ports: string[]) => call<void>('set_selected_ports', { ports }),
  connect: () => call<void>('connect'),
  disconnect: (ports?: string[]) => call<void>('disconnect', { ports }),
  probe: (ports?: string[]) => call<void>('probe', { ports }),

  sendInput: (data: string, port?: string) => call<InputResult>('send_input', { data, port }),
  runCommand: (id: CommandId, ports?: string[]) => call<number>('run_command', { id, ports }),

  getTerminalHistory: (port: string) =>
    invoke<{ data: string; end: number }>('get_terminal_history', { port }),
  clearTerminal: (port: string) => call<void>('clear_terminal', { port }),

  setSteps: (steps: Step[]) => call<void>('set_steps', { steps }),
  addCustomStep: () => call<string>('add_custom_step'),
  resetSteps: () => call<void>('reset_steps'),
  setStepPath: (id: string, path: string | null) => call<void>('set_step_path', { id, path }),
  pickStepFile: (id: string) => call<void>('pick_step_file', { id }),

  updateSettings: (patch: SettingsPatch) => call<void>('update_settings', { patch }),

  setSimDevices: (devices: SimDevice[]) => call<void>('set_sim_devices', { devices }),
  addSimDevice: () => call<number>('add_sim_device'),
  randomizeSimImei: (id: number) => call<void>('randomize_sim_imei', { id }),

  startRun: () => call<number>('start_run'),
  cancelRun: (port?: string) => call<void>('cancel_run', { port }),

  startAuto: () => call<number>('start_auto'),
  stopAuto: () => call<void>('stop_auto'),
  autoRetry: (port: string) => call<void>('auto_retry', { port }),
  simPullUnit: (port: string) => call<void>('sim_pull_unit', { port }),
  simInsertUnit: (port: string) => call<void>('sim_insert_unit', { port }),

  clearTracker: () => call<void>('clear_tracker'),
  exportTracker: () => call<void>('export_tracker'),
  chooseRecordsFolder: () => call<void>('choose_records_folder'),
  resetRecordsFolder: () => call<void>('reset_records_folder'),
  chooseLogFolder: () => call<void>('choose_log_folder'),
  resetLogFolder: () => call<void>('reset_log_folder'),

  openPath: (which: PathTarget) => call<void>('open_path', { which }),
  revealPath: (which: PathTarget) => call<void>('reveal_path', { which }),
  clearLogs: () => call<void>('clear_logs'),
  listLogFiles: (kind: LogKind) => call<LogFile[]>('list_log_files', { kind }),
  readLogFile: (kind: LogKind, name: string) => call<string>('read_log_file', { kind, name }),
  openLogFile: (kind: LogKind, name: string) => call<void>('open_log_file', { kind, name }),
  clearDevLog: () => call<void>('clear_dev_log'),
  setDevLogRecording: (on: boolean) => call<void>('set_dev_log_recording', { on }),

  setPowerConfig: (config: PowerConfig) => call<void>('set_power_config', { config }),
  powerSetVoltage: (port: string, voltage: string) =>
    call<void>('power_set_voltage', { port, voltage }),
  powerToggleOutput: (port: string) => call<void>('power_toggle_output', { port }),
  powerRefresh: (port: string) => call<void>('power_refresh', { port }),
  powerStartCycle: (port: string, onMinutes: number, offMinutes: number) =>
    call<void>('power_start_cycle', { port, onMinutes, offMinutes }),
  powerStopCycle: () => call<void>('power_stop_cycle'),
  powerInterruptCycle: () => call<void>('power_interrupt_cycle'),
  powerConnect: (port: string) => call<void>('power_connect', { port }),
  powerDisconnect: () => call<void>('power_disconnect'),

  ioConnect: (port: string) => call<void>('io_connect', { port }),
  ioDisconnect: () => call<void>('io_disconnect'),
  ioSetChannel: (channel: number, on: boolean) => call<void>('io_set_channel', { channel, on }),
  ioAllOff: () => call<void>('io_all_off'),
  ioRefresh: () => call<void>('io_refresh'),

  dvrStart: (ports: string[]) => call<void>('dvr_start', { ports }),
  dvrStop: (ports?: string[]) => call<void>('dvr_stop', { ports }),
  dvrCaptureOnce: (port: string) => call<void>('dvr_capture_once', { port }),
  dvrSetUnlocked: (port: string, unlocked: boolean) =>
    call<void>('dvr_set_unlocked', { port, unlocked }),
  getDvr: () => call<DvrView[]>('get_dvr'),
  clearDvr: (port?: string) => call<void>('clear_dvr', { port }),
  pickDvrFirmware: () => call<void>('pick_dvr_firmware'),
  setDvrFirmware: (path: string | null) => call<void>('set_dvr_firmware', { path }),
  dvrUpdateStart: (port: string) => call<void>('dvr_update_start', { port }),
  dvrUpdateCancel: (port: string) => call<void>('dvr_update_cancel', { port }),
  dvrUpdateDismiss: (port: string) => call<void>('dvr_update_dismiss', { port }),
  getDvrResults: () => call<DvrResults>('get_dvr_results'),
  clearDvrResults: () => call<void>('clear_dvr_results'),
  exportDvrResults: () => call<void>('export_dvr_results'),

  setBackupEnabled: (on: boolean) => call<void>('set_backup_enabled', { on }),
  chooseBackupFolder: () => call<void>('choose_backup_folder'),
  clearBackupFolder: () => call<void>('clear_backup_folder'),
  /** Resolves to a warning (nothing changed) if the folder holds another PC's backup. */
  setBackupBench: (n: number, force: boolean) =>
    call<string | null>('set_backup_bench', { n, force }),
  testBackupFolder: () => call<string>('test_backup_folder'),
  backupNow: () => call<void>('backup_now'),
};
