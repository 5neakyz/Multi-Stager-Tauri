<script lang="ts">
  // Setup: COM ports (P-1, P-2, N-10) and the ordered staging steps
  // (P-5…P-7, P-9, N-5, N-6, N-8).
  //
  // Every edit is sent to Rust (set_selected_ports / set_steps / pick_step_file)
  // and comes back as state://settings or state://steps. The only local state
  // is the in-progress drag, which is momentary by nature.
  import { api } from '$lib/api';
  import { app, isRunning } from '$lib/state/app.svelte';
  import { bytes, stateLabel } from '$lib/format';
  import type { AfterRunScreen, CommandId, Step, StepView } from '$lib/types';

  const running = $derived(isRunning());
  const selected = $derived(new Set(app.settings.selectedPorts));
  const deviceByPort = $derived(new Map(app.devices.map((d) => [d.port, d])));

  // ---- ports ----------------------------------------------------------------------
  function togglePort(name: string) {
    const next = new Set(selected);
    if (next.has(name)) next.delete(name);
    else next.add(name);
    api.setSelectedPorts([...next]);
  }
  const selectAll = () => api.setSelectedPorts(app.ports.map((p) => p.name));
  const selectNone = () => api.setSelectedPorts([]);

  // ---- steps ----------------------------------------------------------------------
  const toStep = (s: StepView): Step => ({
    id: s.id,
    kind: s.kind,
    label: s.label,
    path: s.path,
    enabled: s.enabled,
  });
  const steps = () => app.steps.map(toStep);
  const save = (next: Step[]) => api.setSteps(next);

  function patch(id: string, p: Partial<Step>) {
    save(steps().map((s) => (s.id === id ? { ...s, ...p } : s)));
  }
  function move(from: number, to: number) {
    if (to < 0 || to >= app.steps.length || from === to) return;
    const next = steps();
    const [it] = next.splice(from, 1);
    next.splice(to, 0, it);
    save(next);
  }
  function remove(id: string) {
    save(steps().filter((s) => s.id !== id));
  }

  // Drag & drop reorder (momentary UI state).
  let dragFrom = $state<number | null>(null);
  let dragOver = $state<number | null>(null);
  function onDrop(i: number) {
    if (dragFrom != null) move(dragFrom, i);
    dragFrom = dragOver = null;
  }

  const kindIcon: Record<string, string> = {
    cert: 'codicon-workspace-trusted',
    firm: 'codicon-chip',
    pers: 'codicon-person',
    ble: 'codicon-radio-tower',
    custom: 'codicon-file',
  };

  // ---- after staging ----------------------------------------------------------------
  // Run order is fixed in Rust (commands::POST_STAGING); this list mirrors it.
  const POST_STAGING: CommandId[] = [
    'reset_bluetooth_name',
    'erase_reports',
    'erase_datastore',
    'erase_debugs',
  ];
  const postTasks = $derived(
    POST_STAGING.map((id) => app.commands.find((c) => c.id === id)).filter((c) => !!c),
  );
  const postSelected = $derived(new Set(app.settings.postStaging));
  function togglePost(id: CommandId) {
    const next = new Set(postSelected);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    api.updateSettings({ postStaging: [...next] });
  }

  const afterRunScreens: { value: AfterRunScreen; label: string }[] = [
    { value: 'productionTest', label: 'Production Test Screen (ESC f)' },
    { value: 'status', label: 'Status screen (ESC 4)' },
    { value: 'systemInfo', label: 'System Info Screen (ESC g)' },
    { value: 'none', label: 'Nothing — leave units as they are' },
  ];

  const enabledCount = $derived(app.steps.filter((s) => s.enabled).length);
  const willErase = $derived(
    app.settings.eraseBeforeFirmOrPers &&
      app.steps.some((s) => s.enabled && (s.kind === 'firm' || s.kind === 'pers')),
  );
</script>

<div class="view-title"><span>Setup</span></div>

<div class="cols">
  <!-- ======================= PORTS ======================= -->
  <section class="pane ports">
    <div class="pane-header">
      <span>COM Ports</span>
      <span class="badge">{selected.size} selected</span>
      <span class="spacer"></span>
      <button class="icon-btn" title="Select all" aria-label="Select all" onclick={selectAll}>
        <i class="codicon codicon-check-all"></i>
      </button>
      <button class="icon-btn" title="Clear selection" aria-label="Clear selection" onclick={selectNone}>
        <i class="codicon codicon-clear-all"></i>
      </button>
      <button class="icon-btn" title="Refresh ports" aria-label="Refresh ports" onclick={() => api.refreshPorts()}>
        <i class="codicon codicon-refresh"></i>
      </button>
    </div>

    <div class="list">
      {#each app.ports as p (p.name)}
        {@const d = deviceByPort.get(p.name)}
        <label class="row" class:checked={selected.has(p.name)}>
          <input
            type="checkbox"
            checked={selected.has(p.name)}
            onchange={() => togglePort(p.name)}
          />
          <i class="codicon {p.simulated ? 'codicon-beaker' : 'codicon-plug'} dim"></i>
          <span class="name">{p.name}</span>
          <span class="desc muted" title={p.description}>{p.description}</span>
          {#if d}
            <span class="state" title={d.detail ?? ''}>
              <span class="dot {d.state}"></span>{stateLabel[d.state]}
            </span>
          {/if}
        </label>
      {:else}
        <div class="empty small">
          <i class="codicon codicon-debug-disconnect"></i>
          <div>No serial ports found.</div>
          <div class="muted">
            Plug in a USB-serial adapter and refresh — or enable the simulator in Settings to try
            the app without hardware.
          </div>
          <button class="btn secondary" onclick={() => api.updateSettings({ activeView: 'settings' })}>
            Open Settings
          </button>
        </div>
      {/each}
    </div>

    {#each app.devices.filter((d) => !selected.has(d.port)) as d (d.port)}
      <div class="note muted">
        <i class="codicon codicon-info"></i>
        {d.port} is connected but not selected — Connect will close it.
      </div>
    {/each}

    <div class="actions">
      <button
        class="btn"
        disabled={running || app.connecting || selected.size === 0}
        onclick={() => api.connect()}
      >
        {#if app.connecting}
          <i class="codicon codicon-loading codicon-modifier-spin"></i>
        {:else}
          <i class="codicon codicon-plug"></i>
        {/if}
        Connect {selected.size ? `(${selected.size})` : ''}
      </button>
      <button
        class="btn secondary"
        disabled={running || app.connecting || app.devices.length === 0}
        onclick={() => api.disconnect()}
      >
        <i class="codicon codicon-debug-disconnect"></i> Disconnect all
      </button>
    </div>
  </section>

  <!-- ======================= STEPS ======================= -->
  <section class="pane steps">
    <div class="pane-header">
      <span>Staging steps</span>
      <span class="badge">{enabledCount} enabled</span>
      <span class="spacer"></span>
      <button
        class="icon-btn"
        title="Add custom file step"
        aria-label="Add custom file"
        disabled={running}
        onclick={() => api.addCustomStep()}
      >
        <i class="codicon codicon-add"></i>
      </button>
    </div>

    <p class="hint muted">
      Steps run top to bottom on every ready device, in parallel. Drag to reorder.
    </p>

    <div class="list" class:locked={running}>
      {#each app.steps as s, i (s.id)}
        <div
          class="step"
          class:disabled={!s.enabled}
          class:over={dragOver === i && dragFrom !== i}
          role="listitem"
          draggable={!running}
          ondragstart={(e) => {
            dragFrom = i;
            e.dataTransfer?.setData('text/plain', s.id);
          }}
          ondragover={(e) => {
            e.preventDefault();
            dragOver = i;
          }}
          ondragleave={() => dragOver === i && (dragOver = null)}
          ondrop={(e) => {
            e.preventDefault();
            onDrop(i);
          }}
          ondragend={() => (dragFrom = dragOver = null)}
        >
          <i class="codicon codicon-gripper grip" title="Drag to reorder"></i>
          <span class="num muted">{i + 1}.</span>
          <input
            type="checkbox"
            title="Include this step"
            checked={s.enabled}
            disabled={running}
            onchange={() => patch(s.id, { enabled: !s.enabled })}
          />
          <i class="codicon {kindIcon[s.kind]} dim"></i>

          <div class="main">
            <div class="line1">
              {#if s.kind === 'custom'}
                <input
                  class="input label-input"
                  value={s.label}
                  disabled={running}
                  onchange={(e) => patch(s.id, { label: e.currentTarget.value })}
                />
              {:else}
                <span class="label">{s.label}</span>
              {/if}
              {#if s.path}
                <span
                  class="file mono"
                  class:missing={!s.fileExists}
                  title={s.path}
                >
                  {s.fileName}
                </span>
                {#if s.fileExists}
                  <span class="muted size">{bytes(s.fileSize)}</span>
                {:else}
                  <span class="v-fail size"><i class="codicon codicon-warning"></i> not found</span>
                {/if}
              {:else}
                <span class="dim">No file selected</span>
              {/if}
            </div>
            {#if s.detail}
              <div class="detail muted">{s.detail}</div>
            {/if}
          </div>

          <div class="step-actions">
            <button
              class="btn secondary small"
              disabled={running}
              onclick={() => api.pickStepFile(s.id)}
            >
              <i class="codicon codicon-folder-opened"></i> Browse…
            </button>
            {#if s.path}
              <button
                class="icon-btn"
                title="Clear file"
                aria-label="Clear file"
                disabled={running}
                onclick={() => api.setStepPath(s.id, null)}
              >
                <i class="codicon codicon-close"></i>
              </button>
            {/if}
            <button
              class="icon-btn"
              title="Move up"
              aria-label="Move up"
              disabled={running || i === 0}
              onclick={() => move(i, i - 1)}
            >
              <i class="codicon codicon-arrow-up"></i>
            </button>
            <button
              class="icon-btn"
              title="Move down"
              aria-label="Move down"
              disabled={running || i === app.steps.length - 1}
              onclick={() => move(i, i + 1)}
            >
              <i class="codicon codicon-arrow-down"></i>
            </button>
            {#if s.kind === 'custom'}
              <button
                class="icon-btn"
                title="Remove step"
                aria-label="Remove step"
                disabled={running}
                onclick={() => remove(s.id)}
              >
                <i class="codicon codicon-trash"></i>
              </button>
            {/if}
          </div>
        </div>
      {/each}
    </div>

    <div class="options">
      <label class="opt">
        <input
          type="checkbox"
          checked={app.settings.eraseBeforeFirmOrPers}
          disabled={running}
          onchange={() =>
            api.updateSettings({ eraseBeforeFirmOrPers: !app.settings.eraseBeforeFirmOrPers })}
        />
        <span>
          Erase config (<code>ESC 9 h y</code>) once before the first Firmware / Personality step
          <div class="muted small">
            Prevents units locking up when the new firmware and the old config are incompatible.
            {#if willErase}<b>Will run for the current plan.</b>{/if}
          </div>
        </span>
      </label>
      <button class="btn secondary small" disabled={running} onclick={() => api.addCustomStep()}>
        <i class="codicon codicon-add"></i> Add custom file
      </button>
    </div>

    <div class="after">
      <div class="group-title">
        <span>After staging</span>
        <span class="badge">{postSelected.size} selected</span>
      </div>
      <p class="hint muted">
        Run on every unit once its files are done, in this order. A unit that fails a file step
        skips them.
      </p>
      <div class="tasks">
        {#each postTasks as c (c.id)}
          <label class="opt task" title={c.description}>
            <input
              type="checkbox"
              checked={postSelected.has(c.id)}
              disabled={running}
              onchange={() => togglePost(c.id)}
            />
            <span>{c.label} <code class="muted">{c.keys}</code></span>
          </label>
        {/each}
      </div>
      <label class="screen">
        <span>When the run finishes, show</span>
        <select
          class="input"
          value={app.settings.afterRunScreen}
          onchange={(e) =>
            api.updateSettings({ afterRunScreen: e.currentTarget.value as AfterRunScreen })}
        >
          {#each afterRunScreens as o (o.value)}
            <option value={o.value}>{o.label}</option>
          {/each}
        </select>
      </label>
      {#if app.settings.afterRunScreen === 'none'}
        <div class="muted small">
          Tracker rows are written the next time a unit shows its IMEI (e.g. Status screen).
        </div>
      {/if}
    </div>
  </section>
</div>

<style>
  .cols {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(320px, 2fr) minmax(420px, 3fr);
    border-top: 1px solid var(--border);
  }
  .pane {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding-top: 6px;
  }
  .ports {
    border-right: 1px solid var(--border);
    background: var(--bg-sidebar);
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 4px 0;
  }
  .list.locked {
    opacity: 0.7;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 26px;
    padding: 0 12px;
    cursor: pointer;
  }
  .row:hover {
    background: var(--bg-hover);
  }
  .name {
    font-weight: 600;
    min-width: 52px;
  }
  .desc {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .note {
    display: flex;
    gap: 6px;
    align-items: center;
    padding: 2px 12px;
    font-size: 12px;
  }
  .actions {
    display: flex;
    gap: 8px;
    padding: 10px 12px;
    border-top: 1px solid var(--border);
  }
  .hint {
    margin: 0 12px 6px;
    font-size: 12px;
  }
  .step {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 10px 6px 6px;
    border-bottom: 1px solid var(--border);
    border-top: 2px solid transparent;
  }
  .step:hover {
    background: var(--bg-hover);
  }
  .step.over {
    border-top-color: var(--focus);
  }
  .step.disabled .main {
    opacity: 0.55;
  }
  .grip {
    cursor: grab;
    color: var(--fg-dim);
  }
  .num {
    width: 18px;
    text-align: right;
    font-size: 12px;
  }
  .main {
    flex: 1;
    min-width: 0;
  }
  .line1 {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .label {
    font-weight: 600;
    min-width: 80px;
  }
  .label-input {
    width: 140px;
    height: 22px;
  }
  .file {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--fg);
  }
  .file.missing {
    text-decoration: line-through;
    color: var(--fail-fg);
  }
  .size {
    font-size: 12px;
    white-space: nowrap;
    display: inline-flex;
    gap: 3px;
    align-items: center;
  }
  .detail {
    font-size: 12px;
    margin-top: 2px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .step-actions {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .options {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 12px;
    border-top: 1px solid var(--border);
  }
  .opt {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    cursor: pointer;
  }
  .small {
    font-size: 12px;
  }
  .after {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border-top: 1px solid var(--border);
  }
  .after .hint {
    margin: 0;
  }
  .group-title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 600;
    color: var(--fg-strong);
  }
  .tasks {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 4px 16px;
  }
  .task code {
    font-size: 11px;
  }
  .screen {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 4px;
  }
  .screen select {
    width: 260px;
  }
  .empty.small {
    height: auto;
    padding: 30px 20px;
  }
</style>
