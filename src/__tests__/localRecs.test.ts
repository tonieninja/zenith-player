import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Track } from '../api/youtube';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
const radio = vi.fn();
const search = vi.fn();
vi.mock('../api/youtube', () => ({
  getRadioTracks: (...a: unknown[]) => radio(...a),
  searchFilterPage: (...a: unknown[]) => search(...a),
  VIDEOS_PARAMS: 'videos',
}));

import { getLocalRecs, interleave } from '../api/localRecs';

const tr = (id: string, artist: string, type: Track['type'] = 'track'): Track => ({
  id,
  type,
  title: id,
  artist,
  cover: '',
});

describe('local recommendations', () => {
  beforeEach(() => {
    invoke.mockReset();
    radio.mockReset();
    search.mockReset();
  });

  it('takes one from each list in turn and drops repeats', () => {
    const a = [tr('a1', 'A'), tr('a2', 'A'), tr('x', 'A')];
    const b = [tr('b1', 'B'), tr('x', 'B')];
    expect(interleave([a, b], 10).map((t) => t.id)).toEqual(['a1', 'b1', 'a2', 'x']);
    expect(interleave([a, b], 3)).toHaveLength(3);
  });

  it('stays silent until there is enough history', async () => {
    invoke.mockResolvedValueOnce({ plays: 3, seeds: ['aaaaaaaaaaA'], artists: ['Band'] });
    expect(await getLocalRecs('en')).toEqual([]);
    expect(radio).not.toHaveBeenCalled();
  });

  it('builds songs, albums and videos from seeds and favourite artists', async () => {
    invoke.mockImplementation(async (cmd: string, args?: { candidates: { id: string }[] }) => {
      if (cmd === 'taste_profile') return { plays: 40, seeds: ['seed0000000'], artists: ['Band'] };
      // Rust odrzuca utwór już słuchany
      return args!.candidates.map((c) => c.id).filter((id) => id !== 'heard000000');
    });
    radio.mockResolvedValue([tr('new00000000', 'Other'), tr('heard000000', 'Band')]);
    search.mockImplementation(async (_q: string, params: string) => ({
      items: params.includes('IY')
        ? [tr('MPREb_1', 'Band • 2020', 'album'), tr('MPREb_2', 'Someone else • 2021', 'album')]
        : [tr('video000000', 'Band'), tr('cover000000', 'Tribute act')],
      next: null,
    }));
    const [songs, albums, videos] = await getLocalRecs('en');
    expect(songs.items.map((t) => t.id)).toEqual(['new00000000']);
    expect(albums.items.map((t) => t.id)).toEqual(['MPREb_1']);
    expect(videos.items.map((t) => t.id)).toEqual(['video000000']);
  });
});
