import type { DeviceState, Phase, SlotState } from './types';

export function bytes(n: number | null | undefined): string {
  if (n == null) return '';
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(2)} MB`;
}

export function percent(sent: number, total: number): number {
  if (total <= 0) return 0;
  return Math.min(100, (sent / total) * 100);
}

/** 14980 mV → "14.98 V". */
export function volts(mv: number): string {
  return `${(Math.floor(mv / 10) / 100).toFixed(2)} V`;
}

/** 412 mA → "0.412 A". */
export function amps(ma: number): string {
  return `${(ma / 1000).toFixed(3)} A`;
}

export function hms(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return [h, m, sec].map((v) => String(v).padStart(2, '0')).join(':');
}

export const phaseLabel: Record<Phase, string> = {
  queued: 'Queued',
  erasingConfig: 'Erasing config',
  enteringDownload: 'Entering download',
  transferring: 'Transferring',
  installing: 'Installing…',
  awaitingResponsive: 'Waiting for unit',
  stepDone: 'Step done',
  postStaging: 'Running',
  passed: 'Passed',
  failed: 'Failed',
  cancelled: 'Cancelled',
};

/** Auto stage slot labels (`done` depends on the result, see DevicePanel). */
export const slotLabel: Record<SlotState, string> = {
  waiting: 'Waiting for unit',
  booting: 'Unit detected, booting',
  checking: 'Checking',
  noImei: 'No IMEI: check unit',
  staging: 'Staging',
  retrying: 'Retrying',
  done: 'Done',
  stopped: 'Stopped',
};

export const stateLabel: Record<DeviceState, string> = {
  probing: 'Probing',
  ready: 'Ready',
  unresponsive: 'Unresponsive',
  staging: 'Staging',
  error: 'Error',
};

export function portNumberSort(a: string, b: string): number {
  const re = /^(.*?)(\d+)$/;
  const ma = a.match(re);
  const mb = b.match(re);
  if (ma && mb && ma[1] === mb[1]) return Number(ma[2]) - Number(mb[2]);
  return a.localeCompare(b);
}
