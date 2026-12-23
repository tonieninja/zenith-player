import { spawn } from 'node:child_process';
import { chromium, expect, type Page } from '@playwright/test';

const PORT = Number(process.env.QA_PORT || 9223);

type Invoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

export function start(exe: string, extra: Record<string, string> = {}) {
  const env = {
    ...process.env,
    // zasłonięte okno 4.x przestaje rysować klatki, a Playwright na nie czeka
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT} --disable-backgrounding-occluded-windows`,
    ...extra,
  };
  spawn(exe, [], { stdio: 'ignore', env });
}

/** Okno 4.x, w którym interfejsem jest strona w WebView2. */
export async function connect() {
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
  return main()!;
}

export const invoker =
  (page: Page): Invoke =>
  (cmd, args) =>
    page.evaluate(
      ([c, a]) =>
        (
          window as unknown as {
            __TAURI_INTERNALS__: { invoke: (c: string, a: unknown) => Promise<never> };
          }
        ).__TAURI_INTERNALS__.invoke(c, a),
      [cmd, args ?? {}] as const
    );
