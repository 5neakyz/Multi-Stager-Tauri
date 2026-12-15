<script lang="ts">
  // In-app help (U-9) — replaces help_menu.py / doc.html / the root README notes.
  // Two editor-style tabs: the operator guide and the changelog. The open tab
  // is a view pref (ui.svelte.ts), so it survives switching views.
  import { app } from '$lib/state/app.svelte';
  import { ui } from '$lib/state/ui.svelte';
  import { changelog, inline } from '$lib/changelog';

  const tabs = [
    { id: 'guide', label: 'Guide', icon: 'codicon-book' },
    { id: 'changelog', label: 'Changelog', icon: 'codicon-history' },
  ] as const;
</script>

<div class="view-title"><span>Help</span></div>

<div class="tabstrip" role="tablist">
  {#each tabs as t (t.id)}
    <button
      class="tab"
      class:active={ui.helpTab === t.id}
      role="tab"
      aria-selected={ui.helpTab === t.id}
      onclick={() => (ui.helpTab = t.id)}
    >
      <i class="codicon {t.icon}"></i>
      {t.label}
    </button>
  {/each}
</div>

{#if ui.helpTab === 'guide'}
<article class="body selectable">
  <h1>Multi-Stager <span class="muted">v{app.version}</span></h1>
  <p>Stage several ML units at once over serial (115200 8N1, XMODEM-1K).</p>

  <h2>Tips</h2>
  <ul>
    <li>
      Click the <i class="codicon codicon-copy inline-icon"></i> copy icon next to the IMEI to copy it
      (double-clicking no longer works).
    </li>
    <li>You can change which screen a device returns to after staging — see Setup.</li>
    <li>
      COM ports and staging steps (everything) are remembered between sessions —
      <b>make sure to check these.</b>
    </li>
    <li>There are other styles in Settings.</li>
    <li>You can switch the device view between split view, tab view and the bench dashboard. The dashboard shows one large tile per slot (IMEI and ICCID with copy buttons, screen checks, time in the current status, and a big status colour with unit counts) that can be read from across the bench; use a tile's Terminal button to open that slot's terminal.</li>
    <li>
      Click into a device screen to send keyboard input. By default it broadcasts to all devices;
      turn Broadcast off to send only to the device you click on.
    </li>
  </ul>

  <h2>Workflow</h2>
  <ol>
    <li><b>Setup → COM Ports</b>: tick the ports the units are on, then <b>Connect</b>.</li>
    <li>
      A unit turns <span class="v-pass">green (Ready)</span> only when it draws its main menu. A
      unit that is powered but erratic — e.g. a power supply that can't deliver enough current —
      shows <span class="v-fail">red (Unresponsive)</span>.
    </li>
    <li>
      <b>Setup → Staging steps</b>: tick the steps you need, choose a file for each (Browse…), and
      drag them into the order you want. Add custom files with <b>+</b>.
    </li>
    <li>
      <b>Devices → Run</b>. Every ready unit is staged in parallel; units that aren't ready are
      skipped (you are asked first). <b>Abort</b> stops the whole run, or use the stop button on a
      single device.
    </li>
    <li>
      Optional <b>After staging</b> tasks (Setup) run on each unit once its files are done: Reset
      Bluetooth name, Erase Reports, Erase DataStore, Erase Debugs.
    </li>
    <li>
      Each unit's result: <span class="v-fail">red</span> if staging failed,
      <span class="v-warn">Staged: awaiting connection</span> (orange) while FW, server IP, server
      connection and GPS are not all green yet (FW and server IP only when those steps were
      staged), then <span class="v-pass">Passed</span> once they are. Readings from before staging
      don't count.
    </li>
    <li>
      After the run the <b>Production Test Screen</b> (<code>ESC f</code>) is opened on every unit and
      its IMEI, ICCID, server and GPS state are recorded in the <b>Tracker</b>. Setup lets you pick
      the Status screen, System Info, or no screen instead.
    </li>
  </ol>

  <h2>Auto stage</h2>
  <p>
    <span class="v-fail"><i class="codicon codicon-warning inline-icon"></i> <b>Warning:</b></span> connecting devices with live power risks damaging or locking up units —
    <b>especially SG14s!</b>
  </p>
  <p>
    To enable: <b>Settings → Dev → Enable auto stage</b>, connect the ports, then press
    <b>Devices → Auto</b>. From then on you only swap units: each slot stages every new unit by itself, on its own
    timeline, with the steps that were set when you pressed Auto.
  </p>
  <ul>
    <li>
      A slot with no unit shows <b>Waiting for unit</b>. When the new unit starts printing, the
      slot waits for it to boot, checks it answers, opens the status screen to read its IMEI, and
      stages it.
    </li>
    <li>
      A finished unit shows <span class="v-warn">Staged: awaiting connection</span> until FW, server
      IP, server connection and GPS are all green (FW and server IP only when those steps are
      staged), then <span class="v-pass">Passed: swap unit</span>. If staging didn't work it shows
      <span class="v-fail">Failed: staging unsuccessful</span>. When the slot goes quiet (the unit
      was pulled) it goes back to waiting.
    </li>
    <li>
      A unit that fails is retried once automatically. If it fails again, the card shows
      <b>Failed</b> with a <b>Retry</b> button.
    </li>
    <li>
      <b>No IMEI: check unit</b>: the unit answered but its status screen shows no IMEI, so it is not
      staged. The slot keeps checking.
    </li>
    <li>
      <b>Stop auto</b> takes no new units and lets slots that are staging finish. <b>Abort</b>
      cancels everything at once.
    </li>
    <li>
      How long a slot must be silent before it is checked is set in Settings → Dev (default 5 s).
    </li>
  </ul>

  <h2>DVR monitor</h2>
  <p>
    For testing DVR firmware: <b>Settings → Dev → Enable DVR monitor</b>, then open the
    <b>DVR Monitor</b> view and press <b>Start</b> on a ready unit. The app returns the unit to its
    main menu, opens the DVR Commissioning screen (<code>ESC 9 e o</code>) and then only listens:
    the screen redraws itself every second.
  </p>
  <ul>
    <li>
      Each card shows the DVR's status, battery, fault code and the eight camera slots: green for
      <code>STATUS 03</code> / <code>ERR 00</code>, red for anything else, grey when not detected.
      Without a DVR it shows <b>No DVR connected</b>.
    </li>
    <li>
      Every change is listed on the card and written to a CSV and a log in the
      <code>dvr</code> folder next to the normal log (<b>Open log folder</b>), one pair per session.
      The ticking <i>Last Server Connection</i> counter alone is not a change.
    </li>
    <li>
      Each power-on from the <b>Power Supply</b> view (and the start of monitoring) is checked:
      within 10 minutes one screen must show <i>Connected</i>, fault 0, every camera OK and no fewer
      cameras than the first good screen. The result (PASS / FAIL with the reason) and the boot
      timings are logged. Silence while the power is OFF is expected.
    </li>
    <li>
      If the screen stops arriving for 10 s with the power on (the unit rebooted), the app opens it
      again, waiting longer after each failed try. Silence for over 5 minutes with the power on is
      marked red.
    </li>
    <li>
      <b>Capture once</b> records one snapshot and returns the unit to its main menu.
      <b>Stop</b> also leaves the unit at its main menu.
    </li>
    <li>
      Keys on the DVR screen are live DVR commands (shutdown, decommission…), so the view has no
      buttons for them. Typing in a monitored unit's terminal stops its monitor first, and
      broadcast typing skips it. Auto stage can't start while monitoring.
    </li>
  </ul>

  <h2>Colours on device cards</h2>
  <table class="grid narrow">
    <tbody>
      <tr><td>FW</td><td>green if it equals the version in the firmware <i>file name</i> (only when the Firmware step is enabled)</td></tr>
      <tr><td>SRVR IP</td><td>green if it is a <code>HostIP</code>/<code>DVRHostIP</code> of the selected personality (only when the Personality step is enabled)</td></tr>
      <tr><td>Server</td><td><span class="v-pass">Connected</span> / <span class="v-fail">Not Connected</span></td></tr>
      <tr><td>GPRS</td><td><span class="v-pass">Connected</span> / <span class="v-warn">Trying</span> / <span class="v-neutral">other</span></td></tr>
      <tr><td>GPS</td><td><span class="v-pass">TRUE</span> / <span class="v-fail">FALSE</span></td></tr>
      <tr><td>BT name</td><td><span class="v-pass">last 6 digits match the IMEI's last 6</span> / <span class="v-fail">mismatch</span> — fix with Maintenance → Reset Bluetooth Name</td></tr>
    </tbody>
  </table>
  <p class="muted">
    The terminals are live. The Status screen (<code>ESC 4</code>) refreshes about once a second;
    other screens are snapshots — press the button again to refresh.
  </p>

  <h2>Keyboard</h2>
  <ul>
    <li>Click a terminal and type. By default keys go to <b>every</b> device (Broadcast, status bar).</li>
    <li>Esc → main menu, Enter, Tab, Backspace, Delete, Ctrl+A…Z are passed through. Arrow keys are not sent.</li>
    <li>Devices that are staging ignore typed input (Esc would cancel an ML30 install).</li>
  </ul>
</article>
{:else}
<article class="body selectable">
  <h1>Changelog <span class="muted">current v{app.version}</span></h1>
  {#each changelog as rel (rel.version)}
    <h3>
      {rel.version === 'Unreleased' ? 'Unreleased' : `v${rel.version}`}
      {#if rel.version === app.version}<span class="badge">current</span>{/if}
      {#if rel.date}<span class="muted date">{rel.date}</span>{/if}
    </h3>
    {#each rel.groups as g (g.title)}
      {#if g.title}<h4>{g.title}</h4>{/if}
      <ul>
        {#each g.items as item, i (i)}
          <li>
            {#each inline(item) as run, j (j)}{#if run.code}<code>{run.text}</code>{:else}{run.text}{/if}{/each}
          </li>
        {/each}
      </ul>
    {/each}
  {/each}
</article>
{/if}

<style>
  .body {
    flex: 1;
    overflow: auto;
    /* Centred 900px column; the scroll container stays full width so the
       scrollbar is at the window edge. */
    padding: 0 max(28px, calc((100% - 900px) / 2)) 40px;
    line-height: 1.6;
  }
  h1 {
    font-size: 24px;
    font-weight: 600;
    color: var(--fg-strong);
  }
  h2 {
    font-size: 16px;
    font-weight: 600;
    color: var(--fg-strong);
    margin-top: 24px;
    padding-bottom: 4px;
    border-bottom: 1px solid var(--border);
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
    font-weight: 600;
    color: var(--fg-strong);
    margin: 18px 0 4px;
  }
  h4 {
    font-size: 12px;
    font-weight: 600;
    color: var(--fg-muted);
    text-transform: uppercase;
    margin: 8px 0 0;
  }
  .date {
    font-weight: normal;
    font-size: 12px;
  }
  code {
    background: var(--bg-input);
    padding: 1px 4px;
    border-radius: 3px;
    font-size: 12px;
  }
  li {
    margin: 4px 0;
  }
  .inline-icon {
    vertical-align: text-bottom;
  }
  .narrow td:first-child {
    font-weight: 600;
    width: 90px;
  }
  .narrow td {
    white-space: normal;
  }
</style>
