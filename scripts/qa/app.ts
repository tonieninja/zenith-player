import { spawn, spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { test as base, chromium, expect, type Page } from '@playwright/test';

const ROOT = resolve(import.meta.dirname, '../..');
const TARGET = join(ROOT, 'src-tauri/target');
const PORT = Number(process.env.QA_PORT || 9223);
// okno na wierzchu przejmuje klawiaturę temu, kto akurat pracuje na tym komputerze
const QUIET = process.env.QA_QUIET === '1';
const ID: string = JSON.parse(
  readFileSync(join(import.meta.dirname, 'tauri.conf.json'), 'utf8')
).identifier;

export interface Snapshot {
  t: number;
  paused: boolean;
  hasSource: boolean;
}

export interface App {
  page: Page;
  invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
  /** Otwiera pliki tak jak system: drugi start oddaje ścieżki działającej aplikacji (po cichu samo zdarzenie). */
  open: (files: string[]) => Promise<void>;
  /** Runner GitHuba nie ma karty dźwiękowej, więc tam odtwarzanie stoi na zerze. */
  hasSound: boolean;
  disconnect: () => Promise<void>;
}

function exePath(): string {
  if (process.env.QA_EXE) return process.env.QA_EXE;
  // osobna nazwa procesu: pomiar pamięci nie policzy zainstalowanego Zenitha, a build nie trafi na zajęty plik
  const exe = join(TARGET, 'qa', 'zenith-qa.exe');
  mkdirSync(join(TARGET, 'qa'), { recursive: true });
  copyFileSync(join(TARGET, 'debug', 'zenith-player.exe'), exe);
  return exe;
}

function wipeProfile() {
  if (!ID.endsWith('.qa')) throw new Error(`to nie jest profil testowy: ${ID}`);
  for (const dir of [process.env.APPDATA!, process.env.LOCALAPPDATA!])
    rmSync(join(dir, ID), { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}

function start(exe: string): number {
  const env = {
    ...process.env,
    // zasłonięte okno przestaje rysować klatki, a kliknięcie Playwrighta na nie czeka
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --disable-backgrounding-occluded-windows`,
  };
  if (!QUIET) return spawn(exe, [], { stdio: 'ignore', env }).pid!;
  const cmd = `(Start-Process -FilePath '${exe}' -WindowStyle Minimized -PassThru).Id`;
  const run = spawnSync('powershell', ['-NoProfile', '-Command', cmd], { env, encoding: 'utf8' });
  return Number(run.stdout);
}

async function connect() {
  const url = `http://127.0.0.1:${PORT}`;
  const up = () =>
    fetch(`${url}/json/version`).then(
      (r) => r.ok,
      () => false
    );
  await expect.poll(up, { timeout: 60_000, message: 'WebView nie wystartował' }).toBe(true);
  const browser = await chromium.connectOverCDP(url);
  const main = () =>
    browser
      .contexts()[0]
      .pages()
      .find((p) => /^https?:\/\/tauri\.localhost\/(index\.html)?$/.test(p.url()));
  await expect.poll(() => !!main(), { timeout: 30_000 }).toBe(true);
  return { browser, page: main()! };
}

export const test = base.extend<{ shotOnFailure: void }, { app: App }>({
  app: [
    // eslint-disable-next-line no-empty-pattern -- Playwright wymaga rozpakowania, nawet pustego
    async ({}, provide) => {
      const exe = exePath();
      if (!process.env.QA_KEEP) wipeProfile();
      const pid = start(exe);
      try {
        const { browser, page } = await connect();
        // zminimalizowane okno nie ma własnego rozmiaru i kliknięcia trafiają w pustkę
        if (QUIET) await page.setViewportSize({ width: 1280, height: 800 });
        const invoke: App['invoke'] = (cmd, args) =>
          page.evaluate(
            ([c, a]) =>
              (
                window as unknown as {
                  __TAURI_INTERNALS__: { invoke: (c: string, a: unknown) => Promise<never> };
                }
              ).__TAURI_INTERNALS__.invoke(c, a),
            [cmd, args ?? {}] as const
          );
        const outputs = await invoke<unknown[]>('zaudio_output_devices');
        await provide({
          page,
          invoke,
          open: async (files) => {
            if (!QUIET) return void spawnSync(exe, files, { timeout: 20_000 });
            await invoke('plugin:event|emit_to', {
              target: { kind: 'AnyLabel', label: 'main' },
              event: 'zenith-open-files',
              payload: JSON.stringify(files),
            });
          },
          hasSound: outputs.length > 0,
          disconnect: () => browser.close(),
        });
        await browser.close();
      } finally {
        process.kill(pid);
      }
    },
    { scope: 'worker', timeout: 120_000 },
  ],
  shotOnFailure: [
    async ({ app }, use, info) => {
      await use();
      if (info.status === info.expectedStatus) return;
      const path = info.outputPath('window.png');
      await app.page.screenshot({ path, timeout: 10_000 }).catch(() => undefined);
    },
    { auto: true },
  ],
});
export { expect };

/** Cichy plik WAV „Wykonawca - Tytuł”, żeby odtwarzanie nie zależało od sieci ani nie grało z głośników. */
export function silentTrack(dir: string, title: string, seconds: number): string {
  const rate = 8000;
  const data = Buffer.alloc(rate * 2 * seconds);
  const h = Buffer.alloc(44);
  h.write('RIFF', 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write('WAVEfmt ', 8);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(1, 22);
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * 2, 28);
  h.writeUInt16LE(2, 32);
  h.writeUInt16LE(16, 34);
  h.write('data', 36);
  h.writeUInt32LE(data.length, 40);
  const file = join(dir, `Smoke Band - ${title}.wav`);
  writeFileSync(file, Buffer.concat([h, data]));
  return file;
}

/** Tekst z testu zamiast źródeł w sieci; reszta komend idzie do prawdziwego Rusta. */
export async function stubLyrics(page: Page, lines: { time: number; text: string }[]) {
  await page.route(/^https?:\/\/ipc\.localhost\/lyrics_get/, (r) => {
    const cors = {
      'access-control-allow-origin': '*',
      'access-control-allow-headers': '*',
      'access-control-expose-headers': '*',
      'tauri-response': 'ok',
    };
    if (r.request().method() === 'OPTIONS') return r.fulfill({ status: 200, headers: cors });
    return r.fulfill({
      headers: { ...cors, 'content-type': 'application/json' },
      body: JSON.stringify({ provider: 'LRCLib', text: null, synced: lines }),
    });
  });
}

/** Pierwsze uruchomienie: zgoda na zastrzeżenie i pominięcie powitania. */
export async function passOnboarding(page: Page) {
  const box = page.locator('.onboarding-legal-check input');
  // powitanie pokazuje się z opóźnieniem, a na zachowanym profilu (QA_KEEP) wcale
  if (
    !(await box.waitFor({ timeout: 10_000 }).then(
      () => true,
      () => false
    ))
  )
    return;
  await box.check();
  await page.locator('.onboarding-btn.primary').click();
  await page.locator('.onboarding-skip').click();
  await expect(page.locator('.onboarding-skip')).toHaveCount(0);
}

export async function muteVolume(page: Page) {
  const slider = page.locator('[data-testid=volume-block] [role=slider]');
  await slider.focus();
  await page.keyboard.press('Home');
  await expect(slider).toHaveAttribute('aria-valuenow', '0');
}
