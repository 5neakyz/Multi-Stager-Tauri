# Versioning, changelog and releases

## Version number

[Semantic Versioning](https://semver.org/): **major** for breaking changes to
files or workflow (tracker columns, settings), **minor** for new features,
**patch** for fixes.

The version is stored in three files that must agree:

| File | Used for |
|---|---|
| `src-tauri/tauri.conf.json` | exe metadata, installer names, `app.package_info()` → status bar + Help |
| `src-tauri/Cargo.toml` (+ `Cargo.lock`) | Rust crate |
| `package.json` | npm |

Never edit them by hand — use the script (`scripts/version.mjs`):

```bash
npm run app-version                 # print + check the three agree
npm run app-version -- check        # also require a CHANGELOG section (CI / release)
npm run app-version -- patch        # 1.0.0 → 1.0.1   (also: minor, major, or 1.2.3)
```

A bump rewrites all files and turns the `## [Unreleased]` entries in
`CHANGELOG.md` into a dated `## [x.y.z] - YYYY-MM-DD` section.

## Changelog

`CHANGELOG.md` (repo root, [Keep a Changelog](https://keepachangelog.com/)
format). Add lines under `## [Unreleased]` as you work, grouped as
`### Added / Changed / Fixed / Removed`.

The same file is bundled into the app (`src/lib/changelog.ts`, imported with
Vite `?raw`) and rendered in **Help → Changelog**; the running version is
marked *current*. The parser understands only `##`, `###`, `- ` items (with
indented continuation lines) and inline `code`.

## Release build

```bash
npm run app-version -- minor   # or patch / major
npm run release
```

`scripts/release.mjs` checks the version + changelog, runs `tauri build`
(release profile) and collects the result in `Output/v<version>/`:

| File | What |
|---|---|
| `Multi-Stager_<v>_x64-setup.exe` | NSIS installer — the one to hand out |
| `Multi-Stager_<v>_x64_en-US.msi` | MSI for managed / group-policy installs |
| `Multi-Stager_<v>_portable.exe` | bare exe, no install (needs WebView2 — built into Windows 10/11) |
| `CHANGELOG.md`, `SHA256SUMS.txt` | notes and checksums |

`Output/` is committed to git, so every released build is kept in the repo.
Suggested git step after a release: commit, then `git tag v<version>`.

## App icon

`static/MultiUnits.ico` (stacked units, "MULTI ML"): hand-drawn frames from
16 to 256 px, used as-is for `src-tauri/icons/icon.ico` (exe, installer,
taskbar). The other platform icons were generated from the same artwork
(`static/test1.png`) with `npx tauri icon`; `static/favicon.png` is its
32 px frame.
