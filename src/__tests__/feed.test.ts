// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import type { Section, Track } from '../api/youtube';
import { loadLanguage, translations } from '../i18n';
import {
  tidyByline,
  upsertSections,
  shelfKey,
  QUICK_PICKS_SHELF,
  hiddenShelfEntry,
  isShelfHidden,
  loadHiddenShelves,
  saveHiddenShelves,
  saveHomeSnapshot,
  loadHomeSnapshot,
  pickForYou,
} from '../utils/feed';
import {
  browseMoodId,
  hitsPlayIcon,
  isViewingPlaylist,
  itemClickPlan,
  playingFromItem,
  sidebarClickPlan,
} from '../utils/tracks';

await Promise.all([loadLanguage('pl'), loadLanguage('de')]);

describe('optimistic click routing', () => {
  it('sends artist/profile/album clicks to a browse page, not the player', () => {
    expect(itemClickPlan({ id: 'UCabc', type: 'artist' }).kind).toBe('browse-page');
    expect(itemClickPlan({ id: 'UCabc', type: 'profile' }).kind).toBe('browse-page');
    expect(itemClickPlan({ id: 'MPREb_x', type: 'album' }).kind).toBe('browse-page');
    expect(itemClickPlan({ id: 'VLPLxxxx', type: 'playlist' }).kind).toBe('browse-page');
    expect(itemClickPlan({ id: 'dQw4w9WgXcQ', type: 'track' }).kind).toBe('play-track');
  });

  it('opens playlists like YouTube Music, while the play button plays them at once', () => {
    expect(itemClickPlan({ id: 'VLRDCLAK5uy_k1Wu8', type: 'playlist' }).kind).toBe('browse-page');
    expect(itemClickPlan({ id: 'VLRDTMAK5uyEnergy', type: 'playlist' }).kind).toBe('browse-page');
    expect(itemClickPlan({ id: 'MPSPPLxyz', type: 'podcast' }).kind).toBe('browse-page');
    expect(itemClickPlan({ id: 'VLPLxxxx', type: 'playlist' }, true).kind).toBe('play-collection');
    expect(itemClickPlan({ id: 'MPREb_x', type: 'album' }, true).kind).toBe('play-collection');
    expect(itemClickPlan({ id: 'UCabc', type: 'artist' }, true).kind).toBe('browse-page');
    expect(itemClickPlan({ id: 'dQw4w9WgXcQ', type: 'track' }, true).kind).toBe('play-track');
    // radio od utworu lub wykonawcy nie ma strony, więc dalej gra od razu
    expect(itemClickPlan({ id: 'VLRDAMVMdQw4w9WgXcQ', type: 'playlist' }).kind).toBe(
      'play-collection'
    );
    expect(itemClickPlan({ id: 'RDEMni3jl65KF37F9JYsJM8DGg', type: 'playlist' }).kind).toBe(
      'play-collection'
    );
  });

  it('plays only when the cover icon of a row is clicked', () => {
    const row = document.createElement('button');
    row.innerHTML = '<div class="search-result-play-icon"><svg></svg></div><span>t</span>';
    expect(hitsPlayIcon({ target: row.querySelector('svg') })).toBe(true);
    expect(hitsPlayIcon({ target: row.querySelector('span') })).toBe(false);
    expect(hitsPlayIcon({ target: null })).toBe(false);
  });

  it('opens sidebar playlists and episodes-for-later as a page', () => {
    expect(sidebarClickPlan({ id: 'VLSE', type: 'playlist' }).kind).toBe('browse-page');
    expect(sidebarClickPlan({ id: 'SE', type: 'podcast' }).kind).toBe('browse-page');
    expect(sidebarClickPlan({ id: 'VLPLxxxx', type: 'playlist' }).kind).toBe('browse-page');
    expect(sidebarClickPlan({ id: 'VLRDTMAK5uyEnergy', type: 'playlist' }).kind).toBe(
      'browse-page'
    );
    expect(sidebarClickPlan({ id: 'VLRDAMVMdQw4w9WgXcQ', type: 'playlist' }).kind).toBe(
      'browse-page'
    );
  });

  it('leaves a deleted playlist view and ignores a different open playlist', () => {
    const open = browseMoodId('VLPL123');
    expect(isViewingPlaylist('mood', open, 'PL123')).toBe(true);
    expect(isViewingPlaylist('mood', open, 'VLPL123')).toBe(true);
    expect(isViewingPlaylist('mood', open, 'VLPL999')).toBe(false);
    expect(isViewingPlaylist('home', open, 'PL123')).toBe(false);
    expect(isViewingPlaylist('mood', 'focus', 'PL123')).toBe(false);
  });
});

describe('artist bylines from YouTube Music', () => {
  it('repairs bylines saved by older builds', () => {
    expect(tidyByline('Daft Punk • , • Pharrell Williams • & • Nile Rodgers')).toBe(
      'Daft Punk, Pharrell Williams & Nile Rodgers'
    );
    expect(tidyByline('A • / • B • Album • 2013')).toBe('A / B • Album • 2013');
    expect(tidyByline('Queen • A Night at the Opera')).toBe('Queen • A Night at the Opera');
  });
});

describe('byline play counts', () => {
  it('drops play and view counts but keeps the artist and years', () => {
    expect(tidyByline('Justin Bieber • 1.5B plays')).toBe('Justin Bieber');
    expect(tidyByline('Kingfishr • 291K views')).toBe('Kingfishr');
    expect(tidyByline('Sanah • 1,5 mln odtworzeń')).toBe('Sanah');
    expect(tidyByline('Sanah • 291 tys. wyświetleń')).toBe('Sanah');
    expect(tidyByline('Daft Punk • 2013')).toBe('Daft Punk • 2013');
    expect(tidyByline('Avi, Oskar • 3M plays')).toBe('Avi, Oskar');
    expect(tidyByline('Daft Punk • 4:09')).toBe('Daft Punk');
    expect(tidyByline('Mix • 1:02:33')).toBe('Mix');
    expect(tidyByline('7 min 9 sec • DJ Vini')).toBe('DJ Vini');
    expect(tidyByline('1.5B plays • 4:09')).toBe('1.5B plays • 4:09');
  });

  it('drops the counters YouTube Music shows in German, Spanish, French, Italian and Portuguese', () => {
    for (const [raw, want] of [
      ['Daft Punk • 65 Mio. Aufrufe', 'Daft Punk'],
      ['REDEFINED TV • 369.585 Aufrufe', 'REDEFINED TV'],
      ['Beyoncé • 2,7 Mrd. Wiedergaben', 'Beyoncé'],
      ['The Weeknd • 1505 M de visualizaciones', 'The Weeknd'],
      ['Los Yakis • 18 K reproducciones', 'Los Yakis'],
      ['Daft Punk • 43 M de vues', 'Daft Punk'],
      ['Mariah Carey • 2,5 Md lectures', 'Mariah Carey'],
      ['Daft Punk • 19 Mln di visualizzazioni', 'Daft Punk'],
      ['Carla Morrison • 1,4 Mld riproduzioni', 'Carla Morrison'],
      ['REDEFINED TV • 369 mil visualizações', 'REDEFINED TV'],
      ['Charli xcx • Tocou 601 mi vezes', 'Charli xcx'],
    ])
      expect(tidyByline(raw), raw).toBe(want);
  });
});

const track = (id: string): Track => ({ id, type: 'track', title: id, artist: '', cover: '' });
const shelf = (title: string, n = 2, extra: Partial<Section> = {}): Section => ({
  title,
  items: Array.from({ length: n }, (_, i) => track(`${title}-${i}`)),
  ...extra,
});

describe('for you shelves', () => {
  const t = translations.pl;
  const yt = (id: string) => `https://i.ytimg.com/vi/${id}/hqdefault.jpg`;
  const lh3 = (id: string) => `https://lh3.googleusercontent.com/${id}=w226-h226`;
  const item = (id: string, type: Track['type'] = 'playlist', cover = lh3(id)): Track => ({
    id,
    type,
    title: id,
    artist: '',
    cover,
  });
  const shelf = (title: string, ...items: Track[]): Section => ({ title, items });
  const ids = (s: Section[]) =>
    Object.fromEntries(s.map((x) => [x.title, x.items.map((i) => i.id)]));

  it('gives every kind its own section: mixes, quick picks, albums, videos, community and the rest', () => {
    const picked = pickForYou(
      [
        shelf('Nowości', item('MPREb_new', 'album')),
        shelf(
          'Posłuchaj ponownie',
          item('songAAAAAAA', 'track'),
          item('MPREb_b', 'album'),
          item('vidAAAAAAAA', 'track', yt('vidAAAAAAAA')),
          item('VLPLmine'),
          item('UCartist', 'artist'),
          item('VLRDCLAK5uy_editorial')
        ),
        shelf('Albumy dla Ciebie', item('MPREb_a', 'album'), item('MPREb_b', 'album')),
        shelf('Mixed', item('VLRDTMAK5uy_mix'), item('RDAMPLartist')),
        shelf('Od społeczności', item('VLPLcommunity')),
        shelf('Puste dla Ciebie'),
      ],
      shelf(t.quickPicks, item('quickAAAAAA', 'track')),
      t
    );
    expect(picked.map((s) => s.title)).toEqual([
      t.mixesForYou,
      t.quickPicks,
      t.libAlbums,
      t.forYouVideos,
      t.forYouCommunity,
      t.libSongs,
      t.libPlaylists,
      t.libArtists,
    ]);
    expect(ids(picked)).toMatchObject({
      [t.mixesForYou]: ['VLRDTMAK5uy_mix', 'RDAMPLartist'],
      // półka albumów idzie przed albumami z „Posłuchaj ponownie”, a powtórka zostaje raz
      [t.libAlbums]: ['MPREb_a', 'MPREb_b'],
      [t.forYouVideos]: ['vidAAAAAAAA'],
      [t.forYouCommunity]: ['VLPLcommunity'],
      [t.libSongs]: ['songAAAAAAA'],
      [t.libPlaylists]: ['VLPLmine', 'VLRDCLAK5uy_editorial'],
      [t.libArtists]: ['UCartist'],
    });
  });

  it('keeps a song that is already in quick picks out of the songs section', () => {
    const song = item('songAAAAAAA', 'track');
    const picked = pickForYou(
      [shelf('Listen again', song, item('MPREb_a', 'album'))],
      shelf(t.quickPicks, song),
      t
    );
    expect(picked.map((s) => s.title)).toEqual([t.quickPicks, t.libAlbums]);
  });

  it('recognises the account shelves in the other interface languages', () => {
    const de = translations.de;
    const picked = pickForYou(
      [
        shelf('Empfohlene Playlists für dich', item('VLRDCLAK5uy_de')),
        shelf('Deine Favoriten', item('songBBBBBBB', 'track')),
        shelf('Aus der Community', item('VLPLgemeinsam')),
        shelf('Super Techno', item('VLPLnot_for_you')),
      ],
      null,
      de
    );
    expect(ids(picked)).toEqual({
      [de.forYouCommunity]: ['VLPLgemeinsam'],
      [de.libSongs]: ['songBBBBBBB'],
      [de.libPlaylists]: ['VLRDCLAK5uy_de'],
    });
    for (const title of [
      'Canciones en tendencia para ti',
      'Playlists sélectionnées pour vous',
      'Playlist in primo piano per te',
      'Playlists em destaque para você',
    ])
      expect(pickForYou([shelf(title, item('VLPLx'))], null, t)).toHaveLength(1);
  });

  it('returns nothing for a guest feed', () => {
    expect(
      pickForYou([shelf('Trending', item('a')), shelf('New albums', item('b', 'album'))], null, t)
    ).toEqual([]);
  });
});

describe('home shelves merge', () => {
  it('replaces a shelf with the same title in place and appends new ones', () => {
    const a = shelf('A');
    const b = shelf('B');
    const b2 = shelf('B', 3);
    const next = upsertSections([a, b], [b2, shelf('C')]);
    expect(next.map((s) => s.title)).toEqual(['A', 'B', 'C']);
    expect(next[1]).toBe(b2);
  });

  it('keeps the same array when nothing changed', () => {
    const cur = [shelf('A'), shelf('B')];
    expect(upsertSections(cur, [cur[1]])).toBe(cur);
  });
});

describe('hidden home shelves', () => {
  it('keys by the "more" target when there is one, else by title', () => {
    expect(shelfKey(shelf('New releases', 1, { more: { browseId: 'FEmusic_new_releases' } }))).toBe(
      'FEmusic_new_releases'
    );
    expect(shelfKey(shelf(' Party Music '))).toBe('party music');
  });

  it('keeps a fixed key for quick picks and tells shelves with one target apart by params', () => {
    expect(shelfKey(shelf('Szybki wybór', 1, { id: QUICK_PICKS_SHELF }))).toBe(QUICK_PICKS_SHELF);
    const mood = (params: string) =>
      shelfKey(shelf('x', 1, { more: { browseId: 'FEmusic_moods_and_genres_category', params } }));
    expect(mood('a')).not.toBe(mood('b'));
  });

  it('moves a quick picks key saved under the translated title', () => {
    localStorage.setItem('zenith_home_hidden', JSON.stringify({ 'szybki wybór': 'Szybki wybór' }));
    expect(loadHiddenShelves()).toEqual({ [QUICK_PICKS_SHELF]: { title: 'Szybki wybór' } });
    localStorage.removeItem('zenith_home_hidden');
  });

  it('remembers the first items of a title-keyed shelf and finds it again in another language', () => {
    const en = shelf('Party music', 8);
    const entry = hiddenShelfEntry(en);
    expect(entry.ids).toHaveLength(6);
    expect(hiddenShelfEntry(shelf('x', 3, { more: { browseId: 'FEmusic_x' } }))).toEqual({
      title: 'x',
    });
    const hidden = { [shelfKey(en)]: entry };
    const pl = { ...en, title: 'Muzyka na imprezę', items: [...en.items].reverse() };
    expect(isShelfHidden(hidden, en)).toBe(true);
    expect(isShelfHidden(hidden, pl)).toBe(true);
    // połowa wspólnych utworów to jeszcze nie ta sama półka
    const mixed = { ...pl, items: [...en.items.slice(0, 3), ...shelf('Other', 5).items] };
    expect(isShelfHidden(hidden, mixed)).toBe(false);
    expect(isShelfHidden(hidden, shelf('Other', 8))).toBe(false);
    // półka z celem „Więcej” ma już stały klucz, więc wspólne utwory jej nie ukrywają
    expect(isShelfHidden(hidden, { ...pl, more: { browseId: 'FEmusic_y' } })).toBe(false);
  });

  it('survives a restart and clears the key when empty', () => {
    const party = { title: 'Party music', ids: ['a', 'b'] };
    saveHiddenShelves({ 'party music': party });
    expect(loadHiddenShelves()).toEqual({ 'party music': party });
    localStorage.setItem(
      'zenith_home_hidden',
      JSON.stringify({ old: 'Old', bad: 1, junk: { title: 'J', ids: ['a', 2] } })
    );
    expect(loadHiddenShelves()).toEqual({
      old: { title: 'Old' },
      junk: { title: 'J', ids: ['a'] },
    });
    saveHiddenShelves({});
    expect(localStorage.getItem('zenith_home_hidden')).toBeNull();
    localStorage.setItem('zenith_home_hidden', '[1]');
    expect(loadHiddenShelves()).toEqual({});
  });
});

describe('home snapshot for a cold start', () => {
  it('is read back only for the same language and sign-in state, trimmed', () => {
    const sections = Array.from({ length: 10 }, (_, i) => shelf(`S${i}`, 20));
    saveHomeSnapshot({ key: 'FEmusic_home:pl:0', sections, quickPicks: [track('q')], chips: [] });
    const snap = loadHomeSnapshot('FEmusic_home:pl:0')!;
    expect(snap.sections).toHaveLength(8);
    expect(snap.sections[0].items).toHaveLength(12);
    expect(snap.quickPicks).toHaveLength(1);
    expect(loadHomeSnapshot('FEmusic_home:pl:1')).toBeNull();
    expect(loadHomeSnapshot('FEmusic_home:en:0')).toBeNull();
    localStorage.setItem('zenith_home_cache_v1', '{broken');
    expect(loadHomeSnapshot('FEmusic_home:pl:0')).toBeNull();
  });
});

describe('playing from link', () => {
  it('opens the artist page, the album or the playlist the queue came from', () => {
    expect(playingFromItem('UCabc', 'Band').type).toBe('artist');
    expect(playingFromItem('MPREb_x', 'Album').type).toBe('album');
    expect(playingFromItem('VLOLAK5uy_y', 'Album').type).toBe('album');
    expect(playingFromItem('PLabc', 'Mix').type).toBe('playlist');
    expect(playingFromItem('RDAMVMabc', 'Radio').type).toBe('playlist');
  });
});
