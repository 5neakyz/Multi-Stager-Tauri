<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';

  export let title = "PLACEHOLDER";
  export let selectedPath = '';
  let fileInput: HTMLInputElement;

  async function openFilePicker() {
    try {
      const path = await open({ multiple: false });
      if (Array.isArray(path)) selectedPath = path[0] ?? '';
      else selectedPath = path ?? '';
    } catch (e) {
      fileInput && fileInput.click();
    }
  }

  function onFileChange(event: Event) {
    const target = event.target as HTMLInputElement;
    const files = target.files;
    selectedPath = files && files.length ? files[0].name : '';
  }

  function clearSelection() {
    if (fileInput) fileInput.value = '';
    selectedPath = '';
  }
</script>

<div class="file-selection">
  <div class="label-group">
  <svg xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 24 24" stroke-width="1.5" stroke="currentColor" class="size-6">
  <path stroke-linecap="round" stroke-linejoin="round" d="m4.5 15.75 7.5-7.5 7.5 7.5" />
</svg>
<svg xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 24 24" stroke-width="1.5" stroke="currentColor" class="size-6">
  <path stroke-linecap="round" stroke-linejoin="round" d="m19.5 8.25-7.5 7.5-7.5-7.5" />
</svg>
    <div class="title">{title}</div>
  </div>

  <div class="controls">
    <!-- hidden file input fallback for browsers -->
    <input
      type="file"
      bind:this={fileInput}
      on:change={onFileChange}
      class="sr-only"
      aria-label="Choose file"
    />

    <button type="button" on:click={openFilePicker}>Choose file</button>
    <button type="button" on:click={clearSelection} aria-label="Clear" style="margin-left:8px">Clear</button>

    <div class="selected">{selectedPath ? selectedPath : 'No file chosen'}</div>
  </div>
</div>

<style>
  .file-selection {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    margin: 0.5rem;
    padding: 0.5rem;
    border: 1px solid var(--border);
    gap: 0.75rem;
  }

  .label-group {
    display: flex;
    align-items: center;
    min-width: 240px;
    gap: 0.5rem;
  }

  .title {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .controls {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    flex-wrap: wrap;
    flex: 1;
  }

  .selected {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }


  .sr-only {
    position: absolute !important;
    width: 1px !important;
    height: 1px !important;
    padding: 0 !important;
    margin: -1px !important;
    overflow: hidden !important;
    clip: rect(0, 0, 0, 0) !important;
    white-space: nowrap !important;
    border: 0 !important;
  }

</style>
