import { describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

const { sortUpcoming, QUEUE_SORT_MAX } = await import('../api/feel');

const q = (...ids: string[]) => ids.map((id) => ({ id }));
const ids = (list: { id: string }[]) => list.map((t) => t.id);

describe('sorting the upcoming queue', () => {
  it('orders songs after the current one by tempo, unknown last, current and earlier untouched', () => {
    const feel = new Map([
      ['b', { bpm: 128, genre: null }],
      ['c', { bpm: null, genre: null }],
      ['d', { bpm: 90, genre: null }],
      ['e', { bpm: 128, genre: null }],
    ]);
    expect(ids(sortUpcoming(q('z', 'a', 'b', 'c', 'd', 'e'), 1, feel, 'tempo'))).toEqual([
      'z',
      'a',
      'd',
      'b',
      'e',
      'c',
    ]);
  });

  it('groups genres in the order they first appear', () => {
    const feel = new Map([
      ['b', { bpm: null, genre: 'Rock' }],
      ['c', { bpm: null, genre: 'Pop' }],
      ['d', { bpm: null, genre: 'Rock' }],
      ['e', { bpm: null, genre: null }],
      ['f', { bpm: null, genre: 'Pop' }],
    ]);
    expect(ids(sortUpcoming(q('a', 'b', 'c', 'd', 'e', 'f'), 0, feel, 'genre'))).toEqual([
      'a',
      'b',
      'd',
      'c',
      'f',
      'e',
    ]);
  });

  it('leaves songs past the analysed window where they were', () => {
    const list = q('cur', ...Array.from({ length: QUEUE_SORT_MAX + 2 }, (_, i) => `t${i}`));
    const feel = new Map([[`t${QUEUE_SORT_MAX + 1}`, { bpm: 1, genre: null }]]);
    expect(sortUpcoming(list, 0, feel, 'tempo')).toEqual(list);
  });
});
