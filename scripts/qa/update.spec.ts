import { spawnSync } from 'node:child_process';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { createServer } from 'node:http';
import { createServer as createSecure } from 'node:https';
import { connect as dial, type AddressInfo, type Server } from 'node:net';
import { join } from 'node:path';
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

/** GitHub z tego komputera: wydana wersja ma adres latest.json wpisany na stałe, więc podmieniamy serwer, a nie adres. */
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
  const github = createSecure({ cert, key }, (req, res) =>
    res.end(req.url!.endsWith('.json') ? feed : setup)
  );
  const port = await listen(github);
  const proxy = createServer((_, res) => res.writeHead(502).end());
  proxy.on('connect', (req, sock) => {
    const [host, real] = req.url!.split(':');
    const up = host === 'github.com' ? dial(port, '127.0.0.1') : dial(Number(real), host);
    up.on('connect', () => {
      sock.write('HTTP/1.1 200 Connection Established\r\n\r\n');
      sock.pipe(up).pipe(sock);
    });
    up.on('error', () => sock.destroy());
    sock.on('error', () => up.destroy());
  });
  return `http://127.0.0.1:${await listen(proxy)}`;
}

test('the last release updates to this build and keeps the data', async () => {
  test.skip(!process.env.CI || !DIR, 'instaluje prawdziwego Zenitha, więc tylko na maszynie CI');
  test.setTimeout(300_000);
  const { version } = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8'));
  const proxy = await fakeGithub(DIR!, version);
  spawnSync(only(join(DIR!, 'old'), '-setup.exe'), ['/S'], { timeout: 120_000 });
  const exe = join(process.env.LOCALAPPDATA!, 'Zenith', 'zenith-player.exe');
  const old = statSync(exe).mtimeMs;
  const quit = () => spawnSync('taskkill', ['/f', '/t', '/im', 'zenith-player.exe']);

  start(exe, { HTTPS_PROXY: proxy });
  try {
    let invoke = invoker((await connect()).page);
    const was = await invoke<string>('plugin:app|version');
    expect(was).not.toBe(version);
    const song = { title: 'Kept song', artist: 'Kept artist' };
    const liked = [{ id: 'aaaaaaaaaaa', type: 'track', cover: '', ...song }];
    const play = { videoId: 'bbbbbbbbbbb', duration: 200, listened: 200, ...song };
    await invoke('db_log_play', { play });
    await invoke('db_rate', { videoId: 'ccccccccccc', rating: -1, ...song });
    await invoke('favorites_save', { body: JSON.stringify(liked) });

    await invoke('auto_update_prepare', { beta: false });
    await invoke('auto_update_restart').catch(() => undefined);
    // instalator po /R sam otwiera nową wersję
    const updated = () => statSync(exe, { throwIfNoEntry: false })?.mtimeMs ?? old;
    await expect.poll(updated, { timeout: 120_000 }).not.toBe(old);
    const running = () => spawnSync('tasklist', { encoding: 'utf8' }).stdout;
    await expect.poll(running, { timeout: 60_000 }).toContain('zenith-player.exe');

    // sama nie ma portu do sterowania, więc otwieramy ją drugi raz
    quit();
    start(exe);
    const { page } = await connect();
    invoke = invoker(page);
    expect(await invoke('plugin:app|version')).toBe(version);
    expect(await invoke('db_recent')).toMatchObject([{ id: 'bbbbbbbbbbb', ...song }]);
    expect(await invoke('db_disliked')).toEqual(['ccccccccccc']);
    expect(JSON.parse(await invoke<string>('favorites_load'))).toMatchObject(liked);
  } finally {
    quit();
  }
});
