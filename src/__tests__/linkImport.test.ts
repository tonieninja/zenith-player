import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invoke(...a) }));
const canRead = vi.fn();
const full = vi.fn();
vi.mock('../api/spotify', () => ({
  canReadSpotifyPlaylists: () => canRead(),
  spotifyPlaylistTracks: (...a: unknown[]) => full(...a),
}));

import { isTrackListText, parseTrackList, readPlaylistLink } from '../api/linkImport';

const tr = (n: number) => ({ title: `T${n}`, artist: 'A', durationSec: 100 });

describe('import from a link or a pasted list', () => {
  beforeEach(() => {
    invoke.mockReset();
    canRead.mockReset();
    full.mockReset();
  });

  it('tells links from pasted song lists', () => {
    expect(isTrackListText('https://open.spotify.com/playlist/abc?si=1')).toBe(false);
    expect(isTrackListText('  deezer.com/pl/playlist/123 ')).toBe(false);
    expect(isTrackListText('spotify:playlist:37i9dQZF1DXcBWIGoYBM5M')).toBe(false);
    expect(isTrackListText('Band - Song')).toBe(true);
    expect(isTrackListText('https://a.com/x\nhttps://b.com/y')).toBe(true);
  });

  it('reads artist and title from each line and drops numbers and times', () => {
    expect(
      parseTrackList('1. Band – First Song 3:21\n\n02) Solo - Part - Two\nJust A Title\t\n')
    ).toEqual([
      { artist: 'Band', title: 'First Song', durationSec: null },
      { artist: 'Solo', title: 'Part - Two', durationSec: null },
      { artist: '', title: 'Just A Title', durationSec: null },
    ]);
  });

  it('keeps a number that belongs to the artist name', () => {
    expect(parseTrackList('50 Cent - In Da Club\n21 Savage - A Lot\n1. Band - Song')).toEqual([
      { artist: '50 Cent', title: 'In Da Club', durationSec: null },
      { artist: '21 Savage', title: 'A Lot', durationSec: null },
      { artist: 'Band', title: 'Song', durationSec: null },
    ]);
    expect(parseTrackList('50 Cent - In Da Club')[0].artist).toBe('50 Cent');
    expect(parseTrackList('1 50 Cent - In Da Club\n2 21 Savage - A Lot')).toEqual([
      { artist: '50 Cent', title: 'In Da Club', durationSec: null },
      { artist: '21 Savage', title: 'A Lot', durationSec: null },
    ]);
    expect(parseTrackList('3\tBand - Song')[0].artist).toBe('Band');
  });

  it('fills a cut Spotify playlist from the connected account', async () => {
    const embed = Array.from({ length: 100 }, (_, i) => tr(i));
    invoke.mockResolvedValue({ service: 'spotify', id: 'x', tracks: embed, partial: true });
    canRead.mockReturnValue(true);
    full.mockResolvedValue(Array.from({ length: 140 }, (_, i) => tr(i)));
    const l = await readPlaylistLink('https://open.spotify.com/playlist/x');
    expect(l.tracks).toHaveLength(140);
    expect(l.partial).toBe(false);
    expect(full).toHaveBeenCalledWith('x');

    full.mockRejectedValue(new Error('403'));
    const kept = await readPlaylistLink('https://open.spotify.com/playlist/x');
    expect(kept.tracks).toHaveLength(100);
    expect(kept.partial).toBe(true);

    canRead.mockReturnValue(false);
    full.mockClear();
    await readPlaylistLink('https://open.spotify.com/playlist/x');
    expect(full).not.toHaveBeenCalled();
  });
});
