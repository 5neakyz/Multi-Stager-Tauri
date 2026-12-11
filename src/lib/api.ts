// Typed wrappers over Tauri commands. Components call these; they never keep
// the results as their own state — changes come back as `state://*` events
// into the mirror (lib/state/app.svelte.ts).

import { invoke } from '@tauri-apps/api/core';
import type {
  AppSnapshot,
  CommandId,
  PortInfo,
  SettingsPatch,
  Step,
} from './types';
import { notifyError } from './state/notify.svelte';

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
  setStepPath: (id: string, path: string | null) => call<void>('set_step_path', { id, path }),
  pickStepFile: (id: string) => call<void>('pick_step_file', { id }),

  updateSettings: (patch: SettingsPatch) => call<void>('update_settings', { patch }),

  startRun: () => call<number>('start_run'),
  cancelRun: (port?: string) => call<void>('cancel_run', { port }),

  clearTracker: () => call<void>('clear_tracker'),
  exportTracker: () => call<void>('export_tracker'),
  chooseTrackerLocation: () => call<void>('choose_tracker_location'),
  resetTrackerLocation: () => call<void>('reset_tracker_location'),
  chooseLogFolder: () => call<void>('choose_log_folder'),
  resetLogFolder: () => call<void>('reset_log_folder'),

  openPath: (which: 'data' | 'log' | 'tracker') => call<void>('open_path', { which }),
  revealPath: (which: 'data' | 'log' | 'tracker') => call<void>('reveal_path', { which }),
  clearLogs: () => call<void>('clear_logs'),
};
