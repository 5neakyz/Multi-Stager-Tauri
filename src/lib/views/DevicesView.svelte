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
  import type { CommandView } from '$lib/types';
  import { untrack } from 'svelte';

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
  const maint = $derived(app.commands.filter((c) => c.group === 'maintenance'));
  // Commands go to every connected device that is not staging (Rust picks them).
  const idle = $derived(devices.filter((d) => d.state !== 'staging' && d.state !== 'error'));
  let maintOpen = $state(false);
  let maintEl = $state<HTMLElement>();
  let maintBtn = $state<HTMLButtonElement>();
  let menuEl = $state<HTMLElement>();
  // Fixed (window) coordinates of the menu, so it floats over the view like a
  // menu-bar menu instead of taking part in the toolbar's layout.
  let menuPos = $state({ top: 0, left: 0 });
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

  async function sendMaint(c: CommandView) {
    maintOpen = false;
    if (c.destructive) {
      const ok = await confirm({
        title: `${c.label} on ${idle.length} device(s)?`,
        message: `Sends ${c.keys} to: ${idle.map((d) => d.port).join(', ')}`,
        detail: c.description,
        confirmLabel: c.label,
        danger: true,
      });
      if (!ok) return;
    }
    api.runCommand(c.id);
  }

  function toggleMaint() {
    if (maintOpen) return closeMaint();
    const r = maintBtn!.getBoundingClientRect();
    menuPos = { top: r.bottom + 2, left: r.left };
    maintOpen = true;
  }
  function closeMaint(refocus = false) {
    maintOpen = false;
    if (refocus) maintBtn?.focus();
  }

  // Once shown: keep the menu inside the window and focus its first item.
  $effect(() => {
    if (!maintOpen || !menuEl) return;
    const m = menuEl.getBoundingClientRect();
    const maxLeft = window.innerWidth - m.width - 4;
    const left = untrack(() => menuPos.left);
    if (left > maxLeft) menuPos = { ...untrack(() => menuPos), left: Math.max(4, maxLeft) };
    menuEl.querySelector<HTMLElement>('[role="menuitem"]')?.focus({ preventScroll: true });
  });

  function onMenuKey(e: KeyboardEvent) {
    const items = [...menuEl!.querySelectorAll<HTMLElement>('[role="menuitem"]')];
    const i = items.indexOf(document.activeElement as HTMLElement);
    const go = (n: number) => items[(n + items.length) % items.length]?.focus();
    if (e.key === 'ArrowDown') go(i + 1);
    else if (e.key === 'ArrowUp') go(i - 1);
    else if (e.key === 'Home') go(0);
    else if (e.key === 'End') go(items.length - 1);
    else if (e.key === 'Escape') closeMaint(true);
    else if (e.key === 'Tab') closeMaint();
    else return;
    if (e.key !== 'Tab') e.preventDefault();
  }

  // Close the maintenance menu on a click outside it, or when the window
  // resizes or loses focus (its fixed position would be stale).
  function onWindowPointer(e: PointerEvent) {
    if (maintOpen && maintEl && !maintEl.contains(e.target as Node)) closeMaint();
  }

  const selectDevice = (port: string) => {
    if (port !== app.settings.activeDevice) api.updateSettings({ activeDevice: port });
  };
</script>

<svelte:window
  onpointerdown={onWindowPointer}
  onresize={() => closeMaint()}
  onblur={() => closeMaint()}
/>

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
    {#if maint.length}
      <div class="menu-wrap" bind:this={maintEl}>
        <button
          bind:this={maintBtn}
          class="menu-title"
          class:open={maintOpen}
          title="Device maintenance commands — sent to all idle devices"
          aria-haspopup="menu"
          aria-expanded={maintOpen}
          disabled={!idle.length}
          onclick={toggleMaint}
          onkeydown={(e) => {
            if (e.key === 'ArrowDown' && !maintOpen) {
              e.preventDefault();
              toggleMaint();
            }
          }}
        >
          Maintenance
          <i class="codicon codicon-chevron-down"></i>
        </button>
        {#if maintOpen && idle.length}
          <div
            bind:this={menuEl}
            class="menu"
            role="menu"
            tabindex="-1"
            aria-label="Maintenance"
            style="top: {menuPos.top}px; left: {menuPos.left}px"
            onkeydown={onMenuKey}
          >
            {#each maint as c (c.id)}
              <button
                class="menu-item"
                role="menuitem"
                tabindex="-1"
                title={c.description}
                onmouseenter={(e) => e.currentTarget.focus({ preventScroll: true })}
                onclick={() => sendMaint(c)}
              >
                <span class="check">
                  {#if c.destructive}<i class="codicon codicon-warning"></i>{/if}
                </span>
                <span class="label">{c.label}{c.destructive ? '…' : ''}</span>
                <span class="keys">{c.keys}</span>
              </button>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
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
  .menu-wrap {
    position: relative;
  }
  /* Menu title, coloured like the screen buttons (.btn.secondary). */
  .menu-title {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 8px;
    border: 1px solid transparent;
    border-radius: 2px;
    background: var(--btn2-bg);
    color: var(--btn2-fg);
    font-size: 12px;
    line-height: 1;
    white-space: nowrap;
    cursor: pointer;
  }
  .menu-title .codicon {
    font-size: 12px;
    opacity: 0.7;
  }
  .menu-title:hover:not(:disabled),
  .menu-title.open {
    background: var(--btn2-bg-hover);
  }
  .menu-title:focus-visible {
    outline: 1px solid var(--focus);
  }
  .menu-title:disabled {
    opacity: 0.4;
    cursor: default;
  }
  /* Floats over the window (fixed), so opening it never moves anything. */
  .menu {
    position: fixed;
    z-index: 1000;
    min-width: 240px;
    padding: 4px 0;
    background: var(--bg-elevated);
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    box-shadow: var(--shadow);
    display: flex;
    flex-direction: column;
    outline: none;
  }
  .menu-item {
    display: grid;
    grid-template-columns: 20px 1fr auto;
    align-items: center;
    gap: 0 8px;
    height: 26px;
    margin: 0 4px;
    padding: 0 10px 0 4px;
    border: none;
    border-radius: 3px;
    background: transparent;
    color: var(--fg);
    font-size: 13px;
    text-align: left;
    white-space: nowrap;
    cursor: pointer;
  }
  .menu-item:hover,
  .menu-item:focus {
    background: var(--btn2-bg-hover);
    color: var(--btn2-fg);
    outline: none;
  }
  .menu-item .check {
    display: flex;
    justify-content: center;
    color: var(--warn);
    font-size: 12px;
  }
  .menu-item:hover .check,
  .menu-item:focus .check {
    color: inherit;
  }
  .menu-item .keys {
    padding-left: 24px;
    font-family: var(--term-font);
    font-size: 12px;
    opacity: 0.7;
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
