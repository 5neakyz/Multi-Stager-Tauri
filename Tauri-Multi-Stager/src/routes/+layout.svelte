<script lang="ts">
  import '../app.css';
  import '@vscode/codicons/dist/codicon.css';
  import '@xterm/xterm/css/xterm.css';
  import { onMount } from 'svelte';
  import { app, initApp } from '$lib/state/app.svelte';

  let { children } = $props();

  // Start the Rust mirror exactly once for the lifetime of the webview.
  onMount(() => {
    initApp();
  });

  // Theme: chosen in Rust settings; "system" follows the OS.
  let systemDark = $state(true);
  onMount(() => {
    const mq = matchMedia('(prefers-color-scheme: dark)');
    systemDark = mq.matches;
    const h = (e: MediaQueryListEvent) => (systemDark = e.matches);
    mq.addEventListener('change', h);
    return () => mq.removeEventListener('change', h);
  });

  $effect(() => {
    const t = app.settings?.theme ?? 'dark';
    document.documentElement.dataset.theme =
      t === 'system' ? (systemDark ? 'dark' : 'light') : t;
  });

  // No browser context menu / reload shortcuts in the desktop app.
  function onContext(e: MouseEvent) {
    const el = e.target as HTMLElement;
    if (!el.closest('input, textarea, .selectable')) e.preventDefault();
  }
</script>

<svelte:window oncontextmenu={onContext} />

{@render children()}
