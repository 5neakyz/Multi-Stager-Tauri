<script lang="ts">
  // Custom window title bar (the native frame is off: "decorations": false in
  // tauri.conf.json). The empty area drags the window and double-click
  // maximises/restores (data-tauri-drag-region); the buttons on the right are
  // Windows-style minimise / maximise / close. The OS still handles edge
  // resizing, snapping and the window shadow.
  import { onMount } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { app } from '$lib/state/app.svelte';

  const win = getCurrentWindow();
  let maximized = $state(false);
  let focused = $state(true);

  onMount(() => {
    const unlisten: (() => void)[] = [];
    const sync = () =>
      win
        .isMaximized()
        .then((m) => (maximized = m))
        .catch(() => {});
    sync();
    win.onResized(sync).then((u) => unlisten.push(u));
    win.onFocusChanged(({ payload }) => (focused = payload)).then((u) => unlisten.push(u));
    return () => unlisten.forEach((u) => u());
  });

  const VIEW_NAMES: Record<string, string> = {
    devices: 'Devices',
    setup: 'Setup',
    maintenance: 'Maintenance',
    tracker: 'Tracker',
    logs: 'Logs',
    devlog: 'Dev Log',
    power: 'Power Supply',
    dvr: 'DVR Monitor',
    settings: 'Settings',
    help: 'Help',
  };
  const viewName = $derived(VIEW_NAMES[app.settings?.activeView ?? 'devices'] ?? '');

  const minimize = () => win.minimize().catch(() => {});
  const toggleMax = () => win.toggleMaximize().catch(() => {});
  const close = () => win.close().catch(() => {});
</script>

<header class="titlebar" class:blurred={!focused} data-tauri-drag-region>
  <img class="icon" src="/app-icon.png" alt="" draggable="false" />
  <span class="title">Multi-Stager</span>
  {#if viewName}
    <span class="sep">—</span>
    <span class="view-name">{viewName}</span>
  {/if}
  <div class="controls">
    <button class="ctl" title="Minimise" aria-label="Minimise" onclick={minimize}>
      <i class="codicon codicon-chrome-minimize"></i>
    </button>
    <button
      class="ctl"
      title={maximized ? 'Restore' : 'Maximise'}
      aria-label={maximized ? 'Restore' : 'Maximise'}
      onclick={toggleMax}
    >
      <i class="codicon {maximized ? 'codicon-chrome-restore' : 'codicon-chrome-maximize'}"></i>
    </button>
    <button class="ctl close" title="Close" aria-label="Close" onclick={close}>
      <i class="codicon codicon-chrome-close"></i>
    </button>
  </div>
</header>

<style>
  .titlebar {
    height: 30px;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding-left: 10px;
    background: var(--titlebar-bg, var(--bg-activity));
    color: var(--titlebar-fg, var(--fg));
    border-bottom: 1px solid var(--border);
    font-size: 12px;
    user-select: none;
  }
  .titlebar.blurred {
    color: var(--fg-muted);
  }
  /* Children ignore the pointer so the whole bar stays a drag region. */
  .icon,
  .title,
  .sep,
  .view-name {
    pointer-events: none;
  }
  .icon {
    width: 16px;
    height: 16px;
  }
  .sep,
  .view-name {
    color: var(--fg-muted);
  }
  .controls {
    margin-left: auto;
    display: flex;
    align-self: stretch;
  }
  .ctl {
    width: 46px;
    display: flex;
    align-items: center;
    justify-content: center;
    border: none;
    background: transparent;
    color: inherit;
    cursor: default;
  }
  .ctl .codicon {
    font-size: 16px !important;
  }
  .ctl:hover {
    background: var(--statusbar-hover);
  }
  .ctl.close:hover {
    background: #c42b1c;
    color: #ffffff;
  }
  .ctl.close:active {
    background: #b22a1b;
  }
</style>
