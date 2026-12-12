# Multi-Stager

Desktop tool for staging several ML telematics units at once over serial
(115200 8N1, XMODEM-1K): connect, push certificate / firmware / personality /
BLE / custom files in parallel, watch every unit's live terminal with pass/fail
checks, and record each unit in a tracker CSV.

Tauri v2 (Rust) + Svelte 5. Port of the Python app in `../Multi-ML-1.0`.
Six "Runner Terminal" colour themes (default) plus VS Code's Dark / Light
Modern, chosen in Settings → Appearance.

- **Run:** `npm install && npm run tauri dev`
- **Test:** `cd src-tauri && cargo test`
- **Release build:** `npm run release` → `Output/v<version>/` (bump with
  `npm run app-version -- patch|minor|major`, notes in [CHANGELOG.md](CHANGELOG.md))
- **No hardware:** Settings → Dev → Simulator

Implementation documentation: [docs/](docs/README.md). Theme design notes:
[docs/design.md](docs/design.md).

## Theme credit

The Runner Terminal themes (DefaultRunner, GreenRunner, PurpleRunner,
RedRunner, InvertedRunner, PinkRunner) are **heavily inspired by the art direction of Bungie's *Marathon*(2026)
The colour palettes are **not my own design**;
No Marathon logos, artwork or proprietary fonts are used. The fonts are free stand-ins
(Archivo, Instrument Serif, JetBrains Mono, Silkscreen) bundled from
[Fontsource](https://fontsource.org/) under the SIL Open Font License.
