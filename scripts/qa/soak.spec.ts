import { spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { expect, muteVolume, passOnboarding, silentTrack, stubLyrics, test } from './app';

const minutes = Number(process.env.QA_SOAK_MIN || 0);

test('memory stays flat while the lyrics move', async ({ app }) => {
  test.skip(!minutes, 'długi przebieg: QA_SOAK_MIN=480');
  test.setTimeout((minutes + 15) * 60_000);
  const { page } = app;
  const dir = mkdtempSync(join(tmpdir(), 'zenith-soak-'));
  try {
    await passOnboarding(page);
    const lines = Array.from({ length: 90 }, (_, i) => ({
      time: i * 2,
      text: `Wiersz próbny numer ${i + 1} z kilkoma słowami`,
    }));
    await stubLyrics(page, lines);
    await muteVolume(page);
    await app.open([silentTrack(dir, 'Loop', 180)]);
    const repeat = page.locator('.pb-mode-btn:has(.lucide-repeat, .lucide-repeat-1)');
    while (!(await page.locator('.lucide-repeat-1').count())) await repeat.click();
    await expect(page.locator('.lyric-row.is-active')).toBeVisible();
    // podłączony debugger sam zbiera dane w procesie strony, więc pomiar idzie już bez niego
    await app.disconnect();
    const script = resolve(import.meta.dirname, '../bench/soak.ps1');
    const skip = String(Math.min(30, minutes / 4));
    const args = ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script];
    args.push('-Name', 'zenith-qa', '-Minutes', String(minutes), '-SkipMin', skip);
    const run = spawn('powershell', args, { stdio: 'inherit' });
    expect(await new Promise((done) => run.on('exit', done))).toBe(0);
  } finally {
    rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 });
  }
});
