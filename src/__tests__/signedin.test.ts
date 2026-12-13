import { beforeEach, describe, expect, it, vi } from 'vitest';

// rozkład stron playlist i kolejek radia sprawdzają testy w src-tauri/src/innertube/tests.rs
const invokeMock = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: unknown) => invokeMock(cmd, args),
}));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
}));

import type { Track } from '../api/youtube';
import {
  addToPlaylist,
  AlreadyInPlaylistError,
  applyPlaylistOverrides,
  getRadioTracks,
  invalidateLibraryCache,
  isGeneratedMixId,
  loadPlaylistItems,
  playlistBrowseCandidates,
  rememberPlaylistDeleted,
  rememberPlaylistRenamed,
  pickSongTwins,
  pickVideoTwin,
  VIDEOS_PARAMS,
  findOtherVersions,
  searchSongsStrict,
  SessionExpiredError,
  toPlaylistBrowseId,
} from '../api/youtube';
import {
  addMissingTracks,
  addTracks,
  changeCover,
  inviteLink,
  joinPlaylist,
  removeEntries,
  removeTracks,
} from '../api/playlistManager';
import { translations } from '../i18n';
import { loadPersistedQueue, savePersistedQueue } from '../plugins/queuePersist';

type Args = Record<string, unknown>;
const track = (id: string, artist = 'Artist'): Track => ({
  id,
  type: 'track',
  title: id,
  artist,
  cover: '',
});
const page = (tracks: Track[], next: string | null = null, albumArtist = '') => ({
  tracks,
  next,
  empty: false,
  albumArtist,
});
const ids = (n: number, from = 0) =>
  Array.from({ length: n }, (_, i) => `mix${String(i + from).padStart(8, '0')}`);
const route = (handler: (cmd: string, args: Args) => unknown) =>
  invokeMock.mockImplementation(async (cmd: string, args: Args = {}) => handler(cmd, args));
const calls = (cmd: string) =>
  invokeMock.mock.calls.filter(([c]) => c === cmd).map(([, a]) => a as Args);
const editsOf = () => calls('ytm_action').filter((a) => a.endpoint === 'browse/edit_playlist');

beforeEach(() => {
  invokeMock.mockReset();
  invalidateLibraryCache();
});

describe('playlist content', () => {
  it('tells an empty playlist from a failed request', async () => {
    route(() => ({ ...page([]), empty: true }));
    expect(await loadPlaylistItems('VLPLempty', 'en')).toEqual({ items: [], status: 'empty' });
    route(() => Promise.reject('playlist HTTP 500'));
    expect((await loadPlaylistItems('VLPLx', 'en')).status).toBe('failed');
  });

  it('gives tracks without an artist the album artist from the header', async () => {
    const various = translations.en.variousArtists;
    route(() => page([track('aaaaaaaaaaa', various), track('bbbbbbbbbbb')], null, 'Ado'));
    const res = await loadPlaylistItems('MPREb_album', 'en');
    expect(res.items.map((t) => t.artist)).toEqual(['Ado', 'Artist']);
    expect(calls('ytm_playlist_page')[0]).toMatchObject({ browseId: 'MPREb_album' });
  });

  it('browses generated mix / supermix ids as VLRD..., never the bare RD id', () => {
    expect(isGeneratedMixId('VLRDTMAK5uyEnergy')).toBe(true);
    expect(isGeneratedMixId('RDTMAK5uyEnergy')).toBe(true);
    expect(isGeneratedMixId('VLPLabc')).toBe(false);
    expect(toPlaylistBrowseId('RDTMAK5uyEnergy')).toBe('VLRDTMAK5uyEnergy');
    expect(toPlaylistBrowseId('VLRDTMAK5uyEnergy')).toBe('VLRDTMAK5uyEnergy');
    expect(toPlaylistBrowseId('PLabc')).toBe('VLPLabc');
    expect(playlistBrowseCandidates('VLRDTMAK5uyEnergy')).toEqual(['VLRDTMAK5uyEnergy']);
    expect(playlistBrowseCandidates('RDTMAK5uyEnergy')).toEqual(['VLRDTMAK5uyEnergy']);
  });

  it('loads a supermix from VLRD... and stops when the next pages only repeat', async () => {
    const first = ids(100);
    route((_cmd, args) =>
      args.continuation
        ? page(
            first.slice(0, 50).map((id) => track(id)),
            'cN'
          )
        : page(
            first.map((id) => track(id)),
            'c1'
          )
    );
    const pages: number[] = [];
    const res = await loadPlaylistItems('VLRDTMAK5uyEnergy', 'en', (items) =>
      pages.push(items.length)
    );
    expect(res.status).toBe('ok');
    expect(res.items).toHaveLength(100);
    expect(pages[0]).toBe(100);
    const sent = calls('ytm_playlist_page');
    expect(sent.map((a) => a.browseId)).toEqual(['VLRDTMAK5uyEnergy', null]);
    expect(sent[1].continuation).toBe('c1');
  });

  it('caps a generated mix at a few continuation pages', async () => {
    let n = 0;
    route((_cmd, args) => {
      if (!args.continuation)
        return page(
          ids(100).map((id) => track(id)),
          'c'
        );
      n += 1;
      return page(
        ids(100, n * 100).map((id) => track(id)),
        `c${n}`
      );
    });
    const res = await loadPlaylistItems('RDTMAK5uyEnergy', 'en');
    expect(res.items).toHaveLength(300);
    expect(n).toBe(2);
  });

  it('keeps the first page when a later page fails', async () => {
    route((_cmd, args) =>
      args.continuation ? Promise.reject('timed out') : page([track('aaaaaaaaaaa')], 'c')
    );
    const res = await loadPlaylistItems('VLPLlong', 'en');
    expect(res.status).toBe('ok');
    expect(res.items.map((t) => t.id)).toEqual(['aaaaaaaaaaa']);
  });

  it('falls back to the watch queue for a radio mix without a browse page', async () => {
    route((cmd) =>
      cmd === 'ytm_next_queue'
        ? { tracks: [track('ZP69PLBqFUo', 'Some Artist')], chips: [] }
        : Promise.reject('playlist without contents')
    );
    const res = await loadPlaylistItems('RDAMVMZP69PLBqFUo', 'en');
    expect(res).toEqual({ items: [track('ZP69PLBqFUo', 'Some Artist')], status: 'ok' });
    expect(calls('ytm_next_queue')[0]).toMatchObject({
      playlistId: 'RDAMVMZP69PLBqFUo',
      videoId: null,
      params: null,
    });
  });
});

describe('add to playlist', () => {
  const target = () =>
    route((cmd) => (cmd === 'ytm_action' ? null : page([track('aaaaaaaaaaa', 'Mine')])));

  it('refuses a duplicate and does not call edit_playlist', async () => {
    target();
    await expect(addToPlaylist('PLxyz', 'aaaaaaaaaaa', 'en')).rejects.toBeInstanceOf(
      AlreadyInPlaylistError
    );
    expect(editsOf()).toHaveLength(0);
    expect(calls('ytm_playlist_page')[0]).toMatchObject({ browseId: 'VLPLxyz' });
  });

  it('adds a new track, and a duplicate when asked to', async () => {
    target();
    await addToPlaylist('PLxyz', 'ddddddddddd', 'en');
    await addToPlaylist('PLxyz', 'aaaaaaaaaaa', 'en', { allowDuplicate: true });
    const edits = editsOf();
    expect(edits).toHaveLength(2);
    expect(edits[0].body).toEqual({
      playlistId: 'PLxyz',
      actions: [{ action: 'ACTION_ADD_VIDEO', addedVideoId: 'ddddddddddd' }],
    });
    expect(JSON.stringify(edits[1].body)).toContain('DEDUPE_OPTION_SKIP');
  });

  it('sends only tracks the target does not have yet', async () => {
    route((cmd) =>
      cmd === 'ytm_action'
        ? null
        : {
            title: 'Mine',
            description: '',
            privacy: 'PRIVATE',
            owned: true,
            next: null,
            entries: [{ videoId: 'aaaaaaaaaaa' }],
          }
    );
    expect(
      await addMissingTracks('PLxyz', ['aaaaaaaaaaa', 'bbbbbbbbbbb', 'bbbbbbbbbbb'], 'en')
    ).toBe(1);
    expect(await addMissingTracks('PLxyz', ['aaaaaaaaaaa'], 'en')).toBe(0);
    const edits = editsOf();
    expect(edits).toHaveLength(1);
    expect(edits[0].body).toEqual({
      playlistId: 'PLxyz',
      actions: [{ action: 'ACTION_ADD_VIDEO', addedVideoId: 'bbbbbbbbbbb' }],
    });
  });

  it('opens a private playlist before inviting, and joins with the token from a link', async () => {
    route(() => 'https://music.youtube.com/playlist?list=PLxyz&jct=tok');
    expect(await inviteLink('VLPLxyz', true, 'en')).toContain('jct=tok');
    await inviteLink('PLxyz', false, 'en');
    await joinPlaylist('PLabc', 'tok', 'en');
    expect(editsOf().map((e) => (e.body as { actions: unknown[] }).actions[0])).toEqual([
      { action: 'ACTION_SET_PLAYLIST_PRIVACY', playlistPrivacy: 'UNLISTED' },
      { action: 'ACTION_CREATE_COLLABORATION_INVITE_LINK' },
      { action: 'ACTION_CREATE_COLLABORATION_INVITE_LINK' },
      { action: 'ACTION_JOIN_COLLABORATION', joinCollaborationToken: 'tok' },
    ]);
    route(() => null);
    await expect(inviteLink('PLxyz', false, 'en')).rejects.toThrow('no invite link');
  });

  it('sets a cover only on a playlist of your own', async () => {
    route(() => 'https://cover');
    expect(await changeCover('VLPLxyz', false, 'en')).toBe('https://cover');
    expect(calls('playlist_cover')).toEqual([{ id: 'PLxyz', remove: false, lang: 'en' }]);
    await expect(changeCover('LM', true, 'en')).rejects.toThrow('not editable');
    route(() => Promise.reject(new Error('session expired')));
    await expect(changeCover('PLxyz', true, 'en')).rejects.toBeInstanceOf(SessionExpiredError);
  });

  const sizes = () =>
    editsOf().map((e) => (e.body as unknown as { actions: unknown[] }).actions.length);

  it('adds a long list in batches of 100', async () => {
    route(() => null);
    await addTracks(
      'PLxyz',
      Array.from({ length: 230 }, (_, i) => `v${i}`),
      'en'
    );
    expect(sizes()).toEqual([100, 100, 30]);
    expect(JSON.stringify(editsOf()[2].body)).toContain('"v229"');
  });

  it('reports the batches that were removed before one failed', async () => {
    const list = Array.from({ length: 230 }, (_, i) => ({
      videoId: `v${i}`,
      setVideoId: i === 0 ? null : `s${i}`,
      title: '',
      artist: '',
      album: '',
      durationSec: null,
      cover: '',
    }));
    route(() => (editsOf().length > 1 ? Promise.reject('HTTP 500') : null));
    const removed = await removeEntries('PLxyz', list, 'en');
    expect(removed.map((e) => e.videoId)).toEqual(list.slice(1, 101).map((e) => e.videoId));
    expect(sizes()).toEqual([100, 100]);
    route(() => Promise.reject('HTTP 500'));
    await expect(removeEntries('PLxyz', list, 'en')).rejects.toThrow('HTTP 500');
  });
});

describe('remove from playlist', () => {
  const entry = (videoId: string, setVideoId: string) => ({ videoId, setVideoId, title: videoId });
  const pages = (cmd: string, a: { continuation?: string | null }) =>
    cmd !== 'ytm_playlist_details'
      ? null
      : a.continuation
        ? { entries: [entry('bbbbbbbbbbb', 's2'), entry('bbbbbbbbbbb', 's3')], next: 'P3' }
        : { title: 'L', entries: [entry('aaaaaaaaaaa', 's1')], next: 'P2' };

  it('takes the first copy of the song and stops paging once it is found', async () => {
    route(pages);
    expect(await removeTracks('PLxyz', ['bbbbbbbbbbb'], 'en')).toEqual(['bbbbbbbbbbb']);
    expect(calls('ytm_playlist_details')).toHaveLength(2);
    expect(editsOf().map((e) => e.body)).toEqual([
      {
        playlistId: 'PLxyz',
        actions: [
          { action: 'ACTION_REMOVE_VIDEO', setVideoId: 's2', removedVideoId: 'bbbbbbbbbbb' },
        ],
      },
    ]);
  });

  it('takes as many copies as were picked', async () => {
    route(pages);
    const picked = ['bbbbbbbbbbb', 'aaaaaaaaaaa', 'bbbbbbbbbbb'];
    expect(await removeTracks('PLxyz', picked, 'en')).toEqual([
      'aaaaaaaaaaa',
      'bbbbbbbbbbb',
      'bbbbbbbbbbb',
    ]);
    expect(editsOf()).toHaveLength(1);
  });

  it('says no when the song is not on the list anymore', async () => {
    route((cmd, a) => (cmd === 'ytm_playlist_details' ? { ...pages(cmd, a), next: null } : null));
    expect(await removeTracks('PLxyz', ['ccccccccccc'], 'en')).toEqual([]);
    expect(editsOf()).toHaveLength(0);
  });
});

describe('import search', () => {
  it('fails loudly on a rate limit instead of returning no songs', async () => {
    route(() => Promise.reject('search HTTP 429'));
    await expect(searchSongsStrict('Hello Adele', 'en')).rejects.toThrow(/429/);
    expect(calls('ytm_search')).toHaveLength(1);
  });
});

describe('radio', () => {
  it('drops the seed unless asked to keep it', async () => {
    route(() => ({ tracks: [track('aaaaaaaaaaa'), track('ccccccccccc')], chips: [] }));
    const plain = await getRadioTracks('aaaaaaaaaaa', 'en');
    const kept = await getRadioTracks('aaaaaaaaaaa', 'en', true);
    expect(plain.map((t) => t.id)).toEqual(['ccccccccccc']);
    expect(kept.map((t) => t.id)).toEqual(['aaaaaaaaaaa', 'ccccccccccc']);
  });
});

describe('playlist overrides', () => {
  it('hides deleted and renames renamed playlists for a while', () => {
    const now = 1_000_000;
    rememberPlaylistDeleted('VLPLgone', now);
    rememberPlaylistRenamed('PLren', 'New name', now);
    const list = [
      { id: 'VLPLgone', title: 'Gone' },
      { id: 'VLPLren', title: 'Old' },
      { id: 'VLPLkeep', title: 'Keep' },
    ];
    expect(applyPlaylistOverrides(list, now + 1000).map((p) => p.title)).toEqual([
      'New name',
      'Keep',
    ]);
    expect(applyPlaylistOverrides(list, now + 11 * 60 * 1000)).toHaveLength(3);
  });
});

describe('queue persistence', () => {
  it('persists the playlist id behind "playing from"', () => {
    savePersistedQueue(
      [{ id: 'aaaaaaaaaaa', type: 'track', title: 't', artist: 'a', cover: '' }],
      0,
      'My list',
      0,
      false,
      'PLmine'
    );
    expect(loadPersistedQueue()?.playingFromId).toBe('PLmine');
  });
});

describe('song twin of an age-gated video', () => {
  const t = (id: string, title: string, artist: string) => ({
    id,
    type: 'track' as const,
    title,
    artist,
    cover: '',
  });

  it('finds the YouTube Music song behind a fan upload title', () => {
    const video = t(
      'qkO6iBwcoe4',
      "Rammstein - ''Pussy'' - (OFFICIAL VIDEO) -  [FIXED AUDIO]",
      'Eliass Kevrelis'
    );
    const found = [
      t('wyS_Kg5MvXI', 'Pussy', 'Rammstein'),
      t('xxxxxxxxxxx', 'Pussy Galore', 'Someone Else'),
    ];
    expect(pickSongTwins(video, found)).toEqual(['wyS_Kg5MvXI']);
  });

  it('finds the music video of a song, not a cover, a concert or a lyric video', () => {
    const song = t('4NRXx6U8ABQ', 'Blinding Lights', 'The Weeknd');
    const found = [
      t('gA6t10NbDns', 'The Weeknd - Blinding Lights (Lyrics)', 'The Vibe Guide'),
      t('HEv5WF09isI', 'The Weeknd - Blinding Lights (IMY2 Cover)', 'IMY2'),
      t('RSSOyuJw1zQ', 'Blinding Lights', 'Pablo Cepeda'),
      t('bbbbbbbbbbb', 'Blinding Lights (Live on Jimmy Kimmel)', 'The Weeknd'),
      t('ccccccccccc', 'Blinding Lights (Official Video)', 'The Weeknd'),
      t('17GxpgE-Fwo', 'Blinding Lights', 'The Weeknd'),
    ];
    expect(pickVideoTwin(song, found)?.id).toBe('17GxpgE-Fwo');
    expect(pickVideoTwin(song, found.slice(0, 5))?.id).toBe('ccccccccccc');
    expect(pickVideoTwin(song, found.slice(0, 4))).toBeUndefined();
    const concert = t('ddddddddddd', 'Alive (Live 2007)', 'Daft Punk');
    const clip = t('eeeeeeeeeee', 'Alive (Live 2007)', 'Daft Punk');
    expect(pickVideoTwin(concert, [clip])?.id).toBe('eeeeeeeeeee');
  });

  it('offers the song first and then its video when one of them is blocked', async () => {
    route((_, args) => {
      const ids = args.params === VIDEOS_PARAMS ? ['vid'] : ['one', 'two'];
      const items = ids.map((id) => t(id, 'Alive', 'Daft Punk'));
      return { sections: [{ title: '', items }], chips: [], next: null };
    });
    expect(await findOtherVersions(t('blocked', 'Alive', 'Daft Punk'), 'en')).toEqual([
      'one',
      'vid',
      'two',
    ]);
  });

  it('accepts a longer song title and either part order', () => {
    const lyrics = t('kDhhjD74C8M', 'GHOSTEMANE - Mercury (LYRICS)', 'Promo Sound');
    expect(pickSongTwins(lyrics, [t('4wvTEbsEOws', 'Mercury: Retrograde', 'Ghostemane')])).toEqual([
      '4wvTEbsEOws',
    ]);
    const swapped = t('Tq92D6wQ1mg', '[MMD] Adios - EVERGLOW [+Motion DL]', 'Projekt Melody');
    expect(pickSongTwins(swapped, [t('aaaaaaaaaaa', 'Adios', 'EVERGLOW')])).toEqual([
      'aaaaaaaaaaa',
    ]);
  });

  it('uses the uploader as the artist and skips other artists and itself', () => {
    const omv = t('p7FCgw_GlWc', 'Famous', 'Kanye West');
    const found = [
      t('p7FCgw_GlWc', 'Famous', 'Kanye West'),
      t('bbbbbbbbbbb', 'Famous', 'Charli XCX'),
      t('Lq2TmRzg19k', 'Famous', 'Kanye West, Rihanna'),
    ];
    expect(pickSongTwins(omv, found)).toEqual(['Lq2TmRzg19k']);
  });
});
