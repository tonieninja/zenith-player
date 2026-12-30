// @vitest-environment jsdom
import { execFileSync } from 'node:child_process';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { describe, expect, it, vi } from 'vitest';
import { RELEASES } from '../site/_src/changelog.mjs';
import { markdown } from '../site/_src/docs.mjs';
import { GUIDES, LANGS, ORIGIN } from '../site/_src/layout.mjs';
import {
  betaRelease,
  fillRelease,
  fillSecurityTxt,
  lastPlaybackCheck,
  loadTexts,
  lockRemotePage,
  renderPages,
  renderTexts,
  rpmRepo,
  sitemap,
} from './build-site.mjs';

const site = resolve(import.meta.dirname, '../site');
const SUFFIXES = [
  'x64-setup.exe',
  'x64_portable.exe',
  'arm64-setup.exe',
  'arm64_portable.exe',
  'x86-setup.exe',
  'x86_portable.exe',
  'amd64.deb',
  '1.x86_64.rpm',
  'x86_64.pkg.tar.zst',
  'amd64.AppImage',
  'arm64.deb',
  '1.aarch64.rpm',
  'aarch64.AppImage',
  'universal.dmg',
];
const release = {
  tag_name: 'v9.8.7',
  published_at: '2030-03-02T23:05:49Z',
  assets: [
    ...SUFFIXES.flatMap((s) => [
      { name: `Zenith_9.8.7_${s}`, size: 10595225, browser_download_url: `https://dl/${s}` },
      { name: `Zenith_9.8.7_${s}.sig`, size: 400, browser_download_url: `https://dl/${s}.sig` },
    ]),
    { name: 'SHA256SUMS', size: 2803, browser_download_url: 'https://dl/SHA256SUMS' },
  ],
};

const CHECKED = new Date('2030-03-05T05:17:00Z');
const pages = renderPages(release, CHECKED);
const llms = renderTexts(release);
const homes = Object.entries(LANGS).map(([lang, root]) => [
  lang,
  pages[`${root.slice(1)}index.html`],
]);
const parse = (html) => new DOMParser().parseFromString(html, 'text/html');

const shape = (v) =>
  Array.isArray(v)
    ? v.map(shape)
    : typeof v === 'object'
      ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, shape(x)]))
      : typeof v;

describe('pages', () => {
  it('exist for every language, plus guides, privacy, help and 404', () => {
    const expected = Object.values(LANGS).flatMap((r) => [
      `${r}index.html`,
      `${r}compare/index.html`,
      `${r}spotify/index.html`,
      `${r}features/index.html`,
    ]);
    const guides = Object.entries(GUIDES).flatMap(([slug, names]) =>
      Object.keys(names).map((l) => `${LANGS[l]}${slug}/index.html`)
    );
    expect(Object.keys(pages).sort()).toEqual(
      [
        ...expected,
        ...guides,
        '/changelog/index.html',
        '/privacy/index.html',
        '/help/index.html',
        '/404.html',
      ]
        .map((p) => p.slice(1))
        .sort()
    );
  });

  it('every language has every text', () => {
    const { en, ...rest } = loadTexts(release);
    for (const [lang, t] of Object.entries(rest)) expect(shape(t), lang).toEqual(shape(en));
  });

  it('every release has its own picture', () => {
    const dom = parse(pages['changelog/index.html']);
    for (const { version } of RELEASES)
      expect(dom.getElementById(`v${version}`).querySelector('img'), version).toBeTruthy();
    const used = [...dom.querySelectorAll('main img')].map((i) => i.getAttribute('src'));
    expect(new Set(used).size).toBe(used.length);
    const dir = resolve(site, 'img/changelog');
    const cards = readdirSync(dir).filter((f) => f.endsWith('.jpg'));
    const { version } = JSON.parse(readFileSync(resolve(site, '../package.json'), 'utf8'));
    expect(RELEASES[0].version).toBe(version);
    expect(cards).toContain(`${version}.jpg`);
    const same = cards.map((f) => readFileSync(resolve(dir, f), 'base64'));
    expect(new Set(same).size).toBe(cards.length);
  });

  it.each(Object.entries(pages))('%s has no gaps and no broken links', (path, html) => {
    expect(html).not.toMatch(/\{\w+\}|undefined|NaN|\[object/);
    const dom = parse(html);
    const here = `/${path.replace(/index\.html$/, '')}`;
    for (const a of dom.querySelectorAll('[href], [src], [srcset]')) {
      const file = a.getAttribute('src') ?? a.getAttribute('srcset');
      const raw = a.getAttribute('href') ?? file;
      const url = new URL(raw, ORIGIN + here);
      if (file) expect(url.origin, raw).toBe(ORIGIN);
      if (url.origin !== ORIGIN) continue;
      const page = url.pathname.slice(1).replace(/(^|\/)$/, '$1index.html');
      const target = pages[page] ?? llms[page];
      expect(target || existsSync(resolve(site, page)), `${path}: ${raw}`).toBeTruthy();
      if (url.hash) {
        const id = decodeURIComponent(url.hash.slice(1));
        expect(target.includes(`id="${id}"`), `${path}: ${raw}`).toBe(true);
      }
    }
    const ids = [...dom.querySelectorAll('[id]')].map((n) => n.id);
    expect(new Set(ids).size).toBe(ids.length);
    expect(dom.querySelectorAll('h1')).toHaveLength(1);
  });

  it.each(homes)('%s: numbers, links and dates come from the release', (lang, html) => {
    const dom = parse(html);
    expect(dom.documentElement.lang).toBe(lang);
    expect(html).not.toContain('releases/latest"');
    expect(html).not.toContain('.sig"');
    expect(html).toContain('href="https://dl/x64-setup.exe"');
    expect(html).toContain('href="https://dl/aarch64.AppImage"');
    expect(html).toContain('/releases/tag/v9.8.7"');
    expect(dom.querySelector('[data-size="x64-setup.exe"]').textContent).toMatch(/10[.,]1/);
    expect(html).toContain('"softwareVersion":"9.8.7"');
    const also = [...dom.querySelectorAll('.also')].map((p) => p.textContent).join(' ');
    expect(also.match(/2030/g)).toHaveLength(2);
    const alternates = dom.querySelectorAll('link[rel="alternate"][hreflang]');
    expect([...alternates].map((l) => l.getAttribute('hreflang'))).toEqual([
      ...Object.keys(LANGS),
      'x-default',
    ]);
    const dane = JSON.parse(dom.querySelector('#dane').textContent);
    for (const opis of Object.values(dane.systemy).flat()) {
      expect(String(opis)).not.toMatch(/[.。।]\s*$/);
    }
  });

  it('says nothing about the playback check when there was none', () => {
    const also = (html) =>
      [...parse(html).querySelectorAll('.also')].map((p) => p.textContent).join(' ');
    expect(also(pages['index.html'])).toContain('5 March 2030');
    const without = also(renderPages(release, null)['index.html']);
    expect(without).toContain('2 March 2030');
    expect(without).not.toContain('5 March 2030');
  });

  it('the list of features can be searched in English in every language', () => {
    const items = (root) => [
      ...parse(pages[`${root.slice(1)}features/index.html`]).querySelectorAll('.grupy li'),
    ];
    const english = items('/').map((li) => li.textContent);
    for (const [lang, root] of Object.entries(LANGS).filter(([l]) => l !== 'en'))
      expect(
        items(root).map((li) => li.dataset.en),
        lang
      ).toEqual(english);
  });

  it('404 knows every language of the site', () => {
    for (const [lang, t] of Object.entries(loadTexts(release)))
      expect(pages['404.html'], lang).toContain(`"${lang}":["${t.zgubiona.h1}"`);
  });
});

describe('llms.txt', () => {
  it.each(Object.entries(llms))('%s is clean text about this release', (_, text) => {
    expect(text).not.toMatch(/\{\w+\}|undefined|NaN|\[object|&\w+;|<\/?(a|p|b|code)\b|\u00a0/);
    expect(text).toMatch(/^# Zenith Player\n\n> Zenith Player is a free, open source desktop app/);
    expect(text).toContain('version 9.8.7, released on 2 March 2030');
    for (const s of SUFFIXES) expect(text).toContain(`(https://dl/${s})`);
  });

  it('links only to what exists', () => {
    const targets = Object.values(llms).flatMap((x) =>
      [...x.matchAll(/\]\(([^)]+)\)/g)].map((m) => m[1])
    );
    const local = targets.filter((u) => u.startsWith(ORIGIN)).map((u) => new URL(u));
    expect(local.length).toBeGreaterThan(5);
    for (const { pathname, hash } of local) {
      const file = pathname.slice(1).replace(/(^|\/)$/, '$1index.html');
      expect(pages[file] ?? llms[file], pathname).toBeTruthy();
      if (hash) expect(pages[file]).toContain(`id="${hash.slice(1)}"`);
    }
    const docs = targets.map((u) => /\/blob\/main\/(.+)$/.exec(u)?.[1]).filter(Boolean);
    expect(docs.length).toBeGreaterThan(5);
    for (const f of docs) expect(existsSync(resolve(site, '..', f)), f).toBe(true);
  });
});

it('structured data names the page it stands on', () => {
  for (const [path, html] of Object.entries(pages).filter(([p]) => p !== '404.html')) {
    const data = JSON.parse(parse(html).querySelector('[type="application/ld+json"]').textContent);
    const url = `${ORIGIN}/${path.replace(/index\.html$/, '')}`;
    if (data['@graph']) expect(data['@graph'][1].name, path).toBe('Zenith Player');
    else expect(data.itemListElement.at(-1).item, path).toBe(url);
  }
});

it('questions in the data are the questions and answers on the page', () => {
  const words = (s) => s.replace(/\s+/g, '');
  let count = 0;
  for (const [path, html] of Object.entries(pages)) {
    const dom = parse(html);
    const seen = words(dom.querySelector('main').textContent);
    for (const script of dom.querySelectorAll('[type="application/ld+json"]')) {
      const data = JSON.parse(script.textContent);
      const faq = (data['@graph'] ?? [data]).find((x) => x['@type'] === 'FAQPage');
      if (!faq) continue;
      count++;
      expect(faq.mainEntity.length, path).toBeGreaterThan(2);
      for (const { name, acceptedAnswer } of faq.mainEntity) {
        expect(seen, path).toContain(words(name));
        expect(seen, path).toContain(words(acceptedAnswer.text));
      }
    }
  }
  const guides = Object.values(GUIDES).flatMap(Object.keys).length;
  expect(count).toBe(Object.keys(LANGS).length + guides);
});

it('a guide offers only the languages it is written in', () => {
  for (const [slug, names] of Object.entries(GUIDES))
    for (const lang of Object.keys(names)) {
      const dom = parse(pages[`${LANGS[lang].slice(1)}${slug}/index.html`]);
      const alternates = [...dom.querySelectorAll('link[rel="alternate"][hreflang]')];
      expect(alternates.map((l) => l.hreflang)).toEqual([...Object.keys(names), 'x-default']);
      expect(dom.querySelector('[name="description"]').content.length).toBeLessThan(230);
    }
});

describe('markdown', () => {
  const md = (s) => markdown(s, 'docs/A.md', { 'PRIVACY.md': '/privacy/' });

  it('renders what the documents use', () => {
    expect(md('## Two *words*')).toContain('<h2 id="two-words">');
    expect(md('a **b** and _c_ in `x_y_z <br>`')).toBe(
      '<p>a <strong>b</strong> and <em>c</em> in <code>x_y_z &lt;br&gt;</code></p>'
    );
    expect(md('`src/a`')).toContain('<code>src/<wbr>a</code>');
    expect(md('# ![Two words](../assets/docs/a.webp)')).toBe('<h1 id="two-words">Two words</h1>');
    expect(md('- one\n  more\n- two')).toBe('<ul><li>one more</li><li>two</li></ul>');
    expect(md('1. one\n   more\n2. two')).toBe('<ol><li>one more</li><li>two</li></ol>');
    expect(md('| A | B |\n| - | - |\n| 1 | 2 |')).toContain('<tbody><tr><td>1</td><td>2</td></tr>');
  });

  it('keeps links to pages of the site on the site and sends the rest to GitHub', () => {
    expect(md('[c](/compare/)')).toContain('href="/compare/"');
    expect(md('[p](../PRIVACY.md#contact)')).toContain('href="/privacy/#contact"');
    expect(md('[b](B.md)')).toContain('/blob/main/docs/B.md"');
  });

  it('stops the build on syntax it does not know', () => {
    expect(() => md('> quote')).toThrow(/docs\/A\.md/);
    expect(() => md('* one')).toThrow();
  });
});

describe('sitemap', () => {
  it('lists every page once, with the later of the release and the last change', () => {
    const xml = sitemap(release, (...paths) =>
      paths.includes('PRIVACY.md') ? '2031-01-01' : '2029-01-01'
    );
    const locs = [...xml.matchAll(/<loc>([^<]+)<\/loc>\s*<lastmod>([^<]+)/g)].map((m) => [
      m[1],
      m[2],
    ]);
    const expected = Object.keys(pages).filter((p) => p !== '404.html');
    expect(locs.map(([l]) => l).sort()).toEqual(
      expected.map((p) => `${ORIGIN}/${p.replace(/index\.html$/, '')}`).sort()
    );
    const dates = Object.fromEntries(locs);
    expect(dates[`${ORIGIN}/`]).toBe('2030-03-02');
    expect(dates[`${ORIGIN}/compare/`]).toBe('2029-01-01');
    expect(dates[`${ORIGIN}/privacy/`]).toBe('2031-01-01');
  });
});

describe('fillRelease', () => {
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
    expect(() => renderPages(missing, null)).toThrow(/universal\.dmg/);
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
});

it('feeds the beta channel the newest release candidate until the finished version is out', () => {
  const rel = (tag_name, prerelease = true, name = 'latest.json') => ({
    tag_name,
    prerelease,
    assets: [{ name }],
  });
  const pick = (latest, ...rest) => betaRelease(rel(latest, false), rest).tag_name;
  const rcs = [rel('v4.11.0-rc.9'), rel('v4.11.0-rc.10'), rel('v4.10.1-rc.1')];
  expect(pick('v4.10.3', ...rcs)).toBe('v4.11.0-rc.10');
  expect(pick('v4.11.0', ...rcs)).toBe('v4.11.0');
  expect(pick('v4.10.3')).toBe('v4.10.3');
  expect(pick('v4.10.3', rel('v4.11.0-rc.1', true, 'SHA256SUMS'))).toBe('v4.10.3');
  expect(pick('v4.10.3', rel('v5.0.0', false))).toBe('v4.10.3');
});

it('puts the dnf index from the release on the website, and skips a release without one', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'zenith-rpm-'));
  try {
    mkdirSync(join(dir, 'made', 'repodata'), { recursive: true });
    writeFileSync(join(dir, 'made', 'repodata', 'repomd.xml'), '<repomd/>');
    const archive = execFileSync('tar', ['-czf', '-', '.'], { cwd: join(dir, 'made') });
    vi.stubGlobal('fetch', () => Promise.resolve(new Response(archive)));
    await rpmRepo({ assets: [] }, dir);
    expect(existsSync(join(dir, 'rpm'))).toBe(false);
    await rpmRepo({ assets: [{ name: 'rpm-repo.tar.gz', browser_download_url: 'x' }] }, dir);
    expect(readFileSync(join(dir, 'rpm', 'repodata', 'repomd.xml'), 'utf8')).toBe('<repomd/>');
  } finally {
    vi.unstubAllGlobals();
    rmSync(dir, { recursive: true, force: true });
  }
});
