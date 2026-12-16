<script lang="ts">
  // Logs: the app's logs, one tab each, and in each tab a choice of the log's
  // three files (.log, .log.1, .log.2). App = multi-stager.log (always);
  // Dev = the dev log (while enabled in Settings → Dev); DVR monitor =
  // dvr-monitor.log (while the DVR monitor is enabled); Power =
  // power-state.log (while the power supply is enabled). The old `devlog`
  // view id opens the Dev tab.
  import { app } from '$lib/state/app.svelte';
  import { ui } from '$lib/state/ui.svelte';
  import AppLogTab from './AppLogTab.svelte';
  import DevLogTab from './DevLogTab.svelte';
  import FileLogTab from './FileLogTab.svelte';

  type TabId = typeof ui.logsTab;
  const tabs = $derived(
    [
      { id: 'app' as TabId, label: 'App', icon: 'codicon-output', show: true },
      { id: 'dev' as TabId, label: 'Dev', icon: 'codicon-debug-console', show: app.settings.devLog },
      {
        id: 'dvr' as TabId,
        label: 'DVR monitor',
        icon: 'codicon-device-camera-video',
        show: app.settings.dvrMonitor,
      },
      { id: 'power' as TabId, label: 'Power', icon: 'codicon-zap', show: app.settings.powerSupply },
    ].filter((t) => t.show),
  );

  $effect(() => {
    if (app.settings.activeView === 'devlog' && app.settings.devLog) ui.logsTab = 'dev';
  });
  // A tab whose feature was turned off falls back to App.
  const tab = $derived(tabs.some((t) => t.id === ui.logsTab) ? ui.logsTab : 'app');
</script>

<div class="view-title"><span>Logs</span></div>

<div class="tabstrip" role="tablist">
  {#each tabs as t (t.id)}
    <button
      class="tab"
      class:active={tab === t.id}
      role="tab"
      aria-selected={tab === t.id}
      onclick={() => (ui.logsTab = t.id)}
    >
      <i class="codicon {t.icon}"></i>
      {t.label}
      {#if t.id === 'dev' && app.devLog.recording}
        <i class="codicon codicon-record rec" title="Recording"></i>
      {/if}
    </button>
  {/each}
</div>

<div class="pane">
  {#if tab === 'dev'}
    <DevLogTab />
  {:else if tab === 'dvr'}
    <FileLogTab kind="dvr" empty="The DVR monitor hasn't written dvr-monitor.log yet." />
  {:else if tab === 'power'}
    <FileLogTab kind="power" empty="No power output change has been logged yet." />
  {:else}
    <AppLogTab />
  {/if}
</div>

<style>
  .pane {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .rec {
    color: var(--fail);
    font-size: 11px !important;
  }
</style>
