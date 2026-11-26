<script lang="ts">
  import { open } from '@tauri-apps/plugin-dialog';
  import { saveFileSelection } from '$lib/utils/fileSelection';
  import type { FileTileId } from '$lib/stores/stagerConfig';

  export let id: FileTileId;
  export let title = "PLACEHOLDER";
  export let selectedPath = '';
  export let enabled = false;
  export let position = 1;
  export let total = 1;
  export let onMoveUp: () => void = () => {};
  export let onMoveDown: () => void = () => {};
  let fileInput: HTMLInputElement;
  let saving = false;
  let saveError = '';

  async function persistSelection(path: string, nextEnabled = enabled) {
    if (saving) return;

    saving = true;
    saveError = '';
    try {
      await saveFileSelection(id, path, nextEnabled);
      selectedPath = path;
      enabled = nextEnabled;
    } catch (error) {
      saveError = `Unable to save ${title} selection: ${error instanceof Error ? error.message : String(error)}`;
    } finally {
      saving = false;
    }
  }

  async function openFilePicker() {
    try {
      const path = await open({ multiple: false });
      const selectedFile = Array.isArray(path) ? path[0] : path;
      if (selectedFile) await persistSelection(selectedFile);
    } catch (error) {
      console.error(`Unable to open the ${title} file picker:`, error);
      fileInput && fileInput.click();
    }
  }

  async function onFileChange(event: Event) {
    const target = event.target as HTMLInputElement;
    const file = target.files?.[0];
    if (file) await persistSelection(file.name);
    target.value = '';
  }

  async function onEnabledChange(event: Event) {
    const checkbox = event.currentTarget as HTMLInputElement;
    await persistSelection(selectedPath, checkbox.checked);
  }

  async function clearSelection() {
    if (fileInput) fileInput.value = '';
    await persistSelection('');
  }
</script>

<div class="file-selection">
  <div class="label-group">
    <div class="move-controls">
      <button type="button" on:click={onMoveUp} disabled={position === 1} aria-label={`Move ${title} up`}>
        <svg xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 24 24" stroke-width="1.5" stroke="currentColor" aria-hidden="true">
          <path stroke-linecap="round" stroke-linejoin="round" d="m4.5 15.75 7.5-7.5 7.5 7.5" />
        </svg>
      </button>
      <button type="button" on:click={onMoveDown} disabled={position === total} aria-label={`Move ${title} down`}>
        <svg xmlns="http://www.w3.org/2000/svg" fill="none" viewBox="0 0 24 24" stroke-width="1.5" stroke="currentColor" aria-hidden="true">
          <path stroke-linecap="round" stroke-linejoin="round" d="m19.5 8.25-7.5 7.5-7.5-7.5" />
        </svg>
      </button>
    </div>
    <span class="position" aria-label={`Position ${position}`}>{position}</span>
    <div class="title-options">
      <div class="title">{title}</div>
      <label class="push-option">
        <input type="checkbox" checked={enabled} disabled={saving} on:change={onEnabledChange} />
        Push
      </label>
    </div>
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

    <button type="button" on:click={openFilePicker} disabled={saving}>Choose file</button>
    <button type="button" on:click={clearSelection} aria-label={`Clear ${title} file`} disabled={saving}>Clear</button>

    <div class="selected">{selectedPath ? selectedPath : 'No file chosen'}</div>
  </div>
  {#if saveError}
    <p class="save-error" role="alert">{saveError}</p>
  {/if}
</div>

<style>
  .file-selection {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    margin: 0.5rem;
    padding: 0.75rem;
    border: 1px solid var(--border);
    border-radius: 8px;
    gap: 0.65rem;
  }

  .label-group {
    display: grid;
    grid-template-columns: 2.25rem 2.25rem minmax(0, 1fr);
    align-items: center;
    column-gap: 0.75rem;
    min-width: 0;
  }

  .title-options {
    display: flex;
    align-items: center;
    justify-self: start;
    gap: 1rem;
    min-width: 0;
  }

  .move-controls {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 0.15rem;
  }

  .move-controls button {
    display: grid;
    width: 2.25rem;
    height: 1.4rem;
    padding: 0;
    place-items: center;
  }

  .move-controls svg {
    width: 1rem;
    height: 1rem;
  }

  .position {
    display: grid;
    flex: 0 0 2rem;
    height: 2rem;
    place-items: center;
    border: 1px solid var(--btn-border);
    border-radius: 50%;
    background: var(--btn-bg);
    color: var(--btn-text);
    font-weight: 700;
  }

  .title {
    min-width: 0;
    max-width: 16rem;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .push-option {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    white-space: nowrap;
    font-weight: 600;
    flex: 0 0 auto;
    cursor: pointer;
  }

  .push-option input {
    appearance: none;
    display: grid;
    width: 1.2rem;
    height: 1.2rem;
    margin: 0;
    place-content: center;
    border: 1px solid var(--btn-border);
    border-radius: 0.35rem;
    background: var(--btn-bg);
    cursor: pointer;
    transition: background-color 0.15s ease, border-color 0.15s ease, box-shadow 0.15s ease;
  }

  .push-option input::before {
    content: "";
    width: 0.55rem;
    height: 0.3rem;
    border: solid var(--link);
    border-width: 0 0 2px 2px;
    transform: translateY(-0.08rem) rotate(-45deg) scale(0);
    transition: transform 0.12s ease;
  }

  .push-option input:checked {
    border-color: var(--link);
    background: var(--btn-hover-bg);
  }

  .push-option input:checked::before {
    transform: translateY(-0.08rem) rotate(-45deg) scale(1);
  }

  .push-option input:focus-visible {
    outline: 2px solid var(--link);
    outline-offset: 2px;
  }

  .push-option:hover input:not(:checked) {
    border-color: var(--link);
    background: var(--btn-hover-bg);
  }

  .controls {
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr);
    align-items: center;
    gap: 0.5rem;
    min-width: 0;
  }

  .selected {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .save-error {
    margin: 0;
    color: #b91c1c;
    font-size: 0.875rem;
  }

  @media (max-width: 480px) {
    .label-group {
      grid-template-columns: 2.25rem 2.25rem minmax(0, 1fr);
    }

    .controls {
      grid-template-columns: auto auto;
    }

    .selected {
      grid-column: 1 / -1;
    }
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
