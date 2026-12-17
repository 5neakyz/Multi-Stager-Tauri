<script lang="ts">
  // Power Supply (Settings → Dev → Enable power supply): a Tenma 72-2535 /
  // 72-2550 bench supply on its own serial port, ported from the test
  // bench's program-powersupply.py. Rust owns the supply state
  // (`state://power`); this view shows it and sends requests. The form values
  // are kept in settings so they survive switching views and restarts.
  // Connect checks the supply answers and reserves its port; while connected
  // the meter (Rust) reads the measured volts and amps about once a second.
  // The IO board section drives a USB-OPTO-RLY88 relay board (`state://io`):
  // its port stays open from Connect to Disconnect.
  import { onDestroy } from 'svelte';
  import { api } from '$lib/api';
  import { amps, volts } from '$lib/format';
  import { app } from '$lib/state/app.svelte';
  import { confirm } from '$lib/state/ui.svelte';

  const SIM_PORT = 'SIMPSU';
  const SIM_IO_PORT = 'SIMIO';
  const p = $derived(app.power);
  const cfg = app.settings.power;

  let port = $state(cfg.port ?? '');
  let voltage = $state(cfg.voltage);
  let onMinutes = $state(cfg.onMinutes);
  let offMinutes = $state(cfg.offMinutes);
  let ioPort = $state(cfg.ioPort ?? '');

  const io = $derived(app.io);

  const cycling = $derived(p.cycle !== null);
  const locked = $derived(p.busy || cycling);
  const connected = $derived(p.connected);
  // While connected, the form shows the connected port.
  $effect(() => {
    if (p.connected && p.port && p.port !== port) port = p.port;
  });
  const ending = $derived(p.cycle?.phase === 'stopping' || p.cycle?.phase === 'interrupting');
  const unitPorts = $derived(new Set(app.devices.map((d) => d.port)));

  // Real serial ports, plus the simulated supply while the simulator is on.
  const portOptions = $derived.by(() => {
    const list = app.ports
      .filter((x) => !x.simulated)
      .map((x) => ({ name: x.name, label: `${x.name} — ${x.description}` }));
    if (app.settings.simulatorEnabled)
      list.push({ name: SIM_PORT, label: `${SIM_PORT} — Simulated Tenma supply` });
    if (port && !list.some((x) => x.name === port))
      list.unshift({ name: port, label: `${port} — not found` });
    return list;
  });
  const portIsUnit = $derived(unitPorts.has(port));

  // IO board ports: real ports, plus the simulated board while the simulator is on.
  const ioPortOptions = $derived.by(() => {
    const list = app.ports
      .filter((x) => !x.simulated)
      .map((x) => ({ name: x.name, label: `${x.name} — ${x.description}` }));
    if (app.settings.simulatorEnabled)
      list.push({ name: SIM_IO_PORT, label: `${SIM_IO_PORT} — Simulated IO board` });
    if (ioPort && !list.some((x) => x.name === ioPort))
      list.unshift({ name: ioPort, label: `${ioPort} — not found` });
    return list;
  });
  const ioTaken = (name: string) => unitPorts.has(name) || name === port;
  const ioConnectedPort = $derived(io.connected ? io.port : null);
  const CHANNELS = [1, 2, 3, 4, 5, 6, 7, 8];

  function save() {
    api.setPowerConfig({
      port: port || null,
      voltage,
      onMinutes: Math.max(1, Math.floor(Number(onMinutes) || 1)),
      offMinutes: Math.max(1, Math.floor(Number(offMinutes) || 1)),
      ioPort: ioPort || null,
    });
  }

  const setVoltage = () => api.powerSetVoltage(port, String(voltage));
  const toggle = () => api.powerToggleOutput(port);
  const refresh = () => api.powerRefresh(port);

  async function interrupt() {
    const ok = await confirm({
      title: 'Interrupt power cycle?',
      message: `The cycle ends now and the output on ${p.port ?? port} stays ${p.output === true ? 'ON' : p.output === false ? 'OFF' : 'as it is'}.`,
      detail: 'Use Stop instead to end the cycle with the output switched OFF.',
      confirmLabel: 'Interrupt',
    });
    if (ok) api.powerInterruptCycle();
  }

  async function runOrStop() {
    if (cycling) {
      api.powerStopCycle();
      return;
    }
    const on = Math.floor(Number(onMinutes));
    const off = Math.floor(Number(offMinutes));
    const ok = await confirm({
      title: 'Start power cycle?',
      message: `The output on ${port} will switch ON for ${on} min, then OFF for ${off} min, repeating until you press Stop or Interrupt.`,
      detail: `Each ON phase delivers the supply's current setpoint${p.setpoint ? ` (${p.setpoint} V)` : ''}. Stopping or closing the app switches the output OFF; Interrupt leaves it as it is.`,
      confirmLabel: 'Start cycle',
    });
    if (ok) api.powerStartCycle(port, on, off);
  }

  // Countdown for the current cycle phase.
  let now = $state(Date.now());
  const timer = setInterval(() => (now = Date.now()), 500);
  onDestroy(() => clearInterval(timer));

  function countdown(endsAt: number | null) {
    if (endsAt === null) return '--:--:--';
    const s = Math.max(0, Math.ceil((endsAt - now) / 1000));
    const pad = (n: number) => String(n).padStart(2, '0');
    return `${pad(Math.floor(s / 3600))}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`;
  }

  const phaseLabel = $derived(
    !p.cycle
      ? ''
      : p.cycle.phase === 'on'
        ? 'ON time left'
        : p.cycle.phase === 'off'
          ? 'OFF time left'
          : p.cycle.phase === 'starting'
            ? 'Starting…'
            : p.cycle.phase === 'interrupting'
              ? 'Interrupting…'
              : 'Stopping…',
  );
</script>

<div class="view-title">
  <span>Power Supply</span>
  <span class="spacer"></span>
  <span class="muted model">Tenma 72-2535 / 72-2550</span>
</div>

<div class="body">
  <!-- Live state -->
  <div class="status-card" class:on={p.output === true} class:off={p.output === false}>
    <div class="lamp" aria-hidden="true"><i class="codicon codicon-zap"></i></div>
    <div class="readout">
      <div class="out-label">Output</div>
      <div class="out-state out-main">{p.output === null ? 'Unknown' : p.output ? 'ON' : 'OFF'}</div>
    </div>
    <div class="readout">
      <div class="out-label">Setpoint</div>
      <div class="out-state mono">{p.setpoint ? `${p.setpoint} V` : '—'}</div>
    </div>
    <div class="readout" title="Measured at the output (VOUT1?)">
      <div class="out-label">Measured</div>
      <div class="out-state mono">{p.reading ? volts(p.reading.millivolts) : '—'}</div>
    </div>
    <div class="readout" title="Current draw at the output (IOUT1?), read about once a second">
      <div class="out-label">Current</div>
      <div class="out-state mono current">{p.reading ? amps(p.reading.milliamps) : '—'}</div>
    </div>
    {#if p.cycle}
      <div class="readout">
        <div class="out-label">{phaseLabel}</div>
        <div class="out-state mono">{countdown(p.cycle.phaseEndsAt)}</div>
      </div>
      <div class="readout">
        <div class="out-label">Cycles done</div>
        <div class="out-state mono">{p.cycle.completed}</div>
      </div>
    {/if}
  </div>
  <div class="message" class:error={p.error} role="status">
    {#if p.busy || p.cycle?.phase === 'starting' || ending}
      <i class="codicon codicon-loading codicon-modifier-spin"></i>
    {:else if p.error}
      <i class="codicon codicon-error"></i>
    {/if}
    <span class="selectable">{p.message}</span>
  </div>
  {#if p.readingError}
    <div class="message error" role="status">
      <i class="codicon codicon-warning"></i>
      <span class="selectable">Readings unavailable: {p.readingError} (retrying)</span>
    </div>
  {:else if !connected}
    <div class="message muted">Connect to the supply to see live voltage and current.</div>
  {/if}

  <section>
    <h2>Connection</h2>
    <div class="setting">
      <div class="name">Serial port</div>
      <div class="desc muted">
        The supply's USB port. 9600 baud, 8N1. Connect checks that the supply answers and keeps the
        port for it until Disconnect; the port is opened only while talking to the supply.
      </div>
      <div class="row">
        <select
          class="input port"
          bind:value={port}
          disabled={locked || connected}
          onchange={save}
          aria-label="Power supply serial port"
        >
          <option value="" disabled>Choose a port…</option>
          {#each portOptions as o (o.name)}
            <option value={o.name} disabled={unitPorts.has(o.name) || o.name === ioConnectedPort}>
              {o.label}{unitPorts.has(o.name)
                ? ' (connected as a unit)'
                : o.name === ioConnectedPort
                  ? ' (IO board)'
                  : ''}
            </option>
          {/each}
        </select>
        <button
          class="icon-btn"
          title="Refresh port list"
          aria-label="Refresh port list"
          disabled={locked || connected}
          onclick={() => api.refreshPorts()}
        >
          <i class="codicon codicon-refresh"></i>
        </button>
        {#if connected}
          <button class="btn secondary small" disabled={locked} onclick={() => api.powerDisconnect()}>
            Disconnect
          </button>
          <button class="btn secondary small" disabled={locked} onclick={refresh}>Read status</button>
        {:else}
          <button
            class="btn small"
            disabled={!port || locked || portIsUnit || port === ioConnectedPort}
            onclick={() => api.powerConnect(port)}
          >
            Connect
          </button>
        {/if}
      </div>
      <div class="message io-status" class:ok={connected} role="status">
        {#if connected}
          <i class="codicon codicon-pass-filled"></i>
          <span>Connected on {p.port}</span>
        {:else}
          <i class="codicon codicon-debug-disconnect"></i>
          <span>Not connected</span>
        {/if}
      </div>
      {#if portIsUnit}
        <div class="warn-note"><i class="codicon codicon-warning"></i> {port} is connected as a unit.</div>
      {/if}
    </div>
  </section>

  <section>
    <h2>Output</h2>
    <div class="setting">
      <div class="name">Voltage</div>
      <div class="desc muted">0 to 30 V, up to two decimals. The supply's reply is checked against it.</div>
      <form
        class="row"
        onsubmit={(e) => {
          e.preventDefault();
          setVoltage();
        }}
      >
        <span class="unit-input">
          <input
            class="input num"
            inputmode="decimal"
            bind:value={voltage}
            disabled={locked}
            onchange={save}
            aria-label="Voltage in volts"
          />
          <span class="unit">V</span>
        </span>
        <button class="btn secondary small" type="submit" disabled={!connected || locked}>
          Set voltage
        </button>
      </form>
    </div>
    <div class="setting">
      <div class="name">Output switch</div>
      <div class="desc muted">Reads the output state, then switches it the other way.</div>
      <div class="row">
        <button
          class="btn small"
          class:danger={p.output === true}
          disabled={!connected || locked}
          onclick={toggle}
        >
          <i class="codicon codicon-zap"></i>
          {p.output === true ? 'Output OFF' : p.output === false ? 'Output ON' : 'Toggle output'}
        </button>
      </div>
    </div>
  </section>

  <section>
    <h2>Power cycle</h2>
    <div class="setting">
      <div class="desc muted">
        Switch the output ON, wait, switch it OFF, wait, and repeat until stopped. Stop, an error,
        or closing the app leaves the output OFF. Interrupt ends the cycle and leaves the output as
        it is.
      </div>
      <div class="row cycle-row">
        <label class="field">
          <span class="field-label">Power ON for</span>
          <span class="unit-input">
            <input
              class="input num"
              type="number"
              min="1"
              step="1"
              bind:value={onMinutes}
              disabled={cycling}
              onchange={save}
            />
            <span class="unit">min</span>
          </span>
        </label>
        <label class="field">
          <span class="field-label">Power OFF for</span>
          <span class="unit-input">
            <input
              class="input num"
              type="number"
              min="1"
              step="1"
              bind:value={offMinutes}
              disabled={cycling}
              onchange={save}
            />
            <span class="unit">min</span>
          </span>
        </label>
        {#if cycling}
          <button
            class="btn secondary small run-btn"
            title="End the cycle and leave the output as it is"
            disabled={ending}
            onclick={interrupt}
          >
            <i class="codicon codicon-debug-pause"></i>
            {p.cycle?.phase === 'interrupting' ? 'Interrupting…' : 'Interrupt'}
          </button>
        {/if}
        <button
          class="btn small run-btn"
          class:danger={cycling}
          title={cycling ? 'End the cycle and switch the output OFF' : undefined}
          disabled={cycling ? p.cycle?.phase === 'stopping' : !connected || p.busy}
          onclick={runOrStop}
        >
          {#if cycling}
            <i class="codicon codicon-debug-stop"></i>
            {p.cycle?.phase === 'stopping' ? 'Stopping…' : 'Stop'}
          {:else}
            <i class="codicon codicon-play"></i> Run
          {/if}
        </button>
      </div>
    </div>
  </section>

  <section>
    <h2>IO board</h2>
    <div class="setting">
      <div class="name">Connection</div>
      <div class="desc muted">
        USB-OPTO-RLY88 relay board. The port stays open until you press Disconnect; the relays keep
        their state when it closes.
      </div>
      <div class="row">
        <select
          class="input port"
          bind:value={ioPort}
          disabled={io.connected}
          onchange={save}
          aria-label="IO board serial port"
        >
          <option value="" disabled>Choose a port…</option>
          {#each ioPortOptions as o (o.name)}
            <option value={o.name} disabled={ioTaken(o.name)}>
              {o.label}{unitPorts.has(o.name)
                ? ' (connected as a unit)'
                : o.name === port
                  ? ' (power supply)'
                  : ''}
            </option>
          {/each}
        </select>
        <button
          class="icon-btn"
          title="Refresh port list"
          aria-label="Refresh port list"
          disabled={io.connected}
          onclick={() => api.refreshPorts()}
        >
          <i class="codicon codicon-refresh"></i>
        </button>
        {#if io.connected}
          <button class="btn secondary small" onclick={() => api.ioDisconnect()}>Disconnect</button>
        {:else}
          <button
            class="btn small"
            disabled={!ioPort || ioTaken(ioPort)}
            onclick={() => api.ioConnect(ioPort)}
          >
            Connect
          </button>
        {/if}
      </div>
      <div class="message io-status" class:error={io.error} class:ok={io.connected} role="status">
        {#if io.error}
          <i class="codicon codicon-error"></i>
        {:else if io.connected}
          <i class="codicon codicon-pass-filled"></i>
        {:else}
          <i class="codicon codicon-debug-disconnect"></i>
        {/if}
        <span class="selectable">
          {io.connected ? `${io.port}: ${io.message}` : io.message}
        </span>
      </div>
    </div>
    <div class="setting">
      <div class="name">Channels</div>
      <div class="desc muted">Click a channel to switch its relay. Lit = relay powered.</div>
      <div class="channels" role="group" aria-label="IO board channels">
        {#each CHANNELS as ch (ch)}
          {@const on = io.channels[ch - 1] === true}
          <button
            class="channel"
            class:on
            aria-pressed={on}
            title={`Channel ${ch}: ${on ? 'ON — click to switch off' : 'OFF — click to switch on'}`}
            disabled={!io.connected}
            onclick={() => api.ioSetChannel(ch, !on)}
          >
            Ch{ch}
          </button>
        {/each}
      </div>
      <div class="row">
        <button class="btn secondary small" disabled={!io.connected} onclick={() => api.ioAllOff()}>
          All off
        </button>
        <button class="btn secondary small" disabled={!io.connected} onclick={() => api.ioRefresh()}>
          Read states
        </button>
      </div>
    </div>
  </section>
</div>

<style>
  .body {
    flex: 1;
    overflow: auto;
    padding: 16px max(20px, calc((100% - 760px) / 2)) 30px;
  }
  .model {
    font-size: 12px;
  }
  section {
    max-width: 760px;
  }
  h2 {
    font-size: 20px;
    font-weight: 600;
    margin: 22px 0 8px;
    color: var(--fg-strong);
  }
  .setting {
    padding: 10px 12px;
    margin-left: -12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    border-left: 2px solid transparent;
  }
  .setting:hover {
    background: var(--bg-hover);
    border-left-color: var(--border-strong);
  }
  .name {
    font-weight: 600;
    color: var(--fg-strong);
  }
  .row {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .cycle-row {
    align-items: flex-end;
    gap: 16px;
  }
  select.port {
    width: 320px;
  }
  .num {
    width: 90px;
  }
  .unit-input {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .unit {
    color: var(--fg-muted);
    font-size: 12px;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .field-label {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-muted);
  }
  .run-btn {
    min-width: 90px;
  }
  .warn-note {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--warn);
    font-size: 12px;
  }

  /* ---- live state ---- */
  .status-card {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px 28px;
    max-width: 736px;
    padding: 14px 16px;
    border: 1px solid var(--border-strong);
    border-left: 4px solid var(--neutral);
    border-radius: 4px;
    background: var(--bg-elevated);
  }
  .status-card.on {
    border-left-color: var(--pass);
  }
  .status-card.off {
    border-left-color: var(--fail);
  }
  .lamp {
    width: 40px;
    height: 40px;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: 50%;
    background: var(--bg-hover);
    color: var(--fg-muted);
  }
  .lamp .codicon {
    font-size: 22px !important;
  }
  .on .lamp {
    background: color-mix(in srgb, var(--pass) 25%, transparent);
    color: var(--pass);
  }
  .readout {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .out-label {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-muted);
  }
  .out-state {
    font-size: 20px;
    font-weight: 600;
    color: var(--fg-strong);
  }
  .on .out-main,
  .on .current {
    color: var(--pass);
  }
  .message {
    display: flex;
    gap: 6px;
    align-items: center;
    max-width: 736px;
    margin-top: 8px;
    min-height: 20px;
    color: var(--fg-muted);
  }
  .message.error {
    color: var(--fail);
  }

  /* ---- IO board ---- */
  .io-status {
    margin-top: 2px;
  }
  .io-status.ok {
    color: var(--pass);
  }
  .channels {
    display: grid;
    grid-template-columns: repeat(4, 72px);
    gap: 8px;
    margin: 4px 0 4px;
  }
  .channel {
    height: 34px;
    border: 1px solid var(--border-strong);
    border-radius: 4px;
    background: var(--bg-elevated);
    color: var(--fg-strong);
    font-weight: 600;
    cursor: pointer;
  }
  .channel:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .channel.on {
    background: color-mix(in srgb, var(--pass) 30%, transparent);
    border-color: var(--pass);
    color: var(--pass);
  }
  .channel:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
