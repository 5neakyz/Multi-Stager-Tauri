<script lang="ts">
  import { onDestroy } from 'svelte';
  import { availablePortsStore, keepValidSelections, refreshAvailablePorts } from '$lib/utils/ports';

  let availablePorts: string[] = [];
  export let selectedPorts: string[] = [];
  let portsLoading = true;
  let portsError = '';

  const unsubscribe = availablePortsStore.subscribe((state) => {
    availablePorts = state.ports;
    portsLoading = state.loading;
    portsError = state.error ?? '';

    if (state.initialized) {
      selectedPorts = keepValidSelections(selectedPorts, availablePorts);
    }
  });

  onDestroy(unsubscribe);

  async function loadPorts() {
    await refreshAvailablePorts(true);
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
          <button type="button" class:selected={selectedPorts.includes(port)} on:click={() => {
            const idx = selectedPorts.indexOf(port);
            if (idx === -1) selectedPorts = [...selectedPorts, port];
            else selectedPorts = selectedPorts.filter((p) => p !== port);
          }}>{port}</button>
        </li>
      {/each}
    {/if}
  </ul>

    <p class="selection-summary">
      {selectedPorts.length} port{selectedPorts.length === 1 ? '' : 's'} selected
    </p>
    <button type="button" on:click={loadPorts}>Refresh Ports</button>
</div>

<style>
  .port-selection {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }

  label {
    font-weight: 600;
  }

  select {
    min-height: 7rem;
    padding: 0.5rem;
    border: 1px solid #ccc;
    border-radius: 0.375rem;
  }

  .selection-summary {
    margin: 0;
    font-size: 0.875rem;
    color: #666;
  }


  .port-list button.selected {
    background:var(--bg-lit);
  }

  .port-list .error {
    color: #b91c1c;
  }
</style>
