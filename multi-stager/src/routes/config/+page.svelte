<script lang="ts">
  import { onMount } from 'svelte';
  import Container from "$lib/components/Container.svelte";
  import FileSelection from "$lib/components/FileSelection.svelte";
  import PortSelection from '$lib/components/PortSelection.svelte';
  import { loadStagerConfig, stagerConfig, type FileTileId } from '$lib/stores/stagerConfig';
  import { saveFileOrder } from '$lib/utils/fileOrder';

  const fileTiles = [
    { id: 'certificate', title: 'Certificate', path: 'certificatePath', push: 'pushCertificate' },
    { id: 'firmware', title: 'Firmware', path: 'firmwarePath', push: 'pushFirmware' },
    { id: 'personality', title: 'Personality', path: 'personalityPath', push: 'pushPersonality' },
    { id: 'ble', title: 'BLE', path: 'BLEPath', push: 'pushBLE' }
  ] as const;

  let fileOrder: FileTileId[] = [...stagerConfig.fileOrder];
  let fileOrderError = '';
  let savingFileOrder = false;
  onMount(async () => {
    await loadStagerConfig();
    fileOrder = [...stagerConfig.fileOrder];
  });

  $: orderedTiles = fileOrder
    .map((id) => fileTiles.find((tile) => tile.id === id))
    .filter((tile) => tile !== undefined);

  $: selectedPaths = orderedTiles
    .map((tile) => stagerConfig[tile.path])
    .filter(Boolean);

  async function moveFile(id: FileTileId, offset: number) {
    const order = [...fileOrder];
    const index = order.indexOf(id);
    const targetIndex = index + offset;
    if (index === -1 || targetIndex < 0 || targetIndex >= order.length || savingFileOrder) return;

    [order[index], order[targetIndex]] = [order[targetIndex], order[index]];
    savingFileOrder = true;
    fileOrderError = '';
    try {
      await saveFileOrder(order);
      fileOrder = order;
      stagerConfig.fileOrder = order;
    } catch (error) {
      fileOrderError = `Unable to save file order: ${error instanceof Error ? error.message : String(error)}`;
    } finally {
      savingFileOrder = false;
    }
  }
</script>

<main class="main">
  <Container>
    <PortSelection bind:selectedPorts={stagerConfig.selectedPorts} />
  </Container>

  <Container>
    {#each orderedTiles as tile, index (tile.id)}
      <FileSelection
        id={tile.id}
        bind:selectedPath={stagerConfig[tile.path]}
        bind:enabled={stagerConfig[tile.push]}
        title={tile.title}
        position={index + 1}
        total={orderedTiles.length}
        onMoveUp={() => moveFile(tile.id, -1)}
        onMoveDown={() => moveFile(tile.id, 1)}
      />
    {/each}
    {#if fileOrderError}
      <p class="error" role="alert">{fileOrderError}</p>
    {/if}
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
  .error {
    color: #b91c1c;
  }
</style>
