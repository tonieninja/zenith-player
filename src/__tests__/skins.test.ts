import { describe, expect, it } from 'vitest';
import base from '../theme.css?raw';
import { SKINS, tintSurface } from '../utils/appearance';
import { PALETTES } from '../utils/palettes';

type Rgba = [number, number, number, number];

const vars = (css: string, selector: string) => {
  const at = css.indexOf(`${selector} {`);
  expect(at, selector).toBeGreaterThanOrEqual(0);
  const body = css.slice(at, css.indexOf('\n}', at));
  return Object.fromEntries(
    [...body.matchAll(/--([\w-]+):\s*([^;]+);/g)].map((m) => [m[1]!, m[2]!.trim()])
  );
};

function parse(value: string): Rgba {
  if (value.startsWith('#')) {
    const hex = value.length === 4 ? value.replace(/[\da-f]/gi, (c) => c + c) : value;
    return [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)).concat(1) as Rgba;
  }
  const [r, g, b, a = 1] = value.match(/[\d.]+/g)!.map(Number);
  return [r!, g!, b!, a];
}

const light = ([r, g, b]: number[]) => {
  const [x, y, z] = [r!, g!, b!].map((v) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * x! + 0.7152 * y! + 0.0722 * z!;
};

/** Kontrast WCAG tekstu nałożonego na tło; przezroczystość miesza go z tłem. */
function contrast(text: string, surface: string) {
  const bg = parse(surface);
  const fg = parse(text);
  const mixed = [0, 1, 2].map((i) => fg[i]! * fg[3] + bg[i]! * (1 - fg[3]));
  const [a, b] = [light(mixed), light(bg)].sort((p, q) => q - p);
  return (a! + 0.05) / (b! + 0.05);
}

const sheets = import.meta.glob<string>('../skins/*.css', {
  query: '?raw',
  import: 'default',
  eager: true,
});
const looks: [string, string][] = [
  ['zenith', ''],
  ...SKINS.map((s): [string, string] => [s, sheets[`../skins/${s}.css`]!]),
];

it('has a stylesheet for every style and no leftovers', () => {
  const files = [...SKINS, 'index'].map((s) => `../skins/${s}.css`);
  expect(Object.keys(sheets).sort()).toEqual(files.sort());
});

describe.each(looks)('%s', (name, css) => {
  const own = `:root[data-skin='${name}']`;
  const dark = { ...vars(base, ':root,\n.on-dark'), ...(css && vars(css, own)) };
  const bright = {
    ...dark,
    ...vars(base, ":root[data-theme='light']"),
    ...(css && { ...vars(css, own), ...vars(css, `${own}[data-theme='light']`) }),
  };
  it.each([
    ['dark', dark],
    ['light', bright],
  ] as [string, Record<string, string>][])('keeps %s text readable (WCAG AA)', (_theme, v) => {
    for (const text of ['text-primary', 'text-secondary', 'text-muted'])
      for (const surface of ['bg', 'bg-low', 'bar', 'raised', 'raised-2'])
        expect(contrast(v[text]!, v[surface]!), `${text} na ${surface}`).toBeGreaterThanOrEqual(
          4.5
        );
  });
  it.each([
    ['dark', dark, false],
    ['light', bright, true],
  ] as [string, Record<string, string>, boolean][])(
    'keeps %s text readable in every theme',
    (_t, v, isLight) => {
      for (const [id, { tint }] of Object.entries(PALETTES))
        for (const text of ['text-primary', 'text-secondary', 'text-muted'])
          for (const surface of ['bg', 'bg-low', 'bar', 'raised', 'raised-2'])
            expect(
              contrast(v[text]!, tintSurface(v[surface]!, tint, isLight)),
              `${id}: ${text} na ${surface}`
            ).toBeGreaterThanOrEqual(4.5);
    }
  );
});
