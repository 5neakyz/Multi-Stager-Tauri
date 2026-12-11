#!/usr/bin/env node
// Single command to read / bump / check the app version.
//
// The version lives in three files that must agree:
//   package.json · src-tauri/Cargo.toml · src-tauri/tauri.conf.json
// Tauri stamps the tauri.conf.json version into the exe, the installers and
// `app.package_info()` (shown in the status bar and Help).
//
//   npm run version                 print the current version (and check sync)
//   npm run version -- check        exit 1 if the files disagree or CHANGELOG.md
//                                   has no "## [x.y.z]" section for it
//   npm run version -- patch|minor|major|1.2.3
//                                   bump all three files and add an empty
//                                   CHANGELOG section moved out of [Unreleased]
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const p = (f) => join(root, f);
const read = (f) => readFileSync(p(f), 'utf8');
const write = (f, s) => writeFileSync(p(f), s);

const SEMVER = /^(\d+)\.(\d+)\.(\d+)$/;
const CARGO_RE = /^(version\s*=\s*")([^"]+)(")/m; // first `version =` = [package]

function current() {
  const pkg = JSON.parse(read('package.json')).version;
  const conf = JSON.parse(read('src-tauri/tauri.conf.json')).version;
  const cargo = read('src-tauri/Cargo.toml').match(CARGO_RE)?.[2];
  return { pkg, conf, cargo };
}

function setAll(v) {
  const pkg = read('package.json').replace(/("version"\s*:\s*")[^"]+(")/, `$1${v}$2`);
  write('package.json', pkg);
  const conf = read('src-tauri/tauri.conf.json').replace(/("version"\s*:\s*")[^"]+(")/, `$1${v}$2`);
  write('src-tauri/tauri.conf.json', conf);
  write('src-tauri/Cargo.toml', read('src-tauri/Cargo.toml').replace(CARGO_RE, `$1${v}$3`));
  // Cargo.lock carries the package version too; keep it in step.
  try {
    const lock = read('src-tauri/Cargo.lock').replace(
      /(name = "tauri-multi-stager"\nversion = ")[^"]+(")/,
      `$1${v}$2`,
    );
    write('src-tauri/Cargo.lock', lock);
  } catch {
    /* no lock file yet */
  }
}

function changelogHas(v) {
  return new RegExp(`^## \\[${v.replace(/\./g, '\\.')}\\]`, 'm').test(read('CHANGELOG.md'));
}

function addChangelogSection(v) {
  const today = new Date().toISOString().slice(0, 10);
  let s = read('CHANGELOG.md');
  if (changelogHas(v)) return;
  // Whatever was collected under [Unreleased] becomes this release.
  s = s.replace(/^## \[Unreleased\]\s*\n/m, `## [Unreleased]\n\n## [${v}] - ${today}\n\n`);
  write('CHANGELOG.md', s);
}

const arg = process.argv[2];
const c = current();
const inSync = c.pkg === c.conf && c.conf === c.cargo;

if (!arg || arg === 'check') {
  console.log(`package.json ${c.pkg} · tauri.conf.json ${c.conf} · Cargo.toml ${c.cargo}`);
  if (!inSync) {
    console.error('✖ versions disagree — run `npm run version -- <x.y.z>`');
    process.exit(1);
  }
  if (arg === 'check' && !changelogHas(c.conf)) {
    console.error(`✖ CHANGELOG.md has no "## [${c.conf}]" section`);
    process.exit(1);
  }
  console.log(`✔ v${c.conf}`);
  process.exit(0);
}

const m = c.conf.match(SEMVER);
let next;
if (SEMVER.test(arg)) next = arg;
else if (m && arg === 'patch') next = `${m[1]}.${m[2]}.${+m[3] + 1}`;
else if (m && arg === 'minor') next = `${m[1]}.${+m[2] + 1}.0`;
else if (m && arg === 'major') next = `${+m[1] + 1}.0.0`;
else {
  console.error(`usage: npm run version -- [check|patch|minor|major|x.y.z]`);
  process.exit(2);
}
setAll(next);
addChangelogSection(next);
console.log(`v${c.conf} → v${next}  (package.json, Cargo.toml, Cargo.lock, tauri.conf.json, CHANGELOG.md)`);
