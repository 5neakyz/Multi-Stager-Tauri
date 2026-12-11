<script lang="ts">
  // Maintenance commands (P-20) from the Rust command table, with confirmation
  // for destructive ones (N-9). Sent to every connected device that is not
  // staging — the same targets the Python app used.
  import { api } from '$lib/api';
  import { app } from '$lib/state/app.svelte';
  import { confirm } from '$lib/state/ui.svelte';
  import type { CommandView } from '$lib/types';

  const cmds = $derived(app.commands.filter((c) => c.group === 'maintenance'));
  const quick = $derived(app.commands.filter((c) => c.group === 'quick'));
  const targets = $derived(app.devices.filter((d) => d.state !== 'staging' && d.state !== 'error'));

  async function send(c: CommandView) {
    if (c.destructive) {
      const ok = await confirm({
        title: `${c.label} on ${targets.length} device(s)?`,
        message: `Sends ${c.keys} to: ${targets.map((d) => d.port).join(', ')}`,
        detail: c.description,
        confirmLabel: c.label,
        danger: true,
      });
      if (!ok) return;
    }
    api.runCommand(c.id);
  }
</script>

<div class="view-title"><span>Maintenance</span></div>

<div class="body">
  <div class="targets">
    <span class="muted">Targets:</span>
    {#each targets as d (d.port)}
      <span class="badge"><span class="dot {d.state}"></span>&nbsp;{d.port}</span>
    {:else}
      <span class="dim">no idle connected devices — connect in Setup</span>
    {/each}
  </div>

  <h3 class="pane-header">Device maintenance</h3>
  <div class="cards">
    {#each cmds as c (c.id)}
      <button class="card" disabled={!targets.length} onclick={() => send(c)}>
        <div class="title">
          {#if c.destructive}<i class="codicon codicon-warning v-warn"></i>{/if}
          {c.label}
        </div>
        <code class="keys">{c.keys}</code>
        <div class="desc muted">{c.description}</div>
      </button>
    {/each}
  </div>

  <h3 class="pane-header">Screens</h3>
  <div class="cards">
    {#each quick as c (c.id)}
      <button class="card" disabled={!targets.length} onclick={() => send(c)}>
        <div class="title">{c.label}</div>
        <code class="keys">{c.keys}</code>
        <div class="desc muted">{c.description}</div>
      </button>
    {/each}
  </div>
</div>

<style>
  .body {
    flex: 1;
    overflow: auto;
    padding: 0 20px 20px;
    border-top: 1px solid var(--border);
  }
  .targets {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    padding: 12px 0;
  }
  h3.pane-header {
    margin: 10px 0 6px;
    padding-left: 0;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 8px;
  }
  .card {
    text-align: left;
    padding: 10px 12px;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    border-radius: 4px;
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .card:hover:not(:disabled) {
    border-color: var(--focus);
    background: var(--bg-hover);
  }
  .card:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .title {
    font-weight: 600;
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--fg-strong);
  }
  .keys {
    font-size: 12px;
    color: var(--info);
  }
  .desc {
    font-size: 12px;
  }
</style>
