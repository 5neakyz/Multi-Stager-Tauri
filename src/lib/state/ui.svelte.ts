// View-only preferences (log filter, tracker sort, help / settings tab, confirm dialog).
//
// These are NOT device/run information, so they don't need to go through Rust,
// but they are module-level so they still survive tab switches (component
// remounts). They reset on a full reload, which is acceptable for view prefs.

import type { DevLogKind, LogLevel, TrackerRow } from '../types';

export const ui = $state({
  logLevel: 'all' as 'all' | LogLevel,
  logSearch: '',
  logFollow: true,
  devLogKind: 'all' as 'all' | DevLogKind,
  devLogSource: 'all',
  devLogSearch: '',
  devLogFollow: true,
  trackerSort: { key: 'dateTime' as keyof TrackerRow, desc: true },
  trackerSearch: '',
  helpTab: 'guide' as 'guide' | 'changelog',
  settingsTab: 'general' as 'general' | 'appearance' | 'dev',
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
