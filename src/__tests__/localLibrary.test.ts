import { describe, expect, it } from 'vitest';
import { localSections } from '../api/localLibrary';
import { isLocalTrackId, isYouTubeVideoId } from '../utils/covers';

describe('local library', () => {
  it('tells files on disk from YouTube ids', () => {
    expect(isLocalTrackId('aB3_-xYz09L')).toBe(true);
    expect(isYouTubeVideoId('aB3_-xYz09L')).toBe(false);
    for (const yt of ['dQw4w9WgXcQ', 'HyHNuVaZJ-k', 'StZcUAPRRac']) {
      expect(isLocalTrackId(yt)).toBe(false);
      expect(isYouTubeVideoId(yt)).toBe(true);
    }
  });

  it('turns scanned files into one playable list', () => {
    expect(localSections([], 'Files')).toEqual([]);
    const [sec] = localSections(
      [
        { id: 'aB3_-xYz09L', title: 'Song', artist: 'Band', album: null, duration: 201.6 },
        { id: 'cD3_-xYz09L', title: 'Other', artist: 'Band', album: 'LP', duration: null },
      ],
      'Files'
    );
    expect(sec.title).toBe('Files');
    expect(sec.items[0]).toEqual({
      id: 'aB3_-xYz09L',
      type: 'track',
      title: 'Song',
      artist: 'Band',
      cover: '',
      durationSec: 202,
    });
    expect(sec.items[1].album).toBe('LP');
  });
});
