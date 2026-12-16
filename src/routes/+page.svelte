<script lang="ts">
  // App shell: Activity Bar | active view, with the Status Bar underneath —
  // the VS Code workbench layout. The active view is stored in Rust settings,
  // so it is restored after a reload. Views are destroyed when switched away
  // from; they re-render from the mirror (app.svelte.ts) when shown again.
  import { app } from '$lib/state/app.svelte';
  import ActivityBar from '$lib/components/ActivityBar.svelte';
  import TitleBar from '$lib/components/TitleBar.svelte';
  import StatusBar from '$lib/components/StatusBar.svelte';
  import ConfirmDialog from '$lib/components/ConfirmDialog.svelte';
  import Toasts from '$lib/components/Toasts.svelte';
  import DevicesView from '$lib/views/DevicesView.svelte';
  import SetupView from '$lib/views/SetupView.svelte';
  import MaintenanceView from '$lib/views/MaintenanceView.svelte';
  import DatabaseView from '$lib/views/DatabaseView.svelte';
  import LogsView from '$lib/views/LogsView.svelte';
  import SettingsView from '$lib/views/SettingsView.svelte';
  import PowerView from '$lib/views/PowerView.svelte';
  import DvrView from '$lib/views/DvrView.svelte';
  import HelpView from '$lib/views/HelpView.svelte';

  const view = $derived(app.settings?.activeView ?? 'devices');
  // Logs also holds the Dev and DVR session tabs, so it is shown for those too.
  const logsShown = $derived(
    !!app.settings && (app.settings.showLogs || app.settings.devLog || app.settings.dvrMonitor),
  );
</script>

<div class="workbench">
  <TitleBar />
  {#if app.error}
    <div class="empty">
      <i class="codicon codicon-error"></i>
      <div>Could not load application state.</div>
      <code class="selectable">{app.error}</code>
    </div>
  {:else if !app.ready}
    <div class="empty"><i class="codicon codicon-loading codicon-modifier-spin"></i></div>
  {:else}
    <div class="main">
      <ActivityBar />
      <section class="view">
        {#if view === 'setup'}
          <SetupView />
        {:else if view === 'maintenance' && app.settings.showMaintenance}
          <MaintenanceView />
        {:else if view === 'tracker' && app.settings.showTracker}
          <DatabaseView />
        {:else if (view === 'logs' && logsShown) || (view === 'devlog' && app.settings.devLog)}
          <LogsView />
        {:else if view === 'power' && app.settings.powerSupply}
          <PowerView />
        {:else if view === 'dvr' && app.settings.dvrMonitor}
          <DvrView />
        {:else if view === 'settings'}
          <SettingsView />
        {:else if view === 'help'}
          <HelpView />
        {:else}
          <DevicesView />
        {/if}
      </section>
    </div>
    <StatusBar />
  {/if}
</div>

<ConfirmDialog />
<Toasts />

<style>
  .workbench {
    display: flex;
    flex-direction: column;
    height: 100vh;
  }
  .main,
  .empty {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .view {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }
</style>
