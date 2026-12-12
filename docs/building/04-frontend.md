# 04 — Frontend (`src/`)

SvelteKit (SPA, `adapter-static`, `ssr = false`) + Svelte 5 runes + TypeScript.
One route; views are swapped in `+page.svelte`.

```
app.css                     VS Code theme tokens (Dark/Light Modern) + base widgets
marathon.css                Runner Terminal themes (docs/design.md): scheme tokens,
                            mapping onto the app tokens, fonts, motifs
routes/+layout.svelte       global CSS, fonts, codicons, xterm CSS, initApp(),
                            sets <html data-theme data-style>
routes/+page.svelte         workbench: ActivityBar | view, StatusBar, dialogs, toasts
lib/types.ts                TS mirror of the Rust serde types
lib/api.ts                  typed invoke wrappers (errors → toast)
lib/terminalBus.ts          one global terminal://data listener → mounted terminals
lib/format.ts               bytes, %, hh:mm:ss, labels
lib/themes.ts               theme registry: id, family, name, picker swatches, credit
lib/state/app.svelte.ts     THE MIRROR of Rust state (see below)
lib/state/ui.svelte.ts      view-only prefs (log filter, tracker sort, help / settings tab) + confirm()
lib/state/notify.svelte.ts  toasts
lib/components/             ActivityBar, StatusBar, DevicePanel, DeviceTerminal,
                            ConfirmDialog, Toasts
lib/views/                  Devices, Setup, Maintenance, Tracker, Logs, DevLog, Settings, Help
```

## State: why nothing is lost on a tab switch

| Kind of state | Lives in | Survives tab switch | Survives reload |
|---|---|---|---|
| Devices, fields, verdicts, run, progress, results, tracker, logs, terminal scrollback | **Rust** | yes | yes |
| Settings: steps/files/order, selected ports, theme, view mode, **active view**, active device tab, broadcast, simulator | **Rust** (`settings.json`) | yes | yes (and restarts) |
| Log filter, tracker sort/filter, Help / Settings tab | `ui.svelte.ts` (module) | yes | no |
| Hover, drag-in-progress, an open confirm dialog, toasts | component | no (by design) | no |

`app.svelte.ts` is a module-level `$state` object. `initApp()` (called once by
the layout) subscribes to every event **before** requesting the snapshot, so
nothing emitted in between is lost; log lines that raced the snapshot are merged
by `seq`. Every `state://*` handler **replaces** its slice.

Components follow two rules:

1. **Read** from `app` (and `$derived` from it). Never copy into local `$state`.
2. **Write** only by calling `api.*`. The result comes back as an event.
   E.g. reordering steps calls `set_steps(newList)`; the list re-renders when
   `state://steps` arrives. Selecting a view is `update_settings({activeView})`.

### Step reorder (Setup)

Dragging uses pointer events on the grip (pointer capture, drop line, edge
auto-scroll), not HTML5 `draggable`: Tauri's window `dragDropEnabled` (on by
default, for native file drops) swallows HTML5 drag events in WebView2 on
Windows. Rows are a fixed CSS grid; buttons that don't apply to a row (clear
file, remove custom step) are `visibility: hidden` rather than removed, so
columns never shift.

### Terminals

`DeviceTerminal.svelte` (xterm.js + fit addon):
subscribe to the bus (queue) → `get_terminal_history` → write → flush queue,
skipping every byte below the history's `end` offset. Input: `onData` →
`send_input(data, port)`; Rust maps keys and chooses targets (broadcast).
**Scroll pinning**: every unit redraw starts a fresh page (see
`ClearHomeFilter`), which would snap the view to the bottom each second. When
no write is in flight the terminal samples the user's viewport; if they are
scrolled up (e.g. reading the top of the 28-line Status screen in a small grid
panel) each write callback scrolls back to that line. Scrolling to the bottom
unpins. Ctrl+C with a selection copies; Ctrl+V pastes. Colours and font follow
`data-theme` / `data-style` via a `MutationObserver`; the font comes from
`--term-font` and is only switched once `document.fonts` has loaded it (then
the terminal is refitted), so xterm never measures cells with a fallback font.

## Themes

`settings.theme` (Rust `Theme` enum) is one of:

| Family (`data-style`) | Themes (`data-theme`) | Defined in |
|---|---|---|
| `marathon`: Runner Terminal | `defaultrunner` (default), `greenrunner`, `purplerunner`, `redrunner`, `invertedrunner`, `pinkrunner` | `marathon.css` |
| `vscode` | `dark`, `light`, `system` (resolved to dark/light from the OS) | `app.css` |

The layout writes both attributes on `<html>`; `lib/themes.ts` maps a theme to
its family. Settings → Appearance tab shows a card per theme, drawn in that theme's
own swatch colours so it previews correctly from any other theme.

### Runner Terminal (Marathon-inspired)

These schemes are **heavily inspired by the art direction of Bungie's
*Marathon*** and are not an original design; the full study is
[docs/design.md](../design.md). The credit is shown in Settings next to the
theme cards, and in the README. No Marathon logos, art or proprietary fonts
are used.

- **Tokens**: each scheme sets the 12 design tokens from design.md §3
  (`--m-bg`, `--m-panel`, `--m-raised`, `--m-line`, `--m-muted`, `--m-text`,
  `--m-text-dim`, `--m-accent`, `--m-accent-ink`, `--m-accent-dim`,
  `--m-signal`, `--m-alert`) plus `--m-pass` / `--m-warn`, which the app needs
  for verdicts. One shared block maps them onto the app tokens (`--bg`,
  `--btn-bg`, `--pass`, `--term-bg`, …), so components need no changes.
  Pass stays green/lime and fail stays red/orange in every scheme.
- **Type** (bundled with `@fontsource`, nothing loaded at runtime):
  JetBrains Mono for body, labels and terminals; Archivo at width 125 / weight
  800 for view titles and Settings headings; Instrument Serif for the confirm
  dialog title (the one "event" headline); Silkscreen for port names, badges
  and the picker's theme codes. Labels are uppercase with wide tracking.
- **Motifs**: 4 px-radius buttons in caps, 2 px pixel-cell status dots,
  segmented progress bars (CSS mask), an accent block before each view title,
  a 1 px crosshair in the top-right of each view, a notched "ticket" confirm
  dialog with ruler ticks, toasts with a solid colour square, and a film-grain
  overlay (6 %; 2.5 % on InvertedRunner). InvertedRunner is the one light scheme.
- **Specificity**: motif selectors start with
  `:root[data-style='marathon'][data-theme]` so they beat Svelte's scoped
  component rules whatever order the stylesheets load in.

## Design: VS Code look

- **Workbench layout**: Activity Bar (48 px, icons only — no count badges — accent bar
  on the active item) · view with an uppercase 35 px title · Status Bar (22 px).
- **Status Bar** turns blue while a run is active (like a debug session) and
  shows ready count, problems, run %, bytes, elapsed, simulator, broadcast,
  `115200 8N1`, version. Items are clickable (open the relevant view / toggle).
  A resize grip sits in the bottom-right corner; it calls
  `getCurrentWindow().startResizeDragging('SouthEast')`, so the OS does the
  resize (needs `core:window:allow-start-resize-dragging` in
  `capabilities/default.json`).
- **Tokens** in `app.css` are taken from VS Code's default *Dark Modern* /
  *Light Modern* themes (`editor.background #1f1f1f`, `focusBorder #0078d4`,
  `input.background #313131`, …). Components use variables only.
- **Light theme readability**: the secondary text greys are darker than VS
  Code's stock Light Modern so they stay legible on the `#f8f8f8` side bars:
  `--fg-muted #595959` (~6.6:1), `--fg-dim #6b6b6b` (~5:1), `--fg-activity
  #4f4f4f`, `--neutral #57606a`, `--warn-fg #7d5600`; borders and input outlines
  are one step darker too (`#dcdcdc` / `#c2c2c2` / `#b4b4b4`). All text tokens
  meet WCAG AA (≥ 4.5:1).
- **Codicons** (`@vscode/codicons`) for every icon; Segoe UI 13 px; Consolas in
  terminals/code.
- Widgets mimic VS Code: 2 px-radius buttons (primary/secondary), square thin
  scrollbars, pane headers (11 px bold uppercase), editor-style tabs for the
  tabbed device view, settings-editor layout, notification toasts, modal dialog.

## Views

| View | Contents |
|---|---|
| Devices | Connect / Disconnect / Probe / Run ⇄ Abort; quick commands (from the Rust table); broadcast + split/tabs toggles; device panels (status, phase, %, result, field row, terminal, per-device abort, clear). Field row: IMEI and ICCID with copy buttons (tick for 1.2 s after copying), FW, SRVR, GPRS, GPS, then BT name — green when its last 6 digits match the IMEI's, red otherwise. |
| Setup | Port list (description, select all/none, refresh, live device state) + Connect; step list (enable, Browse…, file size, expected FW / personality servers, drag + ↑↓ reorder, custom steps rename/remove) + erase-config option; After staging tasks (Reset BT name, erase reports / datastore / debugs) and the after-run screen. |
| Maintenance | Command cards from the Rust table; destructive ones confirm and list the target ports. |
| Tracker | Sortable/filterable table; export copy, open CSV, reveal, clear. |
| Logs | Level filter (incl. keyboard input), text filter, follow tail, open file, clear. |
| Dev Log | Only while `settings.devLog` is on (Settings → Dev). Record / Stop button (`app.devLog.recording`, from `state://devlog`), type filter (TX / RX / parsed / app), source filter, text filter, follow tail, open / reveal file, clear. Screen changes show `-` old / `+` new lines in colour. |
| Settings | Three tabs, kept few on purpose. **General**: device view, broadcast typing, tracker location, log folder, data folder, about (+ GitHub link). **Appearance**: theme picker (Runner Terminal + VS Code cards, Marathon credit). **Dev**: simulator on/off and the simulated-device list (one row per `SIMn`: type, behaviour, IMEI with randomise, delete; add up to 16). Tab styles (`.tabstrip` / `.tab`) are shared in `app.css`. |
| Help | Two tabs: **Guide** (operator guide; replaces `help_menu.py` / `doc.html` / README notes) and **Changelog** (CHANGELOG.md, bundled at build time). |
