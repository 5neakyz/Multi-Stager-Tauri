// How each log type's file lines look (Logs view, file mode): where a line's
// source (port, `app`, `stager`…) is, and how to colour it. Lines that don't
// start a new entry (screen dumps `    | …`, multi-line messages) belong to the
// entry above and take its source.

import type { LogKind } from './types';

export interface LogFormat {
  /** Source filter label ("All sources" / "All ports"). */
  allLabel: string;
  /** The source of a line that starts an entry, else null. */
  sourceOf: (line: string) => string | null;
  /** CSS class for a line (see LogFileView). */
  classify: (line: string) => string;
}

/** `2026-12-16 07:43:10.123 INFO  [COM3] …` (app log, dev log). */
const BRACKETED = /^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+ (\S+)\s+\[([^\]]+)\]/;
/** `2026-12-16 07:43:10  COM3  …` (DVR monitor log). */
const DVR = /^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d {2}(\S+) {2}/;
/** `2026-12-16 07:43:10.123 [COM9] Power output changed to ON` (power state log). */
const POWER = /^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+ \[([^\]]+)\]/;

/** `    | L5   - old` / `    |      + new` (dev log screen changes). */
function diffClass(line: string): string {
  const m = /^ {4}\| (?:L\d+\s*|\s+)([-+]) /.exec(line);
  return m ? (m[1] === '-' ? 'del' : 'add') : 'frame';
}

export const logFormats: Record<LogKind, LogFormat> = {
  app: {
    allLabel: 'All sources',
    sourceOf: (l) => BRACKETED.exec(l)?.[2] ?? null,
    classify: (l) => {
      const level = BRACKETED.exec(l)?.[1];
      return level === 'WARN' ? 'warn' : level === 'ERROR' ? 'fail' : level === 'INPUT' ? 'muted' : '';
    },
  },
  dev: {
    allLabel: 'All sources',
    sourceOf: (l) => BRACKETED.exec(l)?.[2] ?? null,
    classify: (l) => {
      if (l.startsWith('    |')) return diffClass(l);
      const tag = BRACKETED.exec(l)?.[1];
      if (l.includes('Dev log started')) return 'session';
      switch (tag) {
        case 'TX':
          return 'tx';
        case 'RX':
          return 'rx';
        case 'PARSE':
          return 'parse';
        case 'WARN':
          return 'warn';
        case 'ERROR':
          return 'fail';
        case 'INPUT':
          return 'muted';
        default:
          return '';
      }
    },
  },
  dvr: {
    allLabel: 'All ports',
    sourceOf: (l) => DVR.exec(l)?.[1] ?? null,
    classify: (l) => {
      if (l.startsWith('    |')) return 'frame';
      if (l.includes('════ DVR monitor session')) return 'session';
      if (/\s(PASS)\s/.test(l)) return 'pass';
      if (/\s(FAIL)\s|for over \d+ min/.test(l)) return 'fail';
      if (l.includes('── POWER')) return 'power';
      if (/not answering|No DVR screen|back after|Keys (typed|unlocked|locked)/.test(l)) return 'warn';
      if (/Supply|Saved|Not saved/.test(l)) return 'muted';
      return '';
    },
  },
  power: {
    allLabel: 'All ports',
    sourceOf: (l) => POWER.exec(l)?.[1] ?? null,
    classify: (l) => (/changed to ON\b/.test(l) ? 'pass' : /changed to OFF\b/.test(l) ? 'muted' : ''),
  },
};
