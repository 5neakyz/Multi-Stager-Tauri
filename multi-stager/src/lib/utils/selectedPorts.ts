import { invoke } from '@tauri-apps/api/core';

export async function loadSelectedPorts(): Promise<string[]> {
  return await invoke<string[]>('get_selected_ports');
}

export async function saveSelectedPorts(selectedPorts: string[]): Promise<void> {
  await invoke('set_selected_ports', { selectedPorts });
}
