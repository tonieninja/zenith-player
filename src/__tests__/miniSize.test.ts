import { describe, expect, it } from 'vitest';
import { miniSize, miniSpot } from '../plugins/miniPlayer';

const all = {
  play: true,
  seek: true,
  prev: true,
  next: true,
  volume: true,
  lyrics: false,
  card: false,
};

describe('miniSize', () => {
  it('fits the full set of buttons', () => {
    expect(miniSize(all)).toEqual({ w: 418, h: 104 });
  });

  it('shrinks by exactly the hidden parts', () => {
    expect(miniSize({ ...all, prev: false, next: false })).toEqual({ w: 342, h: 104 });
    expect(miniSize({ ...all, play: false, prev: false, next: false })).toEqual({ w: 294, h: 104 });
    expect(miniSize({ ...all, seek: false }).h).toBe(104);
    expect(miniSize({ ...all, seek: false, volume: false }).h).toBe(82);
  });

  it('adds the lyrics strip under the player', () => {
    expect(miniSize({ ...all, lyrics: true }).h).toBe(170);
    expect(miniSize({ ...all, seek: false, volume: false, lyrics: true }).h).toBe(148);
  });

  it('keeps the cover square whatever is hidden', () => {
    expect(miniSize({ ...all, card: true, seek: false })).toEqual({ w: 288, h: 288 });
    expect(miniSize({ ...all, card: true, lyrics: true })).toEqual({ w: 288, h: 354 });
  });
});

describe('miniSpot', () => {
  const screen = { x: 0, y: 0, width: 1920, height: 1040 };
  const bar = { width: 418, height: 104 };
  const square = { width: 288, height: 288 };

  it('holds the nearer side of the screen when the width changes', () => {
    expect(miniSpot({ x: 1478, y: 300 }, bar, square, screen)).toEqual({ x: 1608, y: 300 });
    expect(miniSpot({ x: 24, y: 300 }, bar, square, screen)).toEqual({ x: 24, y: 300 });
  });

  it('never leaves the work area, also on a second screen', () => {
    expect(miniSpot({ x: 1478, y: 900 }, bar, square, screen).y).toBe(752);
    const left = { x: -1600, y: 100, width: 1600, height: 860 };
    expect(miniSpot({ x: -1700, y: 20 }, bar, bar, left)).toEqual({ x: -1600, y: 100 });
  });
});
