import { beforeEach, describe, expect, it, vi } from 'vitest';

// karty wyników, chipy i podpowiedzi rozkłada backend: src-tauri/src/innertube/tests.rs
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
  getSearchSuggestions,
  searchFilterPage,
  searchMusic,
  searchMusicPage,
} from '../api/youtube';
import { addSearchHistory, loadSearchHistory, removeSearchHistory } from '../utils/searchHistory';

type Args = Record<string, unknown>;
const song = (id: string, artist: string): Track => ({
  id,
  type: 'track',
  title: id,
  artist,
  cover: '',
});
const result = (sections: Section[], chips: unknown[] = [], next: string | null = null) => ({
  sections,
  chips,
  next,
});
// drugie zapytanie runSearch idzie z params filtra utworów
const searches = (mixed: unknown, songs: unknown) =>
  invokeMock.mockImplementation(async (cmd: string, args: Args = {}) => {
    if (cmd === 'search_videos') return [];
    return args.params ? songs : mixed;
  });
const calls = (cmd: string) =>
  invokeMock.mock.calls.filter(([c]) => c === cmd).map(([, a]) => a as Args);

describe('searchMusic', () => {
  beforeEach(() => invokeMock.mockReset());

  it('runs the mixed and the songs search and fills a missing artist from the songs filter', async () => {
    const card = result([{ title: 'Top result', items: [song('aaaaaaaaaaa', '')] }]);
    const songs = result([{ title: 'Songs', items: [song('aaaaaaaaaaa', 'Daft Punk • TRON')] }]);
    searches(card, songs);
    const sections = await searchMusic('tron album card', 'en');
    expect(sections.map((s) => s.title)).toEqual(['Top result']);
    expect(sections[0].items[0].artist).toBe('Daft Punk • TRON');
    const sent = calls('ytm_search');
    expect(sent.map((a) => a.query)).toEqual(['tron album card', 'tron album card']);
    expect(sent[0].params).toBeNull();
    expect(sent[1].params).toBe('EgWKAQIIAWoKEAMQBBAJEAoQBQ==');
  });

  it('fails when both requests fail, so the view can offer a retry', async () => {
    invokeMock.mockImplementation(async (cmd: string) =>
      cmd === 'search_videos' ? [] : Promise.reject('search HTTP 429')
    );
    await expect(searchMusic('offline query', 'en')).rejects.toThrow('search failed');
    searches(result([]), result([]));
    await expect(searchMusic('nothing matches this', 'en')).resolves.toEqual([]);
  });

  it('shares one request between two calls for the same query', async () => {
    const songs = result([{ title: 'Songs', items: [song('aaaaaaaaaaa', 'Daft Punk')] }]);
    searches(songs, songs);
    const [a, b] = await Promise.all([
      searchMusic('same query', 'en'),
      searchMusic('Same query ', 'en'),
    ]);
    expect(a).toBe(b);
    expect(calls('ytm_search')).toHaveLength(2);
  });

  it('returns the chips of the unfiltered response with the results', async () => {
    const songs = result([{ title: 'Songs', items: [song('aaaaaaaaaaa', 'Daft Punk')] }]);
    const chips = [{ title: 'Songs', params: 'P_SONGS' }];
    searches({ ...songs, chips }, { ...songs, chips: [{ title: 'Other', params: 'x' }] });
    const res = await searchMusicPage('chips query', 'en');
    expect(res.chips).toEqual(chips);
    expect(res.sections.length).toBeGreaterThan(0);
  });
});

describe('search filters and suggestions', () => {
  beforeEach(() => invokeMock.mockReset());

  it('pages a filter with continuation tokens and stops at the last page', async () => {
    invokeMock
      .mockResolvedValueOnce(result([{ title: '', items: [song('ccccccccccc', 'A')] }], [], 'TOK1'))
      .mockResolvedValueOnce(result([{ title: '', items: [song('ddddddddddd', 'A')] }]));
    const first = await searchFilterPage(' q ', 'P_SONGS', 'en');
    expect(first).toMatchObject({ next: 'TOK1', items: [{ id: 'ccccccccccc' }] });
    const second = await searchFilterPage('q', 'P_SONGS', 'en', first.next);
    expect(second).toEqual({ next: null, items: [expect.objectContaining({ id: 'ddddddddddd' })] });
    const sent = calls('ytm_search');
    expect(sent[0]).toMatchObject({ query: 'q', params: 'P_SONGS', continuation: null });
    expect(sent[1]).toMatchObject({ query: null, params: null, continuation: 'TOK1' });
  });

  it('passes a backend error on with its message', async () => {
    invokeMock.mockRejectedValueOnce('search HTTP 429');
    await expect(searchFilterPage('q', 'P_SONGS', 'en')).rejects.toThrow('search HTTP 429');
  });

  it('asks for suggestions once per trimmed input and language', async () => {
    const data = {
      texts: [{ query: 'daft punk', runs: [{ text: 'daft', bold: true }] }],
      items: [song('bbbbbbbbbbb', 'Daft Punk')],
    };
    invokeMock.mockResolvedValue(data);
    expect(await getSearchSuggestions(' daft ', 'en')).toEqual(data);
    expect(await getSearchSuggestions('daft', 'en')).toEqual(data);
    expect(calls('ytm_suggestions')).toHaveLength(1);
    expect(calls('ytm_suggestions')[0]).toMatchObject({ lang: 'en', input: 'daft' });
  });
});

describe('search history', () => {
  beforeEach(() => localStorage.removeItem('zenith_search_history'));

  it('keeps the newest ten, without case duplicates, and removes one entry', () => {
    for (let i = 0; i < 12; i++) addSearchHistory(`q${i}`);
    expect(loadSearchHistory()).toHaveLength(10);
    expect(addSearchHistory(' Q11 ')[0]).toBe('Q11');
    expect(loadSearchHistory().filter((q) => q.toLowerCase() === 'q11')).toHaveLength(1);
    expect(removeSearchHistory('Q11')).not.toContain('Q11');
    localStorage.setItem('zenith_search_history', '{broken');
    expect(loadSearchHistory()).toEqual([]);
  });
});

describe('zapytanie, którego nie widać w wynikach', () => {
  const guessed = (items: Track[] | Error) =>
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd !== 'ytm_guess')
        return result([{ title: 'Songs', items: [song('Inny utwór', 'X')] }]);
      if (items instanceof Error) throw items;
      return items;
    });
  const asked = () => invokeMock.mock.calls.filter(([cmd]) => cmd === 'ytm_guess').length;

  it('pokazuje na górze utwory wskazane przez filmy', async () => {
    guessed([song('Trafiony', 'Y')]);
    const found = await searchMusic('muzyka z początku tego filmu', 'en');
    expect(found.map((s) => s.title)).toEqual(['Maybe you mean', 'Songs']);
    expect(found[0]!.items[0]!.title).toBe('Trafiony');
  });

  it('bez trafienia albo po błędzie zostają zwykłe wyniki', async () => {
    guessed([]);
    expect(await searchMusic('zupełnie coś innego', 'pl')).toHaveLength(1);
    guessed(new Error('sieć'));
    expect(await searchMusic('jeszcze coś innego', 'pl')).toHaveLength(1);
    expect(asked()).toBe(2);
  });

  it('literówka i odwrócona kolejność nie pytają filmów', async () => {
    guessed([song('Trafiony', 'Y')]);
    await searchMusic('x iny utwor', 'pl');
    await searchMusic('utwor inny', 'pl');
    expect(asked()).toBe(0);
  });
});
