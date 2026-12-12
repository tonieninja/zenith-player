import { describe, expect, it, vi } from 'vitest';
import type { Section } from '../api/youtube';
import { isLocalTrackId, isYouTubeVideoId } from '../utils/covers';

const invoke =
  vi.fn<(cmd: string, args: { offset: number; limit: number }) => Promise<unknown[]>>();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...a: [string, { offset: number; limit: number }]) => invoke(...a),
}));
const { loadLocalLibrary } = await import('../api/localLibrary');

describe('local library', () => {
  it('tells files on disk from YouTube ids', () => {
    expect(isLocalTrackId('aB3_-xYz09L')).toBe(true);
    expect(isYouTubeVideoId('aB3_-xYz09L')).toBe(false);
    for (const yt of ['dQw4w9WgXcQ', 'HyHNuVaZJ-k', 'StZcUAPRRac']) {
      expect(isLocalTrackId(yt)).toBe(false);
      expect(isYouTubeVideoId(yt)).toBe(true);
    }
  });

  it('shows the first files before the rest is read', async () => {
    const disk = Array.from({ length: 5300 }, (_, i) => ({
      id: `${String(i).padStart(10, '0')}L`,
      title: `Song ${i}`,
      artist: 'Band',
      album: i ? 'LP' : null,
      duration: i ? null : 201.6,
    }));
    invoke.mockImplementation(async (_cmd, { offset, limit }) =>
      disk.slice(offset, offset + limit)
    );
    const steps: [number, boolean][] = [];
    let last: Section[] = [];
    await loadLocalLibrary('Files', (s, done) => {
      steps.push([s[0].items.length, done]);
      last = s;
      return true;
    });
    expect(steps).toEqual([
      [200, false],
      [5200, false],
      [5300, true],
    ]);
    expect(last[0].title).toBe('Files');
    expect(new Set(last[0].items.map((t) => t.id)).size).toBe(5300);
    expect(last[0].items[0]).toEqual({
      id: '0000000000L',
      type: 'track',
      title: 'Song 0',
      artist: 'Band',
      cover: '',
      durationSec: 202,
    });
    expect(last[0].items[1].album).toBe('LP');

    // po wyjściu z widoku nie czyta dalej
    invoke.mockClear();
    await loadLocalLibrary('Files', () => false);
    expect(invoke).toHaveBeenCalledTimes(1);

    invoke.mockResolvedValue([]);
    const show = vi.fn(() => true);
    await loadLocalLibrary('Files', show);
    expect(show).toHaveBeenCalledExactlyOnceWith([], true);
  });
});
