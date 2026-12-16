<script lang="ts">
  // VS Code Status Bar. Turns blue while a run is active (like a debug session).
  // Elapsed time is derived from Rust's run.startedAt; the 1 s tick is purely
  // presentational.
  import { onMount } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { api } from '$lib/api';
  import { ui } from '$lib/state/ui.svelte';
  import { app, backupWarning, readyCount } from '$lib/state/app.svelte';
  import { bytes, hms, percent } from '$lib/format';

  let now = $state(Date.now());
  onMount(() => {
    const t = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(t);
  });

  const run = $derived(app.run);
  const running = $derived(run?.running ?? false);
  const pct = $derived(run ? percent(run.sent, run.total) : 0);
  const elapsed = $derived(run ? (run.finishedAt ?? now) - run.startedAt : 0);
  const passed = $derived(
    run?.auto
      ? run.devices.reduce((n, d) => n + d.unitsPassed, 0)
      : (run?.devices.filter((d) => d.ok === true && d.verified).length ?? 0),
  );
  // Normal runs: staged OK, not all green yet.
  const awaiting = $derived(
    run && !run.auto ? run.devices.filter((d) => d.ok === true && !d.verified).length : 0,
  );
  const failed = $derived(
    run?.auto
      ? run.devices.reduce((n, d) => n + d.unitsFailed, 0)
      : (run?.devices.filter((d) => d.ok === false).length ?? 0),
  );
  const unverified = $derived(
    run?.auto ? run.devices.reduce((n, d) => n + d.unitsUnverified, 0) : 0,
  );
  const ready = $derived(readyCount());
  const connected = $derived(app.devices.length);
  const problems = $derived(
    app.devices.filter((d) => d.state === 'error' || d.state === 'unresponsive').length,
  );

  const go = (v: string) => api.updateSettings({ activeView: v });
  // Records backup behind (plan §2.9): a quiet icon, no pop-ups.
  const backupWarn = $derived(backupWarning(now));
  const openBackups = () => {
    ui.settingsTab = 'files';
    go('settings');
  };
  const openDevLog = () => {
    ui.logsTab = 'dev';
    go('logs');
  };

  // Resize grip in the bottom-right corner: hands the drag to the OS, so it
  // resizes exactly like the window border (min size from tauri.conf.json).
  function startResize(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    getCurrentWindow()
      .startResizeDragging('SouthEast')
      .catch(() => {});
  }
</script>

<footer class="statusbar" class:running>
  <div class="side">
    <button class="item" title="Connected devices — open Setup" onclick={() => go('setup')}>
      {#if app.connecting}
        <i class="codicon codicon-loading codicon-modifier-spin"></i> Connecting…
      {:else}
        <i class="codicon codicon-plug"></i>
        {ready}/{connected} ready
      {/if}
    </button>
    {#if problems}
      <button class="item" title="Devices with problems" onclick={() => go('devices')}>
        <i class="codicon codicon-error"></i>
        {problems}
      </button>
    {/if}
    {#if run}
      <button class="item" title="Run progress — open Devices" onclick={() => go('devices')}>
        {#if running && run.auto}
          <i class="codicon codicon-sync codicon-modifier-spin"></i>
          Auto stage{run.stopping ? ' (stopping)' : ''}: {passed} passed{unverified
            ? `, ${unverified} not green`
            : ''}{failed ? `, ${failed} failed` : ''}
        {:else if running}
          <i class="codicon codicon-sync codicon-modifier-spin"></i>
          Staging {pct.toFixed(1)}% · {bytes(run.sent)} / {bytes(run.total)}
        {:else}
          <i class="codicon codicon-check-all"></i>
          {run.auto ? 'Auto' : 'Run'} #{run.id}: {passed} passed{awaiting
            ? `, ${awaiting} awaiting connection`
            : ''}{failed ? `, ${failed} failed` : ''}
        {/if}
      </button>
      <span class="item static" title="Elapsed">
        <i class="codicon codicon-watch"></i>
        {hms(elapsed)}
      </span>
    {/if}
  </div>
  <div class="side">
    {#if backupWarn}
      <button class="item" title="{backupWarn}. Click to open Settings → Files." onclick={openBackups}>
        <i class="codicon codicon-warning warn"></i> Backup
      </button>
    {/if}
    {#if app.devLog.recording}
      <button class="item" title="Dev log is recording: open Logs → Dev" onclick={openDevLog}>
        <i class="codicon codicon-record rec"></i> Recording
      </button>
    {/if}
    {#if app.settings.simulatorEnabled}
      <span class="item static" title="Simulated units are listed as SIM ports">
        <i class="codicon codicon-beaker"></i> Simulator
      </span>
    {/if}
    <button
      class="item"
      title="Keyboard input goes to {app.settings.broadcast ? 'all devices' : 'the focused terminal'} — click to toggle"
      onclick={() => api.updateSettings({ broadcast: !app.settings.broadcast })}
    >
      <i class="codicon {app.settings.broadcast ? 'codicon-broadcast' : 'codicon-terminal'}"></i>
      {app.settings.broadcast ? 'Broadcast' : 'Single'}
    </button>
    <span class="item static">115200 8N1</span>
    <span class="item static">v{app.version}</span>
    <div
      class="grip"
      title="Drag to resize the window"
      role="presentation"
      onpointerdown={startResize}
    >
      <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
        <rect x="8" y="0" width="2" height="2" />
        <rect x="4" y="4" width="2" height="2" />
        <rect x="8" y="4" width="2" height="2" />
        <rect x="0" y="8" width="2" height="2" />
        <rect x="4" y="8" width="2" height="2" />
        <rect x="8" y="8" width="2" height="2" />
      </svg>
    </div>
  </div>
</footer>

<style>
  .rec {
    color: var(--fail-fg);
  }
  .warn {
    color: var(--warn-fg);
  }
  .statusbar {
    height: 22px;
    flex-shrink: 0;
    display: flex;
    justify-content: space-between;
    background: var(--statusbar-bg);
    color: var(--statusbar-fg);
    border-top: 1px solid var(--statusbar-border);
    font-size: 12px;
  }
  .statusbar.running {
    background: var(--statusbar-run-bg);
    color: var(--statusbar-run-fg);
    border-top-color: var(--statusbar-run-bg);
  }
  .side {
    display: flex;
    align-items: stretch;
    padding: 0 6px;
  }
  .item {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 0 6px;
    border: none;
    background: transparent;
    color: inherit;
    font-size: 12px;
    cursor: pointer;
    white-space: nowrap;
  }
  .item .codicon {
    font-size: 14px !important;
  }
  .item:hover:not(.static) {
    background: var(--statusbar-hover);
  }
  .item.static {
    cursor: default;
  }
  /* Window resize grip, flush with the bottom-right corner. */
  .side:last-child {
    padding-right: 0;
  }
  .grip {
    display: flex;
    align-items: flex-end;
    justify-content: flex-end;
    width: 22px;
    margin-left: 4px;
    padding: 0 3px 3px 0;
    cursor: nwse-resize;
    color: inherit;
    opacity: 0.55;
  }
  .grip:hover {
    opacity: 1;
    background: var(--statusbar-hover);
  }
  .grip svg {
    fill: currentColor;
  }
</style>
