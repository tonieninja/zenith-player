import { mkdirSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { connect as dial, type Socket } from 'node:net';
import { join } from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import {
  connect,
  exePath,
  ID,
  invoker,
  muteVolume,
  passOnboarding,
  start,
  wipeProfile,
  type Snapshot,
} from './app';

const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));
const snap = (page: Page) => invoker(page)<Snapshot>('zaudio_snapshot');

/** Sieć Rusta za naszym proxy: `cut` zrywa połączenia i odmawia nowych, a samo audio płynie `rate` bajtów na sekundę. */
async function network(rate: number) {
  const live = new Set<Socket>();
  let down = false;
  const server = createServer((_, res) => res.writeHead(502).end());
  server.on('connect', (req, sock: Socket) => {
    const [host, port] = req.url!.split(':');
    if (down) return sock.destroy();
    const up = dial(Number(port), host, () => {
      sock.write('HTTP/1.1 200 Connection Established\r\n\r\n');
      sock.pipe(up);
    });
    up.on('data', (c) => {
      sock.write(c);
      if (!host.endsWith('.googlevideo.com')) return;
      up.pause();
      setTimeout(() => up.resume(), (c.length * 1000) / rate);
    });
    for (const s of [sock, up]) {
      live.add(s);
      s.on('error', () => undefined);
      s.on('close', () => {
        live.delete(s);
        sock.destroy();
        up.destroy();
      });
    }
  });
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done));
  const address = server.address() as { port: number };
  return {
    url: `http://127.0.0.1:${address.port}`,
    cut(off: boolean) {
      down = off;
      if (off) live.forEach((s) => s.destroy());
    },
    close: () => server.close(),
  };
}

test('a lost network in the tray waits and goes on from the same second', async () => {
  test.skip(process.platform !== 'win32', 'poza Windows okno w zasobniku nie śpi, tylko znika');
  test.skip(!!process.env.CI, 'YouTube odmawia odtwarzania adresom serwerowni');
  test.setTimeout(240_000);
  // trochę szybciej, niż gra utwór, więc zerwana sieć zastaje go niepobranego
  const net = await network(24_000);
  const exe = exePath();
  wipeProfile();
  // własne proxy z ustawień, bo systemowe audio umie ominąć
  const dir = join(process.env.LOCALAPPDATA!, ID);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, 'proxy.json'), JSON.stringify(net.url));
  const { pid } = start(exe, {
    ZENITH_AUDIO_SINK: 'fake',
    ZENITH_UI_DROP_MS: '1000',
    ZENITH_UI_PARK_MS: '1000',
  });
  try {
    let { page } = await connect();
    await passOnboarding(page);
    await muteVolume(page);
    await page.locator('[data-tour=search] input').fill('bach cello suite');
    await page.keyboard.press('Enter');
    await page
      .locator('.search-results-list .search-result-type-track')
      .first()
      .click({ timeout: 30_000 });
    await expect.poll(async () => (await snap(page)).t, { timeout: 60_000 }).toBeGreaterThan(3);
    const song = () => page.locator('.player-bar .player-title').innerText();
    const title = await song();
    const { t: before } = await snap(page);

    await page.locator('.win-ctrl-close').click();
    await page.locator('[data-testid=tray-close-ask] .np-create-btn').click();
    await wait(6000);
    net.cut(true);
    await wait(60_000);
    net.cut(false);
    await wait(15_000);
    start(exe);
    ({ page } = await connect());
    expect(await song()).toBe(title);
    const logs = await invoker(page)<{ msg: string }[]>('diag_logs');
    expect(logs.some((l) => l.msg.includes('no network, waiting'))).toBe(true);
    const { t } = await snap(page);
    expect(t).toBeGreaterThan(before);
    // przez minutę bez sieci zegar stał
    expect(t).toBeLessThan(60);
    await expect.poll(async () => (await snap(page)).t, { timeout: 30_000 }).toBeGreaterThan(t + 2);
  } finally {
    process.kill(pid);
    net.close();
  }
});
