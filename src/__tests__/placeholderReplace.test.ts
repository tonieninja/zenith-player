import { describe, expect, it } from 'vitest';

const sources = import.meta.glob<string>(['../**/*.{ts,tsx}', '!../__tests__/**'], {
  query: '?raw',
  import: 'default',
  eager: true,
});

describe('placeholder replace', () => {
  it('passes outside text as a function, so "$&" or "$$" in a title stays literal', () => {
    expect('Now: {title}'.replace('{title}', () => '$$$')).toBe('Now: $$$');
    expect(Object.keys(sources).length).toBeGreaterThan(50);
    const bad: string[] = [];
    for (const [file, src] of Object.entries(sources)) {
      for (const m of src.matchAll(/\.replace\(\s*'\{[A-Za-z]+\}'\s*,\s*([^\s][^\n]*)/g)) {
        if (!/^(\(\) =>|String\(|formatTime\(|\d)/.test(m[1])) bad.push(`${file}: ${m[0].trim()}`);
      }
    }
    expect(bad).toEqual([]);
  });
});
