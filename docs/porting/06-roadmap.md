# 06 — Roadmap, Testing Strategy & Open Questions

Phases are sequential; each has a clear exit check. Phases 0–2 happen in the Python repo
and make the port safer; Phases 3–6 build the Tauri app.

## Phase 0 — Repository hygiene (½ day)

- `.gitignore`; untrack `__pycache__`, logs, `.exe`, `pymodoro.db` (see [03 §E](03-issues-and-refinements.md#e-repository-hygiene-do-first--cheap-affects-everything)).
- Decide where the real firmware/personality samples live.
- Merge `customtkinter` → `master` (or decide which branch is canonical).

**Exit:** `git status` clean after running the app and tests.

## Phase 1 — Python refine: correctness + extract core (2–4 days)

- Fix the H-severity bugs: D-1, D-2, D-3, D-4, S-1, S-5.
- Use `log_handler.configure_logging` in `run_beryllium.py` (L-1).
- Extract `src/core/` (`protocol`, `parsing`, `tracker`, `keyboard`) with no Tk imports;
  GUI calls into it.
- Convert tests to pytest; move tracker tests onto `core.tracker`; replace the personal-path
  personality script with a fixture test.
- Delete Tungsten + dead code once confirmed.

**Exit:** `pytest` green without a display; bench run on real units behaves as before.

## Phase 2 — Capture the ground truth (1–2 days, needs hardware)

The protocol doc has gaps that only real units can fill. For **each unit family**
(SG14, MTU4, ML30 3.17 — and any others in use) record raw byte transcripts (timestamps +
direction) of:

1. Connect → `ESC` → main menu.
2. `ESC 3` View Config, `ESC 4` Status (several refreshes), `ESC f` **Production Test
   Screen**, `ESC g` System Info.
3. Firmware push: success, and a deliberately failed/aborted one if safe.
4. Personality, certificate, BLE pushes: what the unit prints afterwards.
5. Erase config `ESC 9 h y` output.
6. Low-voltage / erratic unit behaviour, if reproducible.

Store under `fixtures/transcripts/<family>/<scenario>.log` with a small README. Add a
`--capture` flag to the Python listener (or reuse `playground/run1.txt` format).

Then update [02-device-protocol.md](02-device-protocol.md): remove **(unconfirmed)** marks,
fix the GPS regex question, add the Production Test Screen layout.

**Exit:** every marker and regex in doc 02 is backed by a fixture.

## Phase 3 — Tauri skeleton (1 day)

- `npm create tauri-app@latest` → Svelte + TypeScript, Tauri v2. Place in a new folder
  (`app/`) or a new repo — keep the Python app runnable until parity.
- Add plugins: dialog, store, log, opener, single-instance.
- CI (GitHub Actions, Windows runner): `cargo fmt --check`, `cargo clippy`, `cargo test`,
  `npm run check`, `npm run build`.
- App icon via `npm run tauri icon src/assets/mlunitblack.png`.

**Exit:** empty app builds an installer in CI.

## Phase 4 — Rust core (1–2 weeks)

Order chosen so every piece is testable before hardware:

1. `protocol/commands.rs`, `timing.rs`, `markers.rs` — tables from doc 02.
2. `parsing/*` + golden tests against the Phase 2 fixtures (same expectations as Python core tests).
3. `tracker/csv_store.rs` + port the 6 tracker test cases.
4. `serial/transport.rs` + `MockTransport` simulating a unit (port `playground/ml_sim/sim_device.py` behaviour: menu, config, status loop, XMODEM receive, `Hello`).
5. `protocol/xmodem.rs` — test against the mock receiver; cross-check with Python `xmodem` receiver over a com0com pair.
6. `device/actor.rs` + `screen.rs`.
7. `staging/runner.rs` — erase-once rule, validation, cancellation, timeouts — tested end-to-end against `MockTransport`.
8. `commands.rs` IPC wrappers + events.

**Exit:** `cargo test` covers parsing, tracker, XMODEM, and a full simulated staging run
(pass, XMODEM failure, install failure, timeout, cancel).

## Phase 5 — Svelte UI (1–2 weeks)

1. Shell, tabs, theming (port lavender palette to CSS variables).
2. PortPicker + RunBar (connect/disconnect/probe).
3. DeviceGrid + DeviceTerminal (xterm.js) + broadcast keyboard + QuickCommands.
4. StepList (drag reorder, file picker, custom rows, persistence).
5. Run flow: ProgressFooter, per-device phase/progress, results, Abort.
6. DeviceCard verdicts, TrackerTable, LogView, MaintenancePanel (with confirmations), Help.

**Exit:** every P-item in [05](05-feature-parity.md) ticked.

## Phase 6 — Parity & release (3–5 days)

- **Simulator e2e:** run the new app against the Python simulator over com0com pairs
  (`playground/ml_sim/run.py COMx`) — 1, 4 and 10 simulated units.
- **Bench side-by-side:** same units, same files, Python vs Tauri; compare results,
  tracker rows, and timing.
- Soak: 20+ consecutive staging runs, no leaked ports/threads, memory stable.
- Signed (optional) NSIS installer; release notes; retire `output/*.exe`.

**Exit:** technicians use the Tauri build for a week with no regressions; Python app archived.

## Testing strategy summary

| Level | Python (reference) | Rust / Svelte (port) |
|-------|--------------------|----------------------|
| Pure logic | pytest on `core/*` | `cargo test` on `parsing`, `tracker`, `protocol` — **same fixtures** |
| Protocol | — | XMODEM vs mock receiver; actor vs `MockTransport` |
| Workflow | simulator + com0com (manual) | runner vs `MockTransport` (automated) |
| UI | — | `svelte-check`; optional Playwright against `vite dev` with mocked `invoke` |
| End-to-end | real bench | simulator over com0com, then real bench |

## Risks

| Risk | Mitigation |
|------|-----------|
| Hidden protocol behaviour not captured (unit-family quirks) | Phase 2 transcripts; keep Python app available until parity |
| XMODEM edge cases (NAK storms, CAN, slow flash) | Own implementation with exhaustive tests; compare against `xmodem` lib behaviour |
| USB-serial adapter driver differences | Test on the actual bench adapters; expose port descriptions |
| Rust learning curve | Core is small and well-specified; keep the IPC contract stable so UI work can proceed in parallel (use Option B sidecar temporarily if needed) |
| Tracker CSV consumers break | Keep header and formats byte-compatible unless confirmed otherwise |

## Open questions (decide before Phase 4)

1. Which unit families/firmware versions must v1 support? Anything beyond SG14, MTU4, ML30?
2. Is `tracker_log.csv` read by any other tool or process (schema/location must stay fixed)?
3. Should Run be allowed when some units fail the alive check (run on the alive subset)?
4. Should custom files trigger the erase-config rule (e.g. a custom personality)? Today they don't.
5. Implement or drop "Reset Bluetooth" / "Clear logs 9HY / 9IY" as sequence steps?
6. Keystroke broadcast: keep "all devices" as default, or per-terminal by default?
7. Typical/maximum number of units on one bench?
8. Windows only, or should macOS/Linux builds be produced too?
9. Can the firmware/personality samples be kept in the repo as test fixtures?
10. Distribution: installer on a share, GitHub Releases, or auto-updater?
