# Multi-Stager (Tauri) — implementation docs

Migration of `Multi-ML-1.0` (Python / CustomTkinter) to Tauri v2 + Svelte 5,
following the plan in `Project_docs/porting/`.

| Doc | What |
|---|---|
| [01-architecture.md](01-architecture.md) | **Rust owns all state**; the UI mirror; why tab switches lose nothing; threads; persistence |
| [02-rust-core.md](02-rust-core.md) | Module-by-module notes, deliberate differences from Python, tests |
| [03-ipc-contract.md](03-ipc-contract.md) | Commands and events |
| [04-frontend.md](04-frontend.md) | Svelte structure, state rules, themes (Runner Terminal + VS Code) |
| [../design.md](../design.md) | Runner Terminal design notes: colours, type, motifs (Marathon-inspired) |
| [05-simulator.md](05-simulator.md) | Built-in simulated units (`SIMn`) |
| [06-parity-status.md](06-parity-status.md) | Feature parity checklist and open items |
| [07-versioning-release.md](07-versioning-release.md) | Version number, CHANGELOG, `npm run release` → `Output/` |

## Develop

```bash
npm install
npm run tauri dev          # app with hot reload
cd src-tauri && cargo test # 47 tests incl. end-to-end staging against the simulator
npm run check              # svelte-check / TypeScript
npm run release            # versioned build → Output/v<version>/ (see 07)
```

No hardware? **Settings → Dev → Simulator**, then select the `SIM` ports in Setup.
