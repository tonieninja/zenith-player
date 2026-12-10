import { describe, expect, it } from 'vitest';

const sheets = import.meta.glob<string>('../**/*.css', {
  query: '?raw',
  import: 'default',
  eager: true,
});

describe('css prefixes', () => {
  it('leaves the -webkit-backdrop-filter copy to the build', () => {
    expect(Object.keys(sheets).length).toBeGreaterThan(5);
    const bad = Object.keys(sheets).filter((f) => sheets[f].includes('-webkit-backdrop-filter'));
    expect(bad).toEqual([]);
  });
});
