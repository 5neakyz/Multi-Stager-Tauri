<script lang="ts">
  import { onMount } from 'svelte';
  import Container from "$lib/components/Container.svelte";
  import FileSelection from "$lib/components/FileSelection.svelte";
  import PortSelection from '$lib/components/PortSelection.svelte';
  import { loadStagerConfig, saveStagerConfig, stagerConfig } from '$lib/stores/stagerConfig';

  onMount(async () => {
    await loadStagerConfig();
  });

  $: selectedPaths = [
    stagerConfig.certificatePath,
    stagerConfig.firmwarePath,
    stagerConfig.personalityPath,
    stagerConfig.BLEPath,
  ].filter(Boolean);

  $: if (stagerConfig) {
    saveStagerConfig();
  }
</script>

<main class="main">
  <Container>
    <PortSelection bind:selectedPorts={stagerConfig.selectedPorts} />
  </Container>

  <Container>
    <FileSelection bind:selectedPath={stagerConfig.certificatePath} title="Certificate" />
    <FileSelection bind:selectedPath={stagerConfig.firmwarePath} title="Firmware" />
    <FileSelection bind:selectedPath={stagerConfig.personalityPath} title="Personality" />
    <FileSelection bind:selectedPath={stagerConfig.BLEPath} title="BLE" />
  </Container>

  <Container>
    <div class="checkbox-group">
      <h3>Options</h3>
      <label class="p-2"><input type="checkbox" bind:checked={stagerConfig.pushCertificate} /> Push Certificate</label>
      <label class="p-2"><input type="checkbox" bind:checked={stagerConfig.pushFirmware} /> Push Firmware</label>
      <label class="p-2"><input type="checkbox" bind:checked={stagerConfig.pushPersonality} /> Push Personality</label>
      <label class="p-2"><input type="checkbox" bind:checked={stagerConfig.pushBLE} /> Push BLE</label>
    </div>
  </Container>

  <Container>
    <h3>Selected Paths</h3>
    <ul>
      {#each selectedPaths as path}
        <li>{path}</li>
      {/each}
    </ul>
  </Container>
</main>

<style>
  .checkbox-group {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
  }
</style>


