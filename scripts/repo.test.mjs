import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

const ROOT = join(import.meta.dirname, '..');
const read = (file) => readFileSync(join(ROOT, file), 'utf8');
const json = (file) => JSON.parse(read(file));
const holes = (text) => text.match(/\{\w+\}/g) ?? [];

const LOCALES = 'src/i18n/locales';
const codes = readdirSync(join(ROOT, LOCALES)).map((f) => f.replace('.json', ''));
const names = Object.fromEntries(
  [...read('src-tauri/src/i18n.rs').matchAll(/^ {4}"([\w-]+)" "([^"]+)",$/gm)].map((m) => [
    m[1],
    m[2],
  ])
);

describe('translations', () => {
  it('are all built into the app', () => {
    expect(Object.keys(names).sort()).toEqual([...codes].sort());
  });

  // brakujący klucz po cichu pokazałby angielski tekst, a zgubione {n} zjadłoby liczbę
  it.each(codes)('%s has every text and keeps the placeholders', (code) => {
    const en = json(`${LOCALES}/en.json`);
    const own = json(`${LOCALES}/${code}.json`);
    expect(Object.keys(own).sort()).toEqual(Object.keys(en).sort());
    for (const [key, text] of Object.entries(own)) {
      expect(text.trim(), key).not.toBe('');
      for (const hole of holes(en[key])) expect(text, key).toContain(hole);
    }
  });
});

describe('browser extension', () => {
  const manifest = json('extension/manifest.json');
  const videoId = new Function(`${read('extension/video-id.js')}; return zenithVideoId;`)();

  it('finds the video in every YouTube link shape and nothing else', () => {
    const id = 'HyHNuVaZJ-k';
    for (const url of [
      `https://music.youtube.com/watch?v=${id}&list=RDAMVM`,
      `https://www.youtube.com/watch?feature=share&v=${id}`,
      `https://m.youtube.com/watch?v=${id}`,
      `https://youtu.be/${id}?t=42`,
      `https://www.youtube.com/shorts/${id}`,
      `https://youtube.com/live/${id}`,
    ])
      expect(videoId(url), url).toBe(id);
    for (const url of [
      'https://music.youtube.com/',
      'https://www.youtube.com/watch?v=short',
      `https://www.youtube.com/results?search_query=${id}`,
      `https://evil.example/watch?v=${id}`,
      `https://youtube.com.evil.example/watch?v=${id}`,
      'not a url',
    ])
      expect(videoId(url), url).toBeNull();
  });

  it('asks only for the two YouTube sites and points at files that exist', () => {
    expect(manifest.permissions).toEqual(['contextMenus', 'activeTab', 'scripting', 'storage']);
    expect(manifest.host_permissions).toBeUndefined();
    expect(manifest.content_scripts.flatMap((c) => c.matches)).toEqual([
      'https://www.youtube.com/*',
      'https://music.youtube.com/*',
    ]);
    const used = [
      ...Object.values(manifest.icons),
      manifest.background.service_worker,
      ...manifest.background.scripts,
      ...manifest.content_scripts.flatMap((c) => c.js),
    ];
    for (const f of used) expect(existsSync(join(ROOT, 'extension', f)), f).toBe(true);
    const { required } = manifest.browser_specific_settings.gecko.data_collection_permissions;
    expect(required).toEqual(['none']);
  });

  it('has every message in the same languages as the app', () => {
    const dirs = readdirSync(join(ROOT, 'extension/_locales'));
    expect(dirs.sort()).toEqual(codes.map((c) => c.replace('-', '_')).sort());
    const texts = (dir) => json(`extension/_locales/${dir}/messages.json`);
    for (const dir of dirs) {
      expect(Object.keys(texts(dir)).sort(), dir).toEqual(Object.keys(texts('en')).sort());
      // Chrome Web Store odrzuca dłuższy opis
      expect(texts(dir).extDescription.message.length, dir).toBeLessThanOrEqual(132);
    }
  });
});

// host (albo jego domena) i słowo, pod którym PRIVACY.md go opisuje; null to adres, z którym aplikacja się nie łączy
const HOSTS = [
  ['youtube.com', 'YouTube Music'],
  ['youtu.be', 'YouTube Music'],
  ['ytimg.com', 'YouTube Music'],
  ['googleusercontent.com', 'YouTube Music'],
  ['google.com', 'Google'],
  ['translate.googleapis.com', 'Google Translate'],
  ['lrclib.net', 'LRCLib'],
  ['musixmatch.com', 'Musixmatch'],
  ['genius.com', 'Genius'],
  ['163.com', 'NetEase'],
  ['qq.com', 'QQ Music'],
  ['kugou.com', 'Kugou'],
  ['boidu.dev', 'Boidu'],
  ['binimum.org', 'LyricsPlus'],
  ['prjktla.my.id', 'LyricsPlus'],
  ['betterlyrics.org', 'Unison'],
  ['lyrics.ovh', 'lyrics.ovh'],
  ['github.com', 'GitHub'],
  ['githubusercontent.com', 'GitHub'],
  ['ntfy.sh', 'ntfy.sh'],
  ['zenithplayer.me', 'zenithplayer.me'],
  ['deezer.com', 'Deezer'],
  ['spotify.com', 'Spotify'],
  ['music.apple.com', 'Apple Music'],
  ['itunes.apple.com', 'Apple Music'],
  ['tidal.com', 'TIDAL'],
  ['last.fm', 'Last.fm'],
  ['audioscrobbler.com', 'Last.fm'],
  ['listenbrainz.org', 'ListenBrainz'],
  ['libre.fm', 'Libre.fm'],
  ['sponsor.ajay.app', 'SponsorBlock'],
  ['returnyoutubedislikeapi.com', 'Return YouTube Dislike'],
  ['ailist.flow-tube.org', 'ailist.flow-tube.org'],
  ['jsdelivr.net', 'jsDelivr'],
  ['nuget.org', 'NuGet'],
  ['huggingface.co', 'Hugging Face'],
  ['shazam.com', 'Shazam'],
  ['archive.org', 'archive.org'],
  ['plex.tv', 'plex.tv'],
  ['go.microsoft.com', 'Microsoft'],
  // ten komputer albo nazwa, która nigdy nie trafia do sieci
  ['127.0.0.1', null],
  ['localhost', null],
  ['zenith.local', null],
  // przestrzenie nazw XML i DTD plist
  ['www.w3.org', null],
  ['purl.org', null],
  ['schemas.xmlsoap.org', null],
  ['www.apple.com', null],
  // linki otwierane w przeglądarce
  ['discord.com', null],
  ['discord.gg', null],
  ['songkick.com', null],
  ['souloverai.com', null],
  ['buymeacoffee.com', null],
  ['microsoft.com', null],
  ['aka.ms', null],
  ['bandcamp.com', 'bandcamp.com'],
  // adres strony, na której YouTube uznaje osadzony odtwarzacz
  ['reddit.com', null],
];

it('the privacy policy names every service the code talks to', () => {
  const privacy = read('PRIVACY.md');
  const files = ['app/src', 'src-tauri/src', 'src-tauri/remote'].flatMap((dir) =>
    readdirSync(join(ROOT, dir), { recursive: true })
      .map((f) => `${dir}/${f.replaceAll('\\', '/')}`)
      .filter((f) => /\.(rs|html)$/.test(f) && !/tests?(\.rs$|\/)/.test(f))
  );
  expect(files.length).toBeGreaterThan(200);
  const unknown = new Set();
  const missing = new Set();
  for (const file of files) {
    // testy Rusta siedzą w tym samym pliku pod #[cfg(test)] i mają przykładowe adresy
    const src = read(file).split(/#\[cfg\(test\)\]\r?\n(?:pub\(crate\) )?mod /)[0];
    for (const m of src.matchAll(
      /(?:https?|wss?):\/\/([a-z0-9.-]+\.[a-z]{2,}|localhost|127\.0\.0\.1)/gi
    )) {
      const host = m[1].toLowerCase();
      const rule = HOSTS.find(([h]) => host === h || host.endsWith(`.${h}`));
      if (!rule) unknown.add(`${host} (${file})`);
      else if (rule[1] && !privacy.includes(rule[1])) missing.add(`${rule[1]} for ${host}`);
    }
  }
  expect([...unknown]).toEqual([]);
  expect([...missing]).toEqual([]);
});

// szyfr strony telefonu musi dać bajt w bajt to, co remote_seal.rs; wektory policzone niezależnie w Pythonie
it('the phone page opens what Zenith sealed and seals what Zenith opens', () => {
  const html = read('src-tauri/remote/index.html');
  const code = html.slice(html.indexOf('const H0='), html.indexOf('// /SEAL'));
  const Seal = new Function(`${code}; return Seal;`)();
  const phone = Seal('abc', '7');
  expect(phone.open('AAAAAAAAAADV6deCMGcbxmm7feZgYqi1R5o5GsGK')).toBe('Zenith');
  const long =
    'AAAAAAAAAAGGswWinZA3GRbdGqUY09m38h+Cr4hrspMp0QMHJKS7ybPRHm0fUeBT3vrEllTYiigDESsppZPo6nd6PrvDEaiHcHQnICY2Ht4aNYp7QF5s8TT8UQXwwzAYdcphdW2vks8=';
  expect(phone.open(long)).toBe('ż'.repeat(40));
  // drugi raz ta sama wiadomość już nie przechodzi
  expect(phone.open(long)).toBeNull();
  expect(Seal('abc', '7').close('Zenith ąę')).toBe(
    'AAAAAAAAAACriNnLPe/nzLep/jWw0ojVjmR6DTR89FMSO6g='
  );
  expect(Seal('abd', '7').open('AAAAAAAAAADV6deCMGcbxmm7feZgYqi1R5o5GsGK')).toBeNull();
});

describe('numbers in the README, docs and website', () => {
  const facts = json('site/_src/facts.json');
  const [both, main, mini, tray] = facts.ramMb;
  // instalator x64 wydania 5.0.0 w zapisie GitHuba; strona bierze liczbę z wydania przy wdrożeniu
  const installer = 24;

  it('docs/PLUGINS.md describes every optional feature', () => {
    const doc = read('docs/PLUGINS.md');
    const ids = read('app/src/plugins-table.txt')
      .trim()
      .split('\n')
      // piąta kolumna „true” to funkcja bez przełącznika
      .filter((l) => l.split('\t')[4] !== 'true')
      .map((l) => l.split('\t')[0]);
    expect(ids.filter((id) => !doc.includes(`| \`${id}\``))).toEqual([]);
  });

  it('the website counts the same lyrics sources as the app', () => {
    const order = /const DEFAULT_ORDER: \[&str; \d+\] = \[([^\]]+)\]/.exec(
      read('src-tauri/src/lyrics/mod.rs')
    )[1];
    const ids = [...order.matchAll(/"([^"]+)"/g)].map((m) => m[1].toLowerCase());
    const known = facts.sources.map((x) => x.toLowerCase());
    expect(known).toHaveLength(ids.length);
    for (const id of ids)
      expect(
        known.filter((n) => id.includes(n)),
        id
      ).toHaveLength(1);
    // każdy język nazywa się na stronie tak samo jak w aplikacji
    for (const f of readdirSync(join(ROOT, 'site/_src/text')))
      expect(json(`site/_src/text/${f}`).name, f).toBe(names[f.replace('.json', '')]);
  });

  it('the website counts features and themes like the app', () => {
    // piąta kolumna „true” to funkcja bez przełącznika
    const rows = read('app/src/plugins-table.txt').trim().split('\n');
    expect(facts.features).toBe(rows.filter((l) => l.split('\t')[4] !== 'true').length);
    const palettes = /PALETTES: \[.*; (\d+)\]/.exec(read('app/src/appearance.rs'))[1];
    expect(facts.themes).toBe(Number(palettes));
  });

  it.each([
    ['README.md', /(\d+) optional features/g, facts.features],
    ['docs/PLUGINS.md', /(\d+) optional features/g, facts.features],
    ['src-tauri/linux/zenith.metainfo.xml', /(\d+) optional features/g, facts.features],
    ['README.md', /(\d+) languages/g, codes.length],
    ['README.md', /YouTube Music in (\d+) MB of RAM/g, main],
    ['README.md', /(\d+) MB when it plays from the tray/g, tray],
    ['README.md', /RAM, window open[^|]*\|\s*\*\*(\d+) MB/g, main],
    ['README.md', /RAM, playing from the tray\s*\|\s*\*\*(\d+) MB/g, tray],
    ['README.md', /With the mini player open Zenith takes about (\d+) MB/g, both],
    ['README.md', /about (\d+) MB when only the mini player is left/g, mini],
    ['README.md', /Windows download\s*\|\s*\*\*(\d+) MB/g, installer],
  ])('%s: %s', (file, pattern, expected) => {
    const found = [...read(file).matchAll(pattern)].map((m) => Number(m[1]));
    expect(found.length).toBeGreaterThan(0);
    expect(new Set(found)).toEqual(new Set([expected]));
  });
});

describe('icon buttons', () => {
  // [początek, koniec, początek rodzica] każdego elementu; klamry w napisach i komentarzach się nie liczą
  const elements = (s) => {
    const open = [];
    const out = [];
    for (const m of s.matchAll(/\/\/.*|"(?:\\.|[^"\\])*"|[{}]/g))
      if (m[0] === '{') open.push(m.index);
      else if (m[0] === '}') out.push([open.pop(), m.index, open.at(-1)]);
    return out;
  };

  it('say what they do when the cursor stops on them', () => {
    const silent = [];
    let seen = 0;
    for (const f of readdirSync(join(ROOT, 'app/ui')).filter((x) => x.endsWith('.slint'))) {
      const s = read(`app/ui/${f}`);
      const all = elements(s);
      for (const [from, , up] of all) {
        const name = /\b(Press|TouchArea|KeyArea) $/.exec(s.slice(Math.max(0, from - 12), from));
        if (!name || up === undefined) continue;
        const box = s.slice(up, all.find((e) => e[0] === up)[1]);
        if (name[1] !== 'Press' && !box.includes('accessible-role: button')) continue;
        // wiersz i kafelek mają widoczną nazwę, więc dymka nie potrzebują
        if (
          !/\b(Image|Icon) \{/.test(box) ||
          /\b(Text|Pill) \{|label: (root\.text|item\.name)/.test(box)
        )
          continue;
        seen += 1;
        if (!/WithTip|Tips\./.test(box)) silent.push(`${f}:${s.slice(0, from).split('\n').length}`);
      }
    }
    expect(seen).toBeGreaterThan(20);
    expect(silent).toEqual([]);
  });
});
