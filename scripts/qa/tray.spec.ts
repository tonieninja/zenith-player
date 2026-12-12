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
const bar = (page: Page) => page.locator('.player-bar');

async function marks(page: Page) {
  const { marks } = await invoker(page)<{ marks: [string, number][] }>('perf_marks');
  const last = (name: string) => marks.findLast(([n]) => n === name)?.[1] ?? 0;
  return { last, back: last('ui ready') - last('show requested') };
}

test('plays on in the tray and comes back with the right song', async () => {
  test.skip(process.platform !== 'win32', 'poza Windows okno w zasobniku nie śpi, tylko znika');
  const dir = mkdtempSync(join(tmpdir(), 'zenith-qa-'));
  const exe = exePath();
  wipeProfile();
  const { pid } = start(exe, {
    ZENITH_TRACE: '1',
    ZENITH_AUDIO_SINK: 'fake',
    ZENITH_UI_DROP_MS: String(PARK_MS),
    ZENITH_UI_PARK_MS: String(DROP_MS),
  });
  try {
    let { page } = await connect();
    await passOnboarding(page);
    await muteVolume(page);
    const files = ['First', 'Second', 'Third'].map((t, i) => silentTrack(dir, t, i ? 60 : 8));
    await openFiles(exe, invoker(page), files);
    await expect(bar(page)).toContainText('First');

    const hide = () => page.locator('.win-ctrl-close').click();
    await hide();
    // pierwsze zamknięcie pyta, czy chować do zasobnika
    await page.locator('[data-testid=tray-close-ask] .np-create-btn').click();
    await wait(DROP_MS - 2000);
    start(exe);
    // utwór zmienił się, gdy strona spała, więc nowy tytuł zna tylko Rust
    await expect(bar(page)).toContainText('Second', { timeout: 10_000 });
    const parked = await marks(page);
    expect(parked.last('window parked')).toBeGreaterThan(0);
    expect(parked.last('window dropped')).toBe(0);

    await hide();
    await wait(PARK_MS + DROP_MS + 3000);
    start(exe);
    ({ page } = await connect());
    await expect(bar(page)).toContainText('Second', { timeout: 10_000 });
    const dropped = await marks(page);
    expect(dropped.last('window dropped')).toBeGreaterThan(parked.last('show requested'));
    // bez progu: na ukrytym pulpicie nie ma ctfmon i ustawienie fokusu potrafi czekać na niego równe 2 s
    const ms = [parked.back, dropped.back].map(Math.round);
    const description = `uśpione ${ms[0]} ms, zbudowane od nowa ${ms[1]} ms`;
    test.info().annotations.push({ type: 'powrót okna', description });
  } finally {
    process.kill(pid);
    rmSync(dir, { recursive: true, force: true });
  }
});
