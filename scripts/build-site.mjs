#!/usr/bin/env node
import { createHash } from 'node:crypto';
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const REPO = 'https://api.github.com/repos/tonieninja/zenith-player';

// GitHub pokazuje rozmiary w MiB z etykietą MB, więc strona liczy tak samo
const mb = (bytes) => `${(bytes / 1048576).toFixed(1)} MB`;

export function installerMb(release) {
  const a = release.assets.find((x) => x.name.endsWith('x64-setup.exe'));
  if (!a) throw new Error(`brak pliku *x64-setup.exe w ${release.tag_name}`);
  return Math.round(a.size / 1048576);
}

// rzuca, gdy plik ze strony nie ma odpowiednika w wydaniu, bo cichy fallback zostawiłby link do starej wersji
export function fillRelease(html, release) {
  const version = release.tag_name.replace(/^v/, '');
  const find = (suffix) => {
    const a = release.assets.find((x) => x.name.endsWith(suffix));
    if (!a) throw new Error(`brak pliku *${suffix} w ${release.tag_name}`);
    return a;
  };
  // zaokrąglona liczba z opisu strony idzie za prawdziwym instalatorem, a nie za tym, co wpisano przy ostatniej zmianie
  const installer = installerMb(release);
  return (
    html
      .replace(/\b\d+ MB installer/g, () => `${installer} MB installer`)
      .replace(/Instalator \d+ MB/g, () => `Instalator ${installer} MB`)
      .replace(/<a\b[^>]*\bdata-asset="([^"]+)"[^>]*>/g, (tag, suffix) =>
        tag.replace(/\bhref="[^"]*"/, () => `href="${find(suffix).browser_download_url}"`)
      )
      .replace(
        /(<span data-size="([^"]+)">)[^<]*(<\/span>)/g,
        (_, open, suffix, close) => `${open}${mb(find(suffix).size)}${close}`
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

// bez świeżego wyniku notka zostaje ukryta, bo stara data mówiłaby tyle samo co żadna
export function fillCheck(html, at) {
  if (!at) return html;
  const lang = /<html[^>]*\blang="([^"]+)"/.exec(html)?.[1] ?? 'en';
  const day = new Intl.DateTimeFormat(lang === 'pl' ? 'pl' : 'en-GB', {
    dateStyle: 'long',
    timeZone: 'UTC',
  }).format(at);
  return html.replace(
    /(<p[^>]*\bdata-yt-check\b[^>]*?) hidden(>[^<]*<span>)[^<]*(<\/span>)/g,
    (_, open, mid, close) => `${open}${mid}${day}${close}`
  );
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
  cpSync(src, out, { recursive: true });
  // pilot przez internet to ta sama strona co w sieci domowej, ale na HTTPS, bo WebCrypto działa tylko tam
  const remote = join(out, 'remote');
  mkdirSync(remote, { recursive: true });
  for (const f of ['index.html', 'manifest.webmanifest', 'icon-maskable.png'])
    cpSync(`src-tauri/remote/${f}`, join(remote, f));
  cpSync('src-tauri/icons/128x128.png', join(remote, 'icon.png'));
  cpSync('src-tauri/icons/128x128@2x.png', join(remote, 'icon-256.png'));
  cpSync('src-tauri/icons/icon.png', join(remote, 'icon-512.png'));
  const pages = readdirSync(out, { recursive: true }).filter((f) => f.endsWith('.html'));
  for (const page of pages) {
    const file = join(out, page);
    writeFileSync(file, fillCheck(fillRelease(readFileSync(file, 'utf8'), release), checked));
  }
  const remotePage = join(remote, 'index.html');
  writeFileSync(remotePage, lockRemotePage(readFileSync(remotePage, 'utf8')));
  const security = join(out, '.well-known', 'security.txt');
  writeFileSync(security, fillSecurityTxt(readFileSync(security, 'utf8'), Date.now()));
  process.stdout.write(`${release.tag_name}: ${pages.length} stron w ${out}\n`);
  // README nie przechodzi przez ten skrypt, więc rozjazd widać tylko jako ostrzeżenie w logu wdrożenia
  const said = /(\d+) MB installer/.exec(readFileSync('README.md', 'utf8'))?.[1];
  const real = installerMb(release);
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
