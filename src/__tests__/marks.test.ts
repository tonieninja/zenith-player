import { expect, it } from 'vitest';
import { chapterAt, chapterJump, heatPath } from '../audio/marks';

const list = [
  { t: 0, title: 'Intro' },
  { t: 100, title: 'One' },
  { t: 200, title: 'Two' },
];

it('names the chapter under a time', () => {
  expect(chapterAt(list, 99)?.title).toBe('Intro');
  expect(chapterAt(list, 100)?.title).toBe('One');
  expect(chapterAt([], 5)).toBeUndefined();
});

it('jumps like the previous and next buttons do', () => {
  expect(chapterJump(list, 50, 1)?.title).toBe('One');
  expect(chapterJump(list, 250, 1)).toBeUndefined();
  expect(chapterJump(list, 150, -1)?.title).toBe('One');
  expect(chapterJump(list, 101, -1)?.title).toBe('Intro');
  expect(chapterJump(list, 1, -1)).toBeUndefined();
});

it('draws the heatmap only from real points', () => {
  expect(heatPath([], 100)).toBe('');
  expect(heatPath([[0, 1]], 100)).toBe('');
  const d = heatPath(
    [
      [0, 1],
      [50, 0.5],
    ],
    100
  );
  expect(d).toBe('M0,100L0.00,0.00Q0.00,0.00 25.00,25.00L100,50.00L100,100Z');
});
