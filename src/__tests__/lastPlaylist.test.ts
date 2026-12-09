import { describe, expect, it } from 'vitest';
import { lastFirst, rememberPlaylist } from '../utils/lastPlaylist';

const items = [
  { key: 'PLa', g: 'yt' },
  { key: 'PLb', g: 'yt' },
  { key: 'collection:1', g: 'lib' },
  { key: 'collection:2', g: 'lib' },
  { key: 'collection:new', g: 'lib' },
];
const keys = (x: typeof items) => x.map((i) => i.key);

describe('last picked playlist', () => {
  it('goes first, with its group ahead of the others and the rest in order', () => {
    localStorage.removeItem('zenith_last_playlist');
    expect(lastFirst(items, (i) => i.key)).toBe(items);
    rememberPlaylist('PLb');
    expect(keys(lastFirst(items, (i) => i.key))).toEqual([
      'PLb',
      'PLa',
      'collection:1',
      'collection:2',
      'collection:new',
    ]);
    rememberPlaylist('collection:2');
    expect(
      keys(
        lastFirst(
          items,
          (i) => i.key,
          (i) => i.g
        )
      )
    ).toEqual(['collection:2', 'collection:1', 'collection:new', 'PLa', 'PLb']);
    rememberPlaylist('PLgone');
    expect(lastFirst(items, (i) => i.key)).toBe(items);
  });
});
