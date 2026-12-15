// Typed wrappers over Tauri commands. Components call these; they never keep
// the results as their own state — changes come back as `state://*` events
// into the mirror (lib/state/app.svelte.ts).

import { invoke } from '@tauri-apps/api/core';
import type {
  AppSnapshot,
  CommandId,
  DvrView,
  PortInfo,
  PowerConfig,
  SettingsPatch,
  SimDevice,
  Step,
} from './types';
import { notifyError } from './state/notify.svelte';

type PathTarget = 'data' | 'log' | 'tracker' | 'devlog' | 'dvr';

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

  sendInput: (data: string, port?: string) => call<number>('send_input', { data, port }),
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
  chooseTrackerLocation: () => call<void>('choose_tracker_location'),
  resetTrackerLocation: () => call<void>('reset_tracker_location'),
  chooseLogFolder: () => call<void>('choose_log_folder'),
  resetLogFolder: () => call<void>('reset_log_folder'),

  openPath: (which: PathTarget) => call<void>('open_path', { which }),
  revealPath: (which: PathTarget) => call<void>('reveal_path', { which }),
  clearLogs: () => call<void>('clear_logs'),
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

  dvrStart: (ports: string[]) => call<void>('dvr_start', { ports }),
  dvrStop: (ports?: string[]) => call<void>('dvr_stop', { ports }),
  dvrCaptureOnce: (port: string) => call<void>('dvr_capture_once', { port }),
  getDvr: () => call<DvrView[]>('get_dvr'),
  clearDvr: (port?: string) => call<void>('clear_dvr', { port }),
};
