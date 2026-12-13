import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import {
  expect,
  muteVolume,
  passOnboarding,
  silentTrack,
  stubLyrics,
  test,
  type Snapshot,
} from './app';

// kroki idą po sobie w jednym oknie, tak jak u użytkownika
test.describe.configure({ mode: 'serial' });

let dir = '';
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), 'zenith-qa-'));
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

test('starts and lets a new user in', async ({ app: { page } }) => {
  await passOnboarding(page);
  await expect(page.locator('[data-tour=home]')).toBeVisible();
  await muteVolume(page);
});

test('finds songs', async ({ app: { page } }) => {
  await page.locator('[data-tour=search] input').fill('bach cello suite');
  await page.keyboard.press('Enter');
  const rows = page.locator('.search-results-list .search-result-row');
  await expect.poll(() => rows.count(), { timeout: 30_000 }).toBeGreaterThan(5);
});

test('plays a song from YouTube Music', async ({ app }) => {
  test.skip(!!process.env.CI || !app.hasSound, 'YouTube odmawia odtwarzania adresom serwerowni');
  const { page, invoke } = app;
  await page.locator('.search-results-list .search-result-type-track').first().click();
  await expect
    .poll(async () => (await invoke<Snapshot>('zaudio_snapshot')).t, { timeout: 45_000 })
    .toBeGreaterThan(2);
});

test('plays files opened from the system', async ({ app }) => {
  const { page, invoke } = app;
  await stubLyrics(
    page,
    Array.from({ length: 40 }, (_, i) => ({ time: i * 2, text: `Wiersz próbny numer ${i + 1}` }))
  );
  await app.open(['First', 'Second', 'Third', 'Fourth'].map((t) => silentTrack(dir, t, 120)));
  await expect(page.locator('.player-bar')).toContainText('First');
  const snap = () => invoke<Snapshot>('zaudio_snapshot');
  await expect.poll(async () => (await snap()).hasSource).toBe(true);
  if (!app.hasSound) return;
  const from = (await snap()).t;
  await expect.poll(async () => (await snap()).t).toBeGreaterThan(from + 1);
});

test('shows the lyrics and follows the song', async ({ app }) => {
  const { page } = app;
  // panel dokłada wiersze z wyprzedzeniem, więc na początku nie ma jeszcze wszystkich 40
  await expect(page.locator('.lyrics-panel-full .lyric-row').first()).toContainText('próbny');
  if (!app.hasSound) return;
  const active = page.locator('.lyrics-panel-full .lyric-row.is-active');
  const now = await active.textContent();
  await expect(active).not.toHaveText(now!);
});

test('keeps the queue and skips to the next song', async ({ app: { page } }) => {
  await page.locator('.queue-toggle-btn').click();
  const rows = page.locator('.queue-drawer [data-reorder]');
  await expect(rows).toHaveCount(4);
  await page.locator('.queue-drawer-close').click();
  await page.locator('.player-tab[data-tab=upnext]').click();
  await page.locator('.up-next-item').first().click();
  await expect(page.locator('.player-view-title')).toHaveText('Second');
  await expect(page.locator('.up-next-item')).toHaveCount(2);
});

test('opens the palette, takes a dragged song and a swipe', async ({ app: { page } }) => {
  const palette = page.locator('.command-palette');
  await page.keyboard.press('Control+k');
  await palette.locator('input').fill('zenith');
  await expect(palette.locator('.search-suggest-row').first()).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(palette).toHaveCount(0);

  const middle = async (sel: string) => {
    const b = (await page.locator(sel).first().boundingBox())!;
    return { x: b.x + b.width / 2, y: b.y + b.height / 2 };
  };
  const from = await middle('.up-next-item');
  const to = await middle('[data-drop-list=favorites]');
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(to.x, to.y, { steps: 12 });
  await expect(page.locator('.track-drag-ghost')).toContainText('Third');
  await page.mouse.up();
  await expect(page.locator('.toast-item')).toHaveCount(1);
  await expect(page.locator('.player-view-title')).toHaveText('Second');

  const { x, y } = await middle('.player-view-cover-wrap');
  const cdp = await page.context().newCDPSession(page);
  const touch = (type: 'touchStart' | 'touchMove' | 'touchEnd', dx?: number) =>
    cdp.send('Input.dispatchTouchEvent', {
      type,
      touchPoints: dx === undefined ? [] : [{ x: x + dx, y }],
    });
  await touch('touchStart', 60);
  for (const dx of [30, 0, -30, -60]) await touch('touchMove', dx);
  await touch('touchEnd');
  await expect(page.locator('.player-view-title')).toHaveText('Third');
});

// niżej niż ok. 530 px widok celowo się przewija (min-height w playerView.css)
for (const [width, height, side] of [
  [900, 700, false],
  [1040, 650, false],
  [1366, 768, false],
  [1920, 1080, true],
] as const)
  test(`player view fits a ${width}x${height} window`, async ({ app: { page } }) => {
    await page.setViewportSize({ width, height });
    const box = (sel: string) =>
      page
        .locator(sel)
        .first()
        .evaluate((e) => {
          const { left, right, top, bottom, width, height } = e.getBoundingClientRect();
          const scroll = e.scrollHeight - e.clientHeight;
          return { left, right, top, bottom, width, height, scroll };
        });
    await expect.poll(async () => (await box('.player-bar')).bottom).toBeLessThanOrEqual(height);
    const bar = await box('.player-bar');
    const view = await box('.player-view');
    const art = await box('.player-view-art');
    const meta = await box('.player-view-meta');
    const next = await box('.player-col-upnext');
    // widok nie przewija się w pustkę, a lista kończy się tuż nad paskiem
    expect(view.scroll).toBeLessThanOrEqual(1);
    expect(bar.top - next.bottom).toBeGreaterThanOrEqual(0);
    expect(bar.top - next.bottom).toBeLessThanOrEqual(40);
    expect(next.height).toBeGreaterThan(300);
    expect(next.right).toBeLessThanOrEqual(width);
    // okładka jest cała i kwadratowa, a opis pod nią nie wchodzi pod pasek
    expect(Math.abs(art.width - art.height)).toBeLessThanOrEqual(1);
    expect(art.width).toBeGreaterThan(width < 1025 ? 120 : 240);
    expect(art.top).toBeGreaterThanOrEqual(view.top);
    expect(meta.bottom).toBeLessThanOrEqual(bar.top);
    // na szerokim ekranie tekst stoi obok listy, w węższym ma własną zakładkę
    await expect(page.locator('.lyrics-panel-full')).toHaveCount(side ? 1 : 0);
    await expect(page.locator('.player-tab[data-tab=lyrics]')).toHaveCount(side ? 0 : 1);
    if (side) expect((await box('.lyrics-panel-full')).right).toBeLessThan(next.left);
  });
