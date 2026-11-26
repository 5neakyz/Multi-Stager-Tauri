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
  // Create an array of 21*21 cells
  let cells = Array.from({ length: size * size }, (_, i) => i);

  const lit = '#646778';
  const unlit = '#1e1f24';
  const unlitGreen = '#1e1f24';
  const litGreen = '#a4cb16';

  function cellClass(i: number) {
    const row = Math.floor(i / size);
    const col = i % size;
    if (row === 0 || row === size - 1 || col === 0 || col === size - 1) {
      return lit;
    }
    if ((row + col) % 8 === 0) {
      return litGreen;
    }

    return unlit;
  }

  function bitmapCircle(i: number) {
    const x = Math.floor(i / size);
    const y = i % size;
    const centerX = Math.floor(size / 2);
    const centerY = Math.floor(size / 2);
    const radius = size / 2 - 1;
    const distance = Math.sqrt((x - centerX) ** 2 + (y - centerY) ** 2);
    // colour edge of circle green
    if (distance > radius -1 && distance < radius) {
      return litGreen;
    }
    // colour inside of circle light grey
    if (distance <= radius) {
      return lit;
    }
    // colour outside of circle grey
    return unlit;
  }

  function bitmapMoth(i: number) {
    const x = Math.floor(i / size);
    const y = i % size;
    if (x === 0 || x === size - 1 || y === 0 || y === size - 1) {
      return lit;
    }
    if ((x + y) % 8 === 0) {
      return litGreen;
    }

    return unlit;
  }

</script>

<main class="main">
  <div class="grid">

    {#each cells as cell, i}
      <div class="cell" style="background-color:{bitmapCircle(cell)};"></div>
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

  }

  .lit {
    background: #646778;
  }
  .unlit {
    background: #1e1f24;
  }
</style>


