import { describe, expect, it, vi } from 'vitest';
import './languages';

const invokeMock = vi.fn(async (..._a: unknown[]): Promise<unknown> => '');
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...a: unknown[]) => invokeMock(...a) }));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
}));
vi.mock('@tauri-apps/plugin-http', () => ({ fetch: vi.fn() }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn() }));

import {
  classifyPlaylist,
  detailActions,
  filterAndSort,
  loadPlaylistDetails,
  moveAction,
  parseTrackCount,
  toCsv,
  type PlaylistEntry,
  type PlaylistSummary,
  markOwned,
  preserveOwned,
} from '../api/playlistManager';
import { reorder } from '../utils/reorder';
import {
  normalizeTitle,
  pickBest,
  pkceChallenge,
  randomVerifier,
  scoreMatch,
  splitArtists,
} from '../api/spotify';
import { similarity } from '../utils/similar';

const entry = (n: number): PlaylistEntry => ({
  videoId: `vid${n}`.padEnd(11, 'x'),
  setVideoId: `set${n}`,
  title: `T${n}`,
  artist: 'A',
  album: '',
  durationSec: 180,
  cover: '',
});

describe('playlist manager data', () => {
  it('pages playlist details through the backend until the token repeats', async () => {
    const head = { title: 'Mine', description: '', privacy: 'PRIVATE', owned: true };
    const first = { ...head, entries: [entry(1)], next: 'T1' };
    const later = { ...head, owned: false, entries: [entry(2)], next: 'T1' };
    invokeMock.mockImplementation(async (_cmd, args) =>
      (args as { continuation: string | null }).continuation ? later : first
    );
    const partial = vi.fn();
    const got = await loadPlaylistDetails('PLmine', 'en', 60, partial);
    expect(got).toEqual({ ...head, entries: [entry(1), entry(2)] });
    expect(invokeMock).toHaveBeenNthCalledWith(1, 'ytm_playlist_details', {
      lang: 'en',
      browseId: 'VLPLmine',
      continuation: null,
    });
    expect(invokeMock).toHaveBeenNthCalledWith(2, 'ytm_playlist_details', {
      lang: 'en',
      browseId: null,
      continuation: 'T1',
    });
    expect(invokeMock).toHaveBeenCalledTimes(2);
    expect(partial).toHaveBeenCalledTimes(2);
    invokeMock.mockReset();
    invokeMock.mockResolvedValue('');
  });

  it('parses track counts in both languages', () => {
    expect(parseTrackCount('tonieninja • 28 tracks')).toBe(28);
    expect(parseTrackCount('Playlista • 1,204 utworów')).toBe(1204);
    expect(parseTrackCount('1 mld wyświetleń • 182 pozycje • 13 godzin')).toBe(182);
    expect(parseTrackCount('1 Mrd. Aufrufe • 1.182 Titel • 13 Stunden')).toBe(1182);
    expect(parseTrackCount('182 pistas • 13 horas')).toBe(182);
    expect(parseTrackCount('1 Md de vues • 182 titres')).toBe(182);
    expect(parseTrackCount('182 tracce • 13 ore')).toBe(182);
    expect(parseTrackCount('1 bi de visualizações • 182 itens')).toBe(182);
    expect(parseTrackCount('Auto playlist')).toBeNull();
  });

  it('sorts out whose playlist is whose', () => {
    expect(
      classifyPlaylist({ id: 'VLLM', title: 'Liked Music', artist: 'Auto playlist' }, 'me')
    ).toBe('liked');
    expect(
      classifyPlaylist(
        { id: 'VLRDTMAK5uy', title: 'Supermix', artist: 'Mix • YouTube Music' },
        'me'
      )
    ).toBe('generated');
    expect(
      classifyPlaylist(
        { id: 'VLPL1', title: 'Gym', artist: 'tonieninja • 28 tracks' },
        'tonieninja'
      )
    ).toBe('own');
    expect(
      classifyPlaylist(
        { id: 'VLPL2', title: 'Someone', artist: 'DJ Bob • 10 tracks' },
        'tonieninja'
      )
    ).toBe('saved');
  });

  it('filters and sorts the list', () => {
    const base = { subtitle: '', cover: '', editable: false } as const;
    const list: PlaylistSummary[] = [
      { ...base, id: '1', title: 'Zebra', count: 3, kind: 'own' },
      { ...base, id: '2', title: 'apple', count: 30, kind: 'saved' },
      { ...base, id: '3', title: 'Mango', count: null, kind: 'own' },
    ];
    expect(filterAndSort(list, '', 'title').map((p) => p.id)).toEqual(['2', '3', '1']);
    expect(filterAndSort(list, '', 'count').map((p) => p.id)).toEqual(['2', '1', '3']);
    expect(filterAndSort(list, 'an', 'default', ['own']).map((p) => p.id)).toEqual(['3']);
  });

  it('builds the right move action for drag and drop', () => {
    const list = [entry(0), entry(1), entry(2), entry(3)];
    expect(moveAction(list, 0, 2)).toEqual({
      action: 'ACTION_MOVE_VIDEO_BEFORE',
      setVideoId: 'set0',
      movedSetVideoIdSuccessor: 'set3',
    });
    expect(moveAction(list, 3, 0)).toEqual({
      action: 'ACTION_MOVE_VIDEO_BEFORE',
      setVideoId: 'set3',
      movedSetVideoIdSuccessor: 'set0',
    });
    expect(moveAction(list, 1, 3)).toEqual({
      action: 'ACTION_MOVE_VIDEO_BEFORE',
      setVideoId: 'set1',
    });
    expect(moveAction(list, 2, 2)).toBeNull();
    expect(reorder(list, 0, 2).map((e) => e.setVideoId)).toEqual(['set1', 'set2', 'set0', 'set3']);
  });

  it('maps detail edits to edit_playlist actions', () => {
    expect(detailActions({ title: ' New ', description: 'd', privacy: 'UNLISTED' })).toEqual([
      { action: 'ACTION_SET_PLAYLIST_NAME', playlistName: 'New' },
      { action: 'ACTION_SET_PLAYLIST_DESCRIPTION', playlistDescription: 'd' },
      { action: 'ACTION_SET_PLAYLIST_PRIVACY', playlistPrivacy: 'UNLISTED' },
    ]);
    expect(() => detailActions({ title: '  ' })).toThrow();
  });

  it('quotes csv cells that need it', () => {
    const csv = toCsv('Mix', [{ ...entry(1), title: 'Hello, "world"', artist: 'A' }]);
    expect(csv.split('\n')[2]).toBe(
      '"Hello, ""world""",A,,180,https://music.youtube.com/watch?v=vid1xxxxxxx'
    );
  });

  it('keeps titles that start like a formula as plain text in a spreadsheet', () => {
    const csv = toCsv('Mix\n=1+1', [
      { ...entry(1), title: '=HYPERLINK("http://x","y")', artist: '@me', album: '-1' },
    ]);
    const lines = csv.split('\n');
    expect(lines[0]).toBe('# Mix =1+1');
    expect(lines[2]).toBe(
      `"'=HYPERLINK(""http://x"",""y"")",'@me,'-1,180,https://music.youtube.com/watch?v=vid1xxxxxxx`
    );
  });
});

describe('spotify matching', () => {
  it('cleans titles and artists', () => {
    expect(normalizeTitle('Numb (Official Music Video)')).toBe('numb');
    expect(normalizeTitle('Tamagotchi (Remix) (feat. Dawid Podsiadło)')).toBe('tamagotchi remix');
    expect(splitArtists('Taco Hemingway & Rumak • Umowa')).toEqual([
      'taco hemingway',
      'rumak',
      'umowa',
    ]);
    expect(similarity('abc', 'abc')).toBe(1);
    expect(similarity('abc', 'xyz')).toBe(0);
  });

  it('picks the right candidate and rejects bad ones', () => {
    const e = { ...entry(1), title: 'Marmur', artist: 'Taco Hemingway', durationSec: 200 };
    const good = {
      uri: 'spotify:track:good',
      name: 'Marmur',
      artists: ['Taco Hemingway'],
      durationMs: 201000,
    };
    const cover = {
      uri: 'spotify:track:cover',
      name: 'Marmur - Cover',
      artists: ['Somebody'],
      durationMs: 150000,
    };
    const other = {
      uri: 'spotify:track:x',
      name: 'Totally Different',
      artists: ['Nobody'],
      durationMs: 100000,
    };
    expect(scoreMatch(e, good)).toBeGreaterThan(scoreMatch(e, cover));
    expect(pickBest(e, [cover, good, other])?.c.uri).toBe('spotify:track:good');
    expect(pickBest(e, [other])).toBeNull();
  });

  it('makes a valid PKCE pair', async () => {
    const v = randomVerifier();
    expect(v).toMatch(/^[A-Za-z0-9\-._~]{64}$/);
    expect(await pkceChallenge('dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk')).toBe(
      'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM'
    );
  });
});

describe('ownership', () => {
  it('flips a saved summary to editable once we know it is ours', () => {
    const list = [
      {
        id: 'VLPLabc',
        title: 'mine',
        subtitle: '',
        cover: '',
        count: 3,
        kind: 'saved' as const,
        editable: false,
      },
      {
        id: 'VLLM',
        title: 'Liked',
        subtitle: '',
        cover: '',
        count: 3,
        kind: 'liked' as const,
        editable: false,
      },
    ];
    const out = markOwned(list, 'PLabc');
    expect(out[0]).toMatchObject({ kind: 'own', editable: true });
    expect(markOwned(list, 'LM')[1].editable).toBe(false);
  });

  it('keeps previously probed Mine flags when a refresh reclassifies them as Saved', () => {
    const prev: PlaylistSummary[] = [
      {
        id: 'VLPLmine',
        title: 'Workout',
        subtitle: '12 tracks',
        cover: '',
        count: 12,
        kind: 'own',
        editable: true,
      },
      {
        id: 'VLPLsaved',
        title: 'Someone else',
        subtitle: '',
        cover: '',
        count: 3,
        kind: 'saved',
        editable: false,
      },
    ];
    const fresh: PlaylistSummary[] = prev.map((p) => ({
      ...p,
      kind: 'saved' as const,
      editable: false,
    }));
    const out = preserveOwned(fresh, prev, ['VLPLnew']);
    expect(out[0]).toMatchObject({ id: 'VLPLmine', kind: 'own', editable: true });
    expect(out[1]).toMatchObject({ id: 'VLPLsaved', kind: 'saved', editable: false });
  });
});

describe('tracksLabel', () => {
  it('picks the right plural form', async () => {
    const { tracksLabel } = await import('../utils/playlists');
    const { translations } = await import('../i18n');
    expect(tracksLabel(1, translations.en)).toBe('1 track');
    expect(tracksLabel(3, translations.en)).toBe('3 tracks');
    expect(tracksLabel(1, translations.pl)).toBe('1 utwór');
    expect(tracksLabel(3, translations.pl)).toBe('3 utwory');
    expect(tracksLabel(12, translations.pl)).toBe('12 utworów');
    expect(tracksLabel(22, translations.pl)).toBe('22 utwory');
  });
});

describe('fmtTotal', () => {
  it('carries rounded minutes into the hour instead of showing 60 min', async () => {
    const { fmtTotal } = await import('../utils/playlists');
    expect(fmtTotal(7170)).toBe('2 h 0 min');
    expect(fmtTotal(3570)).toBe('1 h 0 min');
    expect(fmtTotal(3725)).toBe('1 h 2 min');
    expect(fmtTotal(125)).toBe('2 min');
  });
});
