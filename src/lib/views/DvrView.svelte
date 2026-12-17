<script lang="ts">
  // DVR Monitor (Settings → Dev → Enable DVR monitor). Rust parks a unit on
  // its DVR Commissioning screen (ESC 9 e o), records every change to a log,
  // and runs the production check on each power-on: Connected + storage
  // reported (cameras are shown but not judged; they are tested in service).
  // Each PASS goes to dvr_records.csv. This view shows `state://dvr`, the
  // `dvr://change` lines and the bench supply's live readings. To commission
  // or decommission, the operator unlocks the keys and types on the unit's
  // terminal. The one DVR action here is Update: it installs the Setup → DVR
  // update package (`state://dvr-update`), and the F/W cell is green when the
  // DVR already runs that version, red when it doesn't.
  import { onDestroy } from 'svelte';
  import { api } from '$lib/api';
  import { amps, bytes, volts } from '$lib/format';
  import { confirm } from '$lib/state/ui.svelte';
  import { app, isRunning } from '$lib/state/app.svelte';
  import { unlockDvrKeys } from '$lib/dvrKeys';
  import type {
    DvrCamera,
    DvrChange,
    DvrSnapshot,
    DvrUpdateView,
    DvrView,
    DeviceView,
  } from '$lib/types';

  const TIMELINE_LIMIT = 300;

  let now = $state(Date.now());
  const timer = setInterval(() => (now = Date.now()), 500);
  onDestroy(() => clearInterval(timer));

  const byPort = $derived(new Map(app.dvr.map((d) => [d.port, d])));
  const cards = $derived(app.devices.map((dev) => ({ dev, dvr: byPort.get(dev.port) ?? null })));
  const power = $derived(app.dvr.find((d) => d.power !== null) ?? null);
  // Live supply readings (Settings → Dev → Power supply).
  const supply = $derived(app.settings.powerSupply ? app.power : null);
  const benchOn = $derived(power?.power ?? supply?.output ?? null);
  const running = $derived(isRunning());
  const canStart = (dev: DeviceView, d: DvrView | null) =>
    dev.state === 'ready' && !d?.monitoring && !running;
  const startable = $derived(cards.filter((c) => canStart(c.dev, c.dvr)).map((c) => c.dev.port));
  const monitoring = $derived(app.dvr.some((d) => d.monitoring));

  // ---- DVR firmware (Setup → DVR update) ---------------------------------------------
  const fwFile = $derived(app.dvrFirmware);
  /** The latest version, when the file exists and has one. */
  const latest = $derived(fwFile.fileExists ? fwFile.version : null);
  const updates = $derived(new Map(app.dvrUpdates.map((u) => [u.port, u])));

  /** Same rule as Rust: `1.0.1_2.18-9` matches `2.18-9` (or the full string). */
  function fwMatches(fw: string | null | undefined, version: string) {
    const f = (fw ?? '').trim();
    const v = version.trim();
    return !!f && !!v && (f === v || f.split('_').pop() === v);
  }
  function fwTone(fw: string | null | undefined): '' | 'ok' | 'bad' {
    if (!latest || !fw) return '';
    return fwMatches(fw, latest) ? 'ok' : 'bad';
  }
  const canUpdate = (dev: DeviceView, u: DvrUpdateView | null) =>
    dev.state === 'ready' && !running && fwFile.fileExists && !u?.active;
  function updateTitle(dev: DeviceView, u: DvrUpdateView | null) {
    if (!fwFile.path) return 'Choose the DVR firmware file in Setup → DVR update';
    if (!fwFile.fileExists) return `${fwFile.fileName} not found: choose it again in Setup`;
    if (running) return 'Not during a run';
    if (u?.active) return 'Updating';
    if (dev.state !== 'ready') return 'The unit must be at its main menu (Ready)';
    return `Install ${fwFile.fileName} on this DVR`;
  }

  async function startUpdate(dev: DeviceView, d: DvrView | null) {
    const fw = d?.snapshot?.fwVersion ?? null;
    const same = !!latest && fwMatches(fw, latest);
    const ok = await confirm({
      title: `Update the DVR on ${dev.port}?`,
      message:
        `Installs ${fwFile.fileName}${fwFile.version ? ` (version ${fwFile.version})` : ''}. ` +
        `The DVR reports ${fw ?? 'no firmware version yet'}.` +
        (same ? ' It already runs this version.' : ''),
      detail:
        'Takes about 4 minutes: the package goes to the tracker (which restarts), the tracker ' +
        'sends it to the DVR, then the DVR reboots. Keep the bench powered. Typed keys are ' +
        'blocked until it finishes.',
      confirmLabel: 'Update',
    });
    if (ok) api.dvrUpdateStart(dev.port);
  }

  // Update progress: the stage each phase belongs to.
  const STAGES = ['Package → tracker', 'Tracker restart', 'DVR connected', 'Tracker → DVR', 'DVR reboot'];
  const STAGE_OF: Record<string, number> = {
    pushing: 0,
    storing: 1,
    connecting: 2,
    opening: 3,
    updating: 3,
    rebooting: 4,
  };
  function stageTone(u: DvrUpdateView, i: number) {
    const at = STAGE_OF[u.phase] ?? STAGES.length;
    return i < at ? 'done' : i === at ? 'now' : '';
  }
  /** The progress bar for the current stage: percent and text, or null. */
  function updateBar(u: DvrUpdateView): { pct: number; text: string } | null {
    if (u.phase === 'pushing' && u.total > 0)
      return { pct: (100 * u.sent) / u.total, text: `${bytes(u.sent)} / ${bytes(u.total)}` };
    if (u.phase === 'updating' && u.dvrProgress) {
      const [a, b] = u.dvrProgress;
      return { pct: b > 0 ? (100 * a) / b : 0, text: `${bytes(a)} / ${bytes(b)}` };
    }
    return null;
  }
  function elapsed(u: DvrUpdateView) {
    const s = Math.max(0, Math.floor(((u.finishedAt ?? now) - u.startedAt) / 1000));
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  }

  function changesFor(port: string): DvrChange[] {
    const out: DvrChange[] = [];
    for (let i = app.dvrChanges.length - 1; i >= 0 && out.length < TIMELINE_LIMIT; i--) {
      if (app.dvrChanges[i].port === port) out.push(app.dvrChanges[i]);
    }
    return out;
  }

  function age(d: DvrView | null): { text: string; tone: '' | 'stale' | 'bad' } {
    if (!d?.lastAt) return { text: 'no frame yet', tone: d?.monitoring ? 'stale' : '' };
    const ms = Math.max(0, now - d.lastAt);
    const text = ms < 60_000 ? `${Math.floor(ms / 1000)} s ago` : `${Math.floor(ms / 60_000)} min ago`;
    if (!d.monitoring) return { text, tone: '' };
    if (d.phase === 'error' || (d.phase === 'entering' && d.lastAt)) return { text, tone: 'bad' };
    return { text, tone: ms > d.staleMs ? 'stale' : '' };
  }

  function countdown(endsAt: number) {
    const s = Math.max(0, Math.ceil((endsAt - now) / 1000));
    return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  }

  const PHASE: Record<string, string> = {
    idle: 'Idle',
    entering: 'Opening screen',
    watching: 'Watching',
    paused: 'Paused',
    error: 'Error',
  };

  const pendingUid = (c: DvrCamera) => !c.uid || /^0+$/.test(c.uid);
  function camTone(c: DvrCamera) {
    if (!c.detected) return 'off';
    if (c.status === '03' && c.err === '00') return 'ok';
    return pendingUid(c) ? 'pending' : 'bad';
  }
  /** "1000GB" → true; "Not reported by DVR" → false (same rule as Rust). */
  const storageOk = (s: DvrSnapshot) => {
    const m = /\b(\d+)\s*(GB|TB)\b/i.exec(s.storage ?? '');
    return !!m && Number(m[1]) > 0;
  };

  function toggleKeys(d: DvrView) {
    if (d.unlocked) api.dvrSetUnlocked(d.port, false);
    else unlockDvrKeys(d.port);
  }
  function camTitle(c: DvrCamera) {
    if (!c.detected) return `${c.pos}: camera not detected`;
    return `${c.pos}\nUID ${c.uid ?? '?'}\nSTATUS ${c.status ?? '?'} · ERR ${c.err ?? '?'}\n${c.model ?? ''}`;
  }
  const connected = (d: DvrView | null) =>
    !!d?.snapshot?.status?.flags.some((f) => f.toLowerCase() === 'connected');
</script>

<div class="view-title">
  <span>DVR Monitor</span>
  <span class="spacer"></span>
  <button
    class="btn secondary small"
    disabled={startable.length === 0}
    title="Start monitoring every ready unit"
    onclick={() => api.dvrStart(startable)}
  >
    <i class="codicon codicon-play"></i> Start all
  </button>
  <button class="btn secondary small" disabled={!monitoring} onclick={() => api.dvrStop()}>
    <i class="codicon codicon-debug-stop"></i> Stop all
  </button>
  <button class="btn secondary small" onclick={() => api.revealPath('dvrLog')} title="Show dvr-monitor.log in the logs folder">
    <i class="codicon codicon-folder-opened"></i> Show log file
  </button>
</div>

<div class="body">
  {#if power || supply}
    <div class="power" class:on={benchOn === true} class:off={benchOn === false}>
      <i class="codicon codicon-zap"></i>
      <span>
        Bench power {benchOn === null ? 'unknown' : benchOn ? 'ON' : 'OFF'}{power?.cycle
          ? ` · cycle ${power.cycle}`
          : ''}
      </span>
      {#if supply?.reading}
        <span class="meter mono" title="Measured at the supply output, about once a second">
          {volts(supply.reading.millivolts)} · <b>{amps(supply.reading.milliamps)}</b>
        </span>
      {:else if supply?.readingError}
        <span class="meter muted" title={supply.readingError}>no supply readings</span>
      {:else if supply && !supply.connected}
        <span class="meter muted">connect the supply in Power Supply for readings</span>
      {/if}
    </div>
  {/if}

  {#each cards as { dev, dvr: d } (dev.port)}
    {@const a = age(d)}
    {@const u = updates.get(dev.port) ?? null}
    {@const snap = d?.snapshot ?? null}
    {@const changes = changesFor(dev.port)}
    <section class="card" class:alarm={d?.gapAlarm}>
      <header>
        <span class="port mono">{dev.port}</span>
        <span class="imei mono muted selectable">{d?.imei ?? dev.fields.imei ?? 'IMEI unknown'}</span>
        {#if d?.monitoring}
          <span class="chip phase {d.phase}">{d.once ? 'Capture once' : PHASE[d.phase]}</span>
        {/if}
        <span class="age {a.tone}" title="Time since the last DVR screen frame">
          <i class="codicon codicon-pulse"></i>
          {a.text}
        </span>
        <span class="spacer"></span>
        {#if u?.active}
          <button class="btn small danger" title="Stop the DVR update" onclick={() => api.dvrUpdateCancel(dev.port)}>
            <i class="codicon codicon-debug-stop"></i> Cancel update
          </button>
        {:else if fwFile.path}
          <button
            class="btn small"
            class:secondary={!!latest && fwMatches(d?.snapshot?.fwVersion, latest)}
            disabled={!canUpdate(dev, u)}
            title={updateTitle(dev, u)}
            onclick={() => startUpdate(dev, d)}
          >
            <i class="codicon codicon-cloud-download"></i> Update
          </button>
        {/if}
        {#if d?.monitoring && !d.once}
          <button
            class="btn small"
            class:secondary={!d.unlocked}
            class:warn={d.unlocked}
            title={d.unlocked
              ? 'Typed keys go to the DVR screen. Click to lock them again.'
              : 'Typed keys are blocked so they cannot trigger DVR actions. Click to unlock (commission / decommission).'}
            onclick={() => toggleKeys(d)}
          >
            <i class="codicon {d.unlocked ? 'codicon-unlock' : 'codicon-lock'}"></i>
            {d.unlocked ? 'Keys unlocked' : 'Keys locked'}
          </button>
        {/if}
        {#if d?.monitoring}
          <button class="btn small danger" onclick={() => api.dvrStop([dev.port])}>
            <i class="codicon codicon-debug-stop"></i> Stop
          </button>
        {:else}
          <button class="btn small" disabled={!canStart(dev, d)} onclick={() => api.dvrStart([dev.port])}>
            <i class="codicon codicon-play"></i> Start
          </button>
          <button
            class="btn secondary small"
            disabled={!canStart(dev, d)}
            title="Open the DVR screen, record one snapshot, return to the main menu"
            onclick={() => api.dvrCaptureOnce(dev.port)}
          >
            Capture once
          </button>
        {/if}
      </header>

      {#if d?.message}
        <div class="message" class:error={d.error}>
          {#if d.monitoring && d.phase === 'entering'}
            <i class="codicon codicon-loading codicon-modifier-spin"></i>
          {/if}
          {d.message}
        </div>
      {/if}
      {#if dev.state !== 'ready' && !d?.monitoring && !u?.active}
        <div class="message muted">The unit must be at its main menu (Ready) to start.</div>
      {/if}

      {#if u}
        {@const bar = updateBar(u)}
        <div class="update {u.phase}">
          <div class="update-head">
            {#if u.active}
              <i class="codicon codicon-loading codicon-modifier-spin"></i>
            {:else if u.phase === 'passed'}
              <i class="codicon codicon-pass"></i>
            {:else if u.phase === 'failed'}
              <i class="codicon codicon-error"></i>
            {:else}
              <i class="codicon codicon-circle-slash"></i>
            {/if}
            <b>DVR update</b>
            <span class="mono muted">{u.fileName}</span>
            <span class="spacer"></span>
            <span class="mono muted" title="Time taken">{elapsed(u)}</span>
            {#if !u.active}
              <button class="icon-btn" title="Dismiss" aria-label="Dismiss" onclick={() => api.dvrUpdateDismiss(dev.port)}>
                <i class="codicon codicon-close"></i>
              </button>
            {/if}
          </div>
          {#if u.active}
            <ol class="stages">
              {#each STAGES as label, i (label)}
                <li class={stageTone(u, i)}>{label}</li>
              {/each}
            </ol>
          {/if}
          <div class="update-msg">
            {#if u.phase === 'failed'}FAIL · {:else if u.phase === 'passed'}PASS · {/if}{u.message}
          </div>
          {#if u.active && bar}
            <div class="bar-row">
              <div class="bar"><div style="width: {bar.pct.toFixed(1)}%"></div></div>
              <span class="mono muted">{bar.text}</span>
            </div>
          {/if}
          {#if u.dvrState !== null && u.active}
            <div class="muted small mono">9 e u · State {u.dvrState}{u.dvrStateText ? `, ${u.dvrStateText}` : ''}</div>
          {/if}
          {#if u.startingVersion || u.currentVersion}
            <div class="muted small">
              F/W <span class="mono">{u.startingVersion ?? '?'}</span> →
              <span class="mono fw {fwTone(u.currentVersion)}">{u.currentVersion ?? '?'}</span>
              {#if u.version}<span>· package {u.version}</span>{/if}
            </div>
          {/if}
        </div>
      {/if}

      {#if d?.gapAlarm}
        <div class="banner fail">
          <i class="codicon codicon-error"></i> The DVR has been silent for over 5 minutes with the power ON.
        </div>
      {/if}

      {#if snap}
        {#if !connected(d)}
          <div class="nodvr">
            <i class="codicon codicon-circle-slash"></i> No DVR connected
            <span class="muted">· DVR Status 0x{snap.status?.code ?? '??'}</span>
          </div>
        {:else}
          <div class="grid">
            <div class="cell wide">
              <div class="label">Storage <span class="muted">· decides the pass</span></div>
              <div class="value storage" class:ok={storageOk(snap)} class:waiting={!storageOk(snap)}>
                <span class="mono">{snap.storage ?? '—'}</span>
              </div>
            </div>
            <div class="cell">
              <div class="label">Analog hub</div>
              <div class="value">{snap.analogHub ?? '—'}</div>
            </div>
            <div class="cell">
              <div class="label">DVR type</div>
              <div class="value">{snap.dvrType ? `${snap.dvrType[0]} (${snap.dvrType[1]})` : '—'}</div>
            </div>
            <div class="cell">
              <div class="label">MAC</div>
              <div class="value mono selectable">{snap.mac ?? '—'}</div>
            </div>
            <div class="cell">
              <div class="label">F/W {#if latest}<span class="muted">· latest {latest}</span>{/if}</div>
              <div
                class="value fw {fwTone(snap.fwVersion)}"
                title={latest
                  ? fwTone(snap.fwVersion) === 'ok'
                    ? `Matches ${fwFile.fileName}`
                    : `Not ${latest} (${fwFile.fileName})`
                  : 'Choose the DVR firmware file in Setup → DVR update to compare'}
              >
                <span class="mono selectable">{snap.fwVersion ?? '—'}</span>
                {#if fwTone(snap.fwVersion) === 'ok'}
                  <span class="chip ok">latest</span>
                {:else if fwTone(snap.fwVersion) === 'bad'}
                  <span class="chip bad">outdated</span>
                {/if}
              </div>
            </div>
            <div class="cell">
              <div class="label">Last server connection</div>
              <div class="value mono">{snap.lastServerSecs ?? '—'} s</div>
            </div>
            <div class="cell wide">
              <div class="label">DVR status <span class="mono">0x{snap.status?.code}</span></div>
              <div class="value chips">
                {#each snap.status?.flags ?? [] as f (f)}<span class="chip">{f}</span>{/each}
              </div>
            </div>
            <div class="cell">
              <div class="label">Battery <span class="mono">0x{snap.battery?.code ?? '??'}</span></div>
              <div class="value">
                {snap.battery?.mv != null ? `${snap.battery.mv} mV` : '—'}
                {#if snap.battery?.state}<span class="chip">{snap.battery.state}</span>{/if}
              </div>
            </div>
            <div class="cell wide">
              <div class="label">Fault code</div>
              <div
                class="value fault"
                class:ok={snap.fault?.code === 0}
                class:transient={d?.fault?.severity === 'transient'}
                class:bad={!!snap.fault && snap.fault.code !== 0 && d?.fault?.severity !== 'transient'}
              >
                <span class="mono">{snap.fault?.code ?? '—'}</span>
                <span class="fault-text">
                  {snap.fault?.text ?? d?.fault?.meaning ?? ''}
                  {#if d?.fault?.name && d.fault.name !== 'unknown'}
                    <span class="muted mono">{d.fault.name}</span>
                  {/if}
                </span>
              </div>
            </div>
          </div>
        {/if}

        <div class="label">Cameras <span class="muted">· info only, not part of the pass (tested in service)</span></div>
        <div class="cams" aria-label="Camera slots">
          {#each snap.cameras as c (c.pos)}
            <div class="cam {camTone(c)}" title={camTitle(c)}>
              <i class="codicon codicon-device-camera-video"></i>
              <span class="cam-pos">{c.pos}</span>
              <span class="cam-state mono">
                {c.detected ? (camTone(c) === 'pending' ? 'pending' : `${c.status} / ${c.err}`) : '—'}
              </span>
            </div>
          {/each}
        </div>
      {:else if d?.monitoring}
        <div class="nodvr muted">Waiting for the DVR screen…</div>
      {/if}

      {#if d?.check && d.monitoring}
        <div class="check" class:pass={d.check.passed === true} class:fail={d.check.passed === false}>
          <span class="label">Production check · {d.check.label}</span>
          {#if d.check.passed === null}
            <span>waiting · closes in {countdown(d.check.endsAt)}</span>
          {:else if d.check.passed}
            <span><i class="codicon codicon-pass"></i> PASS {d.check.text}</span>
          {:else}
            <span><i class="codicon codicon-error"></i> FAIL · {d.check.text}</span>
          {/if}
        </div>
      {/if}

      {#if d?.file}
        <div class="file muted" title="DVR monitor log (all ports). Each PASS is also saved to dvr_records.csv in the records folder.">
          <i class="codicon codicon-file"></i>
          <code class="selectable">{d.file}</code>
        </div>
      {/if}

      {#if changes.length}
        <div class="timeline-head">
          <span class="label">Changes (newest first)</span>
          <span class="spacer"></span>
          <button class="icon-btn" title="Clear (files are kept)" aria-label="Clear changes" onclick={() => api.clearDvr(dev.port)}>
            <i class="codicon codicon-clear-all"></i>
          </button>
        </div>
        <ol class="timeline">
          {#each changes as c (c.seq)}
            <li class={c.kind}>
              <span class="time mono">{c.time}</span>
              <span class="lines mono selectable">{c.lines.join('\n')}</span>
            </li>
          {/each}
        </ol>
      {/if}
    </section>
  {:else}
    <div class="empty-note muted">Connect a unit in Setup to monitor its DVR.</div>
  {/each}
</div>

<style>
  .body {
    flex: 1;
    overflow: auto;
    padding: 16px max(20px, calc((100% - 980px) / 2)) 30px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .view-title .btn {
    margin-left: 6px;
  }
  header .spacer,
  .timeline-head .spacer {
    flex: 1;
  }
  .power {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--fg-muted);
  }
  .power.on {
    color: var(--pass-fg);
  }
  .meter {
    margin-left: 8px;
    color: var(--fg-strong);
  }
  .btn.warn {
    border-color: var(--warn);
    color: var(--warn-fg);
    background: color-mix(in srgb, var(--warn) 18%, transparent);
  }
  .storage .mono {
    font-size: 16px;
    font-weight: 600;
  }
  .storage.ok .mono {
    color: var(--pass-fg);
  }
  .storage.waiting .mono {
    color: var(--warn-fg);
  }
  .card {
    border: 1px solid var(--border-strong);
    border-left: 4px solid var(--neutral);
    border-radius: 4px;
    background: var(--bg-elevated);
    padding: 12px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .card.alarm {
    border-left-color: var(--fail);
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .port {
    font-size: 16px;
    font-weight: 600;
    color: var(--fg-strong);
  }
  .chip {
    display: inline-flex;
    align-items: center;
    padding: 1px 7px;
    border-radius: 10px;
    border: 1px solid var(--border-strong);
    font-size: 11px;
    color: var(--fg);
    background: var(--bg-hover);
  }
  .phase.watching {
    border-color: var(--pass);
    color: var(--pass-fg);
  }
  .phase.entering,
  .phase.paused {
    border-color: var(--warn);
    color: var(--warn-fg);
  }
  .phase.error {
    border-color: var(--fail);
    color: var(--fail-fg);
  }
  .age {
    display: inline-flex;
    gap: 4px;
    align-items: center;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .age.stale {
    color: var(--warn-fg);
  }
  .age.bad {
    color: var(--fail-fg);
  }
  .message {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--fg-muted);
    font-size: 12px;
  }
  .message.error {
    color: var(--fail-fg);
  }
  .banner {
    display: flex;
    gap: 6px;
    align-items: center;
    padding: 6px 10px;
    border-radius: 3px;
  }
  .banner.fail {
    color: var(--fail-fg);
    background: color-mix(in srgb, var(--fail) 14%, transparent);
  }
  .nodvr {
    display: flex;
    gap: 6px;
    align-items: center;
    padding: 10px;
    border-radius: 3px;
    background: var(--bg-hover);
    color: var(--neutral);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 8px 16px;
  }
  .cell.wide {
    grid-column: span 2;
  }
  .label {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-muted);
  }
  .value {
    color: var(--fg-strong);
    display: flex;
    gap: 6px;
    align-items: center;
    flex-wrap: wrap;
    min-height: 20px;
  }
  .fault .mono {
    font-size: 16px;
    font-weight: 600;
  }
  .fault.ok .mono {
    color: var(--pass-fg);
  }
  .fault.transient .mono {
    color: var(--warn-fg);
  }
  .fault.bad .mono {
    color: var(--fail-fg);
  }
  .fault-text {
    display: inline-flex;
    gap: 6px;
    flex-wrap: wrap;
  }
  .cams {
    display: grid;
    grid-template-columns: repeat(8, minmax(0, 1fr));
    gap: 6px;
  }
  .cam {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 8px 4px;
    border-radius: 3px;
    border: 1px solid var(--border-strong);
    background: var(--bg-hover);
    color: var(--neutral);
    font-size: 11px;
  }
  .cam .codicon {
    font-size: 18px !important;
  }
  .cam-pos {
    font-weight: 600;
  }
  .cam.ok {
    border-color: var(--pass);
    color: var(--pass-fg);
    background: color-mix(in srgb, var(--pass) 14%, transparent);
  }
  .cam.pending {
    border-color: var(--warn);
    color: var(--warn-fg);
  }
  .cam.bad {
    border-color: var(--fail);
    color: var(--fail-fg);
    background: color-mix(in srgb, var(--fail) 14%, transparent);
  }
  .check {
    display: flex;
    gap: 10px;
    align-items: center;
    color: var(--fg-muted);
  }
  .check.pass span:last-child {
    color: var(--pass-fg);
    font-weight: 600;
  }
  .check.fail span:last-child {
    color: var(--fail-fg);
    font-weight: 600;
  }
  .file {
    display: flex;
    gap: 6px;
    align-items: center;
    font-size: 12px;
    min-width: 0;
  }
  .file code {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .timeline-head {
    display: flex;
    align-items: center;
  }
  .timeline {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 260px;
    overflow: auto;
    border-top: 1px solid var(--border);
    font-size: 12px;
  }
  .timeline li {
    display: flex;
    gap: 10px;
    padding: 3px 0;
    border-bottom: 1px solid var(--border);
  }
  .timeline .time {
    color: var(--fg-muted);
    flex-shrink: 0;
  }
  .timeline .lines {
    white-space: pre-wrap;
  }
  .timeline li.power {
    background: var(--bg-hover);
    font-weight: 600;
  }
  .timeline li.gap .lines {
    color: var(--warn-fg);
  }
  .timeline li.pass .lines {
    color: var(--pass-fg);
  }
  .timeline li.fail .lines {
    color: var(--fail-fg);
  }
  .timeline li.info .lines {
    color: var(--fg-muted);
  }
  .empty-note {
    padding: 20px 0;
  }
  .fw.ok .mono {
    color: var(--pass-fg);
    font-weight: 600;
  }
  .fw.bad .mono {
    color: var(--fail-fg);
    font-weight: 600;
  }
  .chip.ok {
    border-color: var(--pass);
    color: var(--pass-fg);
  }
  .chip.bad {
    border-color: var(--fail);
    color: var(--fail-fg);
  }
  .update {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 10px;
    border: 1px solid var(--border-strong);
    border-left: 3px solid var(--focus);
    border-radius: 3px;
    background: var(--bg-hover);
  }
  .update.passed {
    border-left-color: var(--pass);
  }
  .update.failed {
    border-left-color: var(--fail);
  }
  .update.cancelled {
    border-left-color: var(--warn);
  }
  .update-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .update-head .spacer {
    flex: 1;
  }
  .update.passed .update-head .codicon-pass,
  .update.passed .update-msg {
    color: var(--pass-fg);
  }
  .update.failed .update-head .codicon-error,
  .update.failed .update-msg {
    color: var(--fail-fg);
  }
  .update.cancelled .update-msg {
    color: var(--warn-fg);
  }
  .stages {
    display: flex;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: 11px;
  }
  .stages li {
    flex: 1;
    padding: 2px 6px;
    border-radius: 2px;
    border: 1px solid var(--border-strong);
    color: var(--fg-muted);
    text-align: center;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .stages li.done {
    border-color: var(--pass);
    color: var(--pass-fg);
  }
  .stages li.now {
    border-color: var(--focus);
    color: var(--fg-strong);
    font-weight: 600;
  }
  .bar-row {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 12px;
  }
  .bar {
    flex: 1;
    height: 6px;
    border-radius: 3px;
    background: var(--border);
    overflow: hidden;
  }
  .bar > div {
    height: 100%;
    background: var(--focus);
    transition: width 0.3s;
  }
  .small {
    font-size: 12px;
  }
</style>
