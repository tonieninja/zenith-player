import { describe, expect, it } from 'vitest';
import appCss from '../App.css?raw';
import pmCss from '../components/PlaylistManager.css?raw';
import miniCss from '../mini/mini.css?raw';

const rule = (css: string, sel: string) => {
  const esc = sel.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const body = new RegExp(`(?:^|\\n)\\s*${esc} \\{([^}]*)\\}`).exec(css)?.[1];
  expect(body, sel).toBeDefined();
  return body!;
};

describe('now playing cover', () => {
  const desktop = appCss.slice(appCss.indexOf('@media (min-width: 1025px)'));

  it('keeps the left column width independent of the window height', () => {
    const cols = /grid-template-columns:([^;]*);/.exec(rule(desktop, '.player-view-inner'))?.[1];
    expect(cols).toContain('26vw');
    expect(cols).not.toContain('100vh');
  });

  it('shrinks the cover with the window height below the old 300px floor', () => {
    const budget = /--cover-h:\s*max\((\d+)px,\s*100vh - 672px\)/.exec(
      rule(desktop, '.player-view-inner')
    );
    expect(Number(budget?.[1])).toBeLessThan(300);
    expect(rule(desktop, '.player-view-inner .player-view-art')).toMatch(
      /width:\s*min\(100%,\s*var\(--cover-h\)\)/
    );
    // teledysk ma tę samą wysokość co kwadratowa okładka, więc szerokość rośnie o 16:9
    expect(rule(desktop, '.player-view-inner .player-view-art.has-video')).toMatch(
      /var\(--cover-h\) \* 16 \/ 9/
    );
  });

  // 4.10.0: 160px dolnego odstępu przewijało widok w pustkę, a „Następne” miało miejsce na jeden utwór
  it('fits the window, with Up next and the lyrics reaching the player bar', () => {
    expect(rule(desktop, '.player-view')).toMatch(/padding-bottom:\s*20px/);
    expect(rule(desktop, '.player-view-inner')).toMatch(/\bheight:\s*100%/);
    expect(rule(desktop, '.player-col-lyrics')).toMatch(/\bheight:\s*100%/);
    expect(rule(desktop, '.player-col-lyrics > .player-view-section')).toMatch(/display:\s*flex/);
    expect(rule(desktop, '.player-col-lyrics .lyrics-panel-full')).toMatch(/height:\s*auto/);
  });
});

describe('spotify import dialog', () => {
  it('keeps the playlist list inside the dialog and in normal case', () => {
    const list = rule(pmCss, '.pm-field .zen-select-list');
    expect(list).toMatch(/max-width:\s*100%/);
    expect(list).toMatch(/text-transform:\s*none/);
    expect(rule(pmCss, '.pm-field .zen-select-option')).toMatch(/white-space:\s*normal/);
  });
});

describe('mini player', () => {
  it('gives the seek bar a fixed box so hovering it does not move the title', () => {
    const seek = rule(miniCss, '.mini-seek');
    expect(seek).toMatch(/height:\s*15px/);
    expect(seek).not.toMatch(/padding/);
  });

  it('shows a focus ring on every button', () => {
    expect(miniCss).toMatch(
      /\.mini-btn:focus-visible,\s*\.mini-like:focus-visible,\s*\.mini-chip:focus-visible \{[^}]*outline: 2px solid/
    );
  });
});
