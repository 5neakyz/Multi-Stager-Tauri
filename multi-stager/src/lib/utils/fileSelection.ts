import { invoke } from '@tauri-apps/api/core';
import type { FileTileId } from '$lib/stores/stagerConfig';

export async function saveFileSelection(
  fileType: FileTileId,
  path: string,
  enabled: boolean
): Promise<void> {
  await invoke('set_file_selection', { fileType, path, enabled });
}
