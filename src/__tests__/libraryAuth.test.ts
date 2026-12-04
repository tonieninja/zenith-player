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
