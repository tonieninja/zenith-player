import { describe, expect, it, vi } from 'vitest';
import type { Section, Track } from '../api/youtube';

vi.mock('@tauri-apps/api/event', () => ({ emit: async () => undefined }));
const {
  filterSections,
  filtersChanged,
  filtersSnapshot,
  hideTrack,
  isHidden,
  trackFilter,
  unhideTrack,
} = await import('../plugins/hiddenTracks');
const { saveBlocked } = await import('../plugins/blockArtists');

const song = (id: string, artist = 'Someone'): Track => ({
  id,
  type: 'track',
  title: id,
  artist,
  cover: '',
});
const ids = (s: Section[]) => s.map((x) => x.items.map((i) => i.id));

describe('hidden songs and blocked artists in lists', () => {
  it('hides a song in one playlist or everywhere, and blocked artists only while blocking is on', () => {
    const list: Track = { id: 'PLmix', type: 'playlist', title: 'Mix', artist: '', cover: '' };
    hideTrack(song('aaaaaaaaaaa'), list);
    hideTrack(song('bbbbbbbbbbb'));
    expect(isHidden('aaaaaaaaaaa', 'PLmix')).toBe(true);
    expect(isHidden('aaaaaaaaaaa', 'PLother')).toBe(false);
    expect(isHidden('bbbbbbbbbbb', 'PLother')).toBe(true);

    saveBlocked(['Blocked Band']);
    filtersChanged();
    const f = filtersSnapshot();
    const off = { block: false, explicit: false };
    const sections: Section[] = [
      {
        title: 'Shelf',
        items: [song('aaaaaaaaaaa'), song('bbbbbbbbbbb'), song('ccccccccccc', 'Blocked Band')],
      },
      { title: 'Gone', items: [song('bbbbbbbbbbb')] },
    ];
    expect(ids(filterSections(sections, trackFilter(f, off)))).toEqual([
      ['aaaaaaaaaaa', 'ccccccccccc'],
    ]);
    expect(ids(filterSections(sections, trackFilter(f, { ...off, block: true })))).toEqual([
      ['aaaaaaaaaaa'],
    ]);
    expect(sections[0].items.filter(trackFilter(f, off, 'PLmix')).map((i) => i.id)).toEqual([
      'ccccccccccc',
    ]);

    for (const h of filtersSnapshot().hidden) unhideTrack(h);
    saveBlocked([]);
    filtersChanged();
    expect(isHidden('bbbbbbbbbbb')).toBe(false);
    expect(filtersSnapshot().hidden).toEqual([]);
  });
});
