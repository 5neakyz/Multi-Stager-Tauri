<script lang="ts">
  // Logs view: choose which of a log's files to show. "Live" is the current
  // file (`name.log`), kept up to date as it is written; `.log.1` and
  // `.log.2` are the older ones. The list is refreshed every few seconds, so
  // a rotation shows up on its own.
  import { onDestroy } from 'svelte';
  import { api } from '$lib/api';
  import { bytes } from '$lib/format';
  import type { LogFile, LogKind } from '$lib/types';

  const LIST_POLL_MS = 5000;

  let {
    kind,
    selected = $bindable(),
    files = $bindable([]),
  }: {
    kind: LogKind;
    /** 'live' (the current `.log`) or an older file's name. */
    selected: string;
    files?: LogFile[];
  } = $props();

  const current = $derived(files.find((f) => f.index === 0) ?? null);
  const older = $derived(files.filter((f) => f.index > 0));

  async function load() {
    const list = await api.listLogFiles(kind);
    if (!list) return;
    files = list;
    // The chosen file is gone (rotated away): back to Live.
    if (selected !== 'live' && !list.some((f) => f.name === selected && f.index > 0)) selected = 'live';
  }

  load();
  const timer = setInterval(load, LIST_POLL_MS);
  onDestroy(() => clearInterval(timer));

  const suffix = (f: LogFile) => (f.index === 0 ? '.log' : `.log.${f.index}`);
  const when = (ms: number) =>
    new Date(ms).toLocaleString([], { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit' });
</script>

<div class="seg" role="group" aria-label="Log file">
  <button
    class:active={selected === 'live'}
    title={current
      ? `${current.name} · ${bytes(current.size)} · last written ${new Date(current.modified).toLocaleString()}`
      : 'The current log file (not written yet)'}
    onclick={() => (selected = 'live')}
  >
    <i class="codicon codicon-pulse"></i> Live
    {#if current}<span class="when">{when(current.modified)}</span>{/if}
    {#if current?.live}<span class="dot" title="Being written"></span>{/if}
  </button>
  {#each older as f (f.name)}
    <button
      class:active={selected === f.name}
      title="{f.name} · {bytes(f.size)} · last written {new Date(f.modified).toLocaleString()}"
      onclick={() => (selected = f.name)}
    >
      <span class="mono">{suffix(f)}</span>
      <span class="when">{when(f.modified)}</span>
    </button>
  {/each}
</div>

<style>
  .seg {
    display: inline-flex;
    border: 1px solid var(--border);
    border-radius: 4px;
    overflow: hidden;
    flex-shrink: 0;
  }
  button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 10px;
    border: none;
    border-left: 1px solid var(--border);
    background: transparent;
    color: var(--fg-muted);
    font-size: 12px;
    cursor: pointer;
    white-space: nowrap;
  }
  button:first-child {
    border-left: none;
  }
  button:hover {
    background: var(--bg-hover);
    color: var(--fg);
  }
  button.active {
    background: var(--bg-hover);
    color: var(--fg-strong);
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .when {
    font-size: 11px;
    color: var(--fg-dim);
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--pass);
  }
</style>
