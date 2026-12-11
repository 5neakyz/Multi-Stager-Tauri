# Multi-Stager

Desktop tool for staging several ML telematics units at once over serial
(115200 8N1, XMODEM-1K): connect, push certificate / firmware / personality /
BLE / custom files in parallel, watch every unit's live terminal with pass/fail
checks, and record each unit in a tracker CSV.

Tauri v2 (Rust) + Svelte 5, styled like VS Code. Port of the Python app in
`../Multi-ML-1.0`.

- **Run:** `npm install && npm run tauri dev`
- **Test:** `cd src-tauri && cargo test`
- **Release build:** `npm run release` → `Output/v<version>/` (bump with
  `npm run app-version -- patch|minor|major`, notes in [CHANGELOG.md](CHANGELOG.md))
- **No hardware:** Settings → Simulator

Implementation documentation: [docs/](docs/README.md).
