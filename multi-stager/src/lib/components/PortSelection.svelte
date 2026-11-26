<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { availablePortsStore, refreshAvailablePorts } from '$lib/utils/ports';
  import { loadSelectedPorts, saveSelectedPorts } from '$lib/utils/selectedPorts';

  let availablePorts: string[] = [];
  export let selectedPorts: string[] = [];
  let portsLoading = true;
  let portsError = '';
  let selectionError = '';
  let selectionLoading = true;
  let savingSelection = false;
  $: unavailableSelectedPorts = selectedPorts.filter((port) => !availablePorts.includes(port));

  const unsubscribe = availablePortsStore.subscribe((state) => {
    availablePorts = state.ports;
    portsLoading = state.loading;
    portsError = state.error ?? '';

  });

  onDestroy(unsubscribe);

  onMount(async () => {
    try {
      selectedPorts = await loadSelectedPorts();
    } catch (error) {
      selectionError = `Unable to load saved COM port selections: ${error instanceof Error ? error.message : String(error)}`;
    } finally {
      selectionLoading = false;
    }
  });

  async function loadPorts() {
    await refreshAvailablePorts(true);
  }

  async function togglePort(port: string) {
    const nextSelection = selectedPorts.includes(port)
      ? selectedPorts.filter((selectedPort) => selectedPort !== port)
      : [...selectedPorts, port];

    savingSelection = true;
    selectionError = '';
    try {
      await saveSelectedPorts(nextSelection);
      selectedPorts = nextSelection;
    } catch (error) {
      selectionError = `Unable to save COM port selections: ${error instanceof Error ? error.message : String(error)}`;
    } finally {
      savingSelection = false;
    }
  }
</script>

<div class="port-selection">
  <label for="port-selection">COM PORT SELECTION</label>

  <ul class="port-list" id="port-selection">
    {#if portsLoading}
      <li>Loading available ports...</li>
    {:else if portsError}
      <li class="error">Error loading ports: {portsError} <button on:click={loadPorts}>Retry</button></li>
    {:else if availablePorts.length === 0}
      <li>No COM ports found. <button on:click={loadPorts}>Refresh</button></li>
    {:else}
      {#each availablePorts as port}
        <li class="py-1">
          <button
            type="button"
            class:selected={selectedPorts.includes(port)}
            disabled={selectionLoading || savingSelection}
            on:click={() => togglePort(port)}
          >{port}</button>
        </li>
      {/each}
    {/if}
  </ul>

  {#if selectionLoading}
    <p class="selection-summary">Loading saved selections...</p>
  {:else}
    <p class="selection-summary">
      {selectedPorts.length} port{selectedPorts.length === 1 ? '' : 's'} selected
    </p>
  {/if}
  {#if unavailableSelectedPorts.length > 0}
    <p class="selection-summary">
      Saved but not currently connected: {unavailableSelectedPorts.join(', ')}
    </p>
  {/if}
  {#if selectionError}
    <p class="error" role="alert">{selectionError}</p>
  {/if}
  <button type="button" on:click={loadPorts}>Refresh Ports</button>
</div>

<style>
  .port-selection {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }

  .port-list {
    display: flex;
    flex-direction: row;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin: 0.25rem 0;
    padding: 0;
    list-style: none;
  }

  label {
    font-weight: 600;
  }

  .port-list li {
    padding: 0;
  }

  .selection-summary {
    margin: 0;
    font-size: 0.875rem;
    color: #666;
  }

  .port-selection > button {
    align-self: flex-start;
    width: fit-content;
  }

  .port-list button.selected {
    background: var(--bg-lit);
  }

  .error {
    color: #b91c1c;
  }
</style>
