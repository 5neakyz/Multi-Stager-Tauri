<script module lang="ts">
  // When each slot entered its current status (port -> status key + time).
  // Module-level so the elapsed time survives switching views.
  const since = new Map<string, { key: string; at: number }>();
</script>

<script lang="ts">
  // Bench dashboard: one large tile per slot (name, status colour and text,
  // IMEI, time in this status, unit counters), readable from across the bench.
  // The Terminal button opens that slot's terminal in Tabs view.
  import { api } from '$lib/api';
  import { app, runDevice } from '$lib/state/app.svelte';
  import { hms, percent, phaseLabel, slotLabel, stateLabel } from '$lib/format';
  import type { DeviceView, RunDevice, Verdict } from '$lib/types';

  let { devices }: { devices: DeviceView[] } = $props();

  type Tone = 'pass' | 'fail' | 'warn' | 'busy' | 'idle';
  interface Status {
    tone: Tone;
    label: string;
    sub: string | null;
    /** Spinner next to the label. */
    spin: boolean;
  }

  // Same rules as the DevicePanel header, reduced to a colour and a few words.
  function status(device: DeviceView, rd: RunDevice | null): Status {
    const run = app.run;
    const slot = run?.running && run.auto ? (rd?.slot ?? null) : null;
    const active = slot
      ? slot === 'staging' || slot === 'retrying'
      : !!rd && !!run?.running && !['passed', 'failed', 'cancelled'].includes(rd.phase);

    if (rd && slot && !active && slot !== 'done') {
      if (slot === 'noImei') return { tone: 'warn', label: 'No IMEI', sub: 'Check unit', spin: false };
      if (slot === 'booting' || slot === 'checking')
        return { tone: 'busy', label: slotLabel[slot], sub: null, spin: true };
      return { tone: 'idle', label: slotLabel[slot], sub: null, spin: false };
    }
    if (rd && active) {
      const step = rd.stepIndex != null ? run?.steps[rd.stepIndex] : undefined;
      const parts: string[] = [];
      if (step) parts.push(`Step ${rd.stepIndex! + 1}/${run!.steps.length}: ${step.label}`);
      if (rd.phase === 'postStaging' && rd.action) parts.push(rd.action);
      let phase = phaseLabel[rd.phase];
      if (rd.phase === 'transferring') phase += ` ${percent(rd.sent, rd.total).toFixed(0)}%`;
      parts.push(phase);
      return {
        tone: 'busy',
        label: slot === 'retrying' ? 'Retrying' : 'Staging',
        sub: parts.join(' · '),
        spin: true,
      };
    }
    if (rd && rd.ok === false)
      return {
        tone: 'fail',
        label: rd.phase === 'cancelled' ? 'Cancelled' : 'Failed',
        sub: rd.message,
        spin: false,
      };
    if (rd && rd.ok === true) {
      if (rd.verified)
        return { tone: 'pass', label: 'Passed', sub: slot ? 'Swap unit' : null, spin: false };
      return { tone: 'warn', label: 'Staged', sub: 'Awaiting connection', spin: true };
    }
    // No run result for this slot: show the connection state.
    if (device.state === 'error' || device.state === 'unresponsive')
      return { tone: 'fail', label: stateLabel[device.state], sub: device.detail, spin: false };
    if (device.state === 'probing' || device.state === 'staging')
      return { tone: 'busy', label: stateLabel[device.state], sub: null, spin: true };
    return { tone: 'idle', label: stateLabel[device.state], sub: null, spin: false };
  }

  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(t);
  });

  const tiles = $derived(
    devices.map((d) => {
      const rd = runDevice(d.port);
      const s = status(d, rd);
      const key = `${s.tone}|${s.label}`;
      let entry = since.get(d.port);
      if (!entry || entry.key !== key) {
        entry = { key, at: Date.now() };
        since.set(d.port, entry);
      }
      return {
        device: d,
        rd,
        s,
        at: entry.at,
        imei: rd?.imei ?? d.fields.imei,
        iccid: d.fields.iccid,
        counters: !!app.run?.auto && !!rd,
        retry: !!app.run?.running && !!app.run.auto && rd?.slot === 'done' && rd.ok === false,
      };
    }),
  );

  const cols = $derived(devices.length <= 1 ? 1 : devices.length <= 4 ? 2 : devices.length <= 9 ? 3 : 4);

  // Opens the slot's terminal in Tabs view.
  const open = (port: string) => api.updateSettings({ viewMode: 'tabs', activeDevice: port });

  // Which value was just copied (port|label), shows a tick for a moment.
  let copied = $state<string | null>(null);
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  async function copy(key: string, value: string) {
    try {
      await navigator.clipboard.writeText(value);
      copied = key;
      clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => (copied = null), 1200);
    } catch {
      /* clipboard unavailable: nothing to do */
    }
  }

  const vc = (x: Verdict | null) => (x ? `v-${x}` : '');
  const vi = (x: Verdict | null) =>
    x === 'pass' ? 'codicon-pass' : x === 'fail' ? 'codicon-error' : x === 'warn' ? 'codicon-warning' : '';
</script>

{#snippet idRow(port: string, label: string, value: string | null)}
  <div class="id">
    <span class="k">{label}</span>
    <span class="val mono selectable">{value ?? '—'}</span>
    {#if value}
      <button
        class="icon-btn copy"
        class:done={copied === `${port}|${label}`}
        title="Copy {label}"
        aria-label="Copy {label}"
        onclick={() => copy(`${port}|${label}`, value)}
      >
        <i class="codicon {copied === `${port}|${label}` ? 'codicon-check' : 'codicon-copy'}"></i>
      </button>
    {/if}
  </div>
{/snippet}

{#snippet field(label: string, value: string | null, verdict: Verdict | null, title = '')}
  <div class="field {vc(verdict)}" title={title || label}>
    <span class="k">{label}</span>
    <span class="val mono">{value ?? '—'}</span>
    {#if vi(verdict)}<i class="codicon {vi(verdict)}"></i>{/if}
  </div>
{/snippet}

<div class="dash" style="grid-template-columns: repeat({cols}, minmax(0, 1fr));">
  {#each tiles as t (t.device.port)}
    {@const f = t.device.fields}
    {@const v = t.device.verdicts}
    <div class="tile {t.s.tone}">
      <div class="top">
        <span class="name">{t.device.port}</span>
        {#if f.family}<span class="badge">{f.family}</span>{/if}
        {#if t.device.simulated}<span class="badge">SIM</span>{/if}
        <span class="spacer"></span>
        <span class="elapsed mono" title="Time in this status">{hms(now - t.at)}</span>
      </div>

      <div class="ids">
        {@render idRow(t.device.port, 'IMEI', t.imei)}
        {@render idRow(t.device.port, 'ICCID', t.iccid)}
      </div>

      <div class="fields">
        {@render field('FW', f.fwVersion, v.fwVersion, 'Firmware version (checked against the firmware file name)')}
        {@render field('Server IP', f.serverIp, v.serverIp, 'Server IP (checked against the personality HostIP)')}
        {@render field('Server', f.serverConnection, v.serverConnection, 'Server connection')}
        {@render field('GPRS', f.gprs, v.gprs)}
        {@render field('GPS', f.gps, v.gps, 'GPS fix')}
        {@render field(
          'BT name',
          f.btName,
          v.btName,
          v.btName === 'pass'
            ? 'Bluetooth name: matches the last 6 digits of the IMEI'
            : 'Bluetooth name: does not match the last 6 digits of the IMEI',
        )}
      </div>

      <div class="status">
        {#if t.s.spin}<i class="codicon codicon-loading codicon-modifier-spin"></i>{/if}
        {t.s.label}
      </div>
      <div class="bottom">
        <span class="sub" title={t.s.sub ?? ''}>{t.s.sub ?? ''}</span>
        <span class="spacer"></span>
        {#if t.retry}
          <button
            class="btn secondary small"
            title="Stage this unit again"
            onclick={() => api.autoRetry(t.device.port)}
          >
            <i class="codicon codicon-debug-restart"></i> Retry
          </button>
        {/if}
        {#if t.counters && t.rd}
          <span
            class="counters mono"
            title="Units in this slot this session: ✓ passed, ! left before going all green, ✗ failed staging"
          >
            <span>✓{t.rd.unitsPassed}</span>
            <span>!{t.rd.unitsUnverified}</span>
            <span>✗{t.rd.unitsFailed}</span>
          </span>
        {/if}
        <button
          class="btn secondary small"
          title="Open {t.device.port} terminal"
          onclick={() => open(t.device.port)}
        >
          <i class="codicon codicon-terminal"></i> Terminal
        </button>
      </div>
    </div>
  {/each}
</div>

<style>
  .dash {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-auto-rows: minmax(340px, 1fr);
    gap: 6px;
    padding: 6px;
    overflow: auto;
  }
  .tile {
    --tone: var(--neutral);
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    padding: 12px 16px;
    background: color-mix(in srgb, var(--tone) 14%, var(--bg-elevated));
    border: 1px solid color-mix(in srgb, var(--tone) 45%, var(--border));
    border-left: 8px solid var(--tone);
    color: var(--fg);
  }
  .tile.pass {
    --tone: var(--pass);
  }
  .tile.fail {
    --tone: var(--fail);
  }
  .tile.warn {
    --tone: var(--warn);
  }
  .tile.busy {
    --tone: var(--info);
  }
  .top,
  .bottom {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .name {
    font-size: 20px;
    font-weight: 600;
    color: var(--fg-strong);
  }
  .elapsed {
    font-size: 18px;
    color: var(--fg-muted);
  }
  .ids {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .id {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font-size: 18px;
  }
  .id .k {
    width: 52px;
    flex-shrink: 0;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .id .val {
    color: var(--fg-strong);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .copy {
    flex-shrink: 0;
    color: var(--fg-muted);
  }
  .copy:hover {
    color: var(--fg-strong);
  }
  .copy.done {
    color: var(--pass-fg);
  }
  .fields {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 4px 16px;
    padding: 6px 0;
    border-top: 1px solid color-mix(in srgb, var(--tone) 30%, var(--border));
    border-bottom: 1px solid color-mix(in srgb, var(--tone) 30%, var(--border));
    font-size: 14px;
  }
  .field {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .field .k {
    flex-shrink: 0;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .field .val {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .field:not([class*='v-']) .val {
    color: var(--fg);
  }
  .field .codicon {
    font-size: 14px !important;
  }
  .status {
    flex: 1;
    display: flex;
    align-items: flex-end;
    gap: 10px;
    min-height: 0;
    font-size: clamp(28px, 4.5vw, 64px);
    font-weight: 700;
    line-height: 1.05;
    color: var(--tone);
    overflow: hidden;
  }
  .tile.idle .status {
    color: var(--fg-muted);
  }
  .status .codicon {
    font-size: 0.7em !important;
  }
  .sub {
    min-width: 0;
    min-height: 1.3em;
    font-size: 15px;
    color: var(--fg);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .counters {
    display: inline-flex;
    gap: 12px;
    font-size: 18px;
  }
  .counters span:nth-child(1) {
    color: var(--pass-fg);
  }
  .counters span:nth-child(2) {
    color: var(--warn-fg);
  }
  .counters span:nth-child(3) {
    color: var(--fail-fg);
  }
  .spacer {
    flex: 1;
  }
</style>
