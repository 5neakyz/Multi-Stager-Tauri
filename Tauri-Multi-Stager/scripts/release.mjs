#!/usr/bin/env node
// Build a release and collect it in Output/v<version>/.
//
//   npm run release
//
// 1. checks the version is in sync and has a CHANGELOG section
// 2. `tauri build` (release profile → NSIS setup + MSI)
// 3. copies into Output/v<version>/:
//      Multi-Stager_<v>_x64-setup.exe   installer (recommended)
//      Multi-Stager_<v>_x64_en-US.msi   MSI for managed installs
//      Multi-Stager_<v>_portable.exe    the bare exe (needs WebView2, which
//                                       Windows 10/11 already ship)
//      CHANGELOG.md, SHA256SUMS.txt
import { execSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const run = (cmd) => execSync(cmd, { cwd: root, stdio: 'inherit' });

run('node scripts/version.mjs check');
const v = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8')).version;

run('npm run tauri build');

const rel = join(root, 'src-tauri/target/release');
const out = join(root, 'Output', `v${v}`);
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });

const files = [];
const take = (src, name) => {
  if (!existsSync(src)) throw new Error(`missing build output: ${src}`);
  copyFileSync(src, join(out, name));
  files.push(name);
};
for (const [dir, ext] of [
  ['bundle/nsis', '.exe'],
  ['bundle/msi', '.msi'],
]) {
  const d = join(rel, dir);
  const f = readdirSync(d).find((n) => n.includes(`_${v}_`) && n.endsWith(ext));
  if (!f) throw new Error(`no ${ext} for v${v} in ${d}`);
  take(join(d, f), f);
}
take(join(rel, 'tauri-multi-stager.exe'), `Multi-Stager_${v}_portable.exe`);
take(join(root, 'CHANGELOG.md'), 'CHANGELOG.md');

const sums = files
  .map((f) => `${createHash('sha256').update(readFileSync(join(out, f))).digest('hex')}  ${f}`)
  .join('\n');
writeFileSync(join(out, 'SHA256SUMS.txt'), sums + '\n');

console.log(`\n✔ Output/v${v}:\n  ${[...files, 'SHA256SUMS.txt'].join('\n  ')}`);
