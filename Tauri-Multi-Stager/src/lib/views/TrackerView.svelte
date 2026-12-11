<script lang="ts">
  // Tracker CSV as a sortable table (P-24, P-26, N-13). Rows come from Rust
  // (state://tracker), which owns the file and the upsert rules.
  import { api } from '$lib/api';
  import { app } from '$lib/state/app.svelte';
  import { confirm, ui } from '$lib/state/ui.svelte';
  import type { TrackerRow } from '$lib/types';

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
  ];

  const rows = $derived.by(() => {
    const q = ui.trackerSearch.trim().toLowerCase();
    const { key, desc } = ui.trackerSort;
    const filtered = q
      ? app.tracker.filter((r) => Object.values(r).some((v) => v.toLowerCase().includes(q)))
      : app.tracker;
    return [...filtered].sort((a, b) => {
      const c = a[key].localeCompare(b[key], undefined, { numeric: true });
      return desc ? -c : c;
    });
  });

  function sortBy(key: keyof TrackerRow) {
    ui.trackerSort =
      ui.trackerSort.key === key ? { key, desc: !ui.trackerSort.desc } : { key, desc: false };
  }

  function cls(key: keyof TrackerRow, v: string) {
    const l = v.toLowerCase();
    if (key === 'serverConnection' || key === 'gprs')
      return l === 'connected' ? 'v-pass' : l === 'trying' ? 'v-warn' : l === 'n/a' ? 'dim' : 'v-fail';
    if (key === 'gps') return l === 'true' ? 'v-pass' : l === 'false' ? 'v-fail' : 'dim';
    return v === 'N/A' ? 'dim' : '';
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

<div class="view-title">
  <span>Tracker</span>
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

<div class="table">
  {#if app.tracker.length === 0}
    <div class="empty">
      <i class="codicon codicon-table"></i>
      <div>No units tracked yet.</div>
      <div class="muted">
        After a run, every unit's Production Test Screen is recorded here — one row per IMEI,
        upgraded when the unit later connects to the server.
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
        {#each rows as r (r.imei)}
          <tr>
            {#each cols as c (c.key)}
              <td class="{c.key === 'dateTime' ? '' : 'mono'} {cls(c.key, r[c.key])}">{r[c.key]}</td>
            {/each}
          </tr>
        {/each}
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
  .view-title :global(.codicon) {
    font-size: 16px;
  }
</style>
