import { invoke } from '@tauri-apps/api/core';
import { writable } from 'svelte/store';

export type PortStoreState = {
  ports: string[];
  error: string | null;
  loading: boolean;
  initialized: boolean;
};

export const availablePortsStore = writable<PortStoreState>({
  ports: [],
  error: null,
  loading: false,
  initialized: false,
});

let refreshInFlight: Promise<void> | null = null;

export async function listAvailablePorts(): Promise<string[]> {
  return await invoke<string[]>('list_com_ports');
}

export async function loadAvailablePorts(): Promise<{ ports: string[]; error: string | null }> {
  try {
    const ports = await listAvailablePorts();
    return {
      ports: [...ports].sort((a, b) => a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' })),
      error: null,
    };
  } catch (err) {
    return {
      ports: [],
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

export async function refreshAvailablePorts(force = false): Promise<void> {
  if (!force && refreshInFlight) {
    await refreshInFlight;
    return;
  }

  refreshInFlight = (async () => {
    availablePortsStore.update((state) => ({
      ...state,
      loading: true,
      error: null,
    }));

    const { ports, error } = await loadAvailablePorts();

    availablePortsStore.set({
      ports: error ? [] : ports,
      error,
      loading: false,
      initialized: true,
    });
  })();

  try {
    await refreshInFlight;
  } finally {
    refreshInFlight = null;
  }
}

export function keepValidSelections(
  selectedPorts: string[],
  availablePorts: string[],
): string[] {
  return selectedPorts.filter((port) => availablePorts.includes(port));
}
