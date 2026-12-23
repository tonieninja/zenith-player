import { spawnSync } from 'node:child_process';
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createServer as createSecure } from 'node:https';
import { DatabaseSync } from 'node:sqlite';
import { connect as dial, type AddressInfo, type Server } from 'node:net';
import { basename, join } from 'node:path';
import { expect, test } from '@playwright/test';
import { updaterPlatforms } from '../make-latest-json.mjs';
import { connect, invoker, start } from './app';

// katalog z CI: old/ z wydanym instalatorem, nsis/ z nowym i jego podpisem, cert.pem i key.pem dla github.com
const DIR = process.env.UPDATE_DIR;
const REPO = 'https://github.com/tonieninja/zenith-player/releases/download';

const only = (dir: string, end: string) =>
  join(dir, readdirSync(dir).find((f) => f.endsWith(end)) ?? `brak ${end}`);
const listen = (s: Server) =>
  new Promise<number>((done) =>
    s.listen(0, '127.0.0.1', () => done((s.address() as AddressInfo).port))
  );

/** Wydana wersja ma adres latest.json wpisany na stałe, więc podmieniamy serwer, a nie adres. */
async function fakeGithub(dir: string, version: string) {
  const setup = readFileSync(only(join(dir, 'nsis'), '-setup.exe'));
  const feed = JSON.stringify({
    version,
    notes: '',
    // od 4.11 aplikacja czeka z nowym wydaniem dobę
    pub_date: new Date(Date.now() - 3 * 86_400_000).toISOString(),
    platforms: updaterPlatforms(dir, `${REPO}/v${version}`),
  });
  const [cert, key] = ['cert.pem', 'key.pem'].map((f) => readFileSync(join(dir, f)));
  const latest = JSON.stringify({ tag_name: `v${version}`, html_url: REPO, body: '' });
  const github = createSecure({ cert, key }, (req, res) => {
    const api = req.url!.endsWith('/releases/latest');
    res.end(api ? latest : req.url!.endsWith('.json') ? feed : setup);
  });
  const port = await listen(github);
  const proxy = createServer((_, res) => res.writeHead(502).end());
  proxy.on('connect', (req, sock) => {
    const [host, real] = req.url!.split(':');
    const up = /^(api\.)?github\.com$/.test(host)
      ? dial(port, '127.0.0.1')
      : dial(Number(real), host);
    up.on('connect', () => {
      sock.write('HTTP/1.1 200 Connection Established\r\n\r\n');
      sock.pipe(up).pipe(sock);
    });
    up.on('error', () => sock.destroy());
    sock.on('error', () => up.destroy());
  });
  return `http://127.0.0.1:${await listen(proxy)}`;
}

const ID = 'com.zenithplayer.desktop';
const [ROAMING, LOCAL] = [process.env.APPDATA ?? '', process.env.LOCALAPPDATA ?? ''].map((d) =>
  join(d, ID)
);
const song = { title: 'Kept song', artist: 'Kept artist' };
const liked = [{ id: 'aaaaaaaaaaa', type: 'track', cover: '', ...song }];
const exe = join(process.env.LOCALAPPDATA ?? '', 'Zenith', 'zenith-player.exe');
const kill = () => spawnSync('taskkill', ['/f', '/t', '/im', 'zenith-player.exe']);
const log = () => {
  try {
    return readFileSync(join(LOCAL, 'logs', 'zenith.log'), 'utf8');
  } catch {
    return '';
  }
};
const db = <T>(run: (d: DatabaseSync) => T) => {
  const d = new DatabaseSync(join(ROAMING, 'zenith.db'));
  try {
    return run(d);
  } finally {
    d.close();
  }
};

/** 4.x ma WebView, więc dane i aktualizację zleca jej samo okno. */
async function updateFrom4(proxy: string) {
  start(exe, { HTTPS_PROXY: proxy });
  const invoke = invoker(await connect());
  const play = { videoId: 'bbbbbbbbbbb', duration: 200, listened: 200, ...song };
  await invoke('db_log_play', { play });
  await invoke('db_rate', { videoId: 'ccccccccccc', rating: -1, ...song });
  await invoke('favorites_save', { body: JSON.stringify(liked) });
  await invoke('auto_update_prepare', { beta: false });
  await invoke('auto_update_restart').catch(() => undefined);
}

/** Od 5.0 nie ma czym sterować, więc dane idą wprost do plików, a Zenith sam pobiera paczkę i podmienia się przy wyjściu. */
async function updateFrom5(proxy: string, version: string) {
  start(exe);
  await expect.poll(log, { timeout: 60_000 }).toContain('[zenith] started');
  await new Promise((done) => setTimeout(done, 5_000));
  kill();
  db((d) => {
    d.prepare(
      `INSERT INTO plays(video_id, title, artist, duration, listened, at, artist_key, title_key)
       VALUES ('bbbbbbbbbbb', ?, ?, 200, 200, ?, 'kept artist', 'kept song')`
    ).run(song.title, song.artist, Date.now());
    d.prepare("INSERT INTO ratings(video_id, rating, at) VALUES ('ccccccccccc', -1, ?)").run(
      Date.now()
    );
    // bez zasobnika zamknięcie okna kończy program
    d.prepare("INSERT OR REPLACE INTO prefs VALUES ('zenith_plugins_enabled', ?)").run(
      JSON.stringify({ 'system-tray': false })
    );
  });
  writeFileSync(join(LOCAL, 'favorites.json'), JSON.stringify(liked));
  start(exe, { HTTPS_PROXY: proxy });
  await expect.poll(log, { timeout: 90_000 }).toContain(`update ${version} downloaded`);
  spawnSync('taskkill', ['/im', 'zenith-player.exe']);
}

test('the last release updates to this build and keeps the data', async () => {
  test.skip(!process.env.CI || !DIR, 'instaluje prawdziwego Zenitha, więc tylko na maszynie CI');
  test.setTimeout(400_000);
  const { version } = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'));
  const proxy = await fakeGithub(DIR!, version);
  const setup = only(join(DIR!, 'old'), '-setup.exe');
  spawnSync(setup, ['/S'], { timeout: 120_000 });
  const old = statSync(exe).mtimeMs;
  try {
    if (basename(setup).startsWith('Zenith_4.')) await updateFrom4(proxy);
    else await updateFrom5(proxy, version);
    const updated = () => statSync(exe, { throwIfNoEntry: false })?.mtimeMs ?? old;
    await expect.poll(updated, { timeout: 120_000 }).not.toBe(old);
    // data zmienia się już na początku zapisu, a do jego końca Windows odmawia startu (EBUSY)
    const starts = () => {
      try {
        start(exe);
        return true;
      } catch {
        return false;
      }
    };
    // po 4.x instalator sam otwiera nową wersję; drugi start tylko pokazałby jej okno
    await expect.poll(starts, { timeout: 120_000 }).toBe(true);
    await expect.poll(log, { timeout: 90_000 }).toContain(`[zenith] started ${version}`);
    await new Promise((done) => setTimeout(done, 5_000));
    const running = spawnSync('tasklist', { encoding: 'utf8' }).stdout;
    expect(running).toContain('zenith-player.exe');
    const rows = (sql: string) => db((d) => d.prepare(sql).all());
    expect(rows('SELECT video_id, title, artist FROM plays')).toMatchObject([
      { video_id: 'bbbbbbbbbbb', ...song },
    ]);
    expect(rows('SELECT video_id, rating FROM ratings')).toMatchObject([
      { video_id: 'ccccccccccc', rating: -1 },
    ]);
    const kept = JSON.parse(readFileSync(join(LOCAL, 'favorites.json'), 'utf8'));
    expect(kept).toMatchObject(liked);
  } finally {
    kill();
  }
});
