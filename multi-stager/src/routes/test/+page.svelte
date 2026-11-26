<script lang="ts">
  import Container from "$lib/components/Container.svelte";
  import { selectionState } from '$lib/state/state.svelte';

  let options = ['Option 1', 'Option 2', 'Option 3'];
  let selectedOption = new selectionState();
</script>

<Container>
  <h1>Test Page</h1>
  <p>This is a test page for the Multi-Stager Tauri App.</p>
  <select value={selectedOption.value} onchange={(event) => selectedOption.setValue(event.currentTarget.value)}>
    <option value="" disabled>Select an option</option>
    {#each options as option}
      <option value={option}>{option}</option>
    {/each}
  </select>
  <p>Selected Option: {selectedOption.value}</p>
</Container>

<style>

</style>


