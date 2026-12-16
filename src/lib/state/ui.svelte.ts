// View-only preferences (log filter, database tab and sorts, help / settings tab, confirm dialog).
//
// These are NOT device/run information, so they don't need to go through Rust,
// but they are module-level so they still survive tab switches (component
// remounts). They reset on a full reload, which is acceptable for view prefs.

import type { DevLogKind, DvrResultRow, LogKind, LogLevel, TrackerRow } from '../types';

/** Logs view, one log type: which file is shown and its filters. */
export interface LogFileViewState {
  /** 'live' = the current file (`name.log`; App / Dev show it from memory), or an older file's name. */
  file: string;
  source: string;
  search: string;
  follow: boolean;
}

const fileView = (): LogFileViewState => ({
  file: 'live',
  source: 'all',
  search: '',
  follow: true,
});

export const ui = $state({
  /** Logs view: which log is shown. */
  logsTab: 'app' as LogKind,
  logLevel: 'all' as 'all' | LogLevel,
  logSearch: '',
  logFollow: true,
  devLogKind: 'all' as 'all' | DevLogKind,
  devLogSource: 'all',
  devLogSearch: '',
  devLogFollow: true,
  /** Logs view: the file shown per log type, and its filters. */
  logFile: {
    app: fileView(),
    dev: fileView(),
    dvr: fileView(),
    power: fileView(),
  } as Record<LogKind, LogFileViewState>,
  trackerSort: { key: 'dateTime' as keyof TrackerRow, desc: true },
  trackerSearch: '',
  /** Database view: which CSV is shown. */
  databaseTab: 'tracker' as 'tracker' | 'dvr',
  dvrSort: { key: 'dateTime' as keyof DvrResultRow, desc: true },
  dvrSearch: '',
  helpTab: 'guide' as 'guide' | 'changelog',
  settingsTab: 'general' as 'general' | 'files' | 'appearance' | 'dev',
});

// ---- confirm dialog (promise based) ----------------------------------------------

export interface ConfirmRequest {
  title: string;
  message: string;
  detail?: string;
  confirmLabel?: string;
  danger?: boolean;
}

export const confirmState = $state({
  open: false,
  req: null as ConfirmRequest | null,
});

let resolver: ((ok: boolean) => void) | null = null;

export function confirm(req: ConfirmRequest): Promise<boolean> {
  resolver?.(false);
  confirmState.req = req;
  confirmState.open = true;
  return new Promise((res) => (resolver = res));
}

export function closeConfirm(ok: boolean) {
  confirmState.open = false;
  const r = resolver;
  resolver = null;
  r?.(ok);
}
