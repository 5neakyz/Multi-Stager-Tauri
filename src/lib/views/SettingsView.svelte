<script lang="ts">
  // Settings (P-28, N-5): VS Code settings-editor style. All values are Rust
  // settings, persisted in settings.json.
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { api } from '$lib/api';
  import { notifyError } from '$lib/state/notify.svelte';
  import { app, isRunning } from '$lib/state/app.svelte';
  import type { SimBehaviour, SimDevice, SimDvr, SimModel, SimSpeed, Theme, ViewMode } from '$lib/types';
  import { MARATHON_CREDIT, THEMES, type ThemeInfo } from '$lib/themes';
  import { ui } from '$lib/state/ui.svelte';

  const s = $derived(app.settings);
  const running = $derived(isRunning());

  const GITHUB_URL = 'https://github.com/5neakyz/Multi-Stager-Tauri';
  const openGithub = () => openUrl(GITHUB_URL).catch((e) => notifyError(String(e)));

  // Three tabs only, to keep navigation simple. The open tab is a view pref
  // (ui.svelte.ts), so it survives switching views.
  const tabs = [
    { id: 'general', label: 'General', icon: 'codicon-settings' },
    { id: 'appearance', label: 'Appearance', icon: 'codicon-symbol-color' },
    { id: 'dev', label: 'Dev', icon: 'codicon-beaker' },
  ] as const;

  // ---- simulated devices (Dev tab); every edit goes to Rust ----
  const MAX_SIMS = 16; // sim::MAX_DEVICES
  const SIM_MODELS: { value: SimModel; label: string }[] = [
    { value: 'sg14', label: 'SG14' },
    { value: 'ml12', label: 'ML12' },
    { value: 'sg301', label: 'SG301S' },
    { value: 'ml30', label: 'ML30 (MTU4)' },
  ];
  const SIM_BEHAVIOURS: { value: SimBehaviour; label: string }[] = [
    { value: 'normal', label: 'Normal' },
    { value: 'needsCtrlX', label: 'Needs Ctrl X (ML30 3.17)' },
    { value: 'unresponsive', label: 'Unresponsive (low voltage)' },
    { value: 'noServer', label: 'Never connects to server' },
    { value: 'noGps', label: 'Never gets GPS' },
    { value: 'onBattery', label: 'On battery (sleeps)' },
  ];
  const SIM_DVRS: { value: SimDvr; label: string }[] = [
    { value: 'fitted', label: 'Fitted' },
    { value: 'cameraFault', label: 'Fitted, camera fault' },
    { value: 'none', label: 'Not fitted' },
  ];
  const connectedPorts = $derived(new Set(app.devices.map((d) => d.port)));
  const editSim = (id: number, p: Partial<SimDevice>) =>
    api.setSimDevices(s.simulatedDevices.map((d) => (d.id === id ? { ...d, ...p } : d)));
  const removeSim = (id: number) =>
    api.setSimDevices(s.simulatedDevices.filter((d) => d.id !== id));

  const marathon = THEMES.filter((t) => t.family === 'marathon');
  const vscode = THEMES.filter((t) => t.family === 'vscode');
  const setTheme = (theme: Theme) => {
    if (theme !== s.theme) api.updateSettings({ theme });
  };
</script>

<!-- Picker card. Drawn in the theme's own colours, so it previews the theme
     whatever is active now. -->
{#snippet card(t: ThemeInfo, i: number)}
  {@const [bg, panel, accent, signal] = t.swatch}
  <button
    class="theme"
    class:selected={s.theme === t.id}
    class:runner={t.family === 'marathon'}
    role="radio"
    aria-checked={s.theme === t.id}
    title={t.blurb}
    style="--c-bg: {bg}; --c-panel: {panel}; --c-accent: {accent}; --c-signal: {signal}"
    onclick={() => setTheme(t.id)}
  >
    <span class="preview">
      <span class="bar"></span>
      <span class="lines"><i></i><i></i><i></i></span>
      {#if t.family === 'marathon'}
        <span class="code">TH-{String(i + 1).padStart(2, '0')}</span>
        <span class="barcode"></span>
      {/if}
    </span>
    <span class="label">
      <span class="tname">{t.name}</span>
      {#if s.theme === t.id}<i class="codicon codicon-check"></i>{/if}
    </span>
    <span class="blurb muted">{t.blurb}</span>
  </button>
{/snippet}

<div class="view-title"><span>Settings</span></div>

<div class="tabstrip" role="tablist">
  {#each tabs as t (t.id)}
    <button
      class="tab"
      class:active={ui.settingsTab === t.id}
      role="tab"
      aria-selected={ui.settingsTab === t.id}
      onclick={() => (ui.settingsTab = t.id)}
    >
      <i class="codicon {t.icon}"></i>
      {t.label}
    </button>
  {/each}
</div>

<div class="body settings-body">
  {#if ui.settingsTab === 'appearance'}
  <section>
    <h2>Theme</h2>
    <div class="setting">
      <div class="name">Color Theme</div>
      <div class="desc muted">Runner Terminal schemes, or VS Code's Dark / Light Modern.</div>

      <div class="group-label">Runner Terminal: inspired by Marathon</div>
      <div class="themes" role="radiogroup" aria-label="Runner Terminal themes">
        {#each marathon as t, i (t.id)}{@render card(t, i)}{/each}
      </div>
      <p class="credit">
        <i class="codicon codicon-info"></i>
        <span>{MARATHON_CREDIT}</span>
      </p>

      <div class="group-label">VS Code</div>
      <div class="themes" role="radiogroup" aria-label="VS Code themes">
        {#each vscode as t, i (t.id)}{@render card(t, i)}{/each}
      </div>
    </div>
  </section>
  {:else if ui.settingsTab === 'dev'}
  <section>
    <h2>Simulator</h2>
    <label class="setting check">
      <input
        type="checkbox"
        checked={s.simulatorEnabled}
        disabled={running}
        onchange={() => api.updateSettings({ simulatorEnabled: !s.simulatorEnabled })}
      />
      <div>
        <div class="name">Enable simulated units</div>
        <div class="desc muted">
          Adds a <code>SIMn</code> port for each device below, backed by a built-in ML unit
          simulator (menus, status screen, XMODEM receive, install).
        </div>
      </div>
    </label>
    {#if s.simulatorEnabled}
    <div class="setting">
      <div class="name">Simulator speed</div>
      <div class="desc muted">
        <strong>Realistic</strong> copies real units: transfers at wire speed, 16–30 s firmware
        installs, a boot log after every reset, and a network that takes up to a minute to
        connect. <strong>Fast</strong> runs every wait at 1/5 of that. Applies the next time a
        port connects.
      </div>
      <select
        class="input"
        value={s.simulatorSpeed}
        disabled={running}
        onchange={(e) =>
          api.updateSettings({ simulatorSpeed: e.currentTarget.value as SimSpeed })}
      >
        <option value="realistic">Realistic</option>
        <option value="fast">Fast</option>
      </select>
    </div>
    <div class="setting">
      <div class="name">Simulated devices</div>
      <div class="desc muted">
        One row per <code>SIMn</code> port. Changes apply the next time that port connects.
      </div>
      <div class="sims">
        {#each s.simulatedDevices as d (d.id)}
          <div class="sim">
            <span class="sim-port mono">{`SIM${d.id}`}</span>
            <label class="field">
              <span class="field-label">Type</span>
              <select
                class="input"
                value={d.model}
                disabled={running}
                onchange={(e) => editSim(d.id, { model: e.currentTarget.value as SimModel })}
              >
                {#each SIM_MODELS as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
              </select>
            </label>
            <label class="field">
              <span class="field-label">Behaviour</span>
              <select
                class="input"
                value={d.behaviour}
                disabled={running}
                onchange={(e) =>
                  editSim(d.id, { behaviour: e.currentTarget.value as SimBehaviour })}
              >
                {#each SIM_BEHAVIOURS as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
              </select>
            </label>
            <label class="field">
              <span class="field-label">DVR</span>
              <select
                class="input"
                value={d.dvr}
                disabled={running}
                title="What the DVR Commissioning screen (ESC 9 e o) shows"
                onchange={(e) => editSim(d.id, { dvr: e.currentTarget.value as SimDvr })}
              >
                {#each SIM_DVRS as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
              </select>
            </label>
            <span class="field imei-field">
              <span class="field-label">IMEI</span>
              <span class="imei">
                <code class="selectable">{d.imei}</code>
                <button
                  class="icon-btn"
                  title="Randomise IMEI"
                  aria-label="Randomise IMEI for SIM{d.id}"
                  disabled={running}
                  onclick={() => api.randomizeSimImei(d.id)}
                >
                  <i class="codicon codicon-refresh"></i>
                </button>
              </span>
            </span>
            {#if connectedPorts.has(`SIM${d.id}`)}
              <span class="badge" title="Changes apply when this port reconnects">connected</span>
            {/if}
            <span class="spacer"></span>
            <button
              class="icon-btn"
              title="Delete SIM{d.id}"
              aria-label="Delete SIM{d.id}"
              disabled={running}
              onclick={() => removeSim(d.id)}
            >
              <i class="codicon codicon-trash"></i>
            </button>
          </div>
        {:else}
          <div class="sim empty-sims muted">No simulated devices. Add one below.</div>
        {/each}
      </div>
      <div class="row">
        <button
          class="btn secondary small"
          disabled={running || s.simulatedDevices.length >= MAX_SIMS}
          onclick={() => api.addSimDevice()}
        >
          <i class="codicon codicon-add"></i> Add simulated device
        </button>
        <span class="muted small-note">{s.simulatedDevices.length} / {MAX_SIMS}</span>
      </div>
    </div>
    {/if}
  </section>
  <section>
    <h2>Auto stage</h2>
    <label class="setting check">
      <input
        type="checkbox"
        checked={s.autoStage}
        onchange={() => api.updateSettings({ autoStage: !s.autoStage })}
      />
      <div>
        <div class="name">Enable auto stage</div>
        <div class="desc muted">
          Adds an <strong>Auto</strong> button to the Devices toolbar. Once the ports are connected,
          press it and every slot stages each new unit by itself as soon as it is plugged in: swap
          units without pressing Run. Each slot works on its own, with the same steps for every
          unit. A unit that fails is retried once, then shows <strong>Failed</strong> with a Retry
          button. A unit is never staged twice in a row unless you press Retry. Turning this off
          stops a running auto session (units already staging finish).
        </div>
      </div>
    </label>
    {#if s.autoStage}
      <div class="setting">
        <div class="name">Check in after silence</div>
        <div class="desc muted">
          A slot that has been silent this long is checked: alive check, then the status screen to
          read the IMEI. That is how a removed or newly plugged-in unit is found. 2–60 seconds.
        </div>
        <div class="row">
          <input
            class="input num"
            type="number"
            min="2"
            max="60"
            value={s.autoSilenceSecs}
            onchange={(e) => {
              const v = Math.round(Number(e.currentTarget.value));
              if (Number.isFinite(v)) api.updateSettings({ autoSilenceSecs: v });
              else e.currentTarget.value = String(s.autoSilenceSecs);
            }}
          />
          <span class="muted">seconds</span>
        </div>
      </div>
      {#if s.simulatorEnabled}
        <div class="setting">
          <div class="desc muted">
            With the simulator, each simulated device card has a <strong>Pull unit</strong> /
            <strong>Insert new unit</strong> button, so auto stage can be tried without hardware.
          </div>
        </div>
      {/if}
    {/if}
  </section>
  <section>
    <h2>Diagnostics</h2>
    <label class="setting check">
      <input
        type="checkbox"
        checked={s.devLog}
        onchange={() => api.updateSettings({ devLog: !s.devLog })}
      />
      <div>
        <div class="name">Enable dev log</div>
        <div class="desc muted">
          Adds a <strong>Dev Log</strong> view to the activity bar, where you can start and stop
          recording what the app does and what every unit shows, for checking behaviour on real
          devices. It records each key sent (TX), each change to a unit's screen (RX), the values
          parsed from screens, and the normal log. A screen that redraws without changing is not
          recorded again. When only some lines change, only those lines are recorded. A change
          to just the date, time or uptime waits until something else on the screen changes.
          Recording is off each time the app starts.
        </div>
      </div>
    </label>
    {#if s.devLog}
      <div class="setting">
        <div class="name">Dev log file</div>
        <div class="desc muted">
          <code>multi-stager-dev.log</code>, kept next to the normal log. A new file starts each
          time recording starts; the previous three are kept (<code>.log.1</code>–<code>.log.3</code>,
          10 MB each at most).
        </div>
        <div class="pathrow">
          <code class="selectable">{app.devLog.path ?? 'Not recording'}</code>
        </div>
        <div class="row">
          <button class="btn secondary small" onclick={() => api.updateSettings({ activeView: 'devlog' })}>
            Open Dev Log view
          </button>
          {#if app.devLog.recording}
            <button class="btn secondary small" onclick={() => api.openPath('devlog')}>Open file</button>
            <button class="btn secondary small" onclick={() => api.revealPath('devlog')}>Show in folder</button>
          {/if}
        </div>
      </div>
    {/if}
  </section>
  <section>
    <h2>Bench equipment</h2>
    <label class="setting check">
      <input
        type="checkbox"
        checked={s.powerSupply}
        onchange={() => api.updateSettings({ powerSupply: !s.powerSupply })}
      />
      <div>
        <div class="name">Enable power supply</div>
        <div class="desc muted">
          Adds a <strong>Power Supply</strong> view to the activity bar for a Tenma 72-2535 /
          72-2550 bench supply on its own serial port (9600 8N1): set the voltage, switch the
          output, and run an ON / OFF power cycle for soak testing. Output changes are written to
          the log and to <code>power-state.log</code> next to it. Turning this off stops a running
          cycle and switches the output off. With the simulator enabled, a simulated supply
          (<code>SIMPSU</code>) is offered too.
        </div>
      </div>
    </label>
    {#if s.powerSupply}
      <div class="row">
        <button class="btn secondary small" onclick={() => api.updateSettings({ activeView: 'power' })}>
          Open Power Supply view
        </button>
      </div>
    {/if}
    <label class="setting check">
      <input
        type="checkbox"
        checked={s.dvrMonitor}
        onchange={() => api.updateSettings({ dvrMonitor: !s.dvrMonitor })}
      />
      <div>
        <div class="name">Enable DVR monitor (dev)</div>
        <div class="desc muted">
          Adds a <strong>DVR Monitor</strong> view to the activity bar. It parks a unit on its DVR
          Commissioning screen (<code>ESC 9 e o</code>) and records what the unit reports about its
          DVR: status, battery, fault code and the eight camera slots. Each change goes to a CSV and
          a log in the <code>dvr</code> folder next to the normal log. With the power supply
          cycling, each power-on is checked: within 10 minutes the DVR must be connected, show
          fault 0 and have every camera at STATUS 03 / ERR 00. Typing to a monitored unit stops
          its monitor first. Turning this off stops all monitoring.
        </div>
      </div>
    </label>
    {#if s.dvrMonitor}
      <div class="row">
        <button class="btn secondary small" onclick={() => api.updateSettings({ activeView: 'dvr' })}>
          Open DVR Monitor view
        </button>
      </div>
    {/if}
  </section>
  {:else}
  <section>
    <h2>Views</h2>
    <label class="setting check">
      <input
        type="checkbox"
        checked={s.showMaintenance}
        onchange={() => api.updateSettings({ showMaintenance: !s.showMaintenance })}
      />
      <div>
        <div class="name">Show Maintenance</div>
        <div class="desc muted">
          Shows the Maintenance view in the activity bar. Post-staging maintenance steps still
          run when it is hidden.
        </div>
      </div>
    </label>
    <label class="setting check">
      <input
        type="checkbox"
        checked={s.showTracker}
        onchange={() => api.updateSettings({ showTracker: !s.showTracker })}
      />
      <div>
        <div class="name">Show Tracker</div>
        <div class="desc muted">
          Shows the Tracker view in the activity bar. Units are still recorded in the tracker CSV
          when it is hidden.
        </div>
      </div>
    </label>
    <label class="setting check">
      <input
        type="checkbox"
        checked={s.showLogs}
        onchange={() => api.updateSettings({ showLogs: !s.showLogs })}
      />
      <div>
        <div class="name">Show Logs</div>
        <div class="desc muted">
          Shows the Logs view in the activity bar. The log file is still written when it is hidden.
        </div>
      </div>
    </label>
  </section>

  <section>
    <h2>Devices</h2>
    <div class="setting">
      <div class="name">Device View</div>
      <div class="desc muted">Show all devices side by side, or one tab per device.</div>
      <select
        class="input"
        value={s.viewMode}
        onchange={(e) => api.updateSettings({ viewMode: e.currentTarget.value as ViewMode })}
      >
        <option value="grid">Split view</option>
        <option value="tabs">Tabs</option>
      </select>
    </div>
    <label class="setting check">
      <input
        type="checkbox"
        checked={s.broadcast}
        onchange={() => api.updateSettings({ broadcast: !s.broadcast })}
      />
      <div>
        <div class="name">Broadcast typing</div>
        <div class="desc muted">
          Keys typed in any terminal are sent to every connected device (original behaviour). Off:
          only the terminal you type in. Devices that are staging never receive typed input.
        </div>
      </div>
    </label>
  </section>

  <section>
    <h2>Files</h2>
    <div class="setting">
      <div class="name">Tracker CSV</div>
      <div class="desc muted">
        Where the tracker log is written. By default it sits beside the log in
        <code>C:\ProgramData\Multi-Stager\logs</code>, shared by every Windows user on this PC;
        choose a fixed path if other tools read the file.
      </div>
      <div class="pathrow">
        <code class="selectable">{app.trackerPath}</code>
      </div>
      <div class="row">
        <button class="btn secondary small" onclick={() => api.chooseTrackerLocation()}>Change…</button>
        {#if s.trackerPath}
          <button class="btn secondary small" onclick={() => api.resetTrackerLocation()}>Use default</button>
        {/if}
        <button class="btn secondary small" onclick={() => api.openPath('tracker')}>Open file</button>
        <button class="btn secondary small" onclick={() => api.revealPath('tracker')}>Show in folder</button>
      </div>
    </div>
    <div class="setting">
      <div class="name">Log file</div>
      <div class="desc muted">
        By default the log is kept in <code>C:\ProgramData\Multi-Stager\logs</code>, so every
        Windows user on this PC writes to the same log. Choose another folder if needed (e.g. a shared drive).
      </div>
      <div class="pathrow"><code class="selectable">{app.logPath ?? 'Not open'}</code></div>
      <div class="row">
        <button class="btn secondary small" onclick={() => api.chooseLogFolder()}>Change…</button>
        {#if s.logDir}
          <button class="btn secondary small" onclick={() => api.resetLogFolder()}>Use default</button>
        {/if}
        <button class="btn secondary small" onclick={() => api.openPath('log')}>Open log file</button>
        <button class="btn secondary small" onclick={() => api.revealPath('log')}>Show in folder</button>
      </div>
    </div>
    <div class="setting">
      <div class="name">Data folder</div>
      <div class="desc muted">Settings (per Windows user).</div>
      <div class="pathrow"><code class="selectable">{app.dataDir}</code></div>
      <div class="row">
        <button class="btn secondary small" onclick={() => api.openPath('data')}>Open folder</button>
      </div>
    </div>
  </section>

  <section>
    <h2>About</h2>
    <div class="setting">
      <div class="name">Multi-Stager v{app.version}</div>
      <div class="desc muted">Tauri v2 + Svelte 5 port of the Python Multi-Stager (Beryllium).</div>
      <div class="row">
        <button class="btn secondary small" title={GITHUB_URL} onclick={openGithub}>
          <i class="codicon codicon-github"></i> View on GitHub
        </button>
      </div>
    </div>
  </section>
  {/if}
</div>

<style>
  .body {
    flex: 1;
    overflow: auto;
    /* Centred 760px column (see section); scrollbar stays at the window edge. */
    padding: 0 max(20px, calc((100% - 760px) / 2)) 30px;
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
  .setting.check {
    flex-direction: row;
    gap: 10px;
    align-items: flex-start;
    cursor: pointer;
  }
  .setting.check input {
    margin-top: 2px;
  }
  .name {
    font-weight: 600;
    color: var(--fg-strong);
  }
  .desc {
    max-width: 640px;
  }
  select.input {
    width: 220px;
  }
  .num {
    width: 80px;
  }
  .pathrow code {
    font-size: 12px;
    word-break: break-all;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .num {
    width: 72px;
  }
  .row:has(.num) {
    align-items: center;
  }

  /* ---- simulated devices ---- */
  .sims {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--border);
    border-radius: 4px;
    max-width: 720px;
  }
  .sim {
    display: flex;
    align-items: flex-end;
    gap: 12px;
    padding: 8px 6px 8px 10px;
    background: var(--bg-elevated);
  }
  .sim + .sim {
    border-top: 1px solid var(--border);
  }
  .sim:hover {
    background: var(--bg-hover);
  }
  .sim-port {
    align-self: center;
    width: 48px;
    font-weight: 600;
    color: var(--fg-strong);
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
  .sims select.input {
    width: auto;
    min-width: 130px;
  }
  .imei {
    display: flex;
    align-items: center;
    gap: 2px;
    height: 26px;
  }
  .imei code {
    font-size: 12px;
  }
  .sim .badge {
    align-self: center;
  }
  .sim .spacer {
    flex: 1;
  }
  .sim > .icon-btn {
    align-self: center;
  }
  .empty-sims {
    padding: 12px;
  }
  .small-note {
    align-self: center;
    font-size: 12px;
  }

  /* ---- theme switcher ---- */
  .group-label {
    margin-top: 8px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--fg-muted);
  }
  .themes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
    gap: 8px;
    max-width: 700px;
  }
  .theme {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 6px 8px;
    border: 1px solid var(--border-strong);
    border-radius: 4px;
    background: var(--bg-elevated);
    text-align: left;
    cursor: pointer;
  }
  .theme:hover {
    border-color: var(--fg-muted);
  }
  .theme.selected {
    border-color: var(--accent);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .theme:focus-visible {
    outline: 1px solid var(--focus);
    outline-offset: 2px;
  }
  .preview {
    position: relative;
    display: block;
    height: 54px;
    background: var(--c-bg);
    border: 1px solid color-mix(in srgb, var(--c-panel) 60%, #808080);
    border-radius: 2px;
    overflow: hidden;
  }
  .preview .bar {
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 14px;
    background: var(--c-panel);
  }
  .preview .lines {
    position: absolute;
    left: 22px;
    top: 10px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .preview .lines i {
    display: block;
    height: 4px;
    width: 46px;
    background: var(--c-signal);
    opacity: 0.55;
  }
  .preview .lines i:first-child {
    width: 62px;
    background: var(--c-accent);
    opacity: 1;
  }
  .preview .lines i:last-child {
    width: 30px;
  }
  /* Runner cards: flat accent block, pixel code and barcode (design.md §1). */
  .runner .preview .bar {
    width: 18px;
    background: var(--c-accent);
  }
  .runner .preview .lines {
    left: 26px;
  }
  .preview .code {
    position: absolute;
    right: 6px;
    top: 5px;
    font-family: 'Silkscreen', monospace;
    font-size: 9px;
    color: var(--c-accent);
  }
  .preview .barcode {
    position: absolute;
    right: 6px;
    bottom: 6px;
    width: 40px;
    height: 10px;
    background: repeating-linear-gradient(
      90deg,
      var(--c-signal) 0 1px,
      transparent 1px 3px,
      var(--c-signal) 3px 5px,
      transparent 5px 6px
    );
    opacity: 0.8;
  }
  .label {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 4px;
    margin-top: 2px;
  }
  .tname {
    font-weight: 600;
    color: var(--fg-strong);
  }
  .label .codicon {
    color: var(--accent);
  }
  .blurb {
    font-size: 11px;
    line-height: 1.35;
  }
  .credit {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    max-width: 700px;
    margin: 2px 0 6px;
    padding: 8px 10px;
    border-left: 2px solid var(--accent);
    background: var(--bg-hover);
    font-size: 12px;
    color: var(--fg-muted);
  }
  .credit .codicon {
    margin-top: 1px;
    flex-shrink: 0;
  }
</style>
