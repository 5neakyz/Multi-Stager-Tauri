<script>
  import { createEventDispatcher } from 'svelte';
  const dispatch = createEventDispatcher();

  export let items = [
    { label: 'Home', action: 'home' },
    { label: 'About', action: 'about' },
    { label: 'Contact', action: 'contact' }
  ];

  export let active = items[0]?.action;

  const selectItem = (item) => {
    active = item.action;
    dispatch('select', { item });
  };
</script>

<nav class="menu">
  <ul>
    {#each items as item}
      <li class:selected={item.action === active}>
        <button type="button" on:click={() => selectItem(item)}>
          {item.label}
        </button>
      </li>
    {/each}
  </ul>
</nav>

<style>
  .menu ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    gap: 0.5rem;
  }

  .menu button {
    border: none;
    background: transparent;
    padding: 0.5rem 1rem;
    cursor: pointer;
    border-radius: 4px;
    transition: background 0.15s ease;
  }

  .menu li.selected button {
    background: #007acc;
    color: #fff;
  }

  .menu button:hover {
    background: rgba(0, 0, 0, 0.05);
  }
</style>
