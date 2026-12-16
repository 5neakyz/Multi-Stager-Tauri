<script lang="ts">
  // VS Code Activity Bar: icon per view, active indicator on the left edge.
  // Selecting a view is a Rust settings change.
  import { api } from '$lib/api';
  import { app } from '$lib/state/app.svelte';

  type Item = { id: string; icon: string; title: string };

  const maintenance: Item = { id: 'maintenance', icon: 'codicon-tools', title: 'Maintenance' };
  const logs: Item = { id: 'logs', icon: 'codicon-output', title: 'Logs' };
  // Database (tracker + DVR CSVs); its view id stays 'tracker'.
  const tracker: Item = { id: 'tracker', icon: 'codicon-database', title: 'Database' };
  // Maintenance, Database and Logs can be hidden in Settings → General. Logs
  // still shows while the dev log, DVR monitor or power supply is on (its Dev /
  // DVR monitor / Power tabs).
  const base = $derived<Item[]>([
    { id: 'devices', icon: 'codicon-terminal', title: 'Devices' },
    { id: 'setup', icon: 'codicon-plug', title: 'Setup — ports & staging steps' },
    ...(app.settings.showMaintenance ? [maintenance] : []),
    ...(app.settings.showTracker ? [tracker] : []),
    ...(app.settings.showLogs || app.settings.devLog || app.settings.dvrMonitor || app.settings.powerSupply
      ? [logs]
      : []),
  ]);
  const power: Item = { id: 'power', icon: 'codicon-zap', title: 'Power Supply' };
  const dvr: Item = { id: 'dvr', icon: 'codicon-device-camera-video', title: 'DVR Monitor' };
  // Dev-only views, shown while enabled in Settings → Dev.
  const top = $derived([
    ...base,
    ...(app.settings.powerSupply ? [power] : []),
    ...(app.settings.dvrMonitor ? [dvr] : []),
  ]);
  const bottom: Item[] = [
    { id: 'help', icon: 'codicon-question', title: 'Help' },
    { id: 'settings', icon: 'codicon-settings-gear', title: 'Settings' },
  ];

  // The old Dev Log view id now opens Logs → Dev.
  const active = $derived(app.settings.activeView === 'devlog' ? 'logs' : app.settings.activeView);

  function select(id: string) {
    if (id !== active) api.updateSettings({ activeView: id });
  }
</script>

{#snippet item(it: Item)}
  <button
    class="item"
    class:active={active === it.id}
    title={it.title}
    aria-label={it.title}
    onclick={() => select(it.id)}
  >
    <i class="codicon {it.icon}"></i>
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
</style>
