import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import {
  REQUIRED,
  changelogNotes,
  missingPlatforms,
  signedVersion,
  stamp,
  updaterPlatforms,
  wrongVersion,
} from './make-latest-json.mjs';

const sig = (name, version) =>
  Buffer.from(
    `untrusted comment: x\nAA==\ntrusted comment: timestamp:1\tfile:${name}${version ? `\tversion:${version}` : ''}\nAA==\n`
  ).toString('base64');
const dir = mkdtempSync(join(tmpdir(), 'zenith-latest-'));
const put = (sub, name, signed = true) => {
  mkdirSync(join(dir, sub), { recursive: true });
  writeFileSync(join(dir, sub, name), '');
  if (signed) writeFileSync(join(dir, sub, `${name}.sig`), `${sig(name, '9.8.7')}\n`);
};
put('appimage', 'Zenith_9.8.7_aarch64.AppImage');
put('appimage', 'Zenith_9.8.7_amd64.AppImage');
put('deb', 'Zenith_9.8.7_amd64.deb');
put('deb', 'Zenith_9.8.7_arm64.deb');
put('rpm', 'Zenith-9.8.7-1.aarch64.rpm');
put('rpm', 'Zenith-9.8.7-1.x86_64.rpm');
put('nsis', 'Zenith_9.8.7_x64-setup.exe');
put('nsis', 'Zenith_9.8.7_arm64-setup.exe', false);
put('macos', 'Zenith.app.tar.gz');
afterAll(() => rmSync(dir, { recursive: true, force: true }));

const platforms = updaterPlatforms(dir, 'https://dl');
const file = (key) => platforms[key]?.url.replace('https://dl/', '');

describe('updaterPlatforms', () => {
  it('gives each Linux architecture its own AppImage, deb and rpm', () => {
    expect(file('linux-x86_64')).toBe('Zenith_9.8.7_amd64.AppImage');
    expect(file('linux-x86_64-appimage')).toBe('Zenith_9.8.7_amd64.AppImage');
    expect(file('linux-x86_64-deb')).toBe('Zenith_9.8.7_amd64.deb');
    expect(file('linux-x86_64-rpm')).toBe('Zenith-9.8.7-1.x86_64.rpm');
    expect(file('linux-aarch64')).toBe('Zenith_9.8.7_aarch64.AppImage');
    expect(file('linux-aarch64-appimage')).toBe('Zenith_9.8.7_aarch64.AppImage');
    expect(file('linux-aarch64-deb')).toBe('Zenith_9.8.7_arm64.deb');
    expect(file('linux-aarch64-rpm')).toBe('Zenith-9.8.7-1.aarch64.rpm');
    expect(platforms['linux-aarch64-deb'].signature).toBe(sig('Zenith_9.8.7_arm64.deb', '9.8.7'));
  });

  it('names every key a release must carry, so an unsigned file fails the build', () => {
    expect(REQUIRED).toHaveLength(19);
    expect(missingPlatforms(platforms)).toEqual(
      REQUIRED.filter((k) => /^windows-/.test(k) && k !== 'windows-x86_64-nsis')
    );
    expect(missingPlatforms(Object.fromEntries(REQUIRED.map((k) => [k, {}])))).toEqual([]);
  });

  it('skips files without a signature and keeps Windows and macOS keys', () => {
    expect(file('windows-x86_64-nsis')).toBe('Zenith_9.8.7_x64-setup.exe');
    expect(platforms['windows-aarch64-nsis']).toBeUndefined();
    expect(platforms['windows-x86_64']).toBeUndefined();
    expect(file('darwin-aarch64')).toBe('Zenith.app.tar.gz');
  });
});

describe('signed versions', () => {
  it('reads the number from a real signature', () => {
    const real = readFileSync(
      resolve(import.meta.dirname, '../src-tauri/tests/fixtures/setup-4.10.2.sig'),
      'utf8'
    );
    expect(signedVersion(real)).toBe('4.10.2');
  });

  it('finds signatures the app would refuse', () => {
    expect(wrongVersion(platforms, '9.8.7')).toEqual([]);
    const old = { a: { signature: sig('x', '9.8.6') }, b: { signature: sig('x') } };
    expect(wrongVersion(old, '9.8.7')).toEqual(['a', 'b']);
  });
});

describe('changelogNotes', () => {
  const md = [
    '# Changelog',
    '',
    '## 9.8.7 (2026-12-11)',
    '',
    '- first change, see [docs/PLUGINS.md](docs/PLUGINS.md)',
    '- second change',
    '  continued text that is not a bullet',
    '',
    '## 9.8.6',
    '',
    '- old change',
  ].join('\n');

  it('takes the bullets of that version only, with links as plain text', () => {
    expect(changelogNotes(md, '9.8.7')).toBe(
      '- first change, see docs/PLUGINS.md\n- second change'
    );
    expect(changelogNotes(md, '9.8.6')).toBe('- old change');
    expect(changelogNotes(md, '9.8.6-rc.2')).toBe('- old change');
  });

  it('caps the list and gives nothing for an unknown version', () => {
    expect(changelogNotes(md, '9.8.7', 1)).toBe('- first change, see docs/PLUGINS.md');
    expect(changelogNotes(md, '1.0.0')).toBe('');
    expect(changelogNotes(md, '9.8')).toBe('');
  });

  it('dates the metainfo releases the same way as the CHANGELOG', () => {
    const read = (p) => readFileSync(resolve(import.meta.dirname, '..', p), 'utf8');
    const releases = [
      ...read('src-tauri/linux/zenith.metainfo.xml').matchAll(
        /<release version="([^"]+)" date="([^"]+)"/g
      ),
    ].map(([, v, d]) => `## ${v} (${d})`);
    const heads = read('CHANGELOG.md').match(/^## .*/gm);
    // wydania sprzed 4.3.0 nie mają tagów, więc metainfo nie ma do czego linkować
    expect(releases.at(-1)).toMatch(/^## 4\.3\.0 /);
    expect(heads.slice(0, releases.length)).toEqual(releases);
  });
});

it('counts the hold from publishing, not from the build', () => {
  const built = {
    version: '9.8.7',
    pub_date: '2026-01-01T00:00:00.000Z',
    platforms: { a: { url: 'u' } },
  };
  const out = JSON.parse(stamp(JSON.stringify(built), Date.UTC(2026, 0, 5)));
  expect(out).toEqual({ ...built, pub_date: '2026-01-05T00:00:00.000Z' });
});
