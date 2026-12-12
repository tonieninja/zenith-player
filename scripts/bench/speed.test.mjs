import { describe, expect, it } from 'vitest';
import { chance, compare, table } from './speed.mjs';

// 20 przebiegów wokół środka, z tym samym rozrzutem i kilkoma skokami w górę, jak na zajętym komputerze
const runs = (mid, spread = 0.06) =>
  Array.from(
    { length: 20 },
    (_, i) => mid * (1 + spread * Math.sin(i * 7)) + (i % 9 ? 0 : mid / 3)
  );

describe('speed comparison', () => {
  it('tells a real slowdown from noise', () => {
    const [r] = compare({ start: runs(400) }, { start: runs(480) });
    expect(r.slower).toBe(true);
    expect(r.change).toBeCloseTo(0.2, 1);
    expect(compare({ start: runs(400) }, { start: runs(410) })[0].slower).toBe(false);
    expect(compare({ start: runs(400) }, { start: runs(300) })[0].slower).toBe(false);
  });

  it('does not block on a big change that a few samples could give by chance', () => {
    const base = [100, 300, 120, 280, 110, 290];
    const head = [290, 130, 310, 105, 285, 125];
    expect(chance(base, head)).toBeGreaterThan(0.1);
    expect(compare({ start: base }, { start: head })[0].slower).toBe(false);
  });

  it('ignores a few milliseconds however big the percentage', () => {
    expect(compare({ setup: runs(6) }, { setup: runs(9) })[0].slower).toBe(false);
  });

  it('gives equal samples an even chance', () => {
    expect(chance([1, 1, 1, 1], [1, 1, 1, 1])).toBeCloseTo(0.5);
    expect(chance(runs(400), runs(400))).toBeCloseTo(0.5);
  });

  it('shows a measurement that the older build does not have', () => {
    const rows = compare({}, { start: [30, 100, 20, 9] });
    expect(rows).toEqual([{ name: 'start', after: 25, slower: false }]);
    expect(table(rows)).toContain('25.0 ms');
  });
});
