<script lang="ts">
  // Logs → Dev (Settings → Dev → Record dev log): one timeline of what the app
  // did (APP), what it sent to each unit (TX), what changed on each unit's
  // screen (RX — identical redraws are not recorded) and what was parsed from
  // it (PARSE). Live (the current multi-stager-dev.log): the Rust-side ring
  // buffer, as in Logs → App, once recording has started this launch. Before
  // that the current file still holds an earlier launch's recording (logs
  // rotate at their first write), so Live shows that file from disk. Older
  // files (.log.1, .log.2) are read from disk too.
  import { tick } from 'svelte';
  import { api } from '$lib/api';
  import LogFilePicker from '$lib/components/LogFilePicker.svelte';
  import LogFileView from '$lib/components/LogFileView.svelte';
  import { app } from '$lib/state/app.svelte';
  import { confirm, ui } from '$lib/state/ui.svelte';
  import type { DevLogEntry, LogFile } from '$lib/types';

  let files = $state<LogFile[]>([]);

  const MAX_RENDER = 1500;
  let scroller = $state<HTMLDivElement>();

  const sources = $derived([...new Set(app.devLogs.map((l) => l.source))].sort());

  const filtered = $derived.by(() => {
    const q = ui.devLogSearch.trim().toLowerCase();
    const list = app.devLogs.filter(
      (l) =>
        (ui.devLogKind === 'all' || l.kind === ui.devLogKind) &&
        (ui.devLogSource === 'all' || l.source === ui.devLogSource) &&
        (!q || l.message.toLowerCase().includes(q)),
    );
    return list.length > MAX_RENDER ? list.slice(list.length - MAX_RENDER) : list;
  });

  $effect(() => {
    void filtered.length;
    if (ui.devLogFollow)
      tick().then(() => scroller && (scroller.scrollTop = scroller.scrollHeight));
  });

  function onScroll() {
    if (!scroller) return;
    const atBottom = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 30;
    if (ui.devLogFollow !== atBottom) ui.devLogFollow = atBottom;
  }

  async function clear() {
    const ok = await confirm({
      title: 'Clear the dev log?',
      message: 'Clears this view and truncates the dev log file. Recording continues.',
      confirmLabel: 'Clear',
    });
    if (ok) api.clearDevLog();
  }

  function tag(l: DevLogEntry) {
    if (l.kind !== 'app') return l.kind.toUpperCase();
    return l.level === 'warn' ? 'WARN' : l.level === 'error' ? 'ERROR' : l.level === 'input' ? 'KEY' : 'APP';
  }

  /** Diff lines of a screen change: `L5   - old` / `     + new`. */
  function lineClass(line: string) {
    const m = /^(?:L\d+\s*|\s+)([-+]) /.exec(line);
    return m ? (m[1] === '-' ? 'del' : 'add') : '';
  }
</script>

{#snippet controls()}
  {#if app.devLog.recording}
    <button class="btn secondary small rec-btn on" onclick={() => api.setDevLogRecording(false)} title="Stop recording">
      <i class="codicon codicon-debug-stop"></i> Stop
    </button>
    <span class="rec-state"><i class="codicon codicon-record"></i> Recording</span>
  {:else}
    <button class="btn secondary small rec-btn" onclick={() => api.setDevLogRecording(true)} title="Start recording">
      <i class="codicon codicon-record"></i> Record
    </button>
  {/if}
  <LogFilePicker kind="dev" bind:selected={ui.logFile.dev.file} bind:files />
{/snippet}

{#if ui.logFile.dev.file !== 'live' || !(app.devLog.recording || app.devLogs.length)}
  <LogFileView
    kind="dev"
    {files}
    view={ui.logFile.dev}
    left={controls}
    empty="Not recording, and no dev log file yet. Press Record to start."
  />
{:else}
<div class="toolbar">
  <div class="log-col bar">
  {@render controls()}
  <span class="spacer"></span>
  <select class="input" bind:value={ui.devLogKind} title="Entry type">
    <option value="all">All types</option>
    <option value="tx">TX: sent to unit</option>
    <option value="rx">RX: screen changes</option>
    <option value="parse">Parsed fields</option>
    <option value="app">App log</option>
  </select>
  <select class="input" bind:value={ui.devLogSource} title="Source">
    <option value="all">All sources</option>
    {#each sources as s (s)}<option value={s}>{s}</option>{/each}
  </select>
  <input class="input search" placeholder="Filter" bind:value={ui.devLogSearch} />
  <button
    class="icon-btn"
    class:active={ui.devLogFollow}
    title="Follow new entries"
    aria-label="Follow"
    onclick={() => (ui.devLogFollow = !ui.devLogFollow)}
  >
    <i class="codicon codicon-fold-down"></i>
  </button>
  <button
    class="icon-btn"
    title="Open dev log file"
    aria-label="Open dev log file"
    disabled={!app.devLog.recording}
    onclick={() => api.openPath('devlog')}
  >
    <i class="codicon codicon-go-to-file"></i>
  </button>
  <button
    class="icon-btn"
    title="Show dev log file in folder"
    aria-label="Show in folder"
    disabled={!app.devLog.recording}
    onclick={() => api.revealPath('devlog')}
  >
    <i class="codicon codicon-folder-opened"></i>
  </button>
  <button class="icon-btn" title="Clear dev log" aria-label="Clear dev log" onclick={clear}>
    <i class="codicon codicon-clear-all"></i>
  </button>
  </div>
</div>

<div class="log mono selectable" bind:this={scroller} onscroll={onScroll}>
  <div class="log-col">
  {#each filtered as l (l.seq)}
    {@const lines = l.message.split('\n')}
    <div class="entry k-{l.kind} lvl-{l.level ?? 'none'}">
      <span class="time">{l.time}</span>
      <span class="tag">{tag(l)}</span>
      <span class="src">[{l.source}]</span>
      <div class="msg">
        <div class="first">{lines[0]}</div>
        {#if lines.length > 1}
          <div class="body">
            {#each lines.slice(1) as line, i (i)}
              <div class={lineClass(line)}>{line || ' '}</div>
            {/each}
          </div>
        {/if}
      </div>
    </div>
  {:else}
    <div class="dim pad">
      {#if app.devLogs.length}
        No entries match the filter.
      {:else if app.devLog.recording}
        Recording. Nothing has happened yet: connect a unit or send it a key.
      {:else}
        Not recording. Press <strong>Record</strong> to start.
      {/if}
    </div>
  {/each}
  </div>
</div>
<div class="footer dim" title="Dev log file">
  <div class="log-col mono selectable">
    {app.devLog.path ?? 'Not recording: entries above are kept until cleared or the app closes.'}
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
  .rec-btn {
    text-transform: none;
  }
  .rec-btn .codicon-record {
    color: var(--fail-fg);
  }
  .rec-state {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    margin-right: 4px;
    font-size: 12px;
    color: var(--fail-fg);
    text-transform: none;
  }
  .rec-state .codicon {
    animation: blink 1.2s steps(2, start) infinite;
  }
  @keyframes blink {
    to {
      visibility: hidden;
    }
  }
  .search {
    width: 180px;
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
  .entry {
    display: flex;
    gap: 8px;
    padding: 0 16px;
  }
  .entry:hover {
    background: var(--bg-hover);
  }
  .time,
  .src {
    color: var(--fg-dim);
    flex-shrink: 0;
  }
  .tag {
    flex-shrink: 0;
    width: 5ch;
    font-weight: 600;
    color: var(--fg-muted);
  }
  .k-tx .tag {
    color: var(--warn-fg);
  }
  .k-rx .tag {
    color: var(--info);
  }
  .k-parse .tag {
    color: var(--pass-fg);
  }
  .lvl-warn .tag,
  .lvl-warn .msg {
    color: var(--warn-fg);
  }
  .lvl-error .tag,
  .lvl-error .msg {
    color: var(--fail-fg);
  }
  .msg {
    flex: 1;
    min-width: 0;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .body {
    margin: 2px 0 4px;
    padding-left: 8px;
    border-left: 2px solid var(--border);
    color: var(--fg-muted);
    white-space: pre;
    overflow-x: auto;
  }
  .body .del {
    color: var(--fail-fg);
  }
  .body .add {
    color: var(--pass-fg);
  }
  .footer {
    padding: 2px 16px;
    font-size: 11px;
    border-top: 1px solid var(--border);
  }
  .footer .log-col {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pad {
    padding: 8px 16px;
  }
</style>
