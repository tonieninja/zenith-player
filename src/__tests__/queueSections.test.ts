import { describe, expect, it } from 'vitest';
import type { Track } from '../api/youtube';
import {
  addedEnd,
  dropFromQueue,
  insertAdded,
  moveInQueue,
  queueSections,
  shuffleUpcoming,
  unshuffle,
  asSource,
} from '../utils/queue';

// „+” przed nazwą oznacza utwór dołożony przez użytkownika
const q = (...ids: string[]): Track[] =>
  ids.map((s) => {
    const added = s.startsWith('+');
    const id = added ? s.slice(1) : s;
    return { id, type: 'track', title: id, artist: '', cover: '', ...(added ? { added } : {}) };
  });
const show = (tracks: Track[]) => tracks.map((t) => (t.added ? '+' : '') + t.id);

describe('queue sections', () => {
  it('splits the queue into played, now, added and next', () => {
    expect(queueSections(q('a', 'b', '+x', '+y', 'c'), 1)).toEqual([
      { at: 0, kind: 'played' },
      { at: 1, kind: 'now' },
      { at: 2, kind: 'added' },
      { at: 4, kind: 'next' },
    ]);
    expect(queueSections(q('a', 'b'), 0).map((s) => s.kind)).toEqual(['now', 'next']);
    expect(queueSections(q('a', '+x'), 0).map((s) => s.kind)).toEqual(['now', 'added']);
    expect(queueSections(q('a'), 0).map((s) => s.kind)).toEqual(['now']);
    expect(queueSections([], 0)).toEqual([]);
    const radio = q('r', 's').map((t) => ({ ...t, similar: true }));
    expect(queueSections([...q('a', '+x', 'b'), ...radio], 0).slice(2)).toEqual([
      { at: 2, kind: 'next' },
      { at: 3, kind: 'similar' },
    ]);
    expect(queueSections([...q('a'), ...radio], 1).map((s) => s.kind)).toEqual([
      'played',
      'now',
      'similar',
    ]);
  });

  it('puts added songs before the rest of the source, in the order they were added', () => {
    let list = insertAdded(q('a', 'b', 'c'), 0, q('x'), false);
    list = insertAdded(list, 0, q('y'), false);
    list = insertAdded(list, 0, q('z'), true);
    expect(show(list)).toEqual(['a', '+z', '+x', '+y', 'b', 'c']);
    expect(addedEnd(list, 0)).toBe(4);
    expect(show(insertAdded([], 0, q('x'), false))).toEqual(['+x']);
    expect(show(asSource(list))).toEqual(['a', 'z', 'x', 'y', 'b', 'c']);
  });

  it('moves a song into and out of the added ones when it is dragged there', () => {
    const list = q('a', '+x', '+y', 'b', 'c');
    expect(show(moveInQueue(list, 0, 4, 2).queue)).toEqual(['a', '+x', '+c', '+y', 'b']);
    expect(show(moveInQueue(list, 0, 1, 4).queue)).toEqual(['a', '+y', 'b', 'c', 'x']);
    expect(show(moveInQueue(list, 0, 1, 2).queue)).toEqual(['a', '+y', '+x', 'b', 'c']);
    const played = moveInQueue(q('a', 'b', '+x', 'c'), 1, 2, 0);
    expect([show(played.queue), played.index]).toEqual([['x', 'a', 'b', 'c'], 2]);
    const current = moveInQueue(q('a', 'b', 'c'), 0, 0, 2);
    expect([show(current.queue), current.index]).toEqual([['b', 'c', 'a'], 2]);
  });

  it('shuffles only the source and gives its order back', () => {
    const before = q('a', 'b', '+x', '+y', 'c', 'd');
    const mixed = shuffleUpcoming(before, 1, (l) => [...l].reverse());
    expect(show(mixed)).toEqual(['b', '+x', '+y', 'd', 'c', 'a']);
    const back = unshuffle(mixed, 0, before);
    expect([show(back.queue), back.index]).toEqual([show(before), 1]);
    // zagrany już „x” wraca na swoje miejsce, a „y” dalej czeka jako następny
    const later = unshuffle(mixed, 1, before);
    expect(show(later.queue)[later.index + 1]).toBe('+y');
    expect(later.queue).toHaveLength(6);
  });
});

describe('dropFromQueue', () => {
  const drop = (index: number, ...gone: number[]) => {
    const r = dropFromQueue(q('a', 'b', 'c', 'd', 'e'), index, gone);
    return [show(r.queue).join(''), r.index, r.swapped, r.follows];
  };

  it('keeps the playing song when others go', () => {
    expect(drop(2, 0, 4)).toEqual(['bcd', 1, false, true]);
  });
  it('hands over to the next song that stayed', () => {
    expect(drop(1, 0, 1, 2)).toEqual(['de', 0, true, true]);
  });
  it('picks the last one without starting it when nothing is left after the playing song', () => {
    expect(drop(3, 3, 4)).toEqual(['abc', 2, true, false]);
  });
  it('can empty the queue', () => {
    expect(drop(1, 0, 1, 2, 3, 4)).toEqual(['', 0, true, false]);
  });
});
