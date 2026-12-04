#!/usr/bin/env node
import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { join, basename } from 'node:path';
import { pathToFileURL } from 'node:url';

export function updaterPlatforms(bundleDir, base) {
  function findSigned(sub, ext) {
    const dir = join(bundleDir, sub);
    if (!existsSync(dir)) return null;
    const f = readdirSync(dir)
      .sort()
      .find((n) => n.endsWith(ext) && existsSync(join(dir, `${n}.sig`)));
    if (!f) return null;
    return {
      signature: readFileSync(join(dir, `${f}.sig`), 'utf8').trim(),
      url: `${base}/${encodeURIComponent(basename(f))}`,
    };
  }

  const platforms = {};
  // przyrostki z nazw bundlera Tauri; bez architektury w przyrostku x86_64 dostałby alfabetycznie paczkę aarch64
  for (const [arch, appimageExt, debExt, rpmExt] of [
    ['x86_64', '_amd64.AppImage', '_amd64.deb', '.x86_64.rpm'],
    ['aarch64', '_aarch64.AppImage', '_arm64.deb', '.aarch64.rpm'],
  ]) {
    const appimage = findSigned('appimage', appimageExt);
    if (appimage) platforms[`linux-${arch}`] = platforms[`linux-${arch}-appimage`] = appimage;
    const deb = findSigned('deb', debExt);
    if (deb) platforms[`linux-${arch}-deb`] = deb;
    const rpm = findSigned('rpm', rpmExt);
    if (rpm) platforms[`linux-${arch}-rpm`] = rpm;
  }
  // bez gołego windows-<arch>: czyta go tylko stary portable, który zamiast siebie zainstalowałby NSIS obok
  for (const [arch, suffix] of [
    ['x86_64', 'x64'],
    ['i686', 'x86'],
    ['aarch64', 'arm64'],
  ]) {
    for (const [kind, sub, file] of [
      ['nsis', 'nsis', `_${suffix}-setup.exe`],
      ['msi', 'msi', `_${suffix}_en-US.msi`],
      ['portable', 'portable', `_${suffix}_portable.exe`],
    ]) {
      const found = findSigned(sub, file);
      if (found) platforms[`windows-${arch}-${kind}`] = found;
    }
  }
  const mac = findSigned('macos', '.app.tar.gz');
  if (mac) platforms['darwin-x86_64'] = platforms['darwin-aarch64'] = mac;
  return platforms;
}

function main() {
  const [bundleDir, versionArg, notes = ''] = process.argv.slice(2);
  if (!bundleDir || !versionArg) {
    console.error('usage: make-latest-json.mjs <bundleDir> <version> [notes]');
    process.exit(2);
  }
  const version = versionArg.replace(/^v/, '');
  const repo = process.env.GITHUB_REPOSITORY || 'tonieninja/zenith-player';
  const platforms = updaterPlatforms(
    bundleDir,
    `https://github.com/${repo}/releases/download/v${version}`
  );
  if (!Object.keys(platforms).length) {
    console.error('no signed updater artifacts found in', bundleDir);
    process.exit(1);
  }
  process.stdout.write(
    JSON.stringify({ version, notes, pub_date: new Date().toISOString(), platforms }, null, 2) +
      '\n'
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
