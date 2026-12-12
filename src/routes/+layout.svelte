<script lang="ts">
  import '../app.css';
  // Runner Terminal (Marathon-inspired) themes: tokens, fonts and motifs.
  import '@fontsource-variable/archivo/wdth.css';
  import '@fontsource-variable/jetbrains-mono';
  import '@fontsource/instrument-serif';
  import '@fontsource/silkscreen';
  import '../marathon.css';
  import '@vscode/codicons/dist/codicon.css';
  import '@xterm/xterm/css/xterm.css';
  import { onMount } from 'svelte';
  import { app, initApp } from '$lib/state/app.svelte';
  import { DEFAULT_THEME, familyOf } from '$lib/themes';

  let { children } = $props();

  // Start the Rust mirror exactly once for the lifetime of the webview.
  onMount(() => {
    initApp();
  });

  // Theme: chosen in Rust settings; "system" follows the OS. data-style picks
  // the family (vscode | marathon) so shared motifs can key off one attribute.
  let systemDark = $state(true);
  onMount(() => {
    const mq = matchMedia('(prefers-color-scheme: dark)');
    systemDark = mq.matches;
    const h = (e: MediaQueryListEvent) => (systemDark = e.matches);
    mq.addEventListener('change', h);
    return () => mq.removeEventListener('change', h);
  });

  $effect(() => {
    const t = app.settings?.theme ?? DEFAULT_THEME;
    const root = document.documentElement;
    root.dataset.theme = t === 'system' ? (systemDark ? 'dark' : 'light') : t;
    root.dataset.style = familyOf(t);
  });

  // No browser context menu / reload shortcuts in the desktop app.
  function onContext(e: MouseEvent) {
    const el = e.target as HTMLElement;
    if (!el.closest('input, textarea, .selectable')) e.preventDefault();
  }
</script>

<svelte:window oncontextmenu={onContext} />

{@render children()}
