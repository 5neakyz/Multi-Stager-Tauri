<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";

  let name = $state("");
  let greetMsg = $state("");

  async function greet(event: Event) {
    event.preventDefault();
    // Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
    greetMsg = await invoke("greet", { name });
  }

  const size = 21;
  // Create an array of 21*21 cells with click state
  let cells = $state(Array.from({ length: size * size }, (_, i) => ({ id: i, clicked: false })));

  const lit = '#646778';
  const unlit = '#1e1f24';
  const unlitGreen = '#1e1f24';
  const litGreen = '#a4cb16';

</script>

<main class="main">
  <div class="grid">

    {#each cells as cell}
      <button
        type="button"
        class="cell"
        style="background-color: {cell.clicked ? '#646778' : '#1e1f24'};"
        onclick={() => (cell.clicked = !cell.clicked)}
        aria-label={`Toggle cell ${cell.id}`}
        title={`Toggle cell ${cell.id}`}
      ></button>
    {/each}
  </div>
</main>

<style>
.main {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: 1rem;
  max-width: 100vw;
  min-height: 100vh;
  background-color: #131316
}
	.grid {
		display: grid;
    grid-template-columns: repeat(21, 1fr);
		gap: 3px;
    
	}

  .cell {
    width: 20px;
    aspect-ratio: 1;
    border-radius: 5px;
    appearance: none;
    border: none;
    padding: 0;
    cursor: pointer;
    transition: transform 0.15s ease, box-shadow 0.15s ease;
  }

  .cell:focus-visible {
    outline: 2px solid rgba(164, 203, 22, 0.9);
    outline-offset: 2px;
  }

  .lit {
    background: #646778;
  }
  .unlit {
    background: #1e1f24;
  }
</style>


