<script lang="ts">
  // Settings (P-28, N-5): VS Code settings-editor style. All values are Rust
  // settings, persisted in settings.json.
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { api } from '$lib/api';
  import { notify, notifyError } from '$lib/state/notify.svelte';
  import { app, isRunning } from '$lib/state/app.svelte';
  import type {
    SimBehaviour,
    SimDevice,
    SimDvr,
    SimModel,
    SimSpeed,
    SimStorage,
    Theme,
    ViewMode,
  } from '$lib/types';
  import { MARATHON_CREDIT, THEMES, type ThemeInfo } from '$lib/themes';
  import { confirm, ui } from '$lib/state/ui.svelte';

  const s = $derived(app.settings);
  const running = $derived(isRunning());

  const GITHUB_URL = 'https://github.com/5neakyz/Multi-Stager-Tauri';
  const openGithub = () => openUrl(GITHUB_URL).catch((e) => notifyError(String(e)));

  // Three tabs only, to keep navigation simple. The open tab is a view pref
  // (ui.svelte.ts), so it survives switching views.
  const tabs = [
    { id: 'general', label: 'General', icon: 'codicon-settings' },
    { id: 'files', label: 'Files', icon: 'codicon-folder' },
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
  const SIM_STORAGES: { value: SimStorage; label: string }[] = [
    { value: 'gb1000', label: '1000GB' },
    { value: 'gb4000', label: '4000GB (reported late)' },
    { value: 'none', label: 'Not reported' },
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

  // ---- records backup (Files tab); settings live in backup-settings.json ----
  const b = $derived(app.backup);
  let now = $state(Date.now());
  $effect(() => {
    const t = setInterval(() => (now = Date.now()), 15000);
    return () => clearInterval(t);
  });
  // A mapped drive letter depends on the Windows user's logon: UNC is safer.
  const mappedDrive = $derived(!!b.networkPath && /^[a-z]:/i.test(b.networkPath));
  let testing = $state(false);
  let benchEdit = $state<string | null>(null);

  function ago(ms: number): string {
    const d = Math.round((now - ms) / 60000);
    if (Math.abs(d) < 1) return d >= 0 ? 'just now' : 'within a minute';
    const unit = (m: number) =>
      m < 60 ? `${m} min` : m < 48 * 60 ? `${Math.round(m / 60)} h` : `${Math.round(m / 1440)} days`;
    return d > 0 ? `${unit(d)} ago` : `in ${unit(-d)}`;
  }
  function when(ms: number | null, none = 'Never'): string {
    if (!ms) return none;
    const t = new Date(ms).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });
    return `${t} (${ago(ms)})`;
  }
  const nextText = $derived(
    !b.enabled || !b.networkPath
      ? 'Not scheduled'
      : b.running
        ? 'Running now'
        : b.nextRun && b.nextRun > now
          ? when(b.nextRun)
          : 'Within a minute',
  );

  async function testBackup() {
    testing = true;
    const r = await api.testBackupFolder();
    testing = false;
    if (r) notify(r);
  }

  async function applyBench() {
    const n = Number(benchEdit);
    if (!Number.isInteger(n) || n < 1 || n > 999) {
      notifyError('Bench number must be a whole number from 1 to 999.');
      return;
    }
    let warning = await api.setBackupBench(n, false);
    if (warning === undefined) return;
    if (warning) {
      const ok = await confirm({
        title: `Use bench-${n}?`,
        message: warning,
        confirmLabel: `Use bench-${n}`,
        danger: true,
      });
      if (!ok) return;
      warning = await api.setBackupBench(n, true);
      if (warning === undefined) return;
    }
    benchEdit = null;
  }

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
  {:else if ui.settingsTab === 'files'}
  <section>
    <h2>Files</h2>
    <h3>Settings</h3>
    <div class="setting">
      <div class="name">Data folder</div>
      <div class="desc muted">Settings (per Windows user).</div>
      <div class="pathrow"><code class="selectable">{app.dataDir}</code></div>
      <div class="row">
        <button class="btn secondary small" onclick={() => api.openPath('data')}>Open folder</button>
      </div>
    </div>
    <h3>Records</h3>
    <div class="setting">
      <div class="name">Records folder</div>
      <div class="desc muted">
        The record-keeping CSVs: the tracker (<code>tracker_records.csv</code>), the DVR results
        (<code>dvr_records.csv</code>) and their two archives each (<code>.1.csv</code>,
        <code>.2.csv</code>). By default they are kept in
        <code>C:\ProgramData\Multi-Stager\records</code>, shared by every Windows user on this PC.
        Choose another folder if needed; files already written stay in the old folder. To keep a
        copy on a network drive, use <strong>Backups</strong> below rather than moving this folder there.
      </div>
      <div class="pathrow"><code class="selectable">{app.recordsDir}</code></div>
      {#if b.recordsOnNetwork}
        <p class="warn-note">
          <i class="codicon codicon-warning"></i>
          <span>
            This folder is on a network drive, so every record saved depends on the network: if
            it drops, records can't be written. Keep the records on this PC and use
            <strong>Backups</strong> below to copy them to the network drive instead.
          </span>
        </p>
      {/if}
      <div class="row">
        <button class="btn secondary small" onclick={() => api.chooseRecordsFolder()}>Change…</button>
        {#if s.recordsDir}
          <button class="btn secondary small" onclick={() => api.resetRecordsFolder()}>Use default</button>
        {/if}
        <button class="btn secondary small" onclick={() => api.openPath('tracker')}>Open tracker</button>
        <button class="btn secondary small" onclick={() => api.openPath('records')}>Open folder</button>
      </div>
    </div>
    <h3>Logs</h3>
    <div class="setting">
      <div class="name">Log file</div>
      <div class="desc muted">
        By default the logs are kept in <code>C:\ProgramData\Multi-Stager\logs</code>, so every
        Windows user on this PC writes to the same logs. Choose another folder if needed (e.g. a shared drive).
        Every log starts a new file each launch and at 10 MB, and keeps three files:
        <code>.log</code>, <code>.log.1</code>, <code>.log.2</code>.
      </div>
      <div class="pathrow"><code class="selectable">{app.logPath ?? 'Not open'}</code></div>
      <div class="row">
        <button class="btn secondary small" onclick={() => api.chooseLogFolder()}>Change…</button>
        {#if s.logDir}
          <button class="btn secondary small" onclick={() => api.resetLogFolder()}>Use default</button>
        {/if}
        <button class="btn secondary small" onclick={() => api.openPath('log')}>Open log file</button>
        <button class="btn secondary small" onclick={() => api.openPath('logs')}>Open folder</button>
      </div>
    </div>
  </section>

  <section>
    <h2>Backups</h2>
    <div class="desc muted">
      Copy the records (tracker and DVR results CSVs, with their archives) to a network folder, so
      several people can open them and they survive if this PC fails. The records are always saved
      on this PC first; the network folder holds a copy. Backup settings are kept in the records
      folder (<code>backup-settings.json</code>), so they are the same for every Windows user on
      this PC.
    </div>
    <label class="setting check">
      <input type="checkbox" checked={b.enabled} onchange={() => api.setBackupEnabled(!b.enabled)} />
      <div>
        <div class="name">Back up records</div>
        <div class="desc muted">
          Copy the records to the network folder at launch and every 4 hours. Staging never waits
          for the network.
        </div>
      </div>
    </label>
    <div class="setting">
      <div class="name">Network folder</div>
      <div class="desc muted">
        Where the copies go. Use a UNC path such as <code>\\server\share\Multi-Stager</code> (type it
        in the folder picker's address bar): a mapped drive letter like <code>Z:</code> only exists
        while that Windows user is logged on. Several stager PCs can share one folder.
      </div>
      <div class="pathrow"><code class="selectable">{b.networkPath ?? 'Not set'}</code></div>
      {#if mappedDrive}
        <p class="warn-note">
          <i class="codicon codicon-warning"></i>
          <span>This is a drive letter. If it's a mapped network drive, use its UNC path instead.</span>
        </p>
      {/if}
      <div class="row">
        <button class="btn secondary small" onclick={() => api.chooseBackupFolder()}>Change…</button>
        {#if b.networkPath}
          <button class="btn secondary small" disabled={testing} onclick={testBackup}>
            {#if testing}<i class="codicon codicon-loading codicon-modifier-spin"></i>{/if} Test
          </button>
          <button class="btn secondary small" onclick={() => api.clearBackupFolder()}>Clear</button>
        {/if}
      </div>
    </div>
    <div class="setting">
      <div class="name">Bench folder</div>
      <div class="desc muted">
        Each PC backs up into its own folder, <code>bench-1</code>, <code>bench-2</code>, …, using
        the lowest free number, assigned the first time the network folder is reached. It holds
        three files: the latest <code>tracker_records.csv</code> and <code>dvr_records.csv</code>
        (they open in Excel), and <code>records-backup.zip</code> with the previous copy and the
        archives. Change the number to make a replacement PC take over an old one's folder.
        Changing the network folder clears it.
      </div>
      <div class="pathrow">
        {#if b.bench}
          <span>This PC backs up to <strong>bench-{b.bench}</strong></span>
        {:else}
          <code>Not assigned yet</code>
        {/if}
      </div>
      {#if benchEdit === null}
        <div class="row">
          <button
            class="btn secondary small"
            disabled={!b.networkPath}
            onclick={() => (benchEdit = String(b.bench ?? 1))}>Change…</button
          >
        </div>
      {:else}
        <div class="row">
          <span class="muted">bench-</span>
          <input
            class="input num"
            type="number"
            min="1"
            max="999"
            bind:value={benchEdit}
            onkeydown={(e) => e.key === 'Enter' && applyBench()}
          />
          <button class="btn small" onclick={applyBench}>Use</button>
          <button class="btn secondary small" onclick={() => (benchEdit = null)}>Cancel</button>
        </div>
      {/if}
    </div>
    <div class="setting">
      <div class="name">When to back up</div>
      <div class="desc muted">
        About a minute after launch (if anything changed, or the last backup is over 4 hours old),
        then every 4 hours, and only when the records have changed. Never when the app closes. If
        the network folder can't be reached, it tries again after 5, 10 and 20 minutes, then every
        30 minutes.
      </div>
    </div>
    <div class="setting">
      <div class="name">Status</div>
      <dl class="status">
        <dt>Last backup</dt>
        <dd>{when(b.lastSuccess)}</dd>
        {#if b.lastMessage}
          <dt></dt>
          <dd class="muted">{b.lastMessage}</dd>
        {/if}
        <dt>Last attempt</dt>
        <dd>{when(b.lastAttempt, 'None since launch')}</dd>
        {#if b.lastError}
          <dt>Last error</dt>
          <dd class="err">
            {b.lastError}{b.consecutiveFailures > 1 ? ` (${b.consecutiveFailures} failures in a row)` : ''}
          </dd>
        {/if}
        <dt>Next backup</dt>
        <dd>{nextText}</dd>
      </dl>
      <div class="row">
        <button
          class="btn secondary small"
          disabled={!b.enabled || !b.networkPath || b.running}
          title={!b.enabled ? 'Turn on backups first' : !b.networkPath ? 'Choose a network folder first' : ''}
          onclick={() => api.backupNow()}
        >
          {#if b.running}<i class="codicon codicon-loading codicon-modifier-spin"></i> Backing up…{:else}Back up now{/if}
        </button>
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
            <div class="sim-fields">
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
            <label class="field">
              <span class="field-label">DVR storage</span>
              <select
                class="input"
                value={d.dvrStorage ?? 'gb1000'}
                disabled={running || d.dvr === 'none'}
                title="The storage size the simulated DVR reports (decides the DVR production check)"
                onchange={(e) => editSim(d.id, { dvrStorage: e.currentTarget.value as SimStorage })}
              >
                {#each SIM_STORAGES as o (o.value)}<option value={o.value}>{o.label}</option>{/each}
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
            </div>
            {#if connectedPorts.has(`SIM${d.id}`)}
              <span class="badge" title="Changes apply when this port reconnects">connected</span>
            {/if}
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
          Adds a <strong>Dev</strong> tab to the <strong>Logs</strong> view, where you can start and stop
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
          <button
            class="btn secondary small"
            onclick={() => {
              ui.logsTab = 'dev';
              api.updateSettings({ activeView: 'logs' });
            }}
          >
            Open Logs → Dev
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
          output, run an ON / OFF power cycle for soak testing, and see the measured voltage and
          current draw (read about once a second). Output changes are written to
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
          DVR: storage, status, battery, fault code and the eight camera slots. Each change goes to
          <code>dvr-monitor.log</code> in the logs folder. Each power-on (and
          the start of monitoring) gets the production check: within 10 minutes the DVR must be
          connected and report its storage (cameras are not judged); each PASS is saved to
          <code>dvr_records.csv</code> in the records folder, one row per DVR. A monitored unit's keys are locked (typing
          shows a banner) until you unlock them. Turning this off stops all monitoring.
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
        checked={s.showTracker}
        onchange={() => api.updateSettings({ showTracker: !s.showTracker })}
      />
      <div>
        <div class="name">Show Database</div>
        <div class="desc muted">
          Shows the Database view (tracker CSV and DVR results CSV) in the activity bar. Units and
          DVRs are still recorded when it is hidden.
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
          Logs stays visible while the dev log or the DVR monitor is enabled, for their tabs.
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
    <label class="setting check">
      <input
        type="checkbox"
        checked={s.skipAliveCheck}
        onchange={() => api.updateSettings({ skipAliveCheck: !s.skipAliveCheck })}
      />
      <div>
        <div class="name">Skip alive check on connect</div>
        <div class="desc muted">
          Connect just opens the port and marks it ready, without waiting for a main menu. Use it to
          open a port with nothing (or something else) attached. Probe still runs the check when
          you ask for it.
        </div>
      </div>
    </label>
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
  h3 {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--fg-muted);
    margin: 14px 0 2px;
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
  .warn-note {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    max-width: 640px;
    margin: 0;
    padding: 6px 10px;
    border-left: 2px solid var(--warn);
    background: var(--bg-hover);
    font-size: 12px;
  }
  .warn-note .codicon {
    color: var(--warn-fg);
    margin-top: 1px;
    flex-shrink: 0;
  }
  .status {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 2px 12px;
    margin: 0;
    max-width: 640px;
  }
  .status dt {
    color: var(--fg-muted);
  }
  .status dd {
    margin: 0;
    word-break: break-word;
  }
  .status .err {
    color: var(--fail-fg);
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
    align-items: center;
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
  /* Fields wrap onto extra lines instead of overflowing the 720px card. */
  .sim-fields {
    flex: 1;
    min-width: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 8px 12px;
    align-items: end;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .field-label {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--fg-muted);
  }
  .sims select.input {
    width: 100%;
    min-width: 0;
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
    flex-shrink: 0;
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
