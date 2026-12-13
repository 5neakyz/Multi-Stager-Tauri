<script lang="ts">
  // One device: status header (N-3), verdict chips (P-23/U-4), per-device run
  // phase + progress (N-4), result (P-14), and the live terminal (P-17).
  // Everything shown comes from the Rust mirror.
  import { api } from '$lib/api';
  import { app, runDevice } from '$lib/state/app.svelte';
  import { confirm } from '$lib/state/ui.svelte';
  import { bytes, percent, phaseLabel, slotLabel, stateLabel } from '$lib/format';
  import type { DeviceView, Verdict } from '$lib/types';
  import DeviceTerminal from './DeviceTerminal.svelte';

  let { device, onfocus }: { device: DeviceView; onfocus?: () => void } = $props();

  const rd = $derived(runDevice(device.port));
  // Auto stage slot state, while an auto session runs.
  const slot = $derived(app.run?.running && app.run.auto ? (rd?.slot ?? null) : null);
  const active = $derived(
    slot
      ? slot === 'staging' || slot === 'retrying'
      : !!rd && !!app.run?.running && !['passed', 'failed', 'cancelled'].includes(rd.phase),
  );
  const waiting = $derived(slot === 'waiting' || slot === 'booting' || slot === 'checking');

  // Auto stage: a unit that staged OK is Passed once Rust has seen all its
  // checks green (rd.verified). `unmet` is only for the hover text.
  // FW / server IP only when the session has that step.
  const unmet = $derived.by(() => {
    const v = device.verdicts;
    const kinds = new Set(app.run?.steps.map((s) => s.kind) ?? []);
    const out: string[] = [];
    if (kinds.has('firm') && v.fwVersion !== 'pass') out.push('FW');
    if (kinds.has('pers') && v.serverIp !== 'pass') out.push('server IP');
    if (v.serverConnection !== 'pass') out.push('server connected');
    if (v.gps !== 'pass') out.push('GPS');
    return out;
  });
  // green / orange / red for a finished auto slot.
  const autoResult = $derived(
    !slot || active || rd?.ok == null
      ? null
      : rd.ok === false
        ? 'fail'
        : rd.verified
          ? 'pass'
          : 'warn',
  );
  const pct = $derived(rd ? percent(rd.sent, rd.total) : 0);
  const step = $derived(
    rd && rd.stepIndex != null ? app.run?.steps[rd.stepIndex] : undefined,
  );
  const dotClass = $derived(
    waiting
      ? 'probing'
      : autoResult
        ? autoResult
        : rd?.ok === false && !active
        ? 'fail'
        : device.state === 'ready' && rd?.ok === true
          ? 'pass'
          : device.state,
  );

  const f = $derived(device.fields);
  const v = $derived(device.verdicts);
  const vc = (x: Verdict | null) => (x ? `v-${x}` : '');
  const vi = (x: Verdict | null) =>
    x === 'pass' ? 'codicon-pass' : x === 'fail' ? 'codicon-error' : x === 'warn' ? 'codicon-warning' : '';

  async function abort() {
    const ok = await confirm({
      title: `Abort ${device.port}?`,
      message: 'The current transfer is cancelled; other devices continue.',
      confirmLabel: 'Abort',
      danger: true,
    });
    if (ok) api.cancelRun(device.port);
  }

  const simPresent = $derived(device.simUnitPresent);

  // Which field was just copied (shows a tick for a moment). View-only state.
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
</script>

{#snippet chip(label: string, value: string | null, verdict: Verdict | null, title = '')}
  <span class="chip {vc(verdict)}" title={title || label}>
    <span class="k">{label}</span>
    <span class="val mono">{value ?? '—'}</span>
    {#if vi(verdict)}<i class="codicon {vi(verdict)}"></i>{/if}
  </span>
{/snippet}

{#snippet copyChip(label: string, value: string | null)}
  <span class="chip" title={label}>
    <span class="k">{label}</span>
    <span class="val mono selectable">{value ?? '—'}</span>
    {#if value}
      <button
        class="icon-btn copy"
        class:done={copied === label}
        title="Copy {label}"
        aria-label="Copy {label}"
        onclick={() => copy(label, value)}
      >
        <i class="codicon {copied === label ? 'codicon-check' : 'codicon-copy'}"></i>
      </button>
    {/if}
  </span>
{/snippet}

<div class="panel">
  <header class="head">
    <span class="dot {dotClass}"></span>
    <span class="port">{device.port}</span>
    {#if f.family}<span class="badge">{f.family}</span>{/if}
    {#if device.simulated}<span class="badge" title="Simulated unit">SIM</span>{/if}
    <span class="muted">{stateLabel[device.state]}</span>

    {#if rd}
      <span class="sep"></span>
      {#if slot && !active && slot !== 'done'}
        <span class="phase" class:v-warn={slot === 'noImei'}>
          {#if slot === 'checking' || slot === 'booting'}
            <i class="codicon codicon-loading codicon-modifier-spin"></i>
          {:else if slot === 'noImei'}
            <i class="codicon codicon-warning"></i>
          {/if}
          {slotLabel[slot]}
        </span>
      {:else if active}
        <span class="phase">
          {#if slot === 'retrying'}<span class="v-warn">Retrying ·</span>{/if}
          {#if step}<span class="muted">Step {rd.stepIndex! + 1}/{app.run!.steps.length}</span>
            {step.label} ·{/if}
          {#if rd.phase === 'postStaging' && rd.action}<span class="muted">After staging</span>
            {rd.action} ·{/if}
          {phaseLabel[rd.phase]}
          {#if rd.phase === 'transferring'}<span class="mono">{pct.toFixed(0)}%</span>{/if}
        </span>
      {:else if autoResult === 'pass'}
        <span class="v-pass result"><i class="codicon codicon-pass-filled"></i> Passed: swap unit</span>
      {:else if autoResult === 'warn'}
        <span class="v-warn result" title="Waiting for: {unmet.join(', ')}">
          <i class="codicon codicon-loading codicon-modifier-spin"></i> Staged: awaiting connection
        </span>
      {:else if autoResult === 'fail'}
        <span class="v-fail result selectable" title={rd.message ?? ''}>
          <i class="codicon codicon-error"></i>
          {rd.phase === 'cancelled' ? 'Cancelled: staging stopped' : 'Failed: staging unsuccessful'}
        </span>
        {#if slot === 'done'}
          <button
            class="btn secondary small"
            title="Stage this unit again"
            onclick={() => api.autoRetry(device.port)}
          >
            <i class="codicon codicon-debug-restart"></i> Retry
          </button>
        {/if}
      {:else if rd.ok === true}
        <span class="v-pass result"><i class="codicon codicon-pass-filled"></i> Passed</span>
      {:else if rd.ok === false}
        <span class="v-fail result selectable" title={rd.message ?? ''}>
          <i class="codicon codicon-error"></i> {rd.message}
        </span>
      {/if}
    {/if}

    <span class="spacer"></span>
    {#if app.run?.auto && rd && (rd.unitsPassed || rd.unitsFailed || rd.unitsUnverified)}
      <span
        class="units mono"
        title="Units in this slot this session: ✓ passed (all checks green), ! staged but left before going all green, ✗ failed staging"
      >
        <span class="v-pass">✓{rd.unitsPassed}</span>
        {#if rd.unitsUnverified}<span class="v-warn">!{rd.unitsUnverified}</span>{/if}
        {#if rd.unitsFailed}<span class="v-fail">✗{rd.unitsFailed}</span>{/if}
      </span>
    {/if}
    {#if simPresent != null && app.settings.autoStage}
      <button
        class="icon-btn"
        title={simPresent
          ? 'Pull unit: the simulated unit goes silent (the port stays open)'
          : 'Insert new unit: random IMEI, boots with debug output'}
        aria-label={simPresent ? 'Pull simulated unit' : 'Insert new simulated unit'}
        onclick={() =>
          simPresent ? api.simPullUnit(device.port) : api.simInsertUnit(device.port)}
      >
        <i class="codicon {simPresent ? 'codicon-debug-disconnect' : 'codicon-plug'}"></i>
      </button>
    {/if}
    {#if active}
      <button class="icon-btn" title="Abort this device" aria-label="Abort" onclick={abort}>
        <i class="codicon codicon-debug-stop"></i>
      </button>
    {/if}
    <button
      class="icon-btn"
      title="Clear terminal"
      aria-label="Clear terminal"
      onclick={() => api.clearTerminal(device.port)}
    >
      <i class="codicon codicon-clear-all"></i>
    </button>
  </header>

  <div class="fields">
    {#if slot && device.state === 'unresponsive'}
      <span class="muted detail"><i class="codicon codicon-circle-large-outline"></i> No unit in this slot</span>
    {:else if device.state === 'error' || device.state === 'unresponsive'}
      <span class="v-fail detail selectable"><i class="codicon codicon-warning"></i> {device.detail}</span>
    {:else}
      {@render copyChip('IMEI', f.imei)}
      {@render copyChip('ICCID', f.iccid)}
      {@render chip('FW', f.fwVersion, v.fwVersion, 'Firmware version (checked against the firmware file name)')}
      {@render chip('SRVR', f.serverIp, v.serverIp, 'Server IP (checked against the personality HostIP)')}
      {@render chip('', f.serverConnection, v.serverConnection, 'Server connection')}
      {@render chip('GPRS', f.gprs, v.gprs)}
      {@render chip('GPS', f.gps, v.gps, 'GPS fix')}
      {@render chip(
        'BT name',
        f.btName,
        v.btName,
        v.btName === 'pass'
          ? 'Bluetooth name — matches the last 6 digits of the IMEI'
          : 'Bluetooth name — does not match the last 6 digits of the IMEI (Maintenance → Reset Bluetooth Name)',
      )}
    {/if}
    {#if rd && active && rd.total}
      <span class="spacer"></span>
      <span class="muted mono small">{bytes(rd.sent)} / {bytes(rd.total)}</span>
    {/if}
  </div>

  <div
    class="progress"
    class:ok={autoResult ? autoResult === 'pass' : rd?.ok === true}
    class:warn={autoResult === 'warn'}
    class:bad={rd?.ok === false}
  >
    <div style="width: {rd ? (rd.ok != null ? 100 : pct) : 0}%"></div>
  </div>

  <div class="term">
    <DeviceTerminal port={device.port} {onfocus} />
  </div>
</div>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    height: 100%;
    background: var(--term-bg);
    border: 1px solid var(--border);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 6px 0 10px;
    background: var(--bg-sidebar);
    white-space: nowrap;
    overflow: hidden;
    flex-shrink: 0;
  }
  .port {
    font-weight: 600;
    color: var(--fg-strong);
  }
  .sep {
    width: 1px;
    height: 14px;
    background: var(--border-strong);
  }
  .phase,
  .result {
    display: inline-flex;
    gap: 4px;
    align-items: center;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .spacer {
    flex: 1;
  }
  .units {
    display: inline-flex;
    gap: 6px;
    font-size: 11px;
  }
  .fields {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 14px;
    padding: 4px 10px;
    min-height: 26px;
    background: var(--bg-sidebar);
    border-top: 1px solid var(--border);
    font-size: 12px;
    flex-shrink: 0;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .chip .k {
    color: var(--fg-muted);
    font-size: 11px;
  }
  .chip .val {
    color: inherit;
  }
  .chip:not([class*='v-']) .val {
    color: var(--fg);
  }
  .chip .codicon {
    font-size: 13px !important;
  }
  .copy {
    width: 18px;
    height: 18px;
    margin-left: -2px;
    color: var(--fg-muted);
  }
  .copy:hover {
    color: var(--fg-strong);
  }
  .copy.done {
    color: var(--pass-fg);
  }
  .detail {
    display: inline-flex;
    gap: 4px;
    align-items: center;
  }
  .small {
    font-size: 11px;
  }
  .term {
    flex: 1;
    min-height: 0;
  }
</style>
