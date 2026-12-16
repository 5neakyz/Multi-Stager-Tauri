<script lang="ts">
  // Logs view, file mode: one log file as it is on disk (its last 2 MiB if
  // larger), with a source / port filter, a text filter and follow-the-end.
  // Lines are coloured per log type (lib/logFormats.ts). A file still being
  // written is re-read every couple of seconds. The toolbar's left side is
  // the tab's (`left` snippet: the file picker and any tab controls).
  import { onDestroy, tick, type Snippet } from 'svelte';
  import { api } from '$lib/api';
  import { logFormats } from '$lib/logFormats';
  import type { LogFileViewState } from '$lib/state/ui.svelte';
  import type { LogFile, LogKind } from '$lib/types';

  const LIVE_POLL_MS = 2000;
  /** Most lines drawn at once (the newest matching ones). */
  const MAX_RENDER = 5000;

  let {
    kind,
    files,
    view,
    left,
    empty = 'No log file yet.',
  }: {
    kind: LogKind;
    files: LogFile[];
    /** ui.logFile[kind]: chosen file and filters (survives tab switches). */
    view: LogFileViewState;
    left?: Snippet;
    empty?: string;
  } = $props();

  const fmt = $derived(logFormats[kind]);
  // 'live' is the current file, `name.log`.
  const current = $derived(
    files.find((f) => (view.file === 'live' ? f.index === 0 : f.name === view.file)) ?? null,
  );

  let text = $state('');
  let loadedName = $state<string | null>(null);
  let scroller = $state<HTMLDivElement>();

  async function load(name: string | null) {
    if (!name) {
      text = '';
      loadedName = null;
      return;
    }
    const t = await api.readLogFile(kind, name);
    if (t !== undefined && name === current?.name) {
      text = t;
      loadedName = name;
    }
  }

  // Another file chosen: read it.
  $effect(() => {
    load(current?.name ?? null);
  });
  const timer = setInterval(() => {
    if (current?.live) load(current.name);
  }, LIVE_POLL_MS);
  onDestroy(() => clearInterval(timer));

  type Line = { text: string; cls: string; source: string | null };
  const all = $derived.by((): Line[] => {
    let source: string | null = null;
    return text.split(/\r?\n/).map((t) => {
      const s = fmt.sourceOf(t);
      if (s !== null) source = s;
      return { text: t, cls: fmt.classify(t), source };
    });
  });
  const sources = $derived(
    [...new Set(all.map((l) => l.source).filter((s): s is string => s !== null))].sort(),
  );
  const matching = $derived.by(() => {
    const q = view.search.trim().toLowerCase();
    return all.filter(
      (l) =>
        (view.source === 'all' || l.source === view.source || l.source === null) &&
        (!q || l.text.toLowerCase().includes(q)),
    );
  });
  const shown = $derived(matching.length > MAX_RENDER ? matching.slice(-MAX_RENDER) : matching);

  $effect(() => {
    void shown.length;
    if (view.follow) tick().then(() => scroller && (scroller.scrollTop = scroller.scrollHeight));
  });

  function onScroll() {
    if (!scroller) return;
    const atBottom = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 30;
    if (view.follow !== atBottom) view.follow = atBottom;
  }
</script>

<div class="toolbar">
  <div class="log-col bar">
    {@render left?.()}
    <span class="spacer"></span>
    <select class="input" bind:value={view.source} title="Show one source">
      <option value="all">{fmt.allLabel}</option>
      {#each sources as s (s)}<option value={s}>{s}</option>{/each}
      {#if view.source !== 'all' && !sources.includes(view.source)}
        <option value={view.source}>{view.source}</option>
      {/if}
    </select>
    <input class="input search" placeholder="Filter lines" bind:value={view.search} />
    <button
      class="icon-btn"
      class:active={view.follow}
      title="Follow the end"
      aria-label="Follow"
      onclick={() => (view.follow = !view.follow)}
    >
      <i class="codicon codicon-fold-down"></i>
    </button>
    <button class="icon-btn" title="Reload" aria-label="Reload" disabled={!current} onclick={() => load(current?.name ?? null)}>
      <i class="codicon codicon-refresh"></i>
    </button>
    <button
      class="icon-btn"
      title="Open file"
      aria-label="Open file"
      disabled={!current}
      onclick={() => current && api.openLogFile(kind, current.name)}
    >
      <i class="codicon codicon-go-to-file"></i>
    </button>
  </div>
</div>

<div class="log mono selectable" bind:this={scroller} onscroll={onScroll}>
  <div class="log-col">
    {#if !current}
      <div class="dim pad">{empty}</div>
    {:else if loadedName !== current.name}
      <div class="dim pad">Loading…</div>
    {:else}
      {#if matching.length > shown.length}
        <div class="dim pad">Showing the last {shown.length} of {matching.length} lines.</div>
      {/if}
      {#each shown as l, i (i)}
        <div class="line {l.cls}">{l.text || ' '}</div>
      {:else}
        <div class="dim pad">No lines match the filter.</div>
      {/each}
    {/if}
  </div>
</div>
{#if current}
  <div class="footer dim">
    <div class="log-col mono selectable" title={current.path}>{current.path}</div>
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
    width: 180px;
    text-transform: none;
  }
  select.input {
    width: auto;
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
    padding: 0 16px;
    white-space: pre-wrap;
    word-break: break-word;
  }
  .line:hover {
    background: var(--bg-hover);
  }
  .line.frame {
    color: var(--fg-dim);
    white-space: pre;
    overflow-x: auto;
  }
  .line.session {
    color: var(--fg-strong);
    font-weight: 600;
    border-top: 1px solid var(--border);
    margin-top: 4px;
    padding-top: 2px;
  }
  .line.pass {
    color: var(--pass-fg);
    font-weight: 600;
  }
  .line.fail {
    color: var(--fail-fg);
  }
  .line.warn,
  .line.tx {
    color: var(--warn-fg);
  }
  .line.rx {
    color: var(--info);
  }
  .line.parse {
    color: var(--pass-fg);
  }
  .line.power {
    background: var(--bg-hover);
    font-weight: 600;
  }
  .line.muted {
    color: var(--fg-muted);
  }
  .line.del {
    color: var(--fail-fg);
    white-space: pre;
  }
  .line.add {
    color: var(--pass-fg);
    white-space: pre;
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
