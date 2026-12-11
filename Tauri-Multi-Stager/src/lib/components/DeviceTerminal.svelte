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
  // and decides the targets (broadcast setting).
  import { onMount } from 'svelte';
  import { Terminal } from '@xterm/xterm';
  import { FitAddon } from '@xterm/addon-fit';
  import { api } from '$lib/api';
  import { decodeBase64, subscribeTerminal } from '$lib/terminalBus';

  let { port, onfocus }: { port: string; onfocus?: () => void } = $props();

  let host: HTMLDivElement;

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

  onMount(() => {
    const term = new Terminal({
      fontFamily: "Consolas, 'Courier New', monospace",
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
    term.onData((data) => api.sendInput(data, port));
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
    const mo = new MutationObserver(() => (term.options.theme = themeFromCss()));
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });

    return () => {
      cancelAnimationFrame(raf);
      unsubscribe();
      ro.disconnect();
      mo.disconnect();
      term.dispose();
    };
  });
</script>

<div class="terminal" bind:this={host}></div>

<style>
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
