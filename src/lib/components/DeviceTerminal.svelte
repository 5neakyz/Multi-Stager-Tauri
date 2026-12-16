<script lang="ts">
  // Live device terminal (xterm.js).
  //
  // Lossless across remounts (tab switches):
  //   1. subscribe to live chunks (queued until step 2 completes)
  //   2. fetch Rust's scrollback: { data, end }  → write it
  //   3. write queued + live chunks, skipping bytes below `end`
  // Every chunk carries its absolute byte offset, so nothing is shown twice
  // and nothing is missed whichever arrives first.
  //
  // Keystrokes go to Rust (send_input), which maps them (Backspace → 0x08…)
  // and decides the targets (broadcast setting). Units the DVR monitor has
  // locked receive nothing; a banner over the terminal says so.
  import { onDestroy, onMount } from 'svelte';
  import { Terminal } from '@xterm/xterm';
  import { FitAddon } from '@xterm/addon-fit';
  import { api } from '$lib/api';
  import { unlockDvrKeys } from '$lib/dvrKeys';
  import { decodeBase64, subscribeTerminal } from '$lib/terminalBus';

  let { port, onfocus }: { port: string; onfocus?: () => void } = $props();

  let host: HTMLDivElement;

  // ---- "keys locked" banner -------------------------------------------------------
  const LOCK_BANNER_MS = 5000;
  let locked = $state<string[]>([]);
  let lockTimer: ReturnType<typeof setTimeout> | undefined;
  const selfLocked = $derived(locked.includes(port));
  function showLocked(ports: string[]) {
    locked = ports;
    clearTimeout(lockTimer);
    lockTimer = setTimeout(() => (locked = []), LOCK_BANNER_MS);
  }
  function hideLocked() {
    clearTimeout(lockTimer);
    locked = [];
  }
  async function unlock() {
    if (await unlockDvrKeys(port)) hideLocked();
  }
  onDestroy(() => clearTimeout(lockTimer));

  function themeFromCss() {
    const cs = getComputedStyle(document.documentElement);
    const v = (n: string) => cs.getPropertyValue(n).trim();
    return {
      background: v('--term-bg'),
      foreground: v('--term-fg'),
      cursor: v('--term-cursor'),
      cursorAccent: v('--term-bg'),
      selectionBackground: v('--term-selection'),
    };
  }

  const FALLBACK_FONT = "Consolas, 'Courier New', monospace";
  const termFont = () =>
    getComputedStyle(document.documentElement).getPropertyValue('--term-font').trim() || FALLBACK_FONT;

  onMount(() => {
    const term = new Terminal({
      fontFamily: FALLBACK_FONT,
      fontSize: 13,
      lineHeight: 1.1,
      scrollback: 5000,
      cursorBlink: false,
      cursorStyle: 'bar',
      convertEol: false,
      theme: themeFromCss(),
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host);

    // ---- output -----------------------------------------------------------------
    let end = -1; // -1 until the history snapshot has been written
    const queue: [number, Uint8Array][] = [];
    // Scroll pinning. Each unit redraw starts a fresh page (Rust appends
    // cursor-home + clear-scrollback to ESC[2J), which would snap the view
    // to the bottom every second. If the user has scrolled up — e.g. to read
    // the top of the 28-line Status screen in a small panel — keep them on
    // that line across redraws. Scrolling back to the bottom unpins.
    let pinnedY: number | null = null;
    let busy = 0; // writes in flight
    const out = (bytes: Uint8Array) => {
      // With no write in flight the viewport reflects only the user (our
      // callbacks below restore the pin), so sample their position here.
      if (busy === 0) {
        const b = term.buffer.active;
        pinnedY = b.viewportY < b.baseY ? b.viewportY : null;
      }
      busy++;
      term.write(bytes, () => {
        busy--;
        if (pinnedY != null) term.scrollToLine(Math.min(pinnedY, term.buffer.active.baseY));
      });
    };
    const write = (offset: number, bytes: Uint8Array) => {
      const stop = offset + bytes.length;
      if (stop <= end) return; // already shown (was in the snapshot)
      if (offset < end) bytes = bytes.subarray(end - offset);
      out(bytes);
      end = stop;
    };
    const unsubscribe = subscribeTerminal(port, {
      data: (offset, bytes) => (end < 0 ? queue.push([offset, bytes]) : write(offset, bytes)),
      cleared: () => {
        pinnedY = null;
        term.reset();
      },
    });
    api
      .getTerminalHistory(port)
      .then((h) => {
        out(decodeBase64(h.data));
        end = h.end;
      })
      .catch(() => {
        end = 0;
      })
      .finally(() => {
        for (const [o, b] of queue) write(o, b);
        queue.length = 0;
      });

    // ---- input ------------------------------------------------------------------
    term.onData((data) =>
      api.sendInput(data, port).then((r) => {
        if (r?.locked.length) showLocked(r.locked);
        else if (r?.sent && locked.length) hideLocked();
      }),
    );
    term.attachCustomKeyEventHandler((e) => {
      if (e.type !== 'keydown' || !e.ctrlKey) return true;
      const k = e.key.toLowerCase();
      // Ctrl+C with a selection copies (P-29) instead of sending ^C.
      if (k === 'c' && term.hasSelection()) {
        navigator.clipboard.writeText(term.getSelection());
        term.clearSelection();
        return false;
      }
      // Ctrl+V: let the browser paste (arrives via onData).
      if (k === 'v') return false;
      return true;
    });
    term.textarea?.addEventListener('focus', () => onfocus?.());

    // ---- sizing & theme ---------------------------------------------------------------
    let raf = 0;
    const ro = new ResizeObserver(() => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(() => {
        if (host.clientWidth > 0 && host.clientHeight > 0) {
          try {
            fit.fit();
          } catch {
            /* hidden */
          }
        }
      });
    });
    ro.observe(host);
    // Colours and font follow the theme. A webfont (the Runner themes use
    // JetBrains Mono) must be loaded before xterm measures its cells, so the
    // font is only switched once document.fonts has it; the fit then
    // recalculates columns for the new cell width.
    let disposed = false;
    const applyLook = async () => {
      term.options.theme = themeFromCss();
      const ff = termFont();
      if (ff === term.options.fontFamily) return;
      try {
        await document.fonts.load(`${term.options.fontSize}px ${ff}`);
      } catch {
        /* fall through: the browser falls back down the stack */
      }
      if (disposed || ff !== termFont()) return;
      term.options.fontFamily = ff;
      if (host.clientWidth > 0 && host.clientHeight > 0) {
        try {
          fit.fit();
        } catch {
          /* hidden */
        }
      }
    };
    applyLook();
    const mo = new MutationObserver(() => applyLook());
    mo.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-theme', 'data-style'],
    });

    return () => {
      disposed = true;
      cancelAnimationFrame(raf);
      unsubscribe();
      ro.disconnect();
      mo.disconnect();
      term.dispose();
    };
  });
</script>

<div class="wrap">
  <div class="terminal" bind:this={host}></div>
  {#if locked.length}
    <div class="locked" role="alert">
      <i class="codicon codicon-lock"></i>
      <span class="text">
        {#if selfLocked}
          <b>Keys locked</b>: {port} is being DVR-monitored, so nothing was sent.
        {:else}
          <b>Not sent to {locked.join(', ')}</b>: locked by the DVR monitor.
        {/if}
      </span>
      {#if selfLocked}
        <button class="btn small" onclick={unlock}>
          <i class="codicon codicon-unlock"></i> Unlock…
        </button>
      {/if}
      <button class="btn secondary small" onclick={() => api.updateSettings({ activeView: 'dvr' })}>
        DVR Monitor
      </button>
      <button class="icon-btn" title="Dismiss" aria-label="Dismiss" onclick={hideLocked}>
        <i class="codicon codicon-close"></i>
      </button>
    </div>
  {/if}
</div>

<style>
  .wrap {
    position: relative;
    width: 100%;
    height: 100%;
  }
  .locked {
    position: absolute;
    left: 8px;
    right: 8px;
    top: 8px;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
    border: 1px solid var(--warn);
    border-radius: 4px;
    background: color-mix(in srgb, var(--warn) 22%, var(--bg-elevated));
    color: var(--fg-strong);
    font-size: 12px;
    z-index: 5;
    box-shadow: 0 2px 8px rgb(0 0 0 / 30%);
  }
  .locked .codicon-lock {
    color: var(--warn-fg);
  }
  .locked .text {
    flex: 1;
    min-width: 0;
  }
  .terminal {
    width: 100%;
    height: 100%;
    padding: 4px 0 0 8px;
    background: var(--term-bg);
    overflow: hidden;
  }
  .terminal :global(.xterm) {
    height: 100%;
  }
  .terminal :global(.xterm-viewport) {
    background: var(--term-bg) !important;
  }
</style>
