import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { Page } from '@playwright/test';
import axe from 'axe-core';
import { expect, muteVolume, passOnboarding, silentTrack, stubLyrics, test } from './app';

/** Poważne błędy dostępności na tym, co widać; drobne (kolejność nagłówków) nie psują obsługi. */
async function audit(page: Page, where: string) {
  // elementy w trakcie pojawiania się mają chwilowo za słaby kontrast
  await page.waitForTimeout(700);
  const found = await page.evaluate(async () => {
    const { violations } = await (window as unknown as { axe: typeof axe }).axe.run({
      rules: {
        'target-size': { enabled: true },
        // „あa” i „0.0 s” to podpisy przycisków, których nazwa mówi więcej
        'label-content-name-mismatch': { enabled: false },
      },
    });
    return violations
      .filter((v) => v.impact === 'serious' || v.impact === 'critical')
      .map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(', ')}`);
  });
  expect.soft(found, where).toEqual([]);
}

/** Tab ma zawsze stanąć na czymś, co widać i co ma obrys. */
async function walk(page: Page, where: string, steps: number) {
  const bad: string[] = [];
  for (let i = 0; i < steps; i += 1) {
    await page.keyboard.press('Tab');
    const at = await page.evaluate(() => {
      const el = document.activeElement as HTMLElement | null;
      if (!el || el === document.body) return '';
      const ring = (x: Element | null) => {
        const s = x && getComputedStyle(x);
        return (
          !!s && ((s.outlineStyle !== 'none' && s.outlineWidth !== '0px') || s.boxShadow !== 'none')
        );
      };
      const field = el.matches('input, textarea');
      const seen = el.checkVisibility({ opacityProperty: true, visibilityProperty: true });
      return seen && (ring(el) || (field && ring(el.parentElement)))
        ? ''
        : el.outerHTML.slice(0, 120);
    });
    if (at) bad.push(at);
  }
  expect.soft(bad, where).toEqual([]);
}

test('works with a screen reader and a keyboard', async ({ app }) => {
  test.setTimeout(240_000);
  const { page } = app;
  const dir = mkdtempSync(join(tmpdir(), 'zenith-qa-'));
  try {
    await passOnboarding(page);
    await muteVolume(page);
    await page.evaluate(axe.source);
    await audit(page, 'home');
    await walk(page, 'home', 25);

    await stubLyrics(
      page,
      Array.from({ length: 20 }, (_, i) => ({ time: i * 2, text: `Wiersz próbny ${i + 1}` }))
    );
    await app.open(['First', 'Second'].map((t) => silentTrack(dir, t, 120)));
    await expect(page.locator('.player-bar')).toContainText('First');
    await expect(page.locator('.player-view-title')).toBeVisible();
    await audit(page, 'player');
    await walk(page, 'player', 40);

    for (const [key, where] of [
      ['q', 'queue'],
      ['?', 'shortcuts'],
      ['Control+k', 'palette'],
    ]) {
      await page.keyboard.press(key!);
      await audit(page, where!);
      await page.keyboard.press('Escape');
    }

    await page.keyboard.press('Control+,');
    const tabs = page.locator('.settings-nav-item');
    await expect(tabs.first()).toBeVisible();
    for (let i = 0; i < (await tabs.count()); i += 1) {
      await tabs.nth(i).click();
      await audit(page, `settings: ${await tabs.nth(i).textContent()}`);
    }

    await page.locator('[data-tour=library]').click();
    for (const chip of await page.locator('.library-chip').all()) {
      await chip.click();
      await audit(page, `library: ${await chip.textContent()}`);
    }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
