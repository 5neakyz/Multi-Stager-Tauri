<script lang="ts">
  // Settings (P-28, N-5): VS Code settings-editor style. All values are Rust
  // settings, persisted in settings.json.
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { api } from '$lib/api';
  import { notifyError } from '$lib/state/notify.svelte';
  import { app, isRunning } from '$lib/state/app.svelte';
  import type { Theme, ViewMode } from '$lib/types';

  const s = $derived(app.settings);
  const running = $derived(isRunning());

  const GITHUB_URL = 'https://github.com/5neakyz/Multi-Stager-Tauri';
  const openGithub = () => openUrl(GITHUB_URL).catch((e) => notifyError(String(e)));
</script>

<div class="view-title"><span>Settings</span></div>

<div class="body">
  <section>
    <h2>Appearance</h2>
    <div class="setting">
      <div class="name">Color Theme</div>
      <div class="desc muted">Matches VS Code's default Dark Modern / Light Modern themes.</div>
      <select
        class="input"
        value={s.theme}
        onchange={(e) => api.updateSettings({ theme: e.currentTarget.value as Theme })}
      >
        <option value="dark">Dark</option>
        <option value="light">Light</option>
        <option value="system">System</option>
      </select>
    </div>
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
  </section>

  <section>
    <h2>Keyboard</h2>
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
          Adds <code>SIM1…SIMn</code> ports backed by a built-in ML unit simulator (menus, status
          screen, XMODEM receive, install). <code>SIM2</code> behaves like an ML30 3.17 that needs
          Ctrl X; <code>SIM4</code> never answers (low-voltage unit).
        </div>
      </div>
    </label>
    {#if s.simulatorEnabled}
      <div class="setting">
        <div class="name">Number of simulated units</div>
        <input
          class="input num"
          type="number"
          min="1"
          max="16"
          value={s.simulatorCount}
          disabled={running}
          onchange={(e) => api.updateSettings({ simulatorCount: Number(e.currentTarget.value) })}
        />
      </div>
    {/if}
  </section>

  <section>
    <h2>Files</h2>
    <div class="setting">
      <div class="name">Tracker CSV</div>
      <div class="desc muted">
        Where the tracker log is written. Default is the app data folder; choose a fixed path if
        other tools read the file.
      </div>
      <div class="pathrow">
        <code class="selectable">{app.trackerPath}</code>
      </div>
      <div class="row">
        <button class="btn secondary small" onclick={() => api.chooseTrackerLocation()}>Change…</button>
        {#if s.trackerPath}
          <button class="btn secondary small" onclick={() => api.resetTrackerLocation()}>Use default</button>
        {/if}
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
      <div class="desc muted">Settings and the default tracker CSV (per Windows user).</div>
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
</div>

<style>
  .body {
    flex: 1;
    overflow: auto;
    padding: 0 20px 30px;
    border-top: 1px solid var(--border);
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
</style>
