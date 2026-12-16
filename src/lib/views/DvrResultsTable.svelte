<script lang="ts">
  // Database → DVR: the DVR results CSV (dvr_records.csv) as a sortable table.
  // One row per passed DVR (by MAC), written by the DVR monitor's production
  // check. Rows come from Rust (state://dvr-results), which owns the file.
  import { api } from '$lib/api';
  import { app } from '$lib/state/app.svelte';
  import { confirm, ui } from '$lib/state/ui.svelte';
  import type { DvrResultRow } from '$lib/types';
  import { VirtualRows, naturalCompare } from '$lib/virtualRows.svelte';

  const cols: { key: keyof DvrResultRow; label: string; title?: string }[] = [
    { key: 'dateTime', label: 'Date Time' },
    { key: 'dvrMac', label: 'DVR MAC' },
    { key: 'imei', label: 'IMEI', title: 'The tracker the DVR was tested on' },
    { key: 'dvrType', label: 'DVR Type' },
    { key: 'dvrFw', label: 'DVR F/W' },
    { key: 'storage', label: 'Storage' },
    { key: 'analogHub', label: 'Analog Hub' },
    { key: 'battery', label: 'Battery' },
    { key: 'faultCode', label: 'Fault Code' },
    { key: 'camerasOk', label: 'Cameras OK', title: 'For information: cameras are tested in service' },
    { key: 'supplyV', label: 'Supply V' },
    { key: 'supplyA', label: 'Supply A', title: 'Current draw at the moment of the pass' },
    { key: 'timeToPass', label: 'Time To Pass (s)' },
    { key: 'check', label: 'Check' },
    { key: 'port', label: 'Port' },
  ];
  const TEXT_COLS: (keyof DvrResultRow)[] = ['dateTime', 'battery', 'faultCode', 'check'];

  const all = $derived(app.dvrResults.rows);
  const rows = $derived.by(() => {
    const q = ui.dvrSearch.trim().toLowerCase();
    const { key, desc } = ui.dvrSort;
    const filtered = q
      ? all.filter((r) => Object.values(r).some((v) => v.toLowerCase().includes(q)))
      : all;
    return [...filtered].sort((a, b) => {
      const c = naturalCompare(a[key], b[key]);
      return desc ? -c : c;
    });
  });

  // Only the rows in view are drawn (the live file can hold ~50,000 rows).
  const vr = new VirtualRows();
  const win = $derived(vr.window(rows.length));

  function sortBy(key: keyof DvrResultRow) {
    ui.dvrSort = ui.dvrSort.key === key ? { key, desc: !ui.dvrSort.desc } : { key, desc: false };
  }

  function cls(key: keyof DvrResultRow, v: string) {
    if (!v) return 'dim';
    if (key === 'storage') return /\d+\s*(GB|TB)/i.test(v) ? 'v-pass' : 'v-fail';
    if (key === 'faultCode') return v.startsWith('0 ') ? '' : 'v-warn';
    return '';
  }

  async function clear() {
    const ok = await confirm({
      title: 'Clear the DVR results?',
      message: `Deletes all ${all.length} row(s) from ${app.dvrResults.path || 'dvr_records.csv'} (the header is kept).`,
      confirmLabel: 'Clear',
      danger: true,
    });
    if (ok) api.clearDvrResults();
  }
</script>

<div class="toolbar">
  <span class="badge">{all.length} DVR(s)</span>
  <span class="spacer"></span>
  <input class="input search" placeholder="Filter (MAC, IMEI, F/W, storage…)" bind:value={ui.dvrSearch} />
  <button class="icon-btn" title="Export a copy…" aria-label="Export" onclick={() => api.exportDvrResults()}>
    <i class="codicon codicon-export"></i>
  </button>
  <button class="icon-btn" title="Open CSV" aria-label="Open CSV" onclick={() => api.openPath('dvrResults')}>
    <i class="codicon codicon-go-to-file"></i>
  </button>
  <button
    class="icon-btn"
    title="Show in folder"
    aria-label="Show in folder"
    onclick={() => api.revealPath('dvrResults')}
  >
    <i class="codicon codicon-folder-opened"></i>
  </button>
  <button class="icon-btn" title="Clear DVR results" aria-label="Clear" disabled={!all.length} onclick={clear}>
    <i class="codicon codicon-clear-all"></i>
  </button>
</div>

<div class="path muted mono selectable" title="Live DVR results file">{app.dvrResults.path}</div>

<div class="table" bind:clientHeight={vr.viewport} onscroll={vr.onscroll}>
  {#if all.length === 0}
    <div class="empty">
      <i class="codicon codicon-device-camera-video"></i>
      <div>No DVRs recorded yet.</div>
      <div class="muted">
        Each DVR that passes the production check in the DVR Monitor (connected, storage reported)
        is recorded here: one row per DVR MAC, updated if it is tested again with a different F/W,
        storage, type or tracker.
      </div>
    </div>
  {:else}
    <table class="grid">
      <thead>
        <tr>
          {#each cols as c (c.key)}
            <th onclick={() => sortBy(c.key)} title={c.title}>
              {c.label}
              {#if ui.dvrSort.key === c.key}
                <i class="codicon {ui.dvrSort.desc ? 'codicon-chevron-down' : 'codicon-chevron-up'}"></i>
              {/if}
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#if win.top}<tr class="spacer-row" style="height: {win.top}px"><td colspan={cols.length}></td></tr>{/if}
        {#each rows.slice(win.start, win.end) as r, i (r.dvrMac || `row-${win.start + i}`)}
          <tr use:vr.measure={i === 0}>
            {#each cols as c (c.key)}
              <td class="{TEXT_COLS.includes(c.key) ? '' : 'mono'} {cls(c.key, r[c.key])}">{r[c.key]}</td>
            {/each}
          </tr>
        {/each}
        {#if win.bottom}<tr class="spacer-row" style="height: {win.bottom}px"><td colspan={cols.length}></td></tr>{/if}
      </tbody>
    </table>
  {/if}
</div>

<style>
  .toolbar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 20px 6px;
  }
  .spacer {
    flex: 1;
  }
  .toolbar :global(.codicon) {
    font-size: 16px;
  }
  .search {
    width: 260px;
  }
  .path {
    padding: 0 20px 6px;
    font-size: 11px;
  }
  .table {
    flex: 1;
    min-height: 0;
    overflow: auto;
    border-top: 1px solid var(--border);
  }
  td {
    white-space: nowrap;
  }
</style>
