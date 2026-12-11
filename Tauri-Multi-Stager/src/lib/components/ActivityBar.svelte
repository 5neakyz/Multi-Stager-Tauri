<script lang="ts">
  // VS Code Activity Bar: icon per view, active indicator on the left edge,
  // badges for counts. Selecting a view is a Rust settings change.
  import { api } from '$lib/api';
  import { app } from '$lib/state/app.svelte';

  type Item = { id: string; icon: string; title: string; badge?: () => number | string | null };

  const top: Item[] = [
    {
      id: 'devices',
      icon: 'codicon-terminal',
      title: 'Devices',
      badge: () => app.devices.length || null,
    },
    {
      id: 'setup',
      icon: 'codicon-plug',
      title: 'Setup — ports & staging steps',
      badge: () => app.steps.filter((s) => s.enabled).length || null,
    },
    { id: 'maintenance', icon: 'codicon-tools', title: 'Maintenance' },
    {
      id: 'tracker',
      icon: 'codicon-table',
      title: 'Tracker',
      badge: () => app.tracker.length || null,
    },
    { id: 'logs', icon: 'codicon-output', title: 'Logs' },
  ];
  const bottom: Item[] = [
    { id: 'help', icon: 'codicon-question', title: 'Help' },
    { id: 'settings', icon: 'codicon-settings-gear', title: 'Settings' },
  ];

  const active = $derived(app.settings.activeView);

  function select(id: string) {
    if (id !== active) api.updateSettings({ activeView: id });
  }
</script>

{#snippet item(it: Item)}
  {@const b = it.badge?.()}
  <button
    class="item"
    class:active={active === it.id}
    title={it.title}
    aria-label={it.title}
    onclick={() => select(it.id)}
  >
    <i class="codicon {it.icon}"></i>
    {#if b}<span class="badge">{b}</span>{/if}
  </button>
{/snippet}

<nav class="activitybar">
  <div class="group">
    {#each top as it (it.id)}{@render item(it)}{/each}
  </div>
  <div class="group">
    {#each bottom as it (it.id)}{@render item(it)}{/each}
  </div>
</nav>

<style>
  .activitybar {
    width: 48px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    background: var(--bg-activity);
    border-right: 1px solid var(--border);
  }
  .item {
    position: relative;
    width: 48px;
    height: 48px;
    display: flex;
    align-items: center;
    justify-content: center;
    border: none;
    background: transparent;
    color: var(--fg-activity);
    cursor: pointer;
  }
  .item .codicon {
    font-size: 24px !important;
  }
  .item:hover,
  .item.active {
    color: var(--fg-activity-active);
  }
  .item.active::before {
    content: '';
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 2px;
    background: var(--accent);
  }
  .item:focus-visible {
    outline: 1px solid var(--focus);
    outline-offset: -1px;
  }
  .item .badge {
    position: absolute;
    right: 5px;
    bottom: 7px;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    justify-content: center;
    font-size: 9px;
    font-weight: 600;
    background: var(--accent);
    color: #fff;
  }
</style>
