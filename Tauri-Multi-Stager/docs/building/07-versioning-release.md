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

The ML unit from `static/mlunitblack.png`, redrawn as clean vector shapes by
`scripts/make-icon.py` (the original is 256 px pixel art with 1 px aliased
outlines: jagged when large, a grey smudge when small).

- Same geometry as the original (coordinates taken from its pixels), body a
  little lighter so it stands out on a dark taskbar.
- Each size is rendered at 8× and downsampled (anti-aliased, crisp edges).
- Below 64 px a simplified drawing is used — no mounting ears, clips, label or
  connector details — so the unit fills the icon instead of turning to blobs.

Regenerate after changing the drawing:

```bash
python scripts/make-icon.py
```

It writes `static/app-icon.png` (1024), `static/app-icon.ico` and
`static/favicon.png`, runs `npx tauri icon` for the full platform set, then
replaces `icon.ico` and the small PNGs in `src-tauri/icons` with its own
per-size renders (Tauri would only shrink the 1024 render) and removes the
android/ios folders. `icon.ico` holds 16–256 px frames, each its own render.
