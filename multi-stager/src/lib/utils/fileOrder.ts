import { invoke } from '@tauri-apps/api/core';
import type { FileTileId } from '$lib/stores/stagerConfig';

export async function saveFileOrder(fileOrder: FileTileId[]): Promise<void> {
  await invoke('set_file_order', { fileOrder });
}
