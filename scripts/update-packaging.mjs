#!/usr/bin/env node
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const RELEASES = 'https://github.com/tonieninja/zenith-player/releases/download';
const FILES = {
  pkgbuild: 'packaging/aur/PKGBUILD',
  srcinfo: 'packaging/aur/.SRCINFO',
  cask: 'packaging/homebrew/zenith-player.rb',
  flatpak: 'packaging/flatpak/io.github.tonieninja.zenith-player.json',
  nix: 'packaging/nix/package.nix',
  nuspec: 'packaging/chocolatey/zenith-player.nuspec',
  choco: 'packaging/chocolatey/tools/chocolateyinstall.ps1',
};

export const sha256 = (data) => createHash('sha256').update(data).digest('hex');

// Nix chce sumę w formacie SRI (base64), a reszta paczek w hex
const sri = (hex) => `sha256-${Buffer.from(hex, 'hex').toString('base64')}`;

export const assetUrls = (version) => ({
  deb: `${RELEASES}/v${version}/Zenith_${version}_amd64.deb`,
  debArm: `${RELEASES}/v${version}/Zenith_${version}_arm64.deb`,
  dmg: `${RELEASES}/v${version}/Zenith_${version}_universal.dmg`,
  exe: `${RELEASES}/v${version}/Zenith_${version}_x64-setup.exe`,
  exe86: `${RELEASES}/v${version}/Zenith_${version}_x86-setup.exe`,
});

// rzuca przy braku wzorca, bo cicho pominięta suma lub wersja dałaby paczkę ze starym plikiem
export function fillPackaging(files, { version, deb, debArm, dmg, exe, exe86 }) {
  const urls = assetUrls(version);
  const rules = {
    pkgbuild: [
      [/^pkgver=.*$/m, () => `pkgver=${version}`],
      [/^pkgrel=.*$/m, () => 'pkgrel=1'],
      [/^sha256sums_x86_64=.*$/m, () => `sha256sums_x86_64=('${deb}')`],
      [/^sha256sums_aarch64=.*$/m, () => `sha256sums_aarch64=('${debArm}')`],
    ],
    srcinfo: [
      [/^\tpkgver = .*$/m, () => `\tpkgver = ${version}`],
      [/^\tpkgrel = .*$/m, () => '\tpkgrel = 1'],
      [
        /^\tsource_x86_64 = .*$/m,
        () => `\tsource_x86_64 = zenith-player-bin-${version}.deb::${urls.deb}`,
      ],
      [/^\tsha256sums_x86_64 = .*$/m, () => `\tsha256sums_x86_64 = ${deb}`],
      [
        /^\tsource_aarch64 = .*$/m,
        () => `\tsource_aarch64 = zenith-player-bin-${version}-aarch64.deb::${urls.debArm}`,
      ],
      [/^\tsha256sums_aarch64 = .*$/m, () => `\tsha256sums_aarch64 = ${debArm}`],
    ],
    cask: [
      [/^ {2}version ".*"$/m, () => `  version "${version}"`],
      [/^ {2}sha256 ".*"$/m, () => `  sha256 "${dmg}"`],
    ],
    flatpak: [[/"tag": "v[^"]*"/, () => `"tag": "v${version}"`]],
    nix: [
      [/^ {2}version = ".*";$/m, () => `  version = "${version}";`],
      [/(_amd64\.deb";\s*hash = ")[^"]*"/, (_, head) => `${head}${sri(deb)}"`],
      [/(_arm64\.deb";\s*hash = ")[^"]*"/, (_, head) => `${head}${sri(debArm)}"`],
    ],
    nuspec: [
      [/<version>.*<\/version>/, () => `<version>${version}</version>`],
      [/\/releases\/tag\/v[^<]*</, () => `/releases/tag/v${version}<`],
    ],
    choco: [
      [/^\$base = .*$/m, () => `$base = '${RELEASES}/v${version}/Zenith_${version}'`],
      [/^( {2}checksum {7}= ').*'$/m, (_, head) => `${head}${exe86}'`],
      [/^( {2}checksum64 {5}= ').*'$/m, (_, head) => `${head}${exe}'`],
    ],
  };
  const out = {};
  for (const [name, list] of Object.entries(rules)) {
    out[name] = list.reduce((text, [re, to]) => {
      if (!re.test(text)) throw new Error(`${FILES[name]}: no line matches ${re}`);
      return text.replace(re, to);
    }, files[name]);
  }
  return out;
}

async function download(url) {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  return Buffer.from(await res.arrayBuffer());
}

async function main() {
  const version = (process.argv[2] || '').replace(/^v/, '');
  if (!/^\d+\.\d+\.\d+$/.test(version)) {
    console.error(
      'usage: update-packaging.mjs <version>   (after the GitHub release is published)'
    );
    process.exit(2);
  }
  const root = new URL('../', import.meta.url);
  const urls = assetUrls(version);
  const sums = Object.fromEntries(
    await Promise.all(Object.entries(urls).map(async ([k, u]) => [k, sha256(await download(u))]))
  );
  const read = (p) => readFileSync(new URL(p, root), 'utf8');
  const files = Object.fromEntries(Object.entries(FILES).map(([k, p]) => [k, read(p)]));
  const filled = fillPackaging(files, { version, ...sums });
  for (const [k, p] of Object.entries(FILES)) writeFileSync(new URL(p, root), filled[k]);
  for (const [k, sum] of Object.entries(sums)) process.stdout.write(`${k} ${sum}\n`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((e) => {
    console.error(e.message);
    process.exit(1);
  });
}
