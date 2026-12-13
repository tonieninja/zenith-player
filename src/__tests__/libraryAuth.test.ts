// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

// parsowanie odpowiedzi i nagłówki konta sprawdzają testy w src-tauri/src/innertube/tests.rs
const invokeMock = vi.fn();
vi.mock('@tauri-apps/api/core', () => ({
  invoke: (cmd: string, args?: unknown) => invokeMock(cmd, args),
}));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async () => {}),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async () => () => {}),
}));

import type { Section, Track } from '../api/youtube';
import {
  clearAuthCache,
  clearCaches,
  clearHomeBrowseCache,
  createPlaylist,
  extendLibrarySections,
  getAccountProfile,
  getHomeFeed,
  getLibrary,
  getUserPlaylists,
  invalidateLibraryCache,
  lastSessionCheckWasInconclusive,
  lastSessionCheckWasNetworkError,
  peekLibraryCache,
  SessionExpiredError,
  verifyYtmSession,
} from '../api/youtube';

type Args = Record<string, unknown>;
type Handler = (cmd: string, args: Args) => unknown;

// konto jest zalogowane, chyba że test powie inaczej
const answer = (handler: Handler, signedIn = true) =>
  invokeMock.mockImplementation(async (cmd: string, args: Args = {}) =>
    cmd === 'ytm_signed_in' ? signedIn : handler(cmd, args)
  );
const calls = (cmd: string) =>
  invokeMock.mock.calls.filter(([c]) => c === cmd).map(([, a]) => a as Args);

const item = (id: string, title: string, type: Track['type'] = 'playlist'): Track => ({
  id,
  type,
  title,
  artist: '',
  cover: '',
});
const page = (items: Track[], next: string | null = null, title = 'Section') => ({
  sections: [{ title, items }] as Section[],
  next,
  visitor: null,
  chips: [],
  header: null,
});

beforeEach(() => {
  invokeMock.mockReset();
  clearCaches();
  clearAuthCache();
});

describe('session check', () => {
  it('maps the backend session state to signed in and the retry flags', async () => {
    const cases: [string, boolean, boolean, boolean][] = [
      ['in', true, false, false],
      ['out', false, false, false],
      ['inconclusive', false, true, false],
      ['network', false, false, true],
    ];
    for (const [state, ok, inconclusive, network] of cases) {
      answer(() => state);
      expect(await verifyYtmSession('en')).toBe(ok);
      expect(lastSessionCheckWasInconclusive()).toBe(inconclusive);
      expect(lastSessionCheckWasNetworkError()).toBe(network);
    }
    expect(calls('ytm_session')[0]).toEqual({ lang: 'en' });
  });

  it('counts a failed call as a network error and skips the check without a session', async () => {
    answer(() => Promise.reject('boom'));
    expect(await verifyYtmSession('en')).toBe(false);
    expect(lastSessionCheckWasNetworkError()).toBe(true);
    clearAuthCache();
    invokeMock.mockReset();
    answer(() => 'in', false);
    expect(await verifyYtmSession('en')).toBe(false);
    expect(calls('ytm_session')).toHaveLength(0);
  });

  it('passes the account profile through and hides a failure', async () => {
    const profile = { name: 'Ada Lovelace', email: 'ada@example.com' };
    answer(() => profile);
    expect(await getAccountProfile('en')).toEqual(profile);
    answer(() => Promise.reject('x'));
    expect(await getAccountProfile('en')).toBeNull();
  });
});

describe('signed-in library', () => {
  it('asks the backend for the library page and returns its shelves', async () => {
    answer(() => page([item('VLPLaaa', 'Gym'), item('VLPLbbb', 'Sleepy')]));
    const sections = await getLibrary('playlists', 'en');
    expect(sections.flatMap((s) => s.items.map((i) => i.title))).toEqual(['Gym', 'Sleepy']);
    expect(calls('ytm_browse_page')[0]).toMatchObject({
      lang: 'en',
      browseId: 'FEmusic_liked_playlists',
      params: null,
      continuation: null,
    });
  });

  it('does not cache a library answer that lands after sign-out', async () => {
    let release: () => void = () => {};
    const gate = new Promise<void>((r) => (release = r));
    answer(async () => {
      await gate;
      return page([item('VLPLaaa', 'Private A')]);
    });
    const pending = getLibrary('playlists', 'en');
    await new Promise((r) => setTimeout(r, 0));
    clearCaches();
    release();
    await pending;
    expect(peekLibraryCache('playlists', 'en')).toBeNull();
  });

  it('follows library continuations, then extends the list in the background', async () => {
    const pages: Record<string, ReturnType<typeof page>> = {
      tok1: page([item('UCtwo', 'Second', 'artist')], 'tok2'),
      tok2: page([item('UCthree', 'Third', 'artist')]),
    };
    answer((_cmd, args) =>
      args.continuation
        ? pages[args.continuation as string]
        : page([item('UCone', 'First', 'artist')], 'tok1')
    );
    const sections = await getLibrary('artists', 'en');
    expect(sections.flatMap((s) => s.items).map((i) => i.title)).toEqual(['First', 'Second']);
    const filled = await extendLibrarySections('artists', 'en', sections);
    expect(filled.flatMap((s) => s.items).map((i) => i.title)).toEqual([
      'First',
      'Second',
      'Third',
    ]);
    const sent = calls('ytm_browse_page');
    expect(sent.map((a) => a.continuation)).toEqual([null, 'tok1', 'tok2']);
    expect(sent[1].browseId).toBeNull();
    expect(await extendLibrarySections('artists', 'en', filled)).toBe(filled);
  });

  it('reads past 1025 uploads, shows them as they come and gives them the album cover', async () => {
    const song = (n: number): Track => ({ ...item(`up${n}`, `Song ${n}`, 'track'), albumId: 'A' });
    const last = 60;
    answer((_cmd, args) => {
      if (args.browseId === 'FEmusic_library_privately_owned_releases')
        return page([{ ...item('A', 'Demo', 'album'), coverLarge: 'big.png' }]);
      const n = Number(String(args.continuation ?? 'p0').slice(1));
      // dwie strony pod rząd bez dostępnych utworów to jeszcze nie koniec listy
      const gap = n === 20 || n === 21;
      const songs = gap ? [] : Array.from({ length: 25 }, (_, i) => song(n * 25 + i));
      return page(songs, n < last ? `p${n + 1}` : null);
    });
    const first = await getLibrary('uploads', 'en');
    const grown: number[] = [];
    const all = await extendLibrarySections('uploads', 'en', first, (s) =>
      grown.push(s[0].items.length)
    );
    expect(all[0].items).toHaveLength((last + 1 - 2) * 25);
    expect(grown.length).toBeGreaterThan(3);
    expect(grown).toEqual([...grown].sort((a, b) => a - b));
    expect(new Set(all[0].items.map((i) => i.coverLarge))).toEqual(new Set(['big.png']));
    expect(peekLibraryCache('uploads', 'en')![0].items[0].coverLarge).toBe('big.png');
  });

  it('stops when the next pages bring nothing new', async () => {
    let n = 0;
    answer(() => page([item('VLPLsame', 'Same')], `t${(n += 1)}`));
    await extendLibrarySections('playlists', 'en', await getLibrary('playlists', 'en'));
    expect(calls('ytm_browse_page').length).toBeLessThan(8);
  });

  // pięć stron po jednej playliście; strona 3 raz pada, gdy test tego chce
  const pagedPlaylists = (failOnce = false) => {
    let broken = failOnce;
    answer((_cmd, args) => {
      if (args.browseId && args.browseId !== 'FEmusic_liked_playlists') return page([]);
      const n = Number(String(args.continuation ?? 'p1').slice(1));
      if (n === 3 && broken) {
        broken = false;
        return Promise.reject('HTTP 503');
      }
      return page([item(`VLPL${n}`, `List ${n}`)], n < 5 ? `p${n + 1}` : null);
    });
  };
  const titles = (list: Track[]) => list.map((p) => p.title);
  const everyList = ['List 1', 'List 2', 'List 3', 'List 4', 'List 5'];
  const tokens = () =>
    calls('ytm_browse_page').flatMap((a) => (a.continuation ? [a.continuation as string] : []));

  it('lists every account playlist even when only the first pages are cached', async () => {
    pagedPlaylists();
    const shown = await getLibrary('playlists', 'en');
    expect(titles(shown.flatMap((s) => s.items))).toEqual(['List 1', 'List 2']);
    expect(titles(await getUserPlaylists('en'))).toEqual(everyList);
    expect(tokens()).toEqual(['p2', 'p3', 'p4', 'p5']);
  });

  it('reads each page once when several views ask at the same time', async () => {
    pagedPlaylists();
    const [, mine, again] = await Promise.all([
      getLibrary('playlists', 'en'),
      getUserPlaylists('en'),
      getUserPlaylists('en'),
    ]);
    expect(titles(mine)).toEqual(everyList);
    expect(titles(again)).toEqual(everyList);
    expect(tokens()).toEqual(['p2', 'p3', 'p4', 'p5']);
  });

  it('picks up at the page that failed', async () => {
    pagedPlaylists(true);
    expect(titles(await getUserPlaylists('en'))).toEqual(['List 1', 'List 2']);
    expect(titles(await getUserPlaylists('en'))).toEqual(everyList);
    expect(tokens()).toEqual(['p2', 'p3', 'p3', 'p4', 'p5']);
  });

  it('asks again after an edit instead of waiting for the answer from before it', async () => {
    const release: (() => void)[] = [];
    let title = 'Before';
    answer(async () => {
      const now = title;
      await new Promise<void>((r) => release.push(r));
      return page([item('VLPLaaa', now)]);
    });
    const before = getLibrary('playlists', 'en');
    await new Promise((r) => setTimeout(r, 0));
    title = 'After';
    invalidateLibraryCache();
    const after = getLibrary('playlists', 'en');
    await new Promise((r) => setTimeout(r, 0));
    release.forEach((r) => r());
    await before;
    expect(titles((await after)[0].items)).toEqual(['After']);
    expect(titles(peekLibraryCache('playlists', 'en')![0].items)).toEqual(['After']);
  });

  it('tells a network error from an empty library only when asked to', async () => {
    answer(() => Promise.reject('HTTP 500'));
    expect(await getLibrary('songs', 'en')).toEqual([]);
    await expect(getLibrary('songs', 'en', { strict: true })).rejects.toThrow('library 500');
    answer(() => Promise.reject('HTTP 401'));
    await expect(getLibrary('songs', 'en', { strict: true })).rejects.toBeInstanceOf(
      SessionExpiredError
    );
    answer(() => Promise.reject('ytm error: empty'));
    expect(await getLibrary('songs', 'en', { strict: true })).toEqual([]);
  });
});

describe('playlist create', () => {
  it('sends the action through the backend and returns the new id', async () => {
    answer(() => 'PLcreatedxyz');
    const id = await createPlaylist('  ZenithQA401 ', 'desc', 'PRIVATE', 'en');
    expect(id).toBe('PLcreatedxyz');
    expect(calls('ytm_action')[0]).toEqual({
      lang: 'en',
      endpoint: 'playlist/create',
      body: { title: 'ZenithQA401', description: 'desc', privacyStatus: 'PRIVATE' },
    });
  });

  it('throws SessionExpiredError when the backend says the session is gone', async () => {
    answer(() => Promise.reject('session expired'));
    await expect(createPlaylist('Nope', '', 'PRIVATE', 'en')).rejects.toBeInstanceOf(
      SessionExpiredError
    );
    answer(() => Promise.reject('playlist/create HTTP 500'));
    await expect(createPlaylist('Nope', '', 'PRIVATE', 'en')).rejects.toThrow(
      'playlist/create HTTP 500'
    );
    answer(() => null);
    await expect(createPlaylist('Nope', '', 'PRIVATE', 'en')).rejects.toThrow('no playlist id');
  });
});

describe('home feed language', () => {
  it('does not keep a previous language heading after the cache is cleared', async () => {
    answer((_cmd, args) =>
      page(
        [item('abcdefghijk', 'A Hit', 'track')],
        null,
        args.lang === 'pl' ? 'Najnowsze wydania i największe hity w Polsce' : 'Latest releases'
      )
    );
    const pl = await getHomeFeed('pl');
    expect(pl.sections.map((s) => s.title)).toContain(
      'Najnowsze wydania i największe hity w Polsce'
    );
    clearHomeBrowseCache();
    const en = await getHomeFeed('en');
    expect(en.sections.map((s) => s.title)).toContain('Latest releases');
    expect(en.sections.map((s) => s.title)).not.toContain(
      'Najnowsze wydania i największe hity w Polsce'
    );
    expect(calls('ytm_browse_page').map((a) => a.lang)).toEqual(['pl', 'en']);
  });
});
