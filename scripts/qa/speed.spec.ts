import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { cpus, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import { compare, table } from '../bench/speed.mjs';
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
  type App,
} from './app';

const RUNS = Number(process.env.QA_SPEED || 0);
const BASE = process.env.QA_BASE_EXE ?? '';

type Samples = Record<string, number[]>;
interface Marks {
  marks: [string, number][];
  first_sample: number;
}
interface Running {
  page: Page;
  invoke: App['invoke'];
  at: number;
  quit: () => Promise<void>;
}

async function launch(exe: string): Promise<Running> {
  const { pid, at } = start(exe, { ZENITH_TRACE: '1' });
  const { browser, page } = await connect();
  const alive = () => {
    try {
      return process.kill(pid, 0);
    } catch {
      return false;
    }
  };
  const quit = async () => {
    await browser.close();
    process.kill(pid);
    await expect.poll(alive, { timeout: 15_000 }).toBe(false);
    await new Promise((r) => setTimeout(r, 1500));
  };
  return { page, at, invoke: invoker(page), quit };
}

const windowMark = (page: Page, name: string) =>
  page.evaluate((n) => {
    const m = performance.getEntriesByName(n).at(-1);
    return m ? performance.timeOrigin + m.startTime : 0;
  }, name);

async function startTimes({ page, invoke, at }: Running): Promise<Record<string, number>> {
  await expect
    .poll(() => windowMark(page, 'zenith:usable'), { timeout: 60_000 })
    .toBeGreaterThan(0);
  const marks = Object.fromEntries((await invoke<Marks>('perf_marks')).marks);
  return {
    setup: marks['setup end'] - marks['setup start'],
    'first render': (await windowMark(page, 'zenith:first-commit')) - at,
    'ready to use': (await windowMark(page, 'zenith:usable')) - at,
  };
}

async function clickToSound({ page, invoke }: Running, click: () => Promise<void>) {
  await page.evaluate(() => {
    performance.clearMarks('qa:click');
    addEventListener('click', () => performance.mark('qa:click'), { capture: true, once: true });
  });
  await click();
  const clicked = await windowMark(page, 'qa:click');
  let heard = 0;
  await expect
    .poll(async () => (heard = (await invoke<Marks>('perf_marks')).first_sample), {
      timeout: 45_000,
      intervals: [100],
    })
    .toBeGreaterThan(clicked);
  return heard - clicked;
}

const SONGS = [9, 8, 7, 6];

const note = (s: string) => process.stdout.write(s + '\n');
const add = (to: Samples, values: Record<string, number>, prefix = '') => {
  for (const [k, v] of Object.entries(values)) (to[prefix + k] ??= []).push(v);
};

test.describe.configure({ retries: 0 });

test('speed', async () => {
  test.skip(!RUNS, 'ustaw QA_SPEED na liczbę przebiegów, zwykle 20');
  test.setTimeout(RUNS * 4 * 60_000);
  const exes = [['head', exePath()]];
  if (existsSync(BASE)) exes.push(['base', resolve(BASE)]);
  const out: Record<string, Samples> = { head: {}, base: {} };
  const dir = mkdtempSync(join(tmpdir(), 'zenith-speed-'));

  for (let i = 0; i < RUNS; i++)
    for (const [name, exe] of i % 2 ? [...exes].reverse() : exes) {
      note(`start ${i + 1}/${RUNS}, ${name}`);
      wipeProfile();
      const cold = await launch(exe);
      add(out[name], await startTimes(cold), 'first start: ');
      await passOnboarding(cold.page);
      await muteVolume(cold.page);
      await cold.page.waitForTimeout(3000);
      await cold.quit();
      const warm = await launch(exe);
      add(out[name], await startTimes(warm), 'start: ');
      await warm.quit();
    }

  for (const [name, exe] of exes) {
    note(`clicks, ${name}`);
    wipeProfile();
    const app = await launch(exe);
    await passOnboarding(app.page);
    await muteVolume(app.page);
    const files = Array.from({ length: RUNS + 1 }, (_, i) => silentTrack(dir, `Track ${i}`, 60));
    await openFiles(exe, app.invoke, files);
    const tab = app.page.locator('.player-tab[data-tab=upnext]');
    if (await tab.count()) await tab.click();
    const next = app.page.locator('.up-next-item').first();
    await expect(next).toBeVisible({ timeout: 30_000 });
    for (let i = 0; i < RUNS; i++) {
      const ms = await clickToSound(app, () => next.click({ delay: 80 }));
      add(out[name], { 'local file, click to sound': ms });
    }
    const play = app.page.locator('.main-play-pause-circle');
    for (let i = 0; i < RUNS; i++) {
      await play.click();
      await app.page.waitForTimeout(5500);
      add(out[name], {
        'resume after a pause': await clickToSound(app, () => play.click({ delay: 80 })),
      });
    }
    await app.quit();
  }
  for (let i = 0; i < (process.env.CI ? 0 : RUNS); i += SONGS.length)
    for (const [name, exe] of (i / SONGS.length) % 2 ? [...exes].reverse() : exes) {
      note(`songs ${i + SONGS.length}/${RUNS}, ${name}`);
      wipeProfile();
      const app = await launch(exe);
      await passOnboarding(app.page);
      await muteVolume(app.page);
      await app.page.locator('[data-tour=search] input').fill('bach cello suite');
      await app.page.keyboard.press('Enter');
      const rows = app.page.locator('.search-results-list .search-result-type-track');
      await expect.poll(() => rows.count(), { timeout: 30_000 }).toBeGreaterThan(SONGS[0]);
      for (const kind of ['new song', 'song played before'])
        for (const row of SONGS) {
          const ms = await clickToSound(app, () => rows.nth(row).click({ delay: 80 }));
          add(out[name], { [`${kind}, click to sound`]: ms });
          await app.page.waitForTimeout(500);
          await app.page.keyboard.press('Alt+ArrowLeft');
        }
      await app.quit();
    }
  rmSync(dir, { recursive: true, force: true });

  const rows = compare(out.base, out.head);
  const report = resolve(import.meta.dirname, '../../test-results/qa/speed.json');
  mkdirSync(dirname(report), { recursive: true });
  writeFileSync(
    report,
    JSON.stringify({ cpu: cpus()[0].model, runs: RUNS, rows, samples: out }, null, 1)
  );
  process.stdout.write(`\n${cpus()[0].model}, ${RUNS} runs, medians\n${table(rows)}\n${report}\n`);
  expect(rows.filter((r) => r.slower).map((r) => r.name)).toEqual([]);
});
