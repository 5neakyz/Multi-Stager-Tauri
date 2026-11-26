<script lang="ts">
  import { theme, themes } from '$lib/stores/theme';
  import Container from '$lib/components/Container.svelte';

  const themeOptions = Object.entries(themes).map(([value, meta]) => ({
    value,
    label: meta.label
  }));
</script>

<main class="main">
  <Container padding="1rem" margin="1rem" borderColor="var(--border, #e5e7eb)" radius="8px" shadow="none">
    <h2>Theme Settings</h2>
    <div class="theme-selector">
      <label for="theme">Select Theme:</label>
      <select id="theme" bind:value={$theme}>
        {#each themeOptions as option}
          <option value={option.value}>{option.label}</option>
        {/each}
      </select>
    </div>
  </Container>

  <Container padding="1rem" margin="1rem" borderColor="var(--border, #e5e7eb)" radius="8px" shadow="none">
    <h2>Logs</h2>
    <p>Log settings can be configured here.</p>
  </Container>
</main>

<style>
.main {
  padding: 1rem;
}

.theme-selector {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  margin-top: 0.75rem;
}

label {
  margin-right: 0.5rem;
}

</style>


