#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { changelog } from '../site/_src/changelog.mjs';
import { compare } from '../site/_src/compare.mjs';
import { doc, guide, notFound } from '../site/_src/docs.mjs';
import { moving } from '../site/_src/moving.mjs';
import { features } from '../site/_src/features.mjs';
import { app, home } from '../site/_src/home.mjs';
import { day, GUIDES, LANGS, ld, megabytes, ORIGIN } from '../site/_src/layout.mjs';
import { llms } from '../site/_src/llms.mjs';

const REPO = 'https://api.github.com/repos/tonieninja/zenith-player';

// rzuca, gdy plik ze strony nie ma odpowiednika w wydaniu, bo cichy fallback zostawiłby link do starej wersji
function asset(release, suffix) {
  const a = release.assets.find((x) => x.name.endsWith(suffix));
  if (!a) throw new Error(`brak pliku *${suffix} w ${release.tag_name}`);
  return a;
}

// GitHub pokazuje rozmiary w MiB z etykietą MB, więc strona liczy tak samo
const MIB = 1048576;
const sizeMb = (release, suffix) => Math.round(asset(release, suffix).size / MIB);

export function fillRelease(html, release) {
  const version = release.tag_name.replace(/^v/, '');
  const find = (suffix) => asset(release, suffix);
  const lang = /<html lang="([^"]+)"/.exec(html)?.[1];
  return (
    html
      .replace(/<a\b[^>]*\bdata-asset="([^"]+)"[^>]*>/g, (tag, suffix) =>
        tag.replace(/\bhref="[^"]*"/, () => `href="${find(suffix).browser_download_url}"`)
      )
      .replace(
        /(<span data-size="([^"]+)">)[^<]*(<\/span>)/g,
        (_, open, suffix, close) => `${open}${megabytes(lang, find(suffix).size / MIB, 1)}${close}`
      )
      .replace(
        /(<span data-version>)[^<]*(<\/span>)/g,
        (_, open, close) => `${open}${version}${close}`
      )
      // AGPL: strona pilota linkuje źródło tej wersji, z której ją zbudowano
      .replace(/zenith-player\/tree\/main(?=")/g, () => `zenith-player/tree/v${version}`)
  );
}

// RFC 9116 każe dać Expires najwyżej rok naprzód; strona buduje się przy każdym wydaniu, więc data się odnawia
export function fillSecurityTxt(text, now) {
  const expires = new Date(now + 365 * 86_400_000).toISOString();
  if (!/^Expires: .*$/m.test(text)) throw new Error('security.txt: brak linii Expires');
  return text.replace(/^Expires: .*$/m, () => `Expires: ${expires}`);
}

const order = (tag) => {
  const [core, rc] = tag.replace(/^v/, '').split('-');
  return [...core.split('.').map(Number), rc ? Number(/\d+/.exec(rc)) : Infinity];
};
const newer = (a, b) => {
  const [x, y] = [order(a), order(b)];
  const i = x.findIndex((n, k) => n !== y[k]);
  return i >= 0 && x[i] > y[i];
};

/** Wydanie dla kanału beta; wersję próbną wycofuje się, kasując jej latest.json. */
export const betaRelease = (latest, releases) =>
  releases
    .filter((r) => r.prerelease && r.assets.some((a) => a.name === 'latest.json'))
    .reduce((best, r) => (newer(r.tag_name, best.tag_name) ? r : best), latest);

const CHECK_MAX_AGE = 3 * 86_400_000;

/** Data ostatniego przebiegu youtube.yml, w którym utwory naprawdę zagrały, albo null. */
export async function lastPlaybackCheck(get, now) {
  const { workflow_runs: runs } = await get(
    '/actions/workflows/youtube.yml/runs?branch=main&status=completed&per_page=1'
  );
  const run = runs?.[0];
  if (run?.conclusion !== 'success') return null;
  const at = new Date(run.run_started_at);
  if (!(now - at < CHECK_MAX_AGE)) return null;
  const { jobs } = await get(`/actions/runs/${run.id}/jobs`);
  return jobs.some((j) => j.name === 'playback-works' && j.conclusion === 'success') ? at : null;
}

// przez join, bo Vite w testach zamienia new URL(…, import.meta.url) na adres zasobu
const read = (file) => readFileSync(join(import.meta.dirname, '..', file), 'utf8');
const source = (file) => JSON.parse(read(`site/_src/${file}`));

// po polsku jednoliterowe słowo nie może zostać na końcu linii
const glue = (text) => text.replace(/(?<![\p{L}&;])([awziou]) /giu, '$1\u00a0');

/** Wpisuje do tekstów liczby z wydania i z facts.json. */
function filler(release) {
  const { ramMb, features, themes, sources } = source('facts.json');
  const version = release.tag_name.replace(/^v/, '');
  const values = {
    ram: ramMb[1],
    oba: ramMb[0],
    zasobnik: ramMb[3],
    wersja: version,
    wydano: day('en', release.published_at),
    exe: sizeMb(release, 'x64-setup.exe'),
    deb: sizeMb(release, 'amd64.deb'),
    dmg: sizeMb(release, 'universal.dmg'),
    zrodel: sources.length,
    zrodla: sources.join(', '),
    dodatki: features,
    motywy: themes,
    jezyki: Object.keys(LANGS).length,
  };
  return function fill(v) {
    return typeof v === 'string'
      ? v
          .replace(/\{(\w+)\}/g, (all, key) => values[key] ?? all)
          // liczba nie może zostać na końcu linii bez jednostki
          .replace(/(\d) (?=(?:MB|Mo|МБ)(?!\p{L}))/gu, '$1\u00a0')
      : Array.isArray(v)
        ? v.map(fill)
        : Object.fromEntries(Object.entries(v).map(([k, x]) => [k, fill(x)]));
  };
}

/** Teksty wszystkich języków z wpisanymi liczbami. */
export function loadTexts(release) {
  const { ramMb, draft, heights, sources, compared } = source('facts.json');
  const fill = filler(release);
  const raw = Object.fromEntries(Object.keys(LANGS).map((l) => [l, source(`text/${l}.json`)]));
  raw.pl = JSON.parse(glue(JSON.stringify(raw.pl)));
  const shared = {
    names: Object.fromEntries(Object.entries(raw).map(([l, t]) => [l, t.name])),
    // wyszukiwarka funkcji rozumie angielskie nazwy w każdym języku
    enItems: fill(raw.en.lista.grupy),
    heights: { ...heights, zenith: ramMb[1] },
    version: release.tag_name.replace(/^v/, ''),
    draft,
    compared,
    ram: ramMb,
    sources: sources.length,
  };
  return Object.fromEntries(Object.entries(raw).map(([l, t]) => [l, { ...fill(t), ...shared }]));
}

const guideFile = (slug, lang) => `site/_src/guides/${slug}.${lang}.md`;

/** Treść poradnika z wpisanymi liczbami. */
const loadGuide = (fill, slug, lang) => {
  const text = fill(read(guideFile(slug, lang)));
  return lang === 'pl' ? glue(text) : text;
};

const DOCS = [
  {
    file: 'PRIVACY.md',
    page: 'privacy/',
    title: 'Privacy policy, Zenith Player',
    description:
      'What data Zenith Player and its website touch, where it goes and how to delete it.',
  },
  {
    file: 'docs/TROUBLESHOOTING.md',
    page: 'help/',
    title: 'YouTube Music problems and fixes | Zenith Player',
    description:
      'Songs that don’t play, sign-in, an empty library, sound, Linux and starting over: fixes for common problems with Zenith Player, a YouTube Music app for the desktop.',
  },
];

/** Wszystkie strony jako pary ścieżka → HTML. */
export function renderPages(release, checked) {
  const texts = loadTexts(release);
  const out = {};
  for (const [lang, root] of Object.entries(LANGS)) {
    const t = texts[lang];
    out[`${root}index.html`] = home({ t, lang, release, checked });
    out[`${root}compare/index.html`] = compare({ t, lang });
    out[`${root}spotify/index.html`] = moving({ t, lang });
    out[`${root}features/index.html`] = features({ t, lang });
  }
  const pages = Object.fromEntries(DOCS.map((d) => [d.file, `/${d.page}`]));
  for (const d of DOCS) {
    out[`/${d.page}index.html`] = doc({ ...d, t: texts.en, source: read(d.file), pages });
  }
  const fill = filler(release);
  for (const [slug, names] of Object.entries(GUIDES)) {
    const langs = Object.keys(names);
    for (const lang of langs) {
      out[`${LANGS[lang]}${slug}/index.html`] = guide({
        t: texts[lang],
        lang,
        langs,
        page: `${slug}/`,
        file: guideFile(slug, lang),
        source: loadGuide(fill, slug, lang),
        data: slug === 'about' ? ld(app({ t: texts[lang], release })) : '',
      });
    }
  }
  out['/changelog/index.html'] = changelog({ t: texts.en });
  out['/404.html'] = notFound({ texts });
  return Object.fromEntries(
    Object.entries(out).map(([k, v]) => [k.slice(1), fillRelease(v, release)])
  );
}

/** Pliki dla asystentów AI, zawsze z liczbami i adresami tego wydania. */
export const renderTexts = (release) => {
  const fill = filler(release);
  const guides = Object.keys(GUIDES).map((slug) => [slug, loadGuide(fill, slug, 'en')]);
  return llms({ t: loadTexts(release).en, release, guides });
};

/** Mapa strony; `changed(ścieżki)` podaje datę ostatniej zmiany plików, z których powstała strona. */
export function sitemap(release, changed) {
  const released = release.published_at.slice(0, 10);
  const last = (...paths) => [changed(...paths), released].sort().at(-1);
  const url = (loc, lastmod, alternates = []) =>
    `  <url>\n    <loc>${ORIGIN}${loc}</loc>\n    <lastmod>${lastmod}</lastmod>\n${alternates
      .map(
        ([l, href]) =>
          `    <xhtml:link rel="alternate" hreflang="${l}" href="${ORIGIN}${href}" />\n`
      )
      .join('')}  </url>\n`;
  const all = (page, lastmod, langs = Object.keys(LANGS)) => {
    const alternates = langs.map((l) => [l, LANGS[l] + page]);
    return alternates.map(([, href]) => url(href, lastmod, alternates)).join('');
  };
  return `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
${all('', last('site'))}${['compare/', 'spotify/', 'features/'].map((p) => all(p, changed('site/_src'))).join('')}${Object.entries(
    GUIDES
  )
    .map(([slug, names]) => {
      const langs = Object.keys(names);
      return all(`${slug}/`, changed(...langs.map((l) => guideFile(slug, l))), langs);
    })
    .join(
      ''
    )}${DOCS.map((d) => url(`/${d.page}`, changed(d.file))).join('')}${url('/changelog/', last('site/_src/changelog.mjs'))}</urlset>
`;
}

/** Przez tę stronę idzie klucz pilota, więc działa na niej tylko jej własny skrypt, a łączy się wyłącznie po HTTPS. */
export function lockRemotePage(html) {
  const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)];
  if (!scripts.length) throw new Error('strona pilota: brak skryptu');
  const hashes = scripts.map(
    ([, js]) => `'sha256-${createHash('sha256').update(js).digest('base64')}'`
  );
  const csp = [
    "default-src 'none'",
    `script-src ${hashes.join(' ')}`,
    "style-src 'unsafe-inline'",
    'img-src https: data:',
    'connect-src https:',
    "manifest-src 'self' data:",
    "base-uri 'none'",
    "form-action 'none'",
  ].join('; ');
  return html.replace(
    '<head>',
    () => `<head>\n<meta http-equiv="Content-Security-Policy" content="${csp}">`
  );
}

// spis paczek dla dnf; wydania bez klucza repozytorium go nie mają
export async function rpmRepo(release, out) {
  const archive = release.assets.find((a) => a.name === 'rpm-repo.tar.gz');
  if (!archive) return;
  const res = await fetch(archive.browser_download_url);
  if (!res.ok) throw new Error(`rpm-repo.tar.gz: ${res.status}`);
  const cwd = join(out, 'rpm');
  mkdirSync(cwd);
  execFileSync('tar', ['-xzf', '-'], { cwd, input: Buffer.from(await res.arrayBuffer()) });
}

async function main() {
  const [src = 'site', out = '_site'] = process.argv.slice(2);
  const headers = { accept: 'application/vnd.github+json' };
  if (process.env.GITHUB_TOKEN) headers.authorization = `Bearer ${process.env.GITHUB_TOKEN}`;
  const get = async (path) => {
    const res = await fetch(REPO + path, { headers });
    if (!res.ok) throw new Error(`GitHub API ${res.status} ${path}`);
    return res.json();
  };
  const release = await get('/releases/latest');
  const checked = await lastPlaybackCheck(get, Date.now()).catch((e) => {
    process.stdout.write(`::warning::${e.message}\n`);
    return null;
  });
  rmSync(out, { recursive: true, force: true });
  cpSync(src, out, { recursive: true, filter: (f) => !/[\\/]_src$/.test(f) });
  // pilot przez internet to ta sama strona co w sieci domowej, ale na HTTPS, bo WebCrypto działa tylko tam
  const remote = join(out, 'remote');
  mkdirSync(remote, { recursive: true });
  for (const f of ['index.html', 'manifest.webmanifest', 'icon-maskable.png'])
    cpSync(`src-tauri/remote/${f}`, join(remote, f));
  cpSync('src-tauri/icons/128x128.png', join(remote, 'icon.png'));
  cpSync('src-tauri/icons/128x128@2x.png', join(remote, 'icon-256.png'));
  cpSync('src-tauri/icons/icon.png', join(remote, 'icon-512.png'));
  const pages = renderPages(release, checked);
  for (const [page, html] of Object.entries(pages)) {
    mkdirSync(dirname(join(out, page)), { recursive: true });
    writeFileSync(join(out, page), html);
  }
  for (const [file, text] of Object.entries(renderTexts(release)))
    writeFileSync(join(out, file), text);
  // data ostatniego commita, który ruszył te pliki; workflow pobiera w tym celu całą historię
  const changed = (...paths) =>
    execFileSync('git', ['log', '-1', '--format=%cs', '--', ...paths], { encoding: 'utf8' }).trim();
  writeFileSync(join(out, 'sitemap.xml'), sitemap(release, changed));
  const remotePage = join(remote, 'index.html');
  writeFileSync(remotePage, lockRemotePage(fillRelease(readFileSync(remotePage, 'utf8'), release)));
  const beta = betaRelease(release, await get('/releases?per_page=30'));
  const feed = await fetch(asset(beta, 'latest.json').browser_download_url);
  if (!feed.ok) throw new Error(`latest.json ${beta.tag_name}: ${feed.status}`);
  mkdirSync(join(out, 'beta'));
  writeFileSync(join(out, 'beta', 'latest.json'), await feed.text());
  // kopia dla programów, którym GitHub nie odpowiada; podpis sprawdza program
  mkdirSync(join(out, 'feed'));
  for (const file of ['youtube-rules/rules.json', 'plugin-store/store.json'])
    for (const end of ['', '.sig']) {
      const res = await fetch(
        `https://github.com/tonieninja/zenith-player/releases/download/${file}${end}`
      );
      if (res.ok) writeFileSync(join(out, 'feed', file.split('/')[1] + end), await res.text());
      else process.stdout.write(`::warning::${file}${end}: ${res.status}\n`);
    }
  await rpmRepo(release, out);
  const security = join(out, '.well-known', 'security.txt');
  writeFileSync(security, fillSecurityTxt(readFileSync(security, 'utf8'), Date.now()));
  process.stdout.write(
    `${release.tag_name}, beta ${beta.tag_name}: ${Object.keys(pages).length} stron w ${out}\n`
  );
  // README nie przechodzi przez ten skrypt, więc rozjazd widać tylko jako ostrzeżenie w logu wdrożenia
  const said = /(\d+) MB installer/.exec(readFileSync('README.md', 'utf8'))?.[1];
  const real = sizeMb(release, 'x64-setup.exe');
  if (said && Number(said) !== real) {
    process.stdout.write(
      `::warning::README.md: ${said} MB installer, a instalator x64 ma ${real} MB\n`
    );
  }
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((e) => {
    console.error(e.message);
    process.exit(1);
  });
}
