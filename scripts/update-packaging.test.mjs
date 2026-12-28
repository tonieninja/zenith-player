import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { fillPackaging, sha256 } from './update-packaging.mjs';

const read = (p) => readFileSync(resolve(import.meta.dirname, '../packaging', p), 'utf8');
const files = {
  pkgbuild: read('aur/PKGBUILD'),
  srcinfo: read('aur/.SRCINFO'),
  cask: read('homebrew/zenith-player.rb'),
  flatpak: read('flatpak/io.github.tonieninja.zenith-player.json'),
  nix: read('nix/package.nix'),
  nuspec: read('chocolatey/zenith-player.nuspec'),
  choco: read('chocolatey/tools/chocolateyinstall.ps1'),
};
const DEB = 'a'.repeat(64);
const DMG = 'b'.repeat(64);
const DEB_ARM = 'd'.repeat(64);
const EXE = 'e'.repeat(64);
const EXE86 = 'f'.repeat(64);
const fill = (f = files) =>
  fillPackaging(f, {
    version: '9.8.7',
    deb: DEB,
    debArm: DEB_ARM,
    dmg: DMG,
    exe: EXE,
    exe86: EXE86,
  });

describe('update-packaging', () => {
  it('hashes with sha256', () => {
    expect(sha256(Buffer.from('abc'))).toBe(
      'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad'
    );
  });

  it('fills the AUR package', () => {
    const { pkgbuild, srcinfo } = fill();
    expect(pkgbuild).toMatch(/^pkgver=9\.8\.7$/m);
    expect(pkgbuild).toMatch(/^pkgrel=1$/m);
    expect(pkgbuild).toContain(`sha256sums_x86_64=('${DEB}')`);
    expect(srcinfo).toContain('\tpkgver = 9.8.7\n');
    expect(srcinfo).toContain(
      '\tsource_x86_64 = zenith-player-bin-9.8.7.deb::https://github.com/tonieninja/zenith-player/releases/download/v9.8.7/Zenith_9.8.7_amd64.deb\n'
    );
    expect(srcinfo).toContain(`\tsha256sums_x86_64 = ${DEB}\n`);
    expect(pkgbuild).toContain(`sha256sums_aarch64=('${DEB_ARM}')`);
    expect(srcinfo).toContain(
      '\tsource_aarch64 = zenith-player-bin-9.8.7-aarch64.deb::https://github.com/tonieninja/zenith-player/releases/download/v9.8.7/Zenith_9.8.7_arm64.deb\n'
    );
    expect(srcinfo).toContain(`\tsha256sums_aarch64 = ${DEB_ARM}\n`);
  });

  it('fills the cask with the dmg hash', () => {
    const { cask } = fill();
    expect(cask).toContain('  version "9.8.7"\n');
    expect(cask).toContain(`  sha256 "${DMG}"\n`);
  });

  it('fills the flatpak tag and keeps valid JSON', () => {
    const manifest = JSON.parse(fill().flatpak);
    expect(manifest.modules[0].sources[0].tag).toBe('v9.8.7');
  });

  it('fills the Nix package with SRI hashes for each architecture', () => {
    const { nix } = fill();
    expect(nix).toContain('  version = "9.8.7";\n');
    // hex aa… i dd… zapisane jako base64
    expect(nix).toMatch(/_amd64\.deb";\s*hash = "sha256-qqqq[^"]*";/);
    expect(nix).toMatch(/_arm64\.deb";\s*hash = "sha256-3d3d[^"]*";/);
    expect(nix).toContain(`"sha256-${Buffer.from(DEB_ARM, 'hex').toString('base64')}"`);
  });

  it('fills the Chocolatey package without mixing up the architectures', () => {
    const { nuspec, choco } = fill();
    expect(nuspec).toContain('<version>9.8.7</version>');
    expect(nuspec).toContain('/releases/tag/v9.8.7</releaseNotes>');
    expect(choco).toContain("/releases/download/v9.8.7/Zenith_9.8.7'\n");
    expect(choco).toContain(`  checksum       = '${EXE86}'\n`);
    expect(choco).toContain(`  checksum64     = '${EXE}'\n`);
  });

  it('is idempotent and leaves other lines alone', () => {
    const once = fill();
    expect(fill(once)).toEqual(once);
    expect(once.pkgbuild.split('\n').length).toBe(files.pkgbuild.split('\n').length);
  });

  it('fails when a template line is missing', () => {
    expect(() => fill({ ...files, cask: files.cask.replace(/^ {2}sha256 .*$/m, '') })).toThrow(
      /zenith-player\.rb/
    );
  });
});
