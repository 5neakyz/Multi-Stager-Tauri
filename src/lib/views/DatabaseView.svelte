<script lang="ts">
  // Database: the app's CSV records, one tab each. Tracker = tracker_records.csv
  // (one row per staged unit's IMEI); DVR = dvr_records.csv (one row per DVR that
  // passed the production check). The view's id stays `tracker` (saved in
  // settings and the Show toggle).
  import { app } from '$lib/state/app.svelte';
  import { ui } from '$lib/state/ui.svelte';
  import DvrResultsTable from './DvrResultsTable.svelte';
  import TrackerTable from './TrackerTable.svelte';

  const tabs = $derived([
    { id: 'tracker' as const, label: 'Tracker', icon: 'codicon-table', count: app.tracker.length },
    {
      id: 'dvr' as const,
      label: 'DVR',
      icon: 'codicon-device-camera-video',
      count: app.dvrResults.rows.length,
    },
  ]);
</script>

<div class="view-title"><span>Database</span></div>

<div class="tabstrip" role="tablist">
  {#each tabs as t (t.id)}
    <button
      class="tab"
      class:active={ui.databaseTab === t.id}
      role="tab"
      aria-selected={ui.databaseTab === t.id}
      onclick={() => (ui.databaseTab = t.id)}
    >
      <i class="codicon {t.icon}"></i>
      {t.label}
      <span class="count muted">{t.count}</span>
    </button>
  {/each}
</div>

<div class="pane">
  {#if ui.databaseTab === 'dvr'}
    <DvrResultsTable />
  {:else}
    <TrackerTable />
  {/if}
</div>

<style>
  .pane {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .count {
    font-size: 11px;
  }
</style>
