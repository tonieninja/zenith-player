import { describe, expect, it } from 'vitest';
import { queueSplice, shiftedIndex } from '../utils/queueSync';

const t = (id: string) => ({ id });

describe('queue edits sent to the engine', () => {
  const [a, b, c, d] = ['a', 'b', 'c', 'd'].map(t);

  it('sends nothing when the queue did not change', () => {
    expect(queueSplice([a, b], [a, b])).toBeNull();
  });

  it('describes append, insert, removal and a move as one splice', () => {
    expect(queueSplice([a, b], [a, b, c])).toEqual({ start: 2, delete: 0, insert: [c] });
    expect(queueSplice([a, b, c], [a, d, b, c])).toEqual({ start: 1, delete: 0, insert: [d] });
    expect(queueSplice([a, b, c], [a, c])).toEqual({ start: 1, delete: 1, insert: [] });
    expect(queueSplice([a, b, c, d], [a, c, b, d])).toEqual({
      start: 1,
      delete: 2,
      insert: [c, b],
    });
    expect(queueSplice([a, b], [])).toEqual({ start: 0, delete: 2, insert: [] });
  });

  it('knows where the engine moves the current song on its own', () => {
    const after = (prev: object[], next: object[], i: number) =>
      shiftedIndex(i, queueSplice(prev, next));
    expect(after([a, b], [a, b, c], 1)).toBe(1);
    expect(after([a, b], [c, d, a, b], 1)).toBe(3);
    expect(after([a, b, c], [b, c], 2)).toBe(1);
    expect(after([a, b], [a, b], 1)).toBe(1);
    // pierwsza lista w pustej kolejce i nowy utwór przed starą: gra zerowy, więc numer musi pójść wprost
    expect(after([], [a, b, c], 0)).toBe(3);
    expect(after([a, b], [c, a, b], 0)).toBe(1);
  });

  it('treats a track with new data as changed even with the same id', () => {
    expect(queueSplice([a, b], [a, { id: 'b' }])).toEqual({
      start: 1,
      delete: 1,
      insert: [{ id: 'b' }],
    });
  });
});
