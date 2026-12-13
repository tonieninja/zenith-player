import { expect, it } from 'vitest';
import { BANDS, Levels, toBands } from '../audio/spectrum';

it('puts a loud bin in its own band', () => {
  const bins = new Uint8Array(1024);
  bins[Math.floor((1000 * 2048) / 48_000)] = 200;
  const bands = toBands(bins, 48_000);
  const want = Math.floor((Math.log(1000 / 40) / Math.log(400)) * BANDS);
  expect(Math.abs(bands.indexOf(200) - want)).toBeLessThanOrEqual(1);
  expect(bands).toHaveLength(BANDS);
});

const run = (levels: Levels, raw: Uint8Array | null, seconds: number) => {
  let moving = false;
  for (let t = 0; t < seconds; t += 1 / 60) moving = levels.step(raw, 1 / 60);
  return moving;
};

it('shows quiet and loud music at the same height', () => {
  const [loud, quiet] = [220, 130].map((v) => {
    const levels = new Levels();
    run(levels, new Uint8Array(BANDS).fill(v), 2);
    return levels.bars[BANDS - 1];
  });
  expect(loud).toBeGreaterThan(0.95);
  expect(quiet).toBeCloseTo(loud, 1);
});

it('stays flat in silence and settles after a pause', () => {
  const levels = new Levels();
  expect(run(levels, new Uint8Array(BANDS), 1)).toBe(false);
  expect(run(levels, new Uint8Array(BANDS).fill(200), 1)).toBe(true);
  expect(run(levels, null, 2)).toBe(false);
});
