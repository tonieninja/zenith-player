import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import {
  fillCheck,
  fillRelease,
  fillSecurityTxt,
  lastPlaybackCheck,
  lockRemotePage,
} from './build-site.mjs';

const read = (p) => readFileSync(resolve(import.meta.dirname, '../site', p), 'utf8');
const SUFFIXES = [
  'x64-setup.exe',
  'x64_portable.exe',
  'arm64-setup.exe',
  'arm64_portable.exe',
  'x86-setup.exe',
  'x86_portable.exe',
  'amd64.deb',
  '1.x86_64.rpm',
  'amd64.AppImage',
  'arm64.deb',
  '1.aarch64.rpm',
  'aarch64.AppImage',
  'universal.dmg',
];
const release = {
  tag_name: 'v9.8.7',
  assets: [
    ...SUFFIXES.flatMap((s) => [
      { name: `Zenith_9.8.7_${s}`, size: 10595225, browser_download_url: `https://dl/${s}` },
      { name: `Zenith_9.8.7_${s}.sig`, size: 400, browser_download_url: `https://dl/${s}.sig` },
    ]),
    { name: 'SHA256SUMS', size: 2803, browser_download_url: 'https://dl/SHA256SUMS' },
  ],
};

describe('fillRelease', () => {
  for (const page of ['index.html', 'pl/index.html']) {
    it(`${page}: each file link and size comes from the release`, () => {
      const html = fillRelease(read(page), release);
      expect(html).not.toContain('releases/latest"');
      expect(html).toContain('href="https://dl/x64-setup.exe"');
      expect(html).not.toContain('.sig"');
      expect(html).toMatch(/<span data-size="x64-setup.exe">10\.1 MB<\/span>/);
      expect(html).toMatch(page === 'index.html' ? /\b10 MB installer/ : /Instalator 10 MB/);
      expect(html).toContain('href="https://dl/aarch64.AppImage"');
      expect(html).not.toMatch(/<span data-version>(?!9\.8\.7<)/);
    });
  }

  it('pins the remote page source link to the release tag', () => {
    const page = readFileSync(
      resolve(import.meta.dirname, '../src-tauri/remote/index.html'),
      'utf8'
    );
    const html = fillRelease(page, release);
    expect(html).toContain('github.com/tonieninja/zenith-player/tree/v9.8.7"');
    expect(html).not.toContain('tree/main');
  });

  it('fails loudly when a release lacks a file the page links to', () => {
    const missing = { ...release, assets: release.assets.filter((a) => !a.name.endsWith('.dmg')) };
    expect(() => fillRelease(read('index.html'), missing)).toThrow(/universal\.dmg/);
  });
});

describe('fillSecurityTxt', () => {
  it('moves Expires to a year after the build and keeps the other fields', () => {
    const file = readFileSync(
      resolve(import.meta.dirname, '../site/.well-known/security.txt'),
      'utf8'
    );
    const out = fillSecurityTxt(file, Date.UTC(2030, 0, 1));
    expect(out).toContain('Expires: 2031-01-01T00:00:00.000Z\n');
    expect(out).toContain(
      'Contact: https://github.com/tonieninja/zenith-player/security/advisories/new\n'
    );
    expect(out.split('\n')).toHaveLength(file.split('\n').length);
  });
});

describe('phone remote page on the site', () => {
  it('runs only its own script', () => {
    const out = lockRemotePage('<html>\n<head>\n<script>\nlet a = 1;\n</script></head></html>');
    expect(out).toContain("script-src 'sha256-wCpX6PRaV2tYabHPuD0EVrhGyeiYQpOhQOJ8OhOtDwA=';");
    expect(out.indexOf('Content-Security-Policy')).toBeLessThan(out.indexOf('<script>'));
    expect(() => lockRemotePage('<head></head>')).toThrow();
  });
});

describe('daily playback check', () => {
  const now = Date.parse('2026-12-12T06:00:00Z');
  const api = (run, jobs) => async (path) =>
    path.includes('/jobs') ? { jobs } : { workflow_runs: run ? [run] : [] };
  const run = { id: 7, conclusion: 'success', run_started_at: '2026-12-12T05:17:00Z' };
  const played = [{ name: 'playback-works', conclusion: 'success' }];

  it('counts only a fresh run in which songs played', async () => {
    const at = await lastPlaybackCheck(api(run, played), now);
    expect(at.toISOString()).toBe('2026-12-12T05:17:00.000Z');
    const skipped = [{ name: 'playback-works', conclusion: 'skipped' }];
    expect(await lastPlaybackCheck(api(run, skipped), now)).toBeNull();
    expect(await lastPlaybackCheck(api({ ...run, conclusion: 'failure' }, played), now)).toBeNull();
    expect(await lastPlaybackCheck(api(run, played), now + 4 * 86_400_000)).toBeNull();
    expect(await lastPlaybackCheck(api(null, []), now)).toBeNull();
  });

  it('shows the date on both pages and stays hidden without one', () => {
    const at = new Date(now);
    for (const [page, day] of [
      ['index.html', '12 December 2026'],
      ['pl/index.html', '12 grudnia 2026'],
    ]) {
      const html = fillCheck(read(page), at);
      expect(html).toMatch(new RegExp(`<p class="also" data-yt-check>[^<]*<span>${day}</span>`));
      expect(fillCheck(read(page), null)).toContain('data-yt-check hidden');
    }
  });
});
