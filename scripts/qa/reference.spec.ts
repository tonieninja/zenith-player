import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { Page } from '@playwright/test';
import { expect, muteVolume, passOnboarding, silentTrack, stubLyrics, test } from './app';

// wzorzec wyglądu dla wersji natywnej: każdy widok w dwóch rozmiarach okna; uruchamiany ręcznie z REF_DIR
const OUT = process.env.REF_DIR ?? '';
const SIZES = [
  [1280, 800],
  [1920, 1080],
] as const;
const SETTINGS = [
  'account',
  'playback',
  'sound',
  'filters',
  'lyrics',
  'look',
  'library',
  'shortcuts',
  'devices',
  'system',
  'advanced',
  'about',
  'plugins',
];

test.describe.configure({ mode: 'serial' });
test.skip(!OUT, 'REF_DIR nie ustawione');

let dir = '';
test.beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), 'zenith-ref-'));
  mkdirSync(OUT, { recursive: true });
});
test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

async function shot(page: Page, name: string) {
  for (const [width, height] of SIZES) {
    await page.setViewportSize({ width, height });
    // przejścia CSS trwają do 400 ms, a obrazki dochodzą z opóźnieniem
    await page.waitForTimeout(900);
    await page.screenshot({
      path: join(OUT, `${name}-${width}x${height}.png`),
      animations: 'disabled',
    });
  }
}

test('views', async ({ app }) => {
  test.setTimeout(600_000);
  const { page } = app;
  await page.locator('.onboarding-btn.primary').waitFor({ timeout: 15_000 });
  await shot(page, 'onboarding');
  await passOnboarding(page);
  await muteVolume(page);
  await page.waitForTimeout(4000);
  await shot(page, 'home');

  for (const [tour, name] of [
    ['library', 'library'],
    ['plugins', 'plugins'],
  ] as const) {
    await page.locator(`[data-tour=${tour}]`).first().click();
    await shot(page, name);
  }
  await page.locator('.nav-item[aria-label]').nth(1).click();
  await page.waitForTimeout(3000);
  await shot(page, 'explore');

  await page.locator('[data-tour=search] input').fill('bach cello suite');
  await page.keyboard.press('Enter');
  await expect
    .poll(() => page.locator('.search-results-list .search-result-row').count(), {
      timeout: 30_000,
    })
    .toBeGreaterThan(5);
  await shot(page, 'search');

  await stubLyrics(
    page,
    Array.from({ length: 40 }, (_, i) => ({ time: i * 2, text: `Wiersz próbny numer ${i + 1}` }))
  );
  await app.open(['First', 'Second', 'Third', 'Fourth'].map((t) => silentTrack(dir, t, 120)));
  await expect(page.locator('.player-bar')).toContainText('First');
  await page.locator('.player-now-playing-block').click();
  await expect(page.locator('.player-view')).toBeVisible();
  await shot(page, 'player');
  await page
    .locator('.player-tab[data-tab=upnext]')
    .click({ timeout: 3000 })
    .catch(() => undefined);
  await shot(page, 'player-upnext');

  await page.locator('.queue-toggle-btn').click();
  await shot(page, 'queue');
  await page.locator('.queue-drawer-close').click();

  await page.locator('.up-next-item').first().click({ button: 'right' });
  await shot(page, 'menu-track');
  await page.keyboard.press('Escape');

  await page.keyboard.press('Control+k');
  await page.locator('.command-palette input').fill('zenith');
  await shot(page, 'palette');
  await page.keyboard.press('Escape');

  for (const cat of SETTINGS) {
    if (cat === 'account') await page.locator('.settings-link').last().click();
    await page.locator(`[data-testid=settings-cat-${cat}]`).click();
    await shot(page, `settings-${cat}`);
  }

  await page.locator('.settings-link').first().click();
  await shot(page, 'sidebar-collapsed');
});

test('no lyrics', async ({ app }) => {
  const { page } = app;
  await page.locator('.onboarding-btn.primary').waitFor({ timeout: 15_000 });
  await passOnboarding(page);
  await muteVolume(page);
  await stubLyrics(page, []);
  await app.open([silentTrack(dir, 'Lonely', 120)]);
  await expect(page.locator('.player-bar')).toContainText('Lonely');
  await page.locator('.player-now-playing-block').click();
  await expect(page.locator('.lyrics-search')).toBeVisible();
  await shot(page, 'player-nolyrics');
  // prostokąty formularza do porównania z oknem natywnym przy 1280×800 (ostatni rozmiar ze `shot` to 1920)
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.waitForTimeout(900);
  const boxes = await page.evaluate(() =>
    [
      '.lyrics-text-content',
      '.lyrics-search',
      '.lyrics-search-title',
      '.lyrics-search-hint',
      '.lyrics-search label',
      '.lyrics-search input',
      '.lyrics-search-btn',
    ].flatMap((sel) =>
      [...document.querySelectorAll(sel)].map((el) => {
        const r = el.getBoundingClientRect();
        return [sel, Math.round(r.x * 10) / 10, Math.round(r.y * 10) / 10, r.width, r.height];
      })
    )
  );
  writeFileSync(join(OUT, 'player-nolyrics-1280x800.json'), JSON.stringify(boxes, null, 1));
});

test('lyrics menu', async ({ app }) => {
  const { page } = app;
  await page.locator('.onboarding-btn.primary').waitFor({ timeout: 15_000 });
  await passOnboarding(page);
  await muteVolume(page);
  await stubLyrics(
    page,
    Array.from({ length: 40 }, (_, i) => ({ time: i * 2, text: `Wiersz próbny numer ${i + 1}` }))
  );
  await app.open([silentTrack(dir, 'Lonely', 120)]);
  await expect(page.locator('.player-bar')).toContainText('Lonely');
  await page.locator('.player-now-playing-block').click();
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.locator('.lyrics-provider-trigger').click();
  await expect(page.locator('.zen-popover-menu-list')).toBeVisible();
  await page.waitForTimeout(900);
  await page.screenshot({
    path: join(OUT, 'player-lyricsmenu-1280x800.png'),
    animations: 'disabled',
  });
  const boxes = await page.evaluate(() =>
    [
      '.lyrics-provider-trigger',
      '.zen-popover-menu-list',
      '.zen-popover-section',
      '.zen-select-option',
      '.zen-select-option small',
    ].flatMap((sel) =>
      [...document.querySelectorAll(sel)].map((el) => {
        const r = el.getBoundingClientRect();
        const cs = getComputedStyle(el);
        return [sel, r.x, r.y, r.width, r.height, cs.lineHeight, cs.fontFamily.slice(0, 30)];
      })
    )
  );
  writeFileSync(join(OUT, 'player-lyricsmenu-1280x800.json'), JSON.stringify(boxes, null, 1));
});

test('related', async ({ app }) => {
  const { page } = app;
  await page.locator('.onboarding-btn.primary').waitFor({ timeout: 15_000 });
  await passOnboarding(page);
  await muteVolume(page);
  const item = (i: number, type = 'track') => ({
    id: `rel${i}`.padEnd(11, 'x'),
    title: `Pozycja próbna ${i}`,
    artist: 'Wykonawca',
    type,
    thumbnail: '',
  });
  const related = {
    sections: [
      { title: 'Sekcja pierwsza', items: [1, 2, 3].map((i) => item(i)) },
      { title: 'Sekcja druga', items: [4, 5].map((i) => item(i, 'artist')) },
    ],
    about:
      'Opis wykonawcy w dwóch zdaniach. Drugie zdanie jest dłuższe, żeby tekst zawinął się w kolumnie.',
  };
  await page.route(/^https?:\/\/ipc\.localhost\/ytm_related/, (r) => {
    const cors = {
      'access-control-allow-origin': '*',
      'access-control-allow-headers': '*',
      'access-control-expose-headers': '*',
      'tauri-response': 'ok',
    };
    if (r.request().method() === 'OPTIONS') return r.fulfill({ status: 200, headers: cors });
    return r.fulfill({
      headers: { ...cors, 'content-type': 'application/json' },
      body: JSON.stringify(related),
    });
  });
  await stubLyrics(page, []);
  await app.open([silentTrack(dir, 'Lonely', 120)]);
  await expect(page.locator('.player-bar')).toContainText('Lonely');
  await page.locator('.player-now-playing-block').click();
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.locator('.player-tab', { hasText: /related|powiązane/i }).click();
  await expect(page.locator('.related-section-title').first()).toBeVisible();
  await page.waitForTimeout(900);
  await page.screenshot({ path: join(OUT, 'player-related-1280x800.png'), animations: 'disabled' });
  const boxes = await page.evaluate(() =>
    ['.player-tab', '.related-section-title', '.up-next-item', '.related-about-text'].flatMap(
      (sel) =>
        [...document.querySelectorAll(sel)].map((el) => {
          const r = el.getBoundingClientRect();
          return [sel, r.x, r.y, r.width, r.height];
        })
    )
  );
  writeFileSync(join(OUT, 'player-related-1280x800.json'), JSON.stringify(boxes, null, 1));
});

test('comments', async ({ app }) => {
  const { page } = app;
  await page.locator('.onboarding-btn.primary').waitFor({ timeout: 15_000 });
  await passOnboarding(page);
  await muteVolume(page);
  const c = (i: number, extra: Record<string, unknown> = {}) => ({
    id: `c${i}`,
    author: `@autor${i}`,
    avatar: '',
    text: `Komentarz próbny ${i}, czas 0:42 przewija utwór.`,
    when: '2 dni temu',
    likes: String(i * 7),
    replies: '',
    thread: null,
    pinned: false,
    byCreator: false,
    ...extra,
  });
  const long = 'Długi komentarz, który przekracza limit znaków i zaczyna zwinięty. '.repeat(6);
  const pages: Record<string, unknown> = {
    first: {
      count: '1 234 komentarze',
      sorts: ['top', 'new'],
      comments: [
        c(1, { pinned: true, byCreator: true }),
        c(2, { text: long, likes: '0' }),
        c(3, { replies: '2', thread: 'r1' }),
        c(4, { text: 'Bez polubień\ni z drugą linią.', likes: '' }),
      ],
      next: null,
      note: null,
    },
    r1: {
      count: null,
      sorts: [],
      comments: [c(5, { text: 'Odpowiedź pierwsza' }), c(6, { text: 'Odpowiedź druga' })],
      next: 'r2',
      note: null,
    },
  };
  await page.route(/^https?:\/\/ipc\.localhost\/track_comments/, async (r) => {
    const cors = {
      'access-control-allow-origin': '*',
      'access-control-allow-headers': '*',
      'access-control-expose-headers': '*',
      'tauri-response': 'ok',
    };
    if (r.request().method() === 'OPTIONS') return r.fulfill({ status: 200, headers: cors });
    const token = (JSON.parse(r.request().postData() ?? '{}') as { token?: string }).token;
    return r.fulfill({
      headers: { ...cors, 'content-type': 'application/json' },
      body: JSON.stringify(pages[token ?? 'first'] ?? pages.first),
    });
  });
  await stubLyrics(page, []);
  // komentarze są tylko pod filmem z YouTube, więc gra utwór z karty na Głównej
  await page.getByRole('button', { name: 'Play', exact: true }).first().click({ timeout: 20_000 });
  // środek bloku to link wykonawcy, więc widok odtwarzacza otwiera okładka
  await page.locator('.player-mini-cover').click({ timeout: 20_000 });
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.locator('.player-tab').last().click();
  await expect(page.locator('.comment').first()).toBeVisible();
  await page.locator('.comment-foot .link-btn').last().click();
  await expect(page.locator('.comment .comment').first()).toBeVisible();
  await page.waitForTimeout(900);
  await page.screenshot({
    path: join(OUT, 'player-comments-1280x800.png'),
    animations: 'disabled',
  });
  const boxes = await page.evaluate(() =>
    [
      '.comments-top',
      '.comments-top span',
      '.comments-top .link-btn',
      '.comment',
      '.comment-avatar',
      '.comment-head',
      '.comment-head strong',
      '.comment-head svg',
      '.comment-text',
      '.comment-time',
      '.comment-foot',
      '.comment-foot span',
      '.comment-foot .link-btn',
      '.comment-more',
    ].flatMap((sel) =>
      [...document.querySelectorAll(sel)].map((el) => {
        const r = el.getBoundingClientRect();
        return [sel, r.x, r.y, r.width, r.height];
      })
    )
  );
  writeFileSync(join(OUT, 'player-comments-1280x800.json'), JSON.stringify(boxes, null, 1));
});

test('queue drawer', async ({ app }) => {
  const { page } = app;
  await page.locator('.onboarding-btn.primary').waitFor({ timeout: 15_000 });
  await passOnboarding(page);
  await muteVolume(page);
  await stubLyrics(page, []);
  await app.open(['First', 'Second', 'Third', 'Fourth'].map((t) => silentTrack(dir, t, 120)));
  await expect(page.locator('.player-bar')).toContainText('First');
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.locator('.queue-toggle-btn').click();
  await expect(page.locator('.queue-drawer-item').first()).toBeVisible();
  await page.mouse.move(640, 300);
  await page.waitForTimeout(900);
  await page.screenshot({ path: join(OUT, 'queue-drawer-1280x800.png'), animations: 'disabled' });
  const boxes = await page.evaluate(() =>
    [
      '.queue-drawer',
      '.queue-drawer-head',
      '.queue-drawer-head h2',
      '.queue-drawer-summary',
      '.queue-clear-btn',
      '.queue-drawer-more',
      '.queue-drawer-close',
      '.queue-drawer-hint',
      '.queue-drawer-list',
      '.queue-section',
      '.queue-drawer-item',
      '.queue-drag-handle',
      '.queue-drawer-select',
      '.queue-drawer-item .up-next-cover',
      '.queue-drawer-item .up-next-title',
      '.queue-drawer-item .up-next-artist',
      '.queue-remove-btn',
      '.queue-drawer-foot',
      '.queue-drawer-foot .plugin-setting-label span',
      '.queue-drawer-foot .plugin-toggle',
    ].flatMap((sel) =>
      [...document.querySelectorAll(sel)].map((el) => {
        const r = el.getBoundingClientRect();
        return [sel, r.x, r.y, r.width, r.height];
      })
    )
  );
  writeFileSync(join(OUT, 'queue-drawer-1280x800.json'), JSON.stringify(boxes, null, 1));
  const rows = page.locator('.queue-drawer-select');
  await rows.nth(1).click({ modifiers: ['Control'] });
  await rows.nth(2).click({ modifiers: ['Control'] });
  await expect(page.locator('.selection-bar')).toBeVisible();
  await page.mouse.move(640, 300);
  await page.waitForTimeout(400);
  await page.screenshot({
    path: join(OUT, 'queue-selection-1280x800.png'),
    animations: 'disabled',
  });
  const bar = await page.evaluate(() =>
    ['.selection-bar', '.selection-btn', '.selection-count'].flatMap((sel) =>
      [...document.querySelectorAll(sel)].map((el) => {
        const r = el.getBoundingClientRect();
        return [sel, r.x, r.y, r.width, r.height];
      })
    )
  );
  writeFileSync(join(OUT, 'queue-selection-1280x800.json'), JSON.stringify(bar, null, 1));
});
