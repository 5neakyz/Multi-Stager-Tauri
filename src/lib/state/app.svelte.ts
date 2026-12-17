// The UI's MIRROR of Rust state.
//
// Rules (docs/04-frontend.md):
//  * Rust is the source of truth. This object is filled from `get_snapshot`
//    once, then each `state://*` event REPLACES one slice.
//  * It is module-level, so it outlives every component. Views can be
//    destroyed and recreated (tab switches) and render the current state
//    immediately — nothing is fetched or lost.
//  * Components never write to it directly; they call `api.*` and wait for
//    the event.

import { listen } from '@tauri-apps/api/event';
import { api } from '../api';
import type {
  AppSnapshot,
  BackupStatus,
  CommandView,
  DevLogEntry,
  DevLogStatus,
  DeviceView,
  DvrChange,
  DvrFirmwareView,
  DvrResults,
  DvrUpdateView,
  DvrView,
  LogEntry,
  PathsView,
  PortInfo,
  PowerView,
  IoView,
  RunView,
  Settings,
  StepView,
  TrackerRow,
} from '../types';
import { initTerminalBus } from '../terminalBus';

const LOG_LIMIT = 5000;
const DEV_LOG_LIMIT = 3000;
const DVR_CHANGE_LIMIT = 4000;

export const app = $state({
  ready: false,
  error: null as string | null,
  version: '',
  dataDir: '',
  logPath: null as string | null,
  trackerPath: '',
  recordsDir: '',
  settings: null as unknown as Settings,
  steps: [] as StepView[],
  ports: [] as PortInfo[],
  devices: [] as DeviceView[],
  connecting: false,
  run: null as RunView | null,
  tracker: [] as TrackerRow[],
  logs: [] as LogEntry[],
  devLog: { recording: false, path: null } as DevLogStatus,
  devLogs: [] as DevLogEntry[],
  commands: [] as CommandView[],
  power: null as unknown as PowerView,
  io: null as unknown as IoView,
  dvr: [] as DvrView[],
  dvrChanges: [] as DvrChange[],
  /** Setup → DVR update: the package the DVR Monitor's Update button installs. */
  dvrFirmware: {
    path: null,
    fileName: null,
    fileSize: null,
    fileExists: false,
    version: null,
  } as DvrFirmwareView,
  /** DVR firmware updates, running or finished, one per port. */
  dvrUpdates: [] as DvrUpdateView[],
  /** The DVR results CSV (Database → DVR). */
  dvrResults: { path: '', rows: [] } as DvrResults,
  /** Records backup (Settings → Files → Backups). */
  backup: null as unknown as BackupStatus,
});

let started = false;

export async function initApp() {
  if (started) return;
  started = true;

  // Subscribe FIRST so nothing emitted during the snapshot round-trip is missed.
  await Promise.all([
    listen<Settings>('state://settings', (e) => (app.settings = e.payload)),
    listen<StepView[]>('state://steps', (e) => (app.steps = e.payload)),
    listen<PortInfo[]>('state://ports', (e) => (app.ports = e.payload)),
    listen<DeviceView[]>('state://devices', (e) => (app.devices = e.payload)),
    listen<boolean>('state://connecting', (e) => (app.connecting = e.payload)),
    listen<PathsView>('state://paths', (e) => {
      app.logPath = e.payload.logPath;
      app.trackerPath = e.payload.trackerPath;
      app.recordsDir = e.payload.recordsDir;
      // The tracker may have moved; refresh the DVR results with it.
      refreshDvrResults();
    }),
    listen<RunView | null>('state://run', (e) => (app.run = e.payload)),
    listen<TrackerRow[]>('state://tracker', (e) => {
      app.tracker = e.payload;
    }),
    listen<LogEntry>('log://entry', (e) => {
      app.logs.push(e.payload);
      if (app.logs.length > LOG_LIMIT) app.logs.splice(0, app.logs.length - LOG_LIMIT);
    }),
    listen('log://cleared', () => (app.logs = [])),
    listen<DevLogEntry>('devlog://entry', (e) => {
      app.devLogs.push(e.payload);
      if (app.devLogs.length > DEV_LOG_LIMIT)
        app.devLogs.splice(0, app.devLogs.length - DEV_LOG_LIMIT);
    }),
    listen('devlog://cleared', () => (app.devLogs = [])),
    listen<DevLogStatus>('state://devlog', (e) => (app.devLog = e.payload)),
    listen<PowerView>('state://power', (e) => (app.power = e.payload)),
    listen<IoView>('state://io', (e) => (app.io = e.payload)),
    listen<DvrView[]>('state://dvr', (e) => (app.dvr = e.payload)),
    listen<DvrFirmwareView>('state://dvr-firmware', (e) => (app.dvrFirmware = e.payload)),
    listen<DvrUpdateView[]>('state://dvr-update', (e) => (app.dvrUpdates = e.payload)),
    listen<DvrChange>('dvr://change', (e) => {
      app.dvrChanges.push(e.payload);
      if (app.dvrChanges.length > DVR_CHANGE_LIMIT)
        app.dvrChanges.splice(0, app.dvrChanges.length - DVR_CHANGE_LIMIT);
    }),
    listen<BackupStatus>('state://backup', (e) => (app.backup = e.payload)),
    listen<DvrResults>('state://dvr-results', (e) => (app.dvrResults = e.payload)),
    listen<string | null>('dvr://cleared', (e) => {
      const port = e.payload;
      app.dvrChanges = port ? app.dvrChanges.filter((c) => c.port !== port) : [];
    }),
    initTerminalBus(),
  ]);

  try {
    applySnapshot(await api.getSnapshot());
    refreshDvrResults();
    app.ready = true;
  } catch (e) {
    app.error = String(e);
  }
}

export async function refreshDvrResults() {
  const r = await api.getDvrResults();
  if (r) app.dvrResults = r;
}

function applySnapshot(s: AppSnapshot) {
  app.version = s.version;
  app.dataDir = s.dataDir;
  app.logPath = s.logPath;
  app.trackerPath = s.trackerPath;
  app.recordsDir = s.recordsDir;
  app.settings = s.settings;
  app.steps = s.steps;
  app.ports = s.ports;
  app.devices = s.devices;
  app.connecting = s.connecting;
  app.run = s.run;
  app.tracker = s.tracker;
  // Live log events may have arrived before the snapshot: merge by seq.
  const known = new Set(s.logs.map((l) => l.seq));
  app.logs = [...s.logs, ...app.logs.filter((l) => !known.has(l.seq))];
  app.devLog = s.devLogStatus;
  const knownDev = new Set(s.devLogs.map((l) => l.seq));
  app.devLogs = [...s.devLogs, ...app.devLogs.filter((l) => !knownDev.has(l.seq))];
  app.commands = s.commands;
  app.power = s.power;
  app.io = s.io;
  app.dvr = s.dvr;
  app.dvrFirmware = s.dvrFirmware;
  app.dvrUpdates = s.dvrUpdates;
  app.backup = s.backup;
  const knownDvr = new Set(s.dvrChanges.map((c) => c.seq));
  app.dvrChanges = [...s.dvrChanges, ...app.dvrChanges.filter((c) => !knownDvr.has(c.seq))];
}

// ---- derived helpers (pure functions of the mirror) ------------------------------

export function runDevice(port: string) {
  return app.run?.devices.find((d) => d.port === port) ?? null;
}

export function readyCount() {
  return app.devices.filter((d) => d.state === 'ready').length;
}

export function isRunning() {
  return app.run?.running ?? false;
}

/** A DVR firmware update is running on some port. */
export function isDvrUpdating() {
  return app.dvrUpdates.some((u) => u.active);
}

/** Why the status bar shows a backup warning, or null (plan §2.9). */
export function backupWarning(now: number): string | null {
  const b = app.backup;
  if (!b?.enabled) return null;
  if (!b.networkPath) return 'Backups are on but no network folder is set';
  if (b.consecutiveFailures >= 3)
    return `The last ${b.consecutiveFailures} backups failed: ${b.lastError ?? 'unknown error'}`;
  if (b.lastSuccess && now - b.lastSuccess > 24 * 3600 * 1000)
    return `No successful backup for more than 24 hours${b.lastError ? `: ${b.lastError}` : ''}`;
  return null;
}
