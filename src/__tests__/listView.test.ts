import { describe, expect, it } from 'vitest';
import type { Track } from '../api/youtube';
import { filterList, sortList } from '../utils/listView';

const tr = (title: string, artist: string, album?: string, durationSec?: number): Track => ({
  id: title,
  type: 'track',
  title,
  artist,
  cover: '',
  album,
  durationSec,
});
const list = [
  tr('Łódź', 'Zespół', 'B', 200),
  tr('Track 10', 'Émile', undefined, 90),
  tr('Track 2', 'adam', 'A'),
  tr('żaba', 'Adam', 'B', 60),
];
const names = (l: Track[]) => l.map((t) => t.title);

describe('search and sort inside a list', () => {
  it('finds songs without diacritics and in any word order', () => {
    expect(names(filterList(list, 'lodz'))).toEqual(['Łódź']);
    expect(names(filterList(list, '  EMILE track '))).toEqual(['Track 10']);
    expect(names(filterList(list, 'adam b'))).toEqual(['żaba']);
    expect(filterList(list, 'nope')).toEqual([]);
    expect(filterList(list, ' ')).toBe(list);
  });

  it('sorts by each field and keeps songs without one at the end', () => {
    expect(names(sortList(list, 'title', false, 'pl'))).toEqual([
      'Łódź',
      'Track 2',
      'Track 10',
      'żaba',
    ]);
    expect(names(sortList(list, 'artist', false, 'pl'))).toEqual([
      'Track 2',
      'żaba',
      'Track 10',
      'Łódź',
    ]);
    expect(names(sortList(list, 'album', true, 'pl'))).toEqual([
      'Łódź',
      'żaba',
      'Track 2',
      'Track 10',
    ]);
    expect(names(sortList(list, 'time', false))).toEqual(['żaba', 'Track 10', 'Łódź', 'Track 2']);
    expect(names(sortList(list, 'time', true))).toEqual(['Łódź', 'Track 10', 'żaba', 'Track 2']);
  });

  it('reads the list order both ways and leaves the source alone', () => {
    expect(sortList(list, 'order', false)).toBe(list);
    expect(names(sortList(list, 'order', true))[0]).toBe('żaba');
    expect(names(list)[0]).toBe('Łódź');
  });
});
