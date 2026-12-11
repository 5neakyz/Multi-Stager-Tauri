# 04 — Frontend (`src/`)

SvelteKit (SPA, `adapter-static`, `ssr = false`) + Svelte 5 runes + TypeScript.
One route; views are swapped in `+page.svelte`.

```
app.css                     VS Code theme tokens (Dark/Light Modern) + base widgets
routes/+layout.svelte       global CSS, codicons, xterm CSS, initApp(), theme switch
routes/+page.svelte         workbench: ActivityBar | view, StatusBar, dialogs, toasts
lib/types.ts                TS mirror of the Rust serde types
lib/api.ts                  typed invoke wrappers (errors → toast)
lib/terminalBus.ts          one global terminal://data listener → mounted terminals
lib/format.ts               bytes, %, hh:mm:ss, labels
lib/state/app.svelte.ts     THE MIRROR of Rust state (see below)
lib/state/ui.svelte.ts      view-only prefs (log filter, tracker sort) + confirm()
lib/state/notify.svelte.ts  toasts
lib/components/             ActivityBar, StatusBar, DevicePanel, DeviceTerminal,
                            ConfirmDialog, Toasts
lib/views/                  Devices, Setup, Maintenance, Tracker, Logs, Settings, Help
```

## State: why nothing is lost on a tab switch

| Kind of state | Lives in | Survives tab switch | Survives reload |
|---|---|---|---|
| Devices, fields, verdicts, run, progress, results, tracker, logs, terminal scrollback | **Rust** | yes | yes |
| Settings: steps/files/order, selected ports, theme, view mode, **active view**, active device tab, broadcast, simulator | **Rust** (`settings.json`) | yes | yes (and restarts) |
| Log filter, tracker sort/filter | `ui.svelte.ts` (module) | yes | no |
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

### Terminals

`DeviceTerminal.svelte` (xterm.js + fit addon):
subscribe to the bus (queue) → `get_terminal_history` → write → flush queue,
skipping every byte below the history's `end` offset. Input: `onData` →
`send_input(data, port)`; Rust maps keys and chooses targets (broadcast).
Ctrl+C with a selection copies; Ctrl+V pastes. Theme follows `data-theme`
via a `MutationObserver`.

## Design: VS Code look

- **Workbench layout**: Activity Bar (48 px, icons + badges, accent bar on the
  active item) · view with an uppercase 35 px title · Status Bar (22 px).
- **Status Bar** turns blue while a run is active (like a debug session) and
  shows ready count, problems, run %, bytes, elapsed, simulator, broadcast,
  `115200 8N1`, version. Items are clickable (open the relevant view / toggle).
- **Tokens** in `app.css` are taken from VS Code's default *Dark Modern* /
  *Light Modern* themes (`editor.background #1f1f1f`, `focusBorder #0078d4`,
  `input.background #313131`, …). Components use variables only.
- **Codicons** (`@vscode/codicons`) for every icon; Segoe UI 13 px; Consolas in
  terminals/code.
- Widgets mimic VS Code: 2 px-radius buttons (primary/secondary), square thin
  scrollbars, pane headers (11 px bold uppercase), editor-style tabs for the
  tabbed device view, settings-editor layout, notification toasts, modal dialog.

## Views

| View | Contents |
|---|---|
| Devices | Connect / Disconnect / Probe / Run ⇄ Abort; quick commands (from the Rust table); broadcast + split/tabs toggles; device panels (status, phase, %, result, verdict chips, terminal, per-device abort, clear). |
| Setup | Port list (description, select all/none, refresh, live device state) + Connect; step list (enable, Browse…, file size, expected FW / personality servers, drag + ↑↓ reorder, custom steps rename/remove) + erase-config option. |
| Maintenance | Command cards from the Rust table; destructive ones confirm and list the target ports. |
| Tracker | Sortable/filterable table; export copy, open CSV, reveal, clear. |
| Logs | Level filter (incl. keyboard input), text filter, follow tail, open file, clear. |
| Settings | Theme, device view, broadcast, simulator (+count), tracker location, data folder, about. |
| Help | Operator guide (replaces `help_menu.py` / `doc.html` / README notes). |
