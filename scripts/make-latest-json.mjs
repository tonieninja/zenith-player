#!/usr/bin/env node
import { readdirSync, readFileSync, existsSync, writeFileSync } from 'node:fs';
import { join, basename } from 'node:path';
import { pathToFileURL } from 'node:url';

// każda instalacja czyta swój klucz; brak jednego zatrzymałby aktualizacje tej paczki bez żadnego błędu w CI
export const REQUIRED = [
  ...['x86_64', 'aarch64'].flatMap((a) =>
    ['', '-appimage', '-deb', '-rpm'].map((k) => `linux-${a}${k}`)
  ),
  ...['x86_64', 'i686', 'aarch64'].flatMap((a) =>
    ['nsis', 'msi', 'portable'].map((k) => `windows-${a}-${k}`)
  ),
  'darwin-x86_64',
  'darwin-aarch64',
];

export const missingPlatforms = (platforms) => REQUIRED.filter((k) => !platforms[k]);

// od 5.0 aktualizator odrzuca podpis bez numeru wersji albo z cudzym; `signer sign` wpisuje go tylko z --app-version
export const signedVersion = (signature) =>
  /^trusted comment:.*\tversion:([^\t\n]+)/m.exec(
    Buffer.from(signature, 'base64').toString('utf8')
  )?.[1];

export const wrongVersion = (platforms, version) =>
  Object.keys(platforms).filter((k) => signedVersion(platforms[k].signature) !== version);

/** Pierwsze punkty sekcji wersji z CHANGELOG: okno aktualizacji pokazuje je, zanim ktoś otworzy GitHuba. */
export function changelogNotes(md, version, max = 8) {
  const lines = md.split(/\r?\n/);
  // wersja próbna (4.11.0-rc.1) nie ma własnej sekcji, tylko tę, do której prowadzi
  const head = `## ${version.split('-')[0]}`;
  // nagłówek ma po wersji datę wydania, a sama wersja nie może złapać dłuższej (4.1.1 i 4.1.10)
  const start = lines.findIndex((l) => l.trim() === head || l.startsWith(`${head} `));
  if (start < 0) return '';
  const end = lines.findIndex((l, i) => i > start && l.startsWith('## '));
  return lines
    .slice(start + 1, end < 0 ? undefined : end)
    .filter((l) => l.startsWith('- '))
    .slice(0, max)
    .map((l) => l.replace(/\[([^\]]+)\]\([^)]*\)/g, (_, text) => text))
    .join('\n');
}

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

/** Aplikacja odlicza dobę od `pub_date`, a szkic wydania potrafi czekać na publikację kilka dni. */
export const stamp = (json, now) =>
  JSON.stringify({ ...JSON.parse(json), pub_date: new Date(now).toISOString() }, null, 2) + '\n';

function main() {
  if (process.argv[2] === '--stamp') {
    const file = process.argv[3] || 'latest.json';
    writeFileSync(file, stamp(readFileSync(file, 'utf8'), Date.now()));
    return;
  }
  const [bundleDir, versionArg, notesArg = ''] = process.argv.slice(2);
  if (!bundleDir || !versionArg) {
    console.error(
      'usage: make-latest-json.mjs <bundleDir> <version> [notes] | --stamp <latest.json>'
    );
    process.exit(2);
  }
  const version = versionArg.replace(/^v/, '');
  const changelog = existsSync('CHANGELOG.md') ? readFileSync('CHANGELOG.md', 'utf8') : '';
  const notes = changelogNotes(changelog, version) || notesArg;
  const repo = process.env.GITHUB_REPOSITORY || 'tonieninja/zenith-player';
  const platforms = updaterPlatforms(
    bundleDir,
    `https://github.com/${repo}/releases/download/v${version}`
  );
  const missing = missingPlatforms(platforms);
  if (missing.length) {
    console.error('no signed updater file for:', missing.join(', '));
    process.exit(1);
  }
  const wrong = wrongVersion(platforms, version);
  if (wrong.length) {
    console.error(
      `signature without version ${version} (signer sign --app-version):`,
      wrong.join(', ')
    );
    process.exit(1);
  }
  process.stdout.write(
    JSON.stringify({ version, notes, pub_date: new Date().toISOString(), platforms }, null, 2) +
      '\n'
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main();
