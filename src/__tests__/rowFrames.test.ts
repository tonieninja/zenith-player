import { expect, it } from 'vitest';
import { rowFrames, type Mark } from '../components/LyricKaraokeText';

it('fills two rows one after another when there are no word times', () => {
  const even: Mark[] = [
    [0, 0],
    [10, 400],
  ];
  expect(rowFrames(even, 10, 0, 300)).toEqual([
    [0, 0],
    [0.75, 1],
    [1, 1],
  ]);
  expect(rowFrames(even, 10, 300, 100)).toEqual([
    [0, 0],
    [0.75, 0],
    [1, 1],
  ]);
});

it('waits on a long word and between words', () => {
  const marks: Mark[] = [
    [0, 0],
    [1, 50],
    [6, 50],
    [8, 100],
  ];
  expect(rowFrames(marks, 10, 0, 100)).toEqual([
    [0, 0],
    [0.1, 0.5],
    [0.6, 0.5],
    [0.8, 1],
  ]);
});

it('splits a word that wraps to the next row', () => {
  const frames = rowFrames([[4, 200]], 4, 100, 100);
  expect(frames).toEqual([
    [0.5, 0],
    [1, 1],
  ]);
});
