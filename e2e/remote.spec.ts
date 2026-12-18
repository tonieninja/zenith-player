import { test, expect, type Page, type WebSocketRoute } from '@playwright/test';
import { readFileSync, existsSync } from 'node:fs';
import { createHmac, webcrypto } from 'node:crypto';
import { resolve } from 'node:path';
import axe from 'axe-core';
import { lockRemotePage } from '../scripts/build-site.mjs';

const LOG = resolve('src-tauri', process.env.ZENITH_REMOTE_E2E_LOG || 'target-e2e-cmds.log');
// serwer dopisuje log w trakcie odczytu, więc niedokończona ostatnia linia jest pomijana
const cmds = () =>
  existsSync(LOG)
    ? readFileSync(LOG, 'utf8')
        .split('\n')
        .slice(0, -1)
        .map((l) => JSON.parse(l))
    : [];

// serwer blokuje wszystkich po 20 błędnych PIN-ach na minutę, więc okno PIN przechodzi tylko test bramki
async function unlock(page: Page, dialog = false) {
  if (!dialog) await page.addInitScript(() => localStorage.setItem('zenithRemotePin', '4321'));
  await page.goto('/');
  if (dialog) {
    await expect(page.locator('#pin')).toHaveClass(/show/);
    await page.fill('#pinin', '4321');
    await page.click('#pinok');
  }
  // po odrzuconym połączeniu bez PIN-u Chromium wstrzymuje następny WebSocket na 3-7 s
  await expect(page.locator('#title')).toHaveText('E2E Song', { timeout: 15_000 });
}

test('manifest and icons for the home-screen app', async ({ request }) => {
  const m = await (await request.get('/manifest.webmanifest')).json();
  expect(m.display).toBe('standalone');
  // tablet w poziomie też ma pilota
  expect(m.orientation).toBeUndefined();
  expect(m.icons.find((i: { purpose?: string }) => i.purpose === 'maskable').src).toBe(
    'icon-maskable.png'
  );
  for (const icon of ['/icon-512.png', '/icon-256.png', '/icon-maskable.png'])
    expect((await request.get(icon)).headers()['content-type']).toContain('image/png');
  // przez internet strona leży w /remote/, więc ścieżka bezwzględna dawała 404
  expect(await (await request.get('/')).text()).toContain(
    'rel="apple-touch-icon" href="icon-256.png"'
  );
});

// sieć lokalna to zwykłe HTTP: w adresach mogą iść tylko podpisy jednorazowej liczby
const mac = (k: string, s: string) => createHmac('sha256', k).update(s).digest('hex');
const N = 'ab'.repeat(16);

async function watchUrls(page: Page, pair: boolean) {
  const urls: string[] = [];
  page.on('request', (r) => urls.push(r.url()));
  await page.routeWebSocket(/\/ws\?/, (ws) => void urls.push(ws.url()));
  await page.route('**/api/nonce', (r) => r.fulfill({ json: { n: N, pair } }));
  await page.route('**/api/pair?*', (r) => r.fulfill({ json: {} }));
  return {
    query: (path: string) => {
      const u = urls.findLast((x) => new URL(x).pathname === path);
      return u ? Object.fromEntries(new URL(u).searchParams) : null;
    },
    all: () => urls.map((u) => u.split('#')[0]).join('\n'),
  };
}

test('the QR code and the phone key never leave the phone', async ({ page }) => {
  const sent = await watchUrls(page, true);
  const code = '0123456789abcdef01234567';
  await page.goto(`/#pair=${code}`);
  const key = mac(code, `new:${N}`).slice(0, 48);
  await expect
    .poll(() => sent.query('/ws'))
    .toEqual({ id: mac(key, 'id').slice(0, 16), n: N, h: mac(key, `key:${N}`) });
  expect(sent.query('/api/pair')).toEqual({ n: N, h: mac(code, `pair:${N}`) });
  expect(sent.all()).not.toContain(code);
  expect(sent.all()).not.toContain(key);
});

test('the PIN never leaves the phone', async ({ page }) => {
  const sent = await watchUrls(page, false);
  const pin = 'zażółć ' + 'x'.repeat(70);
  await page.addInitScript((p) => localStorage.setItem('zenithRemotePin', p), pin);
  await page.goto('/');
  await expect.poll(() => sent.query('/ws')).toEqual({ n: N, h: mac(pin, `pin:${N}`) });
  expect(sent.all()).not.toContain(encodeURIComponent(pin));
});

test('PIN gate, state and controls', async ({ page }) => {
  await unlock(page, true);
  await expect(page.locator('#artist')).toHaveText('Test Artist');
  const before = cmds().length;
  await page.click('#toggle');
  await page.click('#next');
  await expect
    .poll(() =>
      cmds()
        .slice(before)
        .map((c) => c.cmd)
    )
    .toEqual(expect.arrayContaining(['pause', 'next']));
  await page.waitForTimeout(300);
  expect(
    cmds()
      .slice(before)
      .filter((c) => c.cmd === 'next')
  ).toHaveLength(1);
});

test('next and previous work from the keyboard', async ({ page }) => {
  await unlock(page);
  const before = cmds().length;
  await page.focus('#next');
  await page.keyboard.press('Enter');
  await page.focus('#prev');
  await page.keyboard.press('Space');
  await expect
    .poll(() =>
      cmds()
        .slice(before)
        .map((c) => c.cmd)
    )
    .toEqual(['next', 'prev']);
});

test('hold next to scrub forward', async ({ page }) => {
  await unlock(page);
  const before = cmds().length;
  const box = (await page.locator('#next').boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.waitForTimeout(1200);
  await page.mouse.up();
  await page.waitForTimeout(300);
  const seeks = cmds()
    .slice(before)
    .filter((c) => c.cmd === 'seek');
  expect(seeks.length).toBeGreaterThanOrEqual(2);
  expect(
    cmds()
      .slice(before)
      .some((c) => c.cmd === 'next')
  ).toBe(false);
});

test('sleep timer sheet sends minutes', async ({ page }) => {
  await unlock(page);
  const before = cmds().length;
  await page.click('#sleepbtn');
  await page.locator('#sheet [data-m="30"]').click();
  await expect
    .poll(
      () =>
        cmds()
          .slice(before)
          .find((c) => c.cmd === 'sleep')?.minutes
    )
    .toBe(30);
});

test('synced lyrics highlight the current line', async ({ page }) => {
  await unlock(page);
  await page.click('button[data-tab="lyrics"]');
  await expect(page.locator('#lyr .on')).toHaveText('current line');
});

// wiadomości od Zenitha wstrzyknięte w prawdziwe połączenie z serwerem testowym
// Zenith w teście, niezależnie od kodu strony: ten sam szyfr co remote_seal.rs w kierunku do telefonu
function zenithSeal(secret: string, n: string) {
  const hm = (k: Buffer | string, m: Buffer | string) => createHmac('sha256', k).update(m).digest();
  const s = hm(secret, 'ws:' + n);
  const [enc, mac] = [hm(s, 'enc'), hm(s, 'mac')];
  const head = (c: number, j?: number) => {
    const b = Buffer.alloc(j === undefined ? 9 : 13, 100);
    b.writeBigUInt64BE(BigInt(c), 1);
    if (j !== undefined) b.writeUInt32BE(j, 9);
    return b;
  };
  const xor = (c: number, b: Buffer) => {
    for (let j = 0; j * 32 < b.length; j++) {
      const k = hm(enc, head(c, j));
      for (let i = 0; i < 32 && j * 32 + i < b.length; i++) b[j * 32 + i] ^= k[i];
    }
  };
  let down = 0;
  return {
    close(text: string) {
      const c = down++;
      const b = Buffer.from(text);
      xor(c, b);
      const tag = hm(mac, Buffer.concat([head(c), b])).subarray(0, 16);
      return Buffer.concat([head(c).subarray(1), b, tag]).toString('base64');
    },
    read(msg: string) {
      const r = Buffer.from(msg, 'base64');
      const ct = Buffer.from(r.subarray(8, -16));
      xor(Number(r.readBigUInt64BE(0)), ct);
      return ct.toString();
    },
  };
}

async function tap(page: Page) {
  let send: ((text: string) => void) | null = null;
  await page.routeWebSocket(/\/ws/, (route: WebSocketRoute) => {
    const z = zenithSeal('4321', new URL(route.url()).searchParams.get('n')!);
    const server = route.connectToServer();
    // strona przyjmuje tylko kolejne liczniki, więc ramki serwera i wstrzyknięte idą jednym ciągiem
    server.onMessage((m) => route.send(z.close(z.read(String(m)))));
    send = (t) => route.send(z.close(t));
  });
  return (m: object) => send!(JSON.stringify(m));
}

test('a frame without the session key is ignored', async ({ page }) => {
  let route: WebSocketRoute | null = null;
  await page.routeWebSocket(/\/ws/, (r) => {
    r.connectToServer();
    route = r;
  });
  await unlock(page);
  route!.send(
    JSON.stringify({ type: 'state', isPlaying: true, track: { id: 'x', title: 'Forged' } })
  );
  await page.waitForTimeout(300);
  await expect(page.locator('#title')).toHaveText('E2E Song');
});

test('lyrics of the previous song do not follow the next one', async ({ page }) => {
  const push = await tap(page);
  await unlock(page);
  await page.click('button[data-tab="lyrics"]');
  await expect(page.locator('#lyr .on')).toHaveText('current line');
  push({
    type: 'state',
    isPlaying: true,
    position: 65,
    duration: 200,
    track: { id: 't2', title: 'Next Song', artist: 'Other', cover: '' },
    queue: [],
  });
  await expect(page.locator('#title')).toHaveText('Next Song');
  await expect(page.locator('#lyr .empty')).toBeVisible();
  await expect(page.locator('#lyr .on')).toHaveCount(0);
});

test('search results are buttons and tabs follow the tab pattern', async ({ page }) => {
  const push = await tap(page);
  await unlock(page);
  await expect(page.locator('[role="tablist"] [role="tab"]')).toHaveCount(3);
  await page.focus('#t-queue');
  await page.keyboard.press('ArrowLeft');
  await expect(page.locator('#t-search')).toHaveAttribute('aria-selected', 'true');
  await expect(page.locator('#t-queue')).toHaveAttribute('aria-selected', 'false');
  await expect(page.locator('#tab-search')).toBeVisible();
  const typed = cmds().length;
  await page.fill('#q', 'test');
  await expect
    .poll(() =>
      cmds()
        .slice(typed)
        .some((c) => c.cmd === 'search')
    )
    .toBe(true);
  const req = cmds()
    .slice(typed)
    .find((c) => c.cmd === 'search').req;
  push({
    type: 'search',
    req,
    items: [{ id: 'abcdefghijk', title: 'Found Song', artist: 'Someone', cover: '' }],
  });
  const main = page.locator('#results button.main');
  await expect(main).toHaveText(/Found Song/);
  const before = cmds().length;
  await main.focus();
  await page.keyboard.press('Enter');
  await expect
    .poll(() =>
      cmds()
        .slice(before)
        .map((c) => c.cmd)
    )
    .toEqual(['playTrack']);
  await expect(page.locator('#toast')).toHaveAttribute('aria-live', 'polite');
  await expect(page.locator('#conntxt')).toHaveText('Connected');
});

test('controls fit a 320 px screen', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await unlock(page);
  for (const id of ['shuffle', 'prev', 'toggle', 'next', 'like']) {
    const b = (await page.locator(`#${id}`).boundingBox())!;
    expect(b.x).toBeGreaterThanOrEqual(0);
    expect(b.x + b.width).toBeLessThanOrEqual(320);
  }
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(320);
});

test.describe('on a Polish phone', () => {
  test.use({ locale: 'pl-PL' });
  test('the page speaks the phone language', async ({ page }) => {
    await unlock(page);
    await expect(page.locator('html')).toHaveAttribute('lang', 'pl');
    await expect(page.locator('#t-queue')).toHaveText('Kolejka');
    await expect(page.locator('#next')).toHaveAttribute('aria-label', 'Następny');
    await expect(page.locator('#conntxt')).toHaveText('Połączono');
    await expect(page.locator('#pin')).toHaveAttribute('role', 'dialog');
    await expect(page.locator('#pint')).toHaveText('Połącz z Zenithem');
  });
});

// przez internet: strona na HTTPS i serwer ntfy podstawione trasami, wiadomości szyfrowane jak w Zenicie
const SITE = 'https://zenith.test/remote/';
const RELAY = 'https://relay.test';
const RAW = webcrypto.getRandomValues(new Uint8Array(32));
const KEY = Buffer.from(RAW).toString('base64url');
const LINK = `${SITE}#r=room1&k=${KEY}&s=${RELAY}`;
const CORS = { 'access-control-allow-origin': '*' };

async function seal(o: object) {
  const key = await webcrypto.subtle.importKey('raw', RAW, 'AES-GCM', false, ['encrypt']);
  const iv = webcrypto.getRandomValues(new Uint8Array(12));
  const body = new TextEncoder().encode(JSON.stringify({ ...o, ts: Date.now() }));
  const ad = new TextEncoder().encode('d');
  const ct = await webcrypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: ad }, key, body);
  return Buffer.concat([iv, new Uint8Array(ct)]).toString('base64url');
}

async function site(page: Page, sse: (n: number) => { status: number; body: string }) {
  const posts: number[] = [];
  let opens = 0;
  await page.route(`${SITE}**`, (r) => {
    const f = new URL(r.request().url()).pathname.replace('/remote/', '') || 'index.html';
    const file = resolve('src-tauri/remote', f);
    if (!existsSync(file)) return r.fulfill({ status: 404 });
    // na stronie pilot dostaje politykę CSP dopiero przy budowaniu, więc testy mają ją tak samo
    if (f.endsWith('.html'))
      return r.fulfill({
        body: lockRemotePage(readFileSync(file, 'utf8')),
        contentType: 'text/html',
      });
    return r.fulfill({ body: readFileSync(file) });
  });
  await page.route(`${RELAY}/zrroom1d/sse`, (r) => {
    const { status, body } = sse(++opens);
    return r.fulfill({ status, body, headers: { ...CORS, 'content-type': 'text/event-stream' } });
  });
  await page.route(`${RELAY}/zrroom1u**`, (r) => {
    posts.push(Date.now());
    return r.fulfill({ status: 200, body: '{}', headers: CORS });
  });
  return { posts, opens: () => opens };
}

// retry na godzinę, bo inaczej przeglądarka sama otwiera strumień od nowa po końcu odpowiedzi
const stream = async (...msgs: object[]) =>
  'retry: 3600000\n\n' +
  (await Promise.all(msgs.map(seal)))
    .map((m) => `data: ${JSON.stringify({ event: 'message', message: m })}\n\n`)
    .join('');

test('over the internet the page reconnects after the relay refuses', async ({ page }) => {
  const body = await stream({ type: 'state', track: null, queue: [] });
  const blocked: string[] = [];
  page.on('console', (m) => {
    if (m.text().includes('Content Security Policy')) blocked.push(m.text());
  });
  const relay = await site(page, (n) =>
    n === 1 ? { status: 429, body: '' } : { status: 200, body }
  );
  await page.goto(LINK);
  await expect.poll(relay.opens, { timeout: 10_000 }).toBeGreaterThanOrEqual(2);
  // hello idzie dopiero z onopen, więc to dowód, że drugie połączenie doszło do skutku
  await expect.poll(() => relay.posts.length).toBeGreaterThanOrEqual(1);
  expect(blocked).toEqual([]);
  // klucz znika z adresu, a po odświeżeniu strona łączy się dalej
  expect(page.url()).toBe(SITE);
  const before = relay.opens();
  await page.reload();
  await expect.poll(relay.opens).toBeGreaterThan(before);
});

test('over the internet the home-screen app keeps the link', async ({ page }) => {
  const body = await stream({ type: 'state', track: null, queue: [] });
  await site(page, () => ({ status: 200, body }));
  await page.goto(LINK);
  await expect(page.locator('link[rel=manifest]')).toHaveAttribute('href', /^data:/);
  const cdp = await page.context().newCDPSession(page);
  const got = await cdp.send('Page.getAppManifest');
  expect(got.errors).toEqual([]);
  const m = JSON.parse(got.data!);
  expect(m.start_url).toBe(LINK);
  expect(m.scope).toBe(SITE);
  expect(m.icons.every((i: { src: string }) => i.src.startsWith(SITE))).toBe(true);
});

test('over the internet hello waits for the time Zenith keeps the phone', async ({ page }) => {
  await page.clock.install();
  const body = await stream({ type: 'state', track: null, queue: [], attach: 900 });
  // kolejne otwarcia strumienia odrzucone, żeby hello z onopen nie mieszało się z podtrzymaniem
  const relay = await site(page, (n) =>
    n === 1 ? { status: 200, body } : { status: 204, body: '' }
  );
  await page.goto(LINK);
  await expect.poll(() => relay.posts.length).toBe(1);
  await page.clock.runFor('02:30');
  await page.waitForTimeout(300);
  expect(relay.posts).toHaveLength(1);
  await page.clock.runFor('10:00');
  // po runFor fetch z hello rusza dopiero przy kolejnym wywołaniu w stronie
  await expect
    .poll(async () => {
      await page.evaluate(() => 0);
      return relay.posts.length;
    })
    .toBe(2);
});

test('previous, shuffle, like, mute and volume send commands', async ({ page }) => {
  await unlock(page);
  const before = cmds().length;
  await page.click('#prev');
  await page.click('#shuffle');
  await page.click('#like');
  await page.click('#mute');
  await page.locator('#vol').evaluate((el: HTMLInputElement) => {
    el.value = '20';
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  });
  await expect
    .poll(() =>
      cmds()
        .slice(before)
        .map((c) => (c.cmd === 'volume' ? `volume ${c.value}` : c.cmd))
    )
    .toEqual(expect.arrayContaining(['prev', 'shuffle', 'like', 'mute', 'volume 0.2']));
});

test('queue and search tabs are reachable', async ({ page }) => {
  await unlock(page);
  await page.click('button[data-tab="queue"]');
  await expect(page.locator('#tab-queue')).toBeVisible();
  await page.click('button[data-tab="search"]');
  await expect(page.locator('#q')).toBeVisible();
  await page.fill('#q', 'test');
});

test('reconnect after a drop keeps a single socket', async ({ page }) => {
  await page.addInitScript(() => {
    const Native = window.WebSocket;
    const socks: WebSocket[] = [];
    (window as unknown as { __socks: WebSocket[] }).__socks = socks;
    window.WebSocket = class extends Native {
      constructor(url: string | URL, protocols?: string | string[]) {
        super(url, protocols);
        socks.push(this);
      }
    } as typeof WebSocket;
  });
  await unlock(page);
  await page.evaluate(async () => {
    const socks = (window as unknown as { __socks: WebSocket[] }).__socks;
    socks[socks.length - 1].close();
    await new Promise((r) => setTimeout(r, 150));
    document.dispatchEvent(new Event('visibilitychange'));
  });
  const open = () =>
    page.evaluate(
      () =>
        (window as unknown as { __socks: WebSocket[] }).__socks.filter(
          (s) => s.readyState === WebSocket.OPEN || s.readyState === WebSocket.CONNECTING
        ).length
    );
  await expect.poll(open, { timeout: 15_000 }).toBe(1);
  // zaplanowane ponowienie rusza najpóźniej po sekundzie i nie może dołożyć drugiego gniazda
  await page.waitForTimeout(1500);
  expect(await open()).toBe(1);
  await expect(page.locator('#dot')).toHaveClass(/on/);
});

test('a screen reader gets a name, a role and enough contrast everywhere', async ({ page }) => {
  await unlock(page);
  await page.evaluate(axe.source);
  for (const scheme of ['dark', 'light'] as const) {
    await page.emulateMedia({ colorScheme: scheme });
    for (const tab of await page.locator('[role=tab]').all()) {
      await tab.click();
      await page.waitForTimeout(400);
      const found = await page.evaluate(async () => {
        const { violations } = await (window as unknown as { axe: typeof axe }).axe.run({
          rules: { 'target-size': { enabled: true } },
        });
        return violations
          .filter((v) => v.impact === 'serious' || v.impact === 'critical')
          .map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(', ')}`);
      });
      expect.soft(found, `${scheme} ${await tab.textContent()}`).toEqual([]);
    }
  }
});
