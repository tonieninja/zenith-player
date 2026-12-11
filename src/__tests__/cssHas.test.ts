import { expect, it } from 'vitest';

const sheets = import.meta.glob<string>('../**/*.css', {
  query: '?raw',
  import: 'default',
  eager: true,
});

// przecinek poza nawiasami dzieli listę selektorów; ten wewnątrz :is(…) czy :has(…) jej nie dzieli
const topLevelComma = (s: string) => {
  let depth = 0;
  for (const ch of s) {
    if (ch === '(') depth++;
    else if (ch === ')') depth--;
    else if (ch === ',' && depth === 0) return true;
  }
  return false;
};

it('keeps :has() out of selector lists, which older WebKit drops whole', () => {
  expect(Object.keys(sheets).length).toBeGreaterThan(5);
  const bad: string[] = [];
  for (const [file, raw] of Object.entries(sheets)) {
    const css = raw.replace(/\/\*[\s\S]*?\*\//g, '');
    for (const m of css.matchAll(/([^{};]+)\{/g)) {
      const sel = m[1].trim();
      if (!sel.startsWith('@') && sel.includes(':has(') && topLevelComma(sel))
        bad.push(`${file}: ${sel}`);
    }
  }
  expect(bad).toEqual([]);
});
