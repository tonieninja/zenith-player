// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Section, Track } from '../api/youtube';
import { translations } from '../i18n';

// półki z prawdziwych odpowiedzi rozkłada backend (src-tauri/src/innertube/tests.rs); tu zostaje składanie Głównej
type Args = {
  lang: string;
  browseId: string | null;
  params: string | null;
  continuation: string | null;
  visitor: string | null;
};
type Page = {
  sections: Section[];
  next: string | null;
  visitor: string | null;
  chips: { title: string; params: string }[];
  header: null;
};
let signedIn = false;
let route: (a: Args) => Page | Promise<Page> = () => page([]);
const calls: Args[] = [];
let groups: () => unknown = () => [];

vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (cmd: string, args: Args) => {
    if (cmd === 'ytm_signed_in') return signedIn;
    if (cmd === 'ytm_mood_groups') return groups();
    if (cmd === 'ytm_playlist_page')
      return {
        tracks: [tr(`in:${args.browseId}`)],
        next: null,
        empty: false,
        albumArtist: '',
        title: '',
      };
    if (cmd !== 'ytm_browse_page') return null;
    calls.push(args);
    return route(args);
  },
}));

const page = (
  sections: Section[],
  next: string | null = null,
  chips: Page['chips'] = []
): Page => ({ sections, next, visitor: 'VIS', chips, header: null });
const tr = (id: string, cover = ''): Track => ({
  id,
  type: 'track',
  title: id,
  artist: 'A',
  cover,
});
const of = (id: string, type: Track['type']): Track => ({
  id,
  type,
  title: id,
  artist: 'A',
  cover: '',
});
const shelf = (title: string, items: Track[], extra: Partial<Section> = {}): Section => ({
  title,
  items,
  ...extra,
});

const CHIPS = [
  { title: 'Relaks', params: 'P_RELAX' },
  { title: 'Podcasty', params: 'P_PODCASTS' },
  { title: 'Energize', params: 'P_ENERGIZE' },
];
// Główna z dwiema stronami kontynuacji, jak u gościa po polsku
const PL = [
  page(
    [
      shelf('Składanki na bazie utworu', [tr('qp000000001'), of('VLRDCLAK5uy_x', 'playlist')]),
      shelf('Muzyka na imprezę', [of('VLPLparty', 'playlist')], {
        strapline: "IT'S THAT TIME OF THE WEEK",
      }),
    ],
    'T1',
    CHIPS
  ),
  page(
    [
      shelf('Nowości', [of('MPREb_new', 'album')], {
        more: { browseId: 'FEmusic_new_releases_albums' },
      }),
    ],
    'T2'
  ),
  page([shelf('Na koniec', [tr('last0000001')])]),
];
const homeRoute =
  (pages: Page[], extra: (a: Args) => Page = () => page([])) =>
  (a: Args) => {
    if (a.continuation) return pages[Number(a.continuation.slice(1))] ?? page([]);
    if (a.browseId === 'FEmusic_home' && !a.params) return pages[0];
    return extra(a);
  };
const contCalls = () => calls.filter((c) => c.continuation).length;

let yt: typeof import('../api/youtube');

beforeEach(async () => {
  vi.resetModules();
  signedIn = false;
  calls.length = 0;
  route = () => page([]);
  groups = () => [];
  yt = await import('../api/youtube');
});

describe('explore', () => {
  it('takes "trending" from the chosen country and from YouTube when none is chosen', async () => {
    const explore = [
      shelf('Nowe albumy', [of('MPREb_x', 'album')]),
      shelf('Na czasie', [tr('pl1')]),
    ];
    const charts = ['Top 100 występów', '20\u00a0utworów na czasie – Niemcy'].map((title, i) => ({
      ...of(`VLPLde${i}`, 'playlist'),
      title,
    }));
    route = (a) =>
      page(a.browseId === 'FEmusic_charts' ? [shelf('Listy przebojów', charts)] : explore);
    const trending = async () =>
      (await yt.getExplore('pl')).find((s) => s.title === 'Na czasie')?.items.map((i) => i.id);
    expect(await trending()).toEqual(['pl1']);
    expect(calls.map((c) => c.browseId)).toEqual(['FEmusic_explore']);
    localStorage.setItem('zenith_region', 'DE');
    yt.clearHomeBrowseCache();
    expect(await trending()).toEqual(['in:VLPLde1']);
    charts.pop();
    yt.clearHomeBrowseCache();
    expect(await trending()).toEqual(['pl1']);
    localStorage.removeItem('zenith_region');
  });
});

describe('home feed', () => {
  it('turns the song-mix shelf into quick picks and keeps straplines, chips and "more"', async () => {
    route = homeRoute(PL);
    const feed = await yt.getHomeFeed('pl');
    expect(feed.key).toBe('FEmusic_home:pl:0');
    expect(feed.quickPicks.map((t) => t.id)).toEqual(['qp000000001']);
    expect(feed.sections.map((s) => s.title)).toEqual(['Muzyka na imprezę']);
    expect(feed.sections[0].strapline).toBe("IT'S THAT TIME OF THE WEEK");
    expect(feed.more).toBe(true);
    const chips = Object.fromEntries(feed.chips.map((c) => [c.title, c.browseId]));
    // gość: chip z odpowiednikiem w kategoriach otwiera kategorię, reszta kanał chipu
    expect(chips['Relaks']).toBe(yt.MOODS_AND_MOMENTS.find((m) => m.id === 'chill')!.browseId);
    expect(chips['Podcasty']).toBe('FEmusic_home::P_PODCASTS');
    expect(calls[0]).toMatchObject({ lang: 'pl', browseId: 'FEmusic_home', params: null });
  });

  it('finds quick picks and mood chips in a German feed too', async () => {
    route = homeRoute([
      page(
        [
          shelf('Party', [of('VLPLparty', 'playlist')]),
          shelf('Song-Mixe', [tr('qp000000002')]),
          shelf('Coverversionen und Remixe', [tr('cover000001')]),
        ],
        null,
        [
          { title: 'Entspannung', params: 'P_RELAX' },
          { title: 'Arbeitsweg', params: 'P_COMMUTE' },
        ]
      ),
    ]);
    const feed = await yt.getHomeFeed('de');
    expect(feed.quickPicks.map((t) => t.id)).toEqual(['qp000000002']);
    expect(feed.sections.map((s) => s.title)).toEqual(['Party', 'Coverversionen und Remixe']);
    const mood = (id: string) => yt.MOODS_AND_MOMENTS.find((m) => m.id === id)!.browseId;
    expect(feed.chips.map((c) => c.browseId)).toEqual([mood('chill'), mood('commute')]);
  });

  it('loads one continuation page per call and stops after the last one', async () => {
    route = homeRoute(PL);
    await yt.getHomeFeed('pl');
    const [a, b] = await Promise.all([yt.getHomeNextPage('pl'), yt.getHomeNextPage('pl')]);
    expect(a).toBe(b);
    expect(contCalls()).toBe(1);
    expect(calls[1]).toMatchObject({ continuation: 'T1', visitor: 'VIS', browseId: null });
    expect(a.sections[0].more?.browseId).toBe('FEmusic_new_releases_albums');
    expect(a.more).toBe(true);
    const last = await yt.getHomeNextPage('pl');
    expect(last.sections.length).toBeGreaterThan(0);
    expect(last.more).toBe(false);
    expect((await yt.getHomeNextPage('pl')).sections).toEqual([]);
    expect(contCalls()).toBe(2);
    // powrót na Główną z pamięci podręcznej oddaje też doładowane półki
    const again = await yt.getHomeFeed('pl');
    expect(again.sections.map((s) => s.title)).toContain('Nowości');
    expect(again.more).toBe(false);
  });

  it('moves quick picks that arrive with a continuation page', async () => {
    route = homeRoute([
      page([shelf('Listen again', [tr('aaaaaaaaaaa')])], 'T1'),
      page([shelf('Quick picks', [tr('qp000000001'), tr('qp000000002')])]),
    ]);
    const feed = await yt.getHomeFeed('en');
    expect(feed.quickPicks).toEqual([]);
    const next = await yt.getHomeNextPage('en');
    expect(next.quickPicks.map((t) => t.id)).toEqual(['qp000000001', 'qp000000002']);
    expect(next.sections.map((s) => s.title)).not.toContain('Quick picks');
    expect((await yt.getHomeFeed('en')).quickPicks).toEqual(next.quickPicks);
  });

  it('does not invent quick picks from playlist shelves', async () => {
    route = homeRoute([
      page([shelf('Składanki na bazie utworu', [of('VLPLa', 'playlist')]), PL[0].sections[1]]),
    ]);
    const feed = await yt.getHomeFeed('pl');
    expect(feed.quickPicks).toEqual([]);
    expect(feed.sections).toHaveLength(2);
  });

  it('drops a continuation that belongs to a home feed fetched again meanwhile', async () => {
    let release: () => void = () => {};
    const base = homeRoute(PL);
    route = (a) => (a.continuation ? new Promise((r) => (release = () => r(base(a)))) : base(a));
    await yt.getHomeFeed('pl');
    const pending = yt.getHomeNextPage('pl');
    await vi.waitFor(() => expect(contCalls()).toBe(1));
    yt.clearHomeBrowseCache();
    await yt.getHomeFeed('pl');
    release();
    const next = await pending;
    expect(next.sections).toEqual([]);
    expect(next.more).toBe(true);
  });

  it('opens a chip feed and a mood grid with their params and keeps the grid layout', async () => {
    const grid = [
      shelf('Spotlight', [of('VLPLs', 'playlist')], { layout: 'grid' }),
      shelf('Featured playlists', [of('VLPLf', 'playlist')]),
    ];
    route = () => page(grid);
    await yt.getMoodPage('FEmusic_home::podcasts', 'Podcasts', 'en');
    expect(calls[0]).toMatchObject({ browseId: 'FEmusic_home', params: 'podcasts' });
    const xmas = await yt.getMoodPage('FEmusic_moods_and_genres_category::xmas', 'Xmas', 'en');
    expect(xmas.map((s) => [s.title, s.layout])).toEqual([
      ['Spotlight', 'grid'],
      ['Featured playlists', undefined],
    ]);
    expect(calls[1]).toMatchObject({
      browseId: 'FEmusic_moods_and_genres_category',
      params: 'xmas',
    });
  });

  it('signed in: chips open the filtered home feed', async () => {
    signedIn = true;
    route = homeRoute(PL);
    const feed = await yt.getHomeFeed('en');
    expect(feed.key).toBe('FEmusic_home:en:1');
    expect(feed.chips.map((c) => c.browseId)).toEqual([
      'FEmusic_home::P_RELAX',
      'FEmusic_home::P_PODCASTS',
      'FEmusic_home::P_ENERGIZE',
    ]);
  });
});

describe('for you page', () => {
  const lh3 = 'https://lh3.googleusercontent.com/cover=w226-h226-l90-rj';
  const listenAgain = shelf('Listen again', [
    tr('songAAAAAAA', lh3),
    of('MPREb_album', 'album'),
    tr('vidAAAAAAAA', 'https://i.ytimg.com/vi/vidAAAAAAAA/hqdefault.jpg'),
    of('UCartist', 'artist'),
  ]);
  const mixes = shelf('Mixed for you', [
    of('VLRDTMAK5uy_mix1', 'playlist'),
    of('VLRDTMAK5uy_mix2', 'playlist'),
  ]);
  // „New releases” z New Release Mix to półka konta, więc jej miks i albumy też trafiają na stronę
  const releases = shelf('New releases', [
    of('VLRDTMAK5uy_newmix', 'playlist'),
    of('MPREb_new1', 'album'),
  ]);
  const feed = () =>
    homeRoute([
      page([listenAgain, mixes, releases, shelf('Charts', [tr('chart000001')])], 'T1'),
      page([shelf('Quick picks', [tr('qp000000001')])]),
    ]);

  it('signed in: one section per kind, mixes and quick picks on top', async () => {
    signedIn = true;
    route = feed();
    const t = translations.en;
    const updates: number[] = [];
    const sections = await yt.getForYou(
      'en',
      (s) => updates.push(s.length),
      () => false
    );
    expect(sections.map((s) => s.title)).toEqual([
      t.mixesForYou,
      t.quickPicks,
      t.libAlbums,
      t.forYouVideos,
      t.libSongs,
      t.libArtists,
    ]);
    const ids = Object.fromEntries(sections.map((s) => [s.title, s.items.map((i) => i.id)]));
    expect(ids[t.mixesForYou]).toEqual([
      'VLRDTMAK5uy_mix1',
      'VLRDTMAK5uy_mix2',
      'VLRDTMAK5uy_newmix',
    ]);
    expect(ids[t.quickPicks]).toEqual(['qp000000001']);
    expect(ids[t.libAlbums]).toEqual(['MPREb_new1', 'MPREb_album']);
    expect(ids[t.forYouVideos]).toEqual(['vidAAAAAAAA']);
    expect(ids[t.libSongs]).toEqual(['songAAAAAAA']);
    expect(ids[t.libArtists]).toEqual(['UCartist']);
    expect(updates.length).toBeGreaterThan(1);
  });

  it('guest: stays empty', async () => {
    route = feed();
    expect(
      await yt.getForYou(
        'en',
        () => {},
        () => false
      )
    ).toEqual([]);
  });
});

describe('mood page mixes', () => {
  const ENERGIZE = 'FEmusic_moods_and_genres_category::ggMPOg1uX1JOQWZFeDByc2Jm';
  const category = page([shelf('Energize', [of('VLPLenergy', 'playlist')])]);
  const extra = (a: Args) =>
    a.browseId === 'FEmusic_home'
      ? page([
          shelf('Mixed for you: Energize', [
            of('VLRDTMAK5uy_energize1', 'playlist'),
            of('VLRDTMAK5uy_energize2', 'playlist'),
          ]),
        ])
      : category;

  it('signed in: puts the mixes from the chip with the same name on top', async () => {
    signedIn = true;
    route = homeRoute(PL, extra);
    const sections = await yt.getMoodPage(ENERGIZE, 'Energize', 'en');
    expect(sections[0].title).toBe(translations.en.mixesForYou);
    expect(sections[0].items.map((t) => t.id)).toEqual([
      'VLRDTMAK5uy_energize1',
      'VLRDTMAK5uy_energize2',
    ]);
    expect(sections.length).toBe(2);
    expect(calls.some((c) => c.browseId === 'FEmusic_home' && c.params === 'P_ENERGIZE')).toBe(
      true
    );
  });

  it('guest: shows the category page as it is', async () => {
    route = homeRoute(PL, extra);
    const sections = await yt.getMoodPage(ENERGIZE, 'Energize', 'en');
    expect(sections).toEqual(category.sections);
    expect(calls.some((c) => c.browseId === 'FEmusic_home')).toBe(false);
  });
});

describe('moods and genres', () => {
  it('keeps the groups from the backend for the session', async () => {
    const list = [
      {
        title: 'Genres',
        items: [{ id: 'x', title: 'Rock', browseId: 'FEmusic_moods_and_genres_category::x' }],
      },
    ];
    let asked = 0;
    groups = () => {
      asked += 1;
      return list;
    };
    expect(await yt.getMoodGroups('en')).toEqual(list);
    expect(await yt.getMoodGroups('en')).toEqual(list);
    expect(yt.peekMoodGroups('en')).toEqual(list);
    expect(asked).toBe(1);
  });

  it("drops the previous account's groups when the caches are cleared", async () => {
    signedIn = true;
    groups = () => [{ title: 'For you: A', items: [] }];
    await yt.getMoodGroups('en');
    yt.clearCaches();
    expect(yt.peekMoodGroups('en')).toBeNull();
    groups = () => [{ title: 'For you: B', items: [] }];
    expect((await yt.getMoodGroups('en'))?.[0].title).toBe('For you: B');
  });

  it('falls back (null) when the page fails', async () => {
    groups = () => Promise.reject('HTTP 500: x');
    expect(await yt.getMoodGroups('en')).toBeNull();
    groups = () => [];
    expect(await yt.getMoodGroups('pl')).toBeNull();
  });
});
