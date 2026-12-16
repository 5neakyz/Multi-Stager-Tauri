<script lang="ts">
  // Logs → App (P-22, P-27). Live (the current multi-stager.log): the Rust
  // ring buffer, streamed via log://entry, like VS Code's Output panel (level
  // filter, text filter, follow tail). Or an older file (.log.1, .log.2) from disk.
  import { tick } from 'svelte';
  import { api } from '$lib/api';
  import LogFilePicker from '$lib/components/LogFilePicker.svelte';
  import LogFileView from '$lib/components/LogFileView.svelte';
  import { app } from '$lib/state/app.svelte';
  import { confirm, ui } from '$lib/state/ui.svelte';
  import type { LogFile } from '$lib/types';

  let files = $state<LogFile[]>([]);

  const MAX_RENDER = 2000;
  let scroller = $state<HTMLDivElement>();

  const filtered = $derived.by(() => {
    const q = ui.logSearch.trim().toLowerCase();
    const list = app.logs.filter(
      (l) =>
        (ui.logLevel === 'all' || l.level === ui.logLevel) &&
        (!q || l.message.toLowerCase().includes(q) || l.source.toLowerCase().includes(q)),
    );
    return list.length > MAX_RENDER ? list.slice(list.length - MAX_RENDER) : list;
  });

  // Follow the tail when new lines arrive (and on mount).
  $effect(() => {
    void filtered.length;
    if (ui.logFollow) tick().then(() => scroller && (scroller.scrollTop = scroller.scrollHeight));
  });

  function onScroll() {
    if (!scroller) return;
    const atBottom = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 30;
    if (ui.logFollow !== atBottom) ui.logFollow = atBottom;
  }

  async function clear() {
    const ok = await confirm({
      title: 'Clear the log?',
      message: 'Clears the log view and truncates the log file.',
      confirmLabel: 'Clear',
    });
    if (ok) api.clearLogs();
  }

  const icon: Record<string, string> = {
    info: 'codicon-info',
    warn: 'codicon-warning',
    error: 'codicon-error',
    input: 'codicon-keyboard',
  };
</script>

{#snippet picker()}
  <LogFilePicker kind="app" bind:selected={ui.logFile.app.file} bind:files />
{/snippet}

{#if ui.logFile.app.file !== 'live'}
  <LogFileView kind="app" {files} view={ui.logFile.app} left={picker} />
{:else}
<div class="toolbar">
  <div class="log-col bar">
  {@render picker()}
  <span class="spacer"></span>
  <select class="input" bind:value={ui.logLevel} title="Level">
    <option value="all">All</option>
    <option value="info">Info</option>
    <option value="warn">Warnings</option>
    <option value="error">Errors</option>
    <option value="input">Keyboard input</option>
  </select>
  <input class="input search" placeholder="Filter" bind:value={ui.logSearch} />
  <button
    class="icon-btn"
    class:active={ui.logFollow}
    title="Follow new lines"
    aria-label="Follow"
    onclick={() => (ui.logFollow = !ui.logFollow)}
  >
    <i class="codicon codicon-fold-down"></i>
  </button>
  <button class="icon-btn" title="Open log file" aria-label="Open log file" onclick={() => api.openPath('log')}>
    <i class="codicon codicon-go-to-file"></i>
  </button>
  <button class="icon-btn" title="Clear log" aria-label="Clear log" onclick={clear}>
    <i class="codicon codicon-clear-all"></i>
  </button>
  </div>
</div>

<div class="log mono selectable" bind:this={scroller} onscroll={onScroll}>
  <div class="log-col">
  {#each filtered as l (l.seq)}
    <div class="line lvl-{l.level}">
      <span class="time">{l.time}</span>
      <i class="codicon {icon[l.level]} lvl"></i>
      <span class="src">[{l.source}]</span>
      <span class="msg">{l.message}</span>
    </div>
  {:else}
    <div class="dim pad">No log lines{ui.logSearch || ui.logLevel !== 'all' ? ' match the filter' : ''}.</div>
  {/each}
  </div>
</div>
{/if}

<style>
  .toolbar {
    padding: 6px 16px;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .spacer {
    flex: 1;
  }
  .search {
    width: 200px;
    text-transform: none;
  }
  select.input {
    text-transform: none;
    letter-spacing: normal;
  }
  .log {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 4px 0;
    border-top: 1px solid var(--border);
    background: var(--bg-panel);
    font-size: 12px;
    line-height: 18px;
  }
  .line {
    display: flex;
    gap: 8px;
    padding: 0 16px;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .line:hover {
    background: var(--bg-hover);
  }
  .time {
    color: var(--fg-dim);
    flex-shrink: 0;
  }
  .lvl {
    font-size: 13px !important;
    margin-top: 2px;
    color: var(--info);
    flex-shrink: 0;
  }
  .lvl-warn .lvl,
  .lvl-warn .msg {
    color: var(--warn-fg);
  }
  .lvl-error .lvl,
  .lvl-error .msg {
    color: var(--fail-fg);
  }
  .lvl-input .lvl {
    color: var(--fg-muted);
  }
  .src {
    color: var(--fg-muted);
    flex-shrink: 0;
  }
  .pad {
    padding: 8px 16px;
  }
</style>
