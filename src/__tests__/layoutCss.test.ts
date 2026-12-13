import { describe, expect, it } from 'vitest';
import pmCss from '../components/playlists/PlaylistManager.css?raw';
import miniCss from '../mini/mini.css?raw';

const rule = (css: string, sel: string) => {
  const esc = sel.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const body = new RegExp(`(?:^|\\n)\\s*${esc} \\{([^}]*)\\}`).exec(css)?.[1];
  expect(body, sel).toBeDefined();
  return body!;
};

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
    expect(seek).toMatch(/height:\s*16px/);
    expect(seek).not.toMatch(/padding/);
  });

  it('shows a focus ring on every button', () => {
    expect(miniCss).toMatch(
      /\.mini-btn:focus-visible,\s*\.mini-like:focus-visible,\s*\.mini-chip:focus-visible,\s*\.mini-mute:focus-visible,\s*\.mini-volume input:focus-visible \{[^}]*outline: 2px solid/
    );
  });
});

describe('light theme', () => {
  const sheets = import.meta.glob(['../styles/*.css', '../mini/*.css', '../components/**/*.css'], {
    query: '?raw',
    import: 'default',
    eager: true,
  }) as Record<string, string>;

  it('draws no text, border or background in fixed white, which would vanish on a light page', () => {
    expect(Object.keys(sheets).length).toBeGreaterThan(5);
    const found = Object.entries(sheets).flatMap(([file, css]) =>
      [...css.matchAll(/(?<![-\w])(?:color|border[\w-]*|background[\w-]*):[^;]*;/g)]
        .map((m) => m[0].replace(/\s+/g, ' '))
        .filter((d) => /rgba\(\s*255, 255, 255/.test(d))
        .map((d) => `${file} ${d}`)
    );
    // litery na kolorowej okładce zastępczej w menedżerze playlist
    expect(found).toEqual([
      '../components/playlists/PlaylistManager.css color: rgba(255, 255, 255, 0.92);',
    ]);
  });
});
