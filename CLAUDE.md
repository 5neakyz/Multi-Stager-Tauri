# CLAUDE.md

## Rules

- **Record every change in [CHANGELOG.md](CHANGELOG.md).** Any change to the
  app (feature, fix, behaviour change, removal) gets an entry under
  `## [Unreleased]`, in the matching Keep a Changelog section (`Added`,
  `Changed`, `Fixed`, `Removed`, …). Write entries for users of the app: the
  file is shown in the app under Help → Changelog. Don't create release
  sections by hand; `npm run app-version -- <patch|minor|major>` does that.
