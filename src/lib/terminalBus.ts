// Routes `terminal://data` events to whichever terminals are currently mounted.
//
// One global listener (registered once in initApp) instead of one per
// terminal component, so mounting/unmounting terminals never races with the
// event subscription. Terminals that aren't mounted simply don't receive
// chunks — their bytes are in Rust's history and get replayed on mount.

import { listen } from '@tauri-apps/api/event';
import type { TerminalChunk } from './types';

export interface TerminalSink {
  data(offset: number, bytes: Uint8Array): void;
  cleared(): void;
}

const sinks = new Map<string, Set<TerminalSink>>();

export function decodeBase64(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export async function initTerminalBus() {
  await listen<TerminalChunk>('terminal://data', (e) => {
    const set = sinks.get(e.payload.port);
    if (!set || set.size === 0) return;
    const bytes = decodeBase64(e.payload.data);
    for (const s of set) s.data(e.payload.offset, bytes);
  });
  await listen<string>('terminal://cleared', (e) => {
    for (const s of sinks.get(e.payload) ?? []) s.cleared();
  });
}

export function subscribeTerminal(port: string, sink: TerminalSink): () => void {
  let set = sinks.get(port);
  if (!set) sinks.set(port, (set = new Set()));
  set.add(sink);
  return () => set!.delete(sink);
}
