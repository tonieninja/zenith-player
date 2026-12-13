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
  await page.locator('.up-next-item').first().click();
  await expect(page.locator('.player-view-title')).toHaveText('Second');
  await expect(page.locator('.up-next-item')).toHaveCount(2);
});

// niżej niż 650 px widok celowo się przewija (min-height w playerView.css), a węziej niż 1025 ma jedną kolumnę
for (const [width, height, upNext] of [
  [1040, 650, 48],
  [1366, 768, 120],
  [1920, 1080, 120],
])
  test(`player view fits a ${width}x${height} window`, async ({ app: { page } }) => {
    await page.setViewportSize({ width, height });
    const box = (sel: string) =>
      page
        .locator(sel)
        .first()
        .evaluate((e) => {
          const { left, right, top, bottom, width, height } = e.getBoundingClientRect();
          return {
            left,
            right,
            top,
            bottom,
            width,
            height,
            scroll: e.scrollHeight - e.clientHeight,
          };
        });
    await expect.poll(async () => (await box('.player-bar')).bottom).toBeLessThanOrEqual(height);
    const view = await box('.player-view');
    const lyrics = await box('.player-col-lyrics');
    const next = await box('.up-next-list-full');
    const art = await box('.player-view-art');
    const bar = await box('.player-bar');
    // widok nie przewija się w pustkę, a obie kolumny kończą się tuż nad paskiem
    expect(view.scroll).toBeLessThanOrEqual(1);
    expect(bar.top - lyrics.bottom).toBeGreaterThanOrEqual(0);
    expect(bar.top - lyrics.bottom).toBeLessThanOrEqual(40);
    expect(Math.abs(next.bottom - lyrics.bottom)).toBeLessThanOrEqual(24);
    // dwa utwory pod okładką, a w najniższym oknie choć jeden
    expect(next.height).toBeGreaterThanOrEqual(upNext);
    expect(lyrics.right).toBeLessThanOrEqual(width);
    // okładka jest cała, kwadratowa i nie szersza od kolumny, której szerokość nie zależy od wysokości okna
    expect(Math.abs(art.width - art.height)).toBeLessThanOrEqual(1);
    expect(art.top).toBeGreaterThanOrEqual(view.top);
    const col = await box('.player-col-cover');
    expect(col.width).toBeCloseTo(Math.min(460, Math.max(300, width * 0.26)), 0);
    expect(art.width).toBeLessThanOrEqual(col.width);
  });
