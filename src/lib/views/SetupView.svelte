<script lang="ts">
  // Setup: COM ports (P-1, P-2, N-10) and the ordered staging steps
  // (P-5…P-7, P-9, N-5, N-6, N-8).
  //
  // Every edit is sent to Rust (set_selected_ports / set_steps / pick_step_file)
  // and comes back as state://settings or state://steps. The only local state
  // is the in-progress drag, which is momentary by nature.
  import { api } from '$lib/api';
  import { app, isDvrUpdating, isRunning } from '$lib/state/app.svelte';
  import { confirm } from '$lib/state/ui.svelte';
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

  // Clear all: nothing to do when the list is already the default.
  const BUILTIN_ORDER = ['cert', 'firm', 'pers', 'ble'];
  const stepsAreDefault = $derived(
    app.steps.length === BUILTIN_ORDER.length &&
      app.steps.every((s, i) => s.id === BUILTIN_ORDER[i] && !s.enabled && !s.path),
  );
  async function clearSteps() {
    const custom = app.steps.filter((s) => s.kind === 'custom').length;
    const ok = await confirm({
      title: 'Clear all staging steps?',
      message:
        'Unticks every step, removes the selected files, puts the steps back in their default order' +
        (custom ? ` and deletes ${custom} custom file step${custom === 1 ? '' : 's'}.` : '.'),
      detail: 'The files themselves are not touched.',
      confirmLabel: 'Clear all',
      danger: true,
    });
    if (ok) api.resetSteps();
  }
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

  // Drag to reorder, by the grip (momentary UI state). Pointer events, not
  // HTML5 drag & drop: Tauri's native file-drop handling (dragDropEnabled,
  // on by default) swallows HTML5 drag events in WebView2 on Windows.
  // `to` is the index the step will have after the move (move() semantics).
  let drag = $state<{ from: number; to: number } | null>(null);
  let listEl: HTMLDivElement;
  const rowEls: HTMLDivElement[] = [];

  function dragTarget(from: number, y: number): number {
    let t = 0;
    for (let j = 0; j < app.steps.length; j++) {
      if (j === from || !rowEls[j]) continue;
      const r = rowEls[j].getBoundingClientRect();
      if (r.top + r.height / 2 < y) t++;
    }
    return t;
  }
  function gripDown(e: PointerEvent, i: number) {
    if (running || e.button !== 0) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag = { from: i, to: i };
  }
  function gripMove(e: PointerEvent) {
    if (!drag) return;
    // Auto-scroll when dragging near the list's edges.
    const r = listEl.getBoundingClientRect();
    if (e.clientY < r.top + 24) listEl.scrollTop -= 8;
    else if (e.clientY > r.bottom - 24) listEl.scrollTop += 8;
    drag.to = dragTarget(drag.from, e.clientY);
  }
  function gripUp() {
    if (drag && drag.to !== drag.from) move(drag.from, drag.to);
    drag = null;
  }
  function gripKey(e: KeyboardEvent, i: number) {
    if (running) return;
    if (e.key === 'ArrowUp') move(i, i - 1);
    else if (e.key === 'ArrowDown') move(i, i + 1);
    else return;
    e.preventDefault();
  }
  // Drop indicator: a line above row `to` when moving up, below it when moving down.
  const lineAbove = (i: number) => !!drag && drag.to < drag.from && drag.to === i;
  const lineBelow = (i: number) => !!drag && drag.to > drag.from && drag.to === i;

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

  // ---- DVR update (not part of staging) ---------------------------------------------
  const dvrFw = $derived(app.dvrFirmware);
  const dvrBusy = $derived(isDvrUpdating());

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
        disabled={running || dvrBusy || app.connecting || selected.size === 0}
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
        disabled={running || dvrBusy || app.connecting || app.devices.length === 0}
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
    </div>

    <p class="hint muted">
      Steps run top to bottom on every ready device, in parallel. Drag the grip to reorder.
    </p>

    <div class="list steps-list" class:locked={running} class:dragging={!!drag} bind:this={listEl}>
      {#each app.steps as s, i (s.id)}
        <div
          class="step"
          class:disabled={!s.enabled}
          class:lifted={drag?.from === i}
          class:line-above={lineAbove(i)}
          class:line-below={lineBelow(i)}
          role="listitem"
          bind:this={rowEls[i]}
        >
          <button
            class="grip"
            title="Drag to reorder (or focus and use ↑ ↓)"
            aria-label="Reorder {s.label}"
            disabled={running}
            onpointerdown={(e) => gripDown(e, i)}
            onpointermove={gripMove}
            onpointerup={gripUp}
            onpointercancel={() => (drag = null)}
            onkeydown={(e) => gripKey(e, i)}
          >
            <i class="codicon codicon-gripper"></i>
          </button>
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
            <div class="fileinfo">
              {#if s.path}
                <span class="file mono" class:missing={!s.fileExists} title={s.path}>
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

          <!-- Fixed slots: buttons that don't apply are hidden, not removed, so
               every row's controls line up whether or not a file is set. -->
          <div class="step-actions">
            <button
              class="btn secondary small"
              disabled={running}
              onclick={() => api.pickStepFile(s.id)}
            >
              <i class="codicon codicon-folder-opened"></i> Browse…
            </button>
            <button
              class="icon-btn"
              class:slot-hidden={!s.path}
              title="Clear file"
              aria-label="Clear file"
              aria-hidden={!s.path}
              tabindex={s.path ? 0 : -1}
              disabled={running || !s.path}
              onclick={() => api.setStepPath(s.id, null)}
            >
              <i class="codicon codicon-close"></i>
            </button>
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
            <button
              class="icon-btn"
              class:slot-hidden={s.kind !== 'custom'}
              title="Remove step"
              aria-label="Remove step"
              aria-hidden={s.kind !== 'custom'}
              tabindex={s.kind === 'custom' ? 0 : -1}
              disabled={running || s.kind !== 'custom'}
              onclick={() => remove(s.id)}
            >
              <i class="codicon codicon-trash"></i>
            </button>
          </div>
        </div>
      {/each}
      <!-- Pinned to the bottom-right of the steps box (follows the last step
           once the list scrolls). -->
      <div class="list-foot">
        <button class="btn secondary small" disabled={running} onclick={() => api.addCustomStep()}>
          <i class="codicon codicon-add"></i> Add custom file
        </button>
        <button
          class="btn small"
          title="Untick every step, remove files and custom steps, default order"
          disabled={running || stepsAreDefault}
          onclick={clearSteps}
        >
          <i class="codicon codicon-clear-all"></i> Clear all
        </button>
      </div>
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

    <!-- DVR update: one file, never pushed by a run. The DVR Monitor compares
         every DVR with it and its Update button installs it. -->
    <div class="dvr-update">
      <div class="group-title">
        <span>DVR update</span>
        <span class="badge">not part of staging</span>
      </div>
      <p class="hint muted">
        The latest DVR firmware package. The DVR Monitor shows each DVR's firmware green when it
        matches this version and red when it doesn't; its Update button installs it.
      </p>
      <div class="step dvr-step" class:disabled={!dvrFw.path}>
        <i class="codicon codicon-device-camera-video dim"></i>
        <div class="main">
          <span class="label">DVR firmware</span>
          <div class="fileinfo">
            {#if dvrFw.path}
              <span class="file mono" class:missing={!dvrFw.fileExists} title={dvrFw.path}>
                {dvrFw.fileName}
              </span>
              {#if dvrFw.fileExists}
                <span class="muted size">{bytes(dvrFw.fileSize)}</span>
              {:else}
                <span class="v-fail size"><i class="codicon codicon-warning"></i> not found</span>
              {/if}
            {:else}
              <span class="dim">No file selected</span>
            {/if}
          </div>
          {#if dvrFw.path}
            <div class="detail muted">
              {#if dvrFw.version}
                Latest version {dvrFw.version}
              {:else}
                <span class="v-warn">No version in the file name or package: DVRs can't be compared</span>
              {/if}
            </div>
          {/if}
        </div>
        <div class="step-actions">
          <button
            class="btn secondary small"
            disabled={dvrBusy}
            title={dvrBusy ? 'A DVR update is running' : 'Select the DVR firmware package (.deb)'}
            onclick={() => api.pickDvrFirmware()}
          >
            <i class="codicon codicon-folder-opened"></i> Browse…
          </button>
          <button
            class="icon-btn"
            class:slot-hidden={!dvrFw.path}
            title="Clear file"
            aria-label="Clear DVR firmware file"
            aria-hidden={!dvrFw.path}
            tabindex={dvrFw.path ? 0 : -1}
            disabled={dvrBusy || !dvrFw.path}
            onclick={() => api.setDvrFirmware(null)}
          >
            <i class="codicon codicon-close"></i>
          </button>
        </div>
      </div>
      {#if !app.settings.dvrMonitor}
        <div class="muted small">
          <i class="codicon codicon-info"></i> Turn on the DVR monitor in Settings → Dev to compare
          and update DVRs.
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
  .steps-list {
    display: flex;
    flex-direction: column;
  }
  .steps-list > * {
    flex-shrink: 0;
  }
  .list-foot {
    margin-top: auto;
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 8px 10px 4px;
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
  /* Fixed columns so every row lines up: grip | # | include | icon | main | actions. */
  .step {
    display: grid;
    grid-template-columns: 18px 20px 16px 16px minmax(0, 1fr) auto;
    align-items: center;
    column-gap: 8px;
    padding: 6px 10px 6px 6px;
    border-bottom: 1px solid var(--border);
    box-shadow: inset 0 0 0 transparent;
  }
  .step:hover {
    background: var(--bg-hover);
  }
  .step.line-above {
    box-shadow: inset 0 2px 0 var(--focus);
  }
  .step.line-below {
    box-shadow: inset 0 -2px 0 var(--focus);
  }
  .step.lifted {
    opacity: 0.45;
  }
  .list.dragging,
  .list.dragging * {
    cursor: grabbing !important;
  }
  .step.disabled .main {
    opacity: 0.55;
  }
  .grip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 22px;
    padding: 0;
    border: none;
    border-radius: 3px;
    background: transparent;
    color: var(--fg-dim);
    cursor: grab;
    touch-action: none;
  }
  .grip:hover:not(:disabled) {
    color: var(--fg);
    background: var(--statusbar-hover);
  }
  .grip:focus-visible {
    outline: 1px solid var(--focus);
  }
  .grip:disabled {
    cursor: default;
    opacity: 0.4;
  }
  .num {
    text-align: right;
    font-size: 12px;
  }
  /* Label column has one width for built-in and custom (editable) steps, so
     file names start at the same x on every row. */
  .main {
    min-width: 0;
    display: grid;
    grid-template-columns: 150px minmax(0, 1fr);
    align-items: center;
    column-gap: 10px;
  }
  .label {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .label-input {
    width: 100%;
    height: 22px;
  }
  .fileinfo {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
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
    grid-column: 2;
    font-size: 12px;
    margin-top: 2px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .slot-hidden {
    visibility: hidden;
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
  .dvr-update {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px 12px;
    border-top: 1px solid var(--border);
  }
  .dvr-update .hint {
    margin: 0;
  }
  /* Same row as a staging step, without grip / number / include box. */
  .step.dvr-step {
    grid-template-columns: 16px minmax(0, 1fr) auto;
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: 3px;
  }
</style>
