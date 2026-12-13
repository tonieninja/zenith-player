import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import {
  connect,
  exePath,
  invoker,
  muteVolume,
  openFiles,
  passOnboarding,
  silentTrack,
  start,
  wipeProfile,
} from './app';

const PARK_MS = 1500;
const DROP_MS = 12_000;
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

test('the mini player resizes, turns the volume and brings the window back', async () => {
  test.skip(process.platform !== 'win32', 'poza Windows okno w zasobniku nie śpi, tylko znika');
  const dir = mkdtempSync(join(tmpdir(), 'zenith-qa-'));
  const exe = exePath();
  wipeProfile();
  const { pid } = start(exe, {
    ZENITH_AUDIO_SINK: 'fake',
    ZENITH_UI_DROP_MS: String(PARK_MS),
    ZENITH_UI_PARK_MS: String(DROP_MS),
  });
  try {
    let { page } = await connect();
    await passOnboarding(page);
    await muteVolume(page);
    await openFiles(exe, invoker(page), [silentTrack(dir, 'First', 300)]);
    await expect(page.locator('.player-bar')).toContainText('First');
    await page.locator('[data-testid=mini-toggle]').click();

    const pages = page.context();
    const find = () => pages.pages().find((p) => p.url().endsWith('/mini.html'));
    await expect.poll(() => !!find(), { timeout: 20_000 }).toBe(true);
    const mini = find()!;
    await expect(mini.locator('.mini-title')).toHaveText('First');

    const size = async () => {
      type Size = { width: number; height: number };
      const s = await invoker(mini)<Size>('plugin:window|outer_size', { label: 'mini-player' });
      const dpr = await mini.evaluate(() => devicePixelRatio);
      return [Math.round(s.width / dpr), Math.round(s.height / dpr)];
    };
    const chip = async (n: number) => {
      await mini.mouse.move(150, 40);
      await mini.locator('.mini-chip').nth(n).click();
    };
    expect(await size()).toEqual([418, 104]);
    await chip(1);
    await expect.poll(size).toEqual([288, 288]);
    await chip(1);
    await expect.poll(size).toEqual([418, 104]);

    const slider = mini.locator('.mini-volume input');
    const shown = (p: Page) => p.locator('[data-testid=volume-block] [role=slider]');
    await mini.mouse.move(150, 40);
    await mini.mouse.wheel(0, -100);
    await expect(shown(page)).toHaveAttribute('aria-valuenow', '2');

    // najpierw uśpiona strona, potem okno zwolnione do końca
    for (const [ms, before, after] of [
      [PARK_MS + 5000, '0.02', '0.04'],
      [PARK_MS + DROP_MS + 3000, '0.04', '0.06'],
    ] as const) {
      await page.locator('.win-ctrl-close').click();
      const ask = page.locator('[data-testid=tray-close-ask] .np-create-btn');
      if (before === '0.02') await ask.click();
      await wait(ms);
      await expect(slider).toHaveValue(before);
      await mini.mouse.move(150, 40);
      await mini.mouse.wheel(0, -100);
      await expect(slider).toHaveValue(after);
      await chip(2);
      ({ page } = await connect());
      await expect(shown(page)).toHaveAttribute('aria-valuenow', String(Number(after) * 100));
    }
  } finally {
    process.kill(pid);
    rmSync(dir, { recursive: true, force: true });
  }
});
