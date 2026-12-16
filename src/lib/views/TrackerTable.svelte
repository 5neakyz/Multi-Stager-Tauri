<script lang="ts">
  // Database → Tracker: the tracker CSV as a sortable table (P-24, P-26,
  // N-13). Rows come from Rust (state://tracker), which owns the file and the
  // upsert rules.
  import { api } from '$lib/api';
  import { app } from '$lib/state/app.svelte';
  import { confirm, ui } from '$lib/state/ui.svelte';
  import type { TrackerRow } from '$lib/types';
  import { VirtualRows, naturalCompare } from '$lib/virtualRows.svelte';

  const cols: { key: keyof TrackerRow; label: string }[] = [
    { key: 'dateTime', label: 'Date Time' },
    { key: 'imei', label: 'IMEI' },
    { key: 'iccid', label: 'ICCID' },
    { key: 'firmware', label: 'Firmware' },
    { key: 'personality', label: 'Personality' },
    { key: 'serverIp', label: 'Server IP' },
    { key: 'serverConnection', label: 'Server Connection' },
    { key: 'gprs', label: 'GPRS' },
    { key: 'gps', label: 'GPS' },
    { key: 'fwVersion', label: 'FW Version' },
    { key: 'btName', label: 'BT Name' },
    { key: 'numSats', label: 'Num Sats' },
    { key: 'stageResult', label: 'Stage Result' },
    { key: 'timeToPass', label: 'Time To Pass (s)' },
  ];

  const rows = $derived.by(() => {
    const q = ui.trackerSearch.trim().toLowerCase();
    const { key, desc } = ui.trackerSort;
    const filtered = q
      ? app.tracker.filter((r) => Object.values(r).some((v) => v.toLowerCase().includes(q)))
      : app.tracker;
    return [...filtered].sort((a, b) => {
      const c = naturalCompare(a[key], b[key]);
      return desc ? -c : c;
    });
  });

  // Only the rows in view are drawn (the live file can hold ~50,000 rows).
  const vr = new VirtualRows();
  const win = $derived(vr.window(rows.length));

  function sortBy(key: keyof TrackerRow) {
    ui.trackerSort =
      ui.trackerSort.key === key ? { key, desc: !ui.trackerSort.desc } : { key, desc: false };
  }

  function cls(key: keyof TrackerRow, v: string) {
    const l = v.toLowerCase();
    if (key === 'serverConnection' || key === 'gprs')
      return l === 'connected' ? 'v-pass' : l === 'trying' ? 'v-warn' : l === 'n/a' ? 'dim' : 'v-fail';
    if (key === 'gps') return l === 'true' ? 'v-pass' : l === 'false' ? 'v-fail' : 'dim';
    if (key === 'stageResult')
      return l === 'passed' ? 'v-pass' : l === 'staged' ? 'v-warn' : l === 'failed' || l === 'cancelled' ? 'v-fail' : 'dim';
    return v === 'N/A' || v === '' ? 'dim' : '';
  }

  async function clear() {
    const ok = await confirm({
      title: 'Clear the tracker log?',
      message: `Deletes all ${app.tracker.length} row(s) from the tracker CSV (the header is kept).`,
      confirmLabel: 'Clear',
      danger: true,
    });
    if (ok) api.clearTracker();
  }
</script>

<div class="toolbar">
  <span class="badge">{app.tracker.length} unit(s)</span>
  <span class="spacer"></span>
  <input
    class="input search"
    placeholder="Filter (IMEI, ICCID, file…)"
    bind:value={ui.trackerSearch}
  />
  <button class="icon-btn" title="Export a copy…" aria-label="Export" onclick={() => api.exportTracker()}>
    <i class="codicon codicon-export"></i>
  </button>
  <button class="icon-btn" title="Open CSV" aria-label="Open CSV" onclick={() => api.openPath('tracker')}>
    <i class="codicon codicon-go-to-file"></i>
  </button>
  <button class="icon-btn" title="Show in folder" aria-label="Show in folder" onclick={() => api.revealPath('tracker')}>
    <i class="codicon codicon-folder-opened"></i>
  </button>
  <button class="icon-btn" title="Clear tracker log" aria-label="Clear" disabled={!app.tracker.length} onclick={clear}>
    <i class="codicon codicon-clear-all"></i>
  </button>
</div>

<div class="path muted mono selectable" title="Live tracker file">{app.trackerPath}</div>

<div class="table" bind:clientHeight={vr.viewport} onscroll={vr.onscroll}>
  {#if app.tracker.length === 0}
    <div class="empty">
      <i class="codicon codicon-table"></i>
      <div>No units tracked yet.</div>
      <div class="muted">
        After a run, every unit's Production Test Screen is recorded here — one row per IMEI,
        upgraded when the unit later connects to the server, and marked Passed once all its
        checks are green.
      </div>
    </div>
  {:else}
    <table class="grid">
      <thead>
        <tr>
          {#each cols as c (c.key)}
            <th onclick={() => sortBy(c.key)}>
              {c.label}
              {#if ui.trackerSort.key === c.key}
                <i class="codicon {ui.trackerSort.desc ? 'codicon-chevron-down' : 'codicon-chevron-up'}"></i>
              {/if}
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#if win.top}<tr class="spacer-row" style="height: {win.top}px"><td colspan={cols.length}></td></tr>{/if}
        {#each rows.slice(win.start, win.end) as r, i (r.imei)}
          <tr use:vr.measure={i === 0}>
            {#each cols as c (c.key)}
              <td class="{c.key === 'dateTime' ? '' : 'mono'} {cls(c.key, r[c.key])}">{r[c.key]}</td>
            {/each}
          </tr>
        {/each}
        {#if win.bottom}<tr class="spacer-row" style="height: {win.bottom}px"><td colspan={cols.length}></td></tr>{/if}
      </tbody>
    </table>
  {/if}
</div>

<style>
  .search {
    width: 240px;
    text-transform: none;
    letter-spacing: normal;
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
</style>
