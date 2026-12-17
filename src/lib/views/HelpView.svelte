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
      its IMEI, ICCID, server and GPS state are recorded in the <b>Database</b> view (Tracker
      tab), with the unit's FW version, BT name and satellite count (from the Status screen) and
      its stage result: <i>Staged</i>, then <i>Passed</i> with the time to pass (seconds from the
      start of staging to all checks green), or <i>Failed</i> / <i>Cancelled</i>. Setup lets you
      pick the Status screen, System Info, or no screen instead.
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
    For the DVR production test and DVR firmware testing: <b>Settings → Dev → Enable DVR
    monitor</b>, then open the <b>DVR Monitor</b> view and press <b>Start</b> on a ready unit. If
    the unit's IMEI isn't known yet, the app reads it from the status screen first. Then it returns
    the unit to its main menu, opens the DVR Commissioning screen (<code>ESC 9 e o</code>) and only
    listens: the screen redraws itself every second.
  </p>
  <ul>
    <li>
      Each card shows the DVR's <b>storage</b> (green once it reports a size such as
      <code>1000GB</code> or <code>4000GB</code>), status, battery, fault code and the eight camera
      slots. Cameras are for information only: green for <code>STATUS 03</code> /
      <code>ERR 00</code>, amber while the DVR hasn't identified the camera yet, red for anything
      else, grey when not detected. Without a DVR it shows <b>No DVR connected</b>.
    </li>
    <li>
      <b>Production check:</b> each power-on from the <b>Power Supply</b> view (and the start of
      monitoring) passes when, within 10 minutes, one screen shows <i>Connected</i> and a storage
      size, with no storage or hardware fault (10, 41, 240, 254). Camera faults don't fail it:
      cameras are tested in service. Storage can take up to two minutes to appear.
    </li>
    <li>
      Each PASS is saved to <code>dvr_records.csv</code> in the records folder
      (<code>C:\ProgramData\Multi-Stager\records</code>), and shown in the <b>Database</b> view's <b>DVR</b> tab: one row per DVR (by its
      MAC), with the IMEI, F/W,
      storage, battery, camera count and the supply's voltage and current at the pass. Testing the
      same DVR again only updates its row if its F/W, storage, type or IMEI changed.
    </li>
    <li>
      Every change is listed on the card and written to <code>dvr-monitor.log</code> in the logs
      folder, one log for every port (each session starts with a header line). The <b>Logs</b>
      view's <b>DVR monitor</b> tab shows it and its two older files (the <code>.log</code>,
      <code>.log.1</code> and <code>.log.2</code> buttons, as on every Logs tab), can show just one
      port, keeps the current file up to date while monitoring, and colours PASS, FAIL, power and
      gap lines. The ticking <i>Last Server Connection</i> counter alone is not a change.
    </li>
    <li>
      With the power supply enabled and connected, the bench power line shows the live
      voltage and current draw.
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
      <b>Keys locked / unlocked:</b> keys on the DVR screen are live DVR commands (shutdown,
      decommission…), so a monitored unit receives no typed keys, from its own terminal or a
      broadcast. Its terminal shows a <b>Keys locked</b> banner when you try, with an
      <b>Unlock…</b> button. To commission or decommission cameras or an analog hub while
      monitoring, unlock (there or with <b>Keys locked</b> on the DVR Monitor card): your keys then
      go to the DVR screen, are written to the session log, and the monitor keeps recording but
      sends no keys of its own (it won't re-open the screen until you lock again). Toolbar commands
      and <b>Stop</b> still stop the monitor. Every session starts locked. Auto stage can't start
      while monitoring.
    </li>
    <li>
      <b>Simulator:</b> simulated units' DVRs come up like the bench units in the example logs
      (identified ~33 s after power-on, connected ~36 s, cameras identified one by one, all OK by
      ~100 s). Each simulated unit has a <b>DVR storage</b> option (1000GB, 4000GB reported about
      107 s after connecting, or not reported). Switching the simulated supply
      (<code>SIMPSU</code>) OFF silences the simulated units; ON boots them. Simulated DVRs start
      on F/W <code>1.0.1_2.18-1</code> with a <code>2.18-9</code> package already stored, so
      <code>ESC 9 e u</code> shows "package stored" straight away; an update installs the pushed
      package's version.
    </li>
  </ul>

  <h2>DVR firmware update</h2>
  <p>
    Choose the latest DVR firmware package (<code>.deb</code>) in <b>Setup → DVR update</b>, at the
    bottom of the staging steps. It is never pushed by a run. Its version comes from the file name
    (<code>dvr_2.18-9_pkg.deb</code> → <code>2.18-9</code>), or else from the package itself.
  </p>
  <ul>
    <li>
      On the <b>DVR Monitor</b>, each DVR's <b>F/W</b> is <span class="v-pass">green</span> with
      <b>latest</b> when it matches that version (<code>1.0.1_2.18-9</code> matches
      <code>2.18-9</code>) and <span class="v-fail">red</span> with <b>outdated</b> when it doesn't.
    </li>
    <li>
      <b>Update</b> on a ready unit's card (after a confirmation) pushes the package to the tracker
      the same way staging pushes a file (the tracker restarts), waits for the DVR to show
      <b>Connected</b>, then opens the tracker's <b>DVR Firmware Update</b> screen
      (<code>ESC 9 e u</code>): it presses <code>u</code> once the package is stored, follows the
      transfer to the DVR, and presses <code>c</code> at "Update sent. DVR rebooting". Finally it
      watches the DVR Commissioning screen until the DVR reports the new version (it took about 90 s
      on the bench). The card shows each stage, the transfer progress and the result. It takes
      about 4 minutes.
    </li>
    <li>
      It fails, pressing <code>c</code> to cancel the update on the tracker, if the DVR doesn't
      connect within 3 minutes, stays at "waiting for DVR response" for 90 s, the transfer to the
      DVR stalls for 60 s, or the DVR doesn't report the new version within 5 minutes.
      <b>Cancel update</b> stops it the same way.
    </li>
    <li>
      While it runs, the unit receives no typed keys or toolbar commands, and runs and auto stage
      can't start. A monitored unit's monitor stops for the update and starts again afterwards.
      Each step is written to the app log.
    </li>
  </ul>

  <h2>Backups</h2>
  <p>
    Settings → Files → <b>Backups</b> copies the records (tracker and DVR results CSVs, with their
    archives) to a network folder, so they can be opened by others and survive if this PC fails.
    Records are always saved on this PC first; staging never waits for the network.
  </p>
  <ul>
    <li>
      Tick <b>Back up records</b>, choose the <b>network folder</b> (a UNC path such as
      <code>\\server\share\Multi-Stager</code> works best) and press <b>Test</b>.
    </li>
    <li>
      Each PC gets its own folder there, <code>bench-1</code>, <code>bench-2</code>, …, holding three
      files: the latest <code>tracker_records.csv</code> and <code>dvr_records.csv</code>, and
      <code>records-backup.zip</code> with the previous copy and the archive files.
    </li>
    <li>
      Backups run about a minute after launch and every 4 hours, only when something changed, or
      from <b>Back up now</b>. Not when the app closes. If the network is down, it retries later;
      nothing is lost.
    </li>
    <li>
      If the records got smaller (e.g. after Database → Clear), the CSVs are still copied but the
      zip is kept, so the larger copy survives one accidental clear.
    </li>
    <li>
      Treat the network folder as <b>read-only</b>: the next backup replaces the CSVs. A CSV left
      open in Excel on the share blocks the backup until it is closed.
    </li>
    <li>
      A <i class="codicon codicon-warning inline-icon"></i> <b>Backup</b> item in the status bar
      means the last 3 backups failed or there has been no backup for 24 hours. Click it for
      details.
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
      <tr><td>BT name</td><td><span class="v-pass">last 6 digits match the IMEI's last 6</span> / <span class="v-fail">mismatch</span> — fix with Devices → Maintenance → Reset Bluetooth Name</td></tr>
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
