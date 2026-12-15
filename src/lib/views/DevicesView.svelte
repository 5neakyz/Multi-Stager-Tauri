<script lang="ts">
  // Devices: run bar (Connect / Disconnect / Probe / Run / Auto / Abort), quick
  // commands (P-19), split grid (P-17), one tab per device (P-18) or the bench
  // dashboard (one large status tile per slot).
  import { api } from '$lib/api';
  import { app, isRunning } from '$lib/state/app.svelte';
  import { confirm } from '$lib/state/ui.svelte';
  import { stateLabel } from '$lib/format';
  import DevicePanel from '$lib/components/DevicePanel.svelte';
  import BenchDashboard from '$lib/components/BenchDashboard.svelte';

  const running = $derived(isRunning());
  const auto = $derived(running && !!app.run?.auto);
  const autoPassed = $derived(app.run?.devices.reduce((n, d) => n + d.unitsPassed, 0) ?? 0);
  const autoFailed = $derived(app.run?.devices.reduce((n, d) => n + d.unitsFailed, 0) ?? 0);
  const autoUnverified = $derived(
    app.run?.devices.reduce((n, d) => n + d.unitsUnverified, 0) ?? 0,
  );
  const busy = $derived(running || app.connecting);
  const devices = $derived(app.devices);
  const ready = $derived(devices.filter((d) => d.state === 'ready'));
  const quick = $derived(app.commands.filter((c) => c.group === 'quick'));
  const mode = $derived(app.settings.viewMode);
  const cols = $derived(devices.length <= 1 ? 1 : devices.length <= 4 ? 2 : 3);
  const activePort = $derived(
    devices.find((d) => d.port === app.settings.activeDevice)?.port ?? devices[0]?.port,
  );

  async function run() {
    const skipped = devices.filter((d) => d.state !== 'ready');
    if (ready.length && skipped.length) {
      const ok = await confirm({
        title: `Stage ${ready.length} ready device(s)?`,
        message: 'These devices are not ready and will be skipped:',
        detail: skipped.map((d) => `${d.port} — ${stateLabel[d.state]}`).join('\n'),
        confirmLabel: 'Run',
      });
      if (!ok) return;
    }
    api.startRun();
  }

  async function abort() {
    const ok = await confirm(
      auto
        ? {
            title: 'Abort auto stage?',
            message:
              'Every unit still staging is cancelled (XMODEM is aborted with CAN) and the auto session ends. Use Stop auto to let staging units finish instead.',
            confirmLabel: 'Abort',
            danger: true,
          }
        : {
            title: 'Abort the run?',
            message: 'Every device still staging is cancelled (XMODEM is aborted with CAN).',
            confirmLabel: 'Abort run',
            danger: true,
          },
    );
    if (ok) api.cancelRun();
  }

  async function disconnect() {
    api.disconnect();
  }

  const selectDevice = (port: string) => {
    if (port !== app.settings.activeDevice) api.updateSettings({ activeDevice: port });
  };
</script>

<div class="view-title">
  <span>Devices</span>
  <span class="spacer"></span>
</div>

<div class="toolbar">
  <div class="group">
    <button
      class="btn secondary"
      disabled={busy || app.settings.selectedPorts.length === 0}
      title={app.settings.selectedPorts.length
        ? `Connect ${app.settings.selectedPorts.join(', ')}`
        : 'Select ports in Setup first'}
      onclick={() => api.connect()}
    >
      {#if app.connecting}
        <i class="codicon codicon-loading codicon-modifier-spin"></i>
      {:else}
        <i class="codicon codicon-plug"></i>
      {/if}
      Connect
    </button>
    <button class="btn secondary" disabled={busy || !devices.length} onclick={disconnect}>
      <i class="codicon codicon-debug-disconnect"></i> Disconnect
    </button>
    <button
      class="icon-btn"
      title="Re-check which units are alive"
      aria-label="Probe"
      disabled={busy || !devices.length}
      onclick={() => api.probe()}
    >
      <i class="codicon codicon-refresh"></i>
    </button>
    <span class="divider"></span>
    {#if running}
      {#if auto}
        <button
          class="btn secondary"
          disabled={app.run?.stopping}
          title="Take no new units; units already staging finish, then the session ends"
          onclick={() => api.stopAuto()}
        >
          {#if app.run?.stopping}
            <i class="codicon codicon-loading codicon-modifier-spin"></i> Stopping…
          {:else}
            <i class="codicon codicon-circle-slash"></i> Stop auto
          {/if}
        </button>
      {/if}
      <button class="btn danger" onclick={abort}>
        <i class="codicon codicon-debug-stop"></i> Abort
      </button>
    {:else}
      <button
        class="btn"
        disabled={busy || ready.length === 0}
        title={ready.length ? `Stage ${ready.length} ready device(s)` : 'No ready devices'}
        onclick={run}
      >
        <i class="codicon codicon-play"></i> Run
      </button>
      {#if app.settings.autoStage}
        <button
          class="btn secondary"
          disabled={busy || !devices.length}
          title="Auto stage: every connected slot stages each new unit as soon as it is plugged in"
          onclick={() => api.startAuto()}
        >
          <i class="codicon codicon-sync"></i> Auto
        </button>
      {/if}
    {/if}
  </div>

  <div class="group">
    {#each quick as c (c.id)}
      <button
        class="btn secondary small"
        title="{c.description} — sent to all idle devices"
        disabled={!devices.length}
        onclick={() => api.runCommand(c.id)}>{c.label}</button
      >
    {/each}
    <span class="divider"></span>
    <button
      class="icon-btn"
      class:active={app.settings.broadcast}
      title={app.settings.broadcast
        ? 'Broadcast: typing goes to every device (click for focused terminal only)'
        : 'Typing goes to the focused terminal only (click to broadcast)'}
      aria-label="Toggle keyboard broadcast"
      onclick={() => api.updateSettings({ broadcast: !app.settings.broadcast })}
    >
      <i class="codicon codicon-broadcast"></i>
    </button>
    <button
      class="icon-btn"
      class:active={mode === 'grid'}
      title="Split view"
      aria-label="Split view"
      onclick={() => api.updateSettings({ viewMode: 'grid' })}
    >
      <i class="codicon codicon-split-horizontal"></i>
    </button>
    <button
      class="icon-btn"
      class:active={mode === 'tabs'}
      title="One tab per device"
      aria-label="Tabbed view"
      onclick={() => api.updateSettings({ viewMode: 'tabs' })}
    >
      <i class="codicon codicon-window"></i>
    </button>
    <button
      class="icon-btn"
      class:active={mode === 'dashboard'}
      title="Bench dashboard: one large status tile per slot (each tile has a Terminal button)"
      aria-label="Bench dashboard"
      onclick={() => api.updateSettings({ viewMode: 'dashboard' })}
    >
      <i class="codicon codicon-dashboard"></i>
    </button>
  </div>
</div>

{#if auto}
  <div class="banner">
    <i class="codicon codicon-sync"></i>
    Auto stage: swap units in any slot, no need to press Run. {autoPassed} passed{autoUnverified
      ? `, ${autoUnverified} left before going all green`
      : ''}{autoFailed ? `, ${autoFailed} failed` : ''} so far.
    {#if app.run?.stopping}<b>Stopping: finishing units already staging.</b>{/if}
  </div>
{/if}
{#if app.run && app.run.skipped.length && app.run.running}
  <div class="banner">
    <i class="codicon codicon-info"></i>
    Skipped (not ready): {app.run.skipped.join(', ')}
  </div>
{/if}

<div class="content">
  {#if devices.length === 0}
    <div class="empty">
      <i class="codicon codicon-plug"></i>
      <div>No devices connected.</div>
      <div class="muted">Pick COM ports in Setup, then Connect.</div>
      <div class="row">
        <button class="btn secondary" onclick={() => api.updateSettings({ activeView: 'setup' })}>
          Open Setup
        </button>
        {#if app.settings.selectedPorts.length}
          <button class="btn" disabled={busy} onclick={() => api.connect()}>
            Connect {app.settings.selectedPorts.join(', ')}
          </button>
        {/if}
      </div>
    </div>
  {:else if mode === 'dashboard'}
    <BenchDashboard {devices} />
  {:else if mode === 'grid'}
    <div class="grid" style="grid-template-columns: repeat({cols}, minmax(0, 1fr));">
      {#each devices as d (d.port)}
        <DevicePanel device={d} />
      {/each}
    </div>
  {:else}
    <div class="tabs">
      <div class="tabstrip" role="tablist">
        {#each devices as d (d.port)}
          <button
            role="tab"
            aria-selected={d.port === activePort}
            class="tab"
            class:active={d.port === activePort}
            onclick={() => selectDevice(d.port)}
          >
            <span class="dot {d.state}"></span>
            {d.port}
          </button>
        {/each}
      </div>
      {#each devices.filter((d) => d.port === activePort) as d (d.port)}
        <div class="tabbody"><DevicePanel device={d} /></div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 6px;
    padding: 0 12px 8px 20px;
    flex-shrink: 0;
  }
  .group {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .divider {
    width: 1px;
    height: 18px;
    background: var(--border-strong);
    margin: 0 4px;
  }
  .banner {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 12px 8px 20px;
    padding: 4px 8px;
    background: var(--bg-elevated);
    border-left: 3px solid var(--info);
    font-size: 12px;
  }
  .content {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-top: 1px solid var(--border);
  }
  .grid {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-auto-rows: minmax(240px, 1fr);
    gap: 4px;
    padding: 4px;
    overflow: auto;
  }
  .tabs {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .tabstrip {
    display: flex;
    height: 35px;
    background: var(--bg-tab-inactive);
    border-bottom: 1px solid var(--border);
    overflow-x: auto;
    flex-shrink: 0;
  }
  .tab {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 14px;
    border: none;
    border-right: 1px solid var(--border);
    background: var(--bg-tab-inactive);
    color: var(--fg-muted);
    cursor: pointer;
    position: relative;
  }
  .tab.active {
    background: var(--bg-tab-active);
    color: var(--fg-strong);
  }
  .tab.active::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    height: 1px;
    background: var(--accent);
  }
  .tabbody {
    flex: 1;
    min-height: 0;
  }
  .row {
    display: flex;
    gap: 8px;
  }
</style>
