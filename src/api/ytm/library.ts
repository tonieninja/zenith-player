import type { Language } from '../../i18n';
import { isLoggedIn, SessionExpiredError } from './auth';
import { browsePage, dedupeSections, failureStatus } from './browse';
import { type LibraryEntry, libraryEpoch, libraryHeads, librarySectionCache } from './cache';
import { applyPlaylistOverrides } from './overrides';
import type { Section, Track } from './types';

/** Zakładki z tego komputera: ulubione, kolekcje i tagi, pobrane, pliki z dysku i własna historia. */
export const OWN_CATEGORIES = ['favorites', 'collections', 'downloads', 'local', 'heard'] as const;
export type OwnCategory = (typeof OWN_CATEGORIES)[number];

export type LibraryCategory =
  | OwnCategory
  | 'landing'
  | 'playlists'
  | 'songs'
  | 'albums'
  | 'artists'
  | 'subscriptions'
  | 'history'
  | 'podcasts'
  | 'uploads'
  | 'uploadAlbums';

/** Kategorie z konta YouTube Music. */
export type YtLibraryCategory = Exclude<LibraryCategory, OwnCategory>;

export const isOwnCategory = (c: LibraryCategory): c is OwnCategory =>
  (OWN_CATEGORIES as readonly string[]).includes(c);

export const LIBRARY_BROWSE_IDS: Record<YtLibraryCategory, string> = {
  landing: 'FEmusic_library_landing',
  playlists: 'FEmusic_liked_playlists',
  songs: 'FEmusic_liked_videos',
  albums: 'FEmusic_liked_albums',
  artists: 'FEmusic_library_corpus_track_artists',
  subscriptions: 'FEmusic_library_corpus_artists',
  history: 'FEmusic_history',
  podcasts: 'FEmusic_library_non_music_audio_list',
  uploads: 'FEmusic_library_privately_owned_tracks',
  uploadAlbums: 'FEmusic_library_privately_owned_releases',
};

// 100 tys. pozycji po 25 na stronę, czyli tyle, ile plików wolno wgrać na konto
const LIBRARY_PAGE_LIMIT = 4000;
// strona bez niczego nowego bywa, gdy wszystkie jej utwory zniknęły z YouTube; kilka z rzędu to pętla
const DRY_PAGES = 3;
const SHOW_EVERY = 10;
const LIBRARY_CACHE_TTL_MS = 10 * 60 * 1000;

function libraryCacheKey(category: LibraryCategory, lang: Language) {
  return `${category}:${lang}`;
}

// token leży przy swojej liście: wspólny dla kategorii zabierał ten, kto pierwszy sięgnął po drugą stronę
async function appendLibraryPage(entry: LibraryEntry, lang: Language): Promise<boolean> {
  const token = entry.next;
  if (!token) return false;
  const cont = await browsePage(lang, { continuation: token }, 14000);
  const last = entry.sections[entry.sections.length - 1];
  const seen = new Set(last.items.map((i) => i.id));
  const items = last.items.slice();
  for (const item of cont.sections.flatMap((s) => s.items)) {
    if (seen.has(item.id)) continue;
    seen.add(item.id);
    items.push(item);
  }
  entry.sections = [...entry.sections.slice(0, -1), { ...last, items }];
  entry.next = cont.next !== token ? cont.next : null;
  return items.length > last.items.length;
}

async function fetchLibraryHead(category: YtLibraryCategory, lang: Language) {
  const epoch = libraryEpoch;
  const page = await browsePage(lang, { browseId: LIBRARY_BROWSE_IDS[category] }, 8000);
  const entry: LibraryEntry = {
    at: Date.now(),
    sections: dedupeSections(page.sections),
    next: page.next,
  };
  if (!entry.sections.length) return entry;
  // nieudana druga strona nie kasuje pierwszej, a token czeka na doczytanie reszty
  await appendLibraryPage(entry, lang).catch(() => false);
  if (epoch === libraryEpoch) librarySectionCache.set(libraryCacheKey(category, lang), entry);
  return entry;
}

function libraryHead(category: YtLibraryCategory, lang: Language): Promise<LibraryEntry> {
  const key = libraryCacheKey(category, lang);
  let run = libraryHeads.get(key);
  if (!run) {
    run = fetchLibraryHead(category, lang).finally(() => {
      if (libraryHeads.get(key) === run) libraryHeads.delete(key);
    });
    libraryHeads.set(key, run);
  }
  return run;
}

function readWholeLibrary(
  entry: LibraryEntry,
  lang: Language,
  show: LibraryEntry['show']
): Promise<void> {
  if (!entry.next || !entry.sections.length) return Promise.resolve();
  const epoch = libraryEpoch;
  entry.show = show ?? entry.show;
  entry.rest ??= (async () => {
    let dry = 0;
    for (let i = 1; entry.next && i <= LIBRARY_PAGE_LIMIT && dry < DRY_PAGES; i += 1) {
      dry = (await appendLibraryPage(entry, lang)) ? 0 : dry + 1;
      if (epoch !== libraryEpoch) return;
      if (i % SHOW_EVERY === 0) entry.show?.(withOverrides(entry.sections));
    }
  })()
    // zostaje to, co przyszło; następne pytanie o całość zacznie od tej samej strony
    .catch(() => undefined)
    .finally(() => (entry.rest = undefined));
  return entry.rest;
}

/** Wiersz wgranego utworu ma okładkę 120 px, a jego album tę samą w 544. */
async function sharpenUploads(entry: LibraryEntry, lang: Language) {
  const albums = (await getLibrary('uploadAlbums', lang, { whole: true })).flatMap((s) => s.items);
  const covers = new Map(albums.map((a) => [a.id, a.coverLarge || a.cover]));
  entry.sections = entry.sections.map((s) => ({
    ...s,
    items: s.items.map((i) => {
      const cover = covers.get(i.albumId ?? '');
      return cover ? { ...i, cover, coverLarge: cover } : i;
    }),
  }));
}

/** Reszta kategorii pokazanej z pierwszych stron; `show` dostaje kolejne porcje długiej listy. */
export async function extendLibrarySections(
  category: YtLibraryCategory,
  lang: Language,
  sections: Section[],
  show?: (sections: Section[]) => void
): Promise<Section[]> {
  if (!sections.length) return sections;
  const whole = await getLibrary(category, lang, { whole: true, show });
  if (category === 'uploads') return whole;
  // bez nowych stron ta sama referencja, żeby Biblioteka nie renderowała się drugi raz po nic
  const count = (list: Section[]) => list.reduce((n, s) => n + s.items.length, 0);
  return count(whole) > count(sections) ? whole : sections;
}

const withOverrides = (sections: Section[]) =>
  sections.map((sec) => ({ ...sec, items: applyPlaylistOverrides(sec.items) }));

export function peekLibraryCache(category: LibraryCategory, lang: Language): Section[] | null {
  const hit = librarySectionCache.get(libraryCacheKey(category, lang));
  if (!hit?.sections?.length) return null;
  return withOverrides(hit.sections);
}

const LIBRARY_PREFETCH_ORDER: YtLibraryCategory[] = [
  'playlists',
  'songs',
  'albums',
  'artists',
  'subscriptions',
  'history',
  'podcasts',
];

export function prefetchLibrary(lang: Language, except?: LibraryCategory) {
  void (async () => {
    for (const cat of LIBRARY_PREFETCH_ORDER) {
      if (cat === except) continue;
      await getLibrary(cat, lang);
    }
  })();
}

/** `whole` doczytuje wszystkie strony; bez niego wystarczą pierwsze dwie. */
export async function getLibrary(
  category: YtLibraryCategory,
  lang: Language,
  opts: {
    whole?: boolean;
    show?: LibraryEntry['show'];
    bypassCache?: boolean;
    strict?: boolean;
  } = {}
): Promise<Section[]> {
  if (!(await isLoggedIn())) return [];
  const hit = opts.bypassCache ? null : librarySectionCache.get(libraryCacheKey(category, lang));
  try {
    const entry =
      hit && Date.now() - hit.at < LIBRARY_CACHE_TTL_MS ? hit : await libraryHead(category, lang);
    if (opts.whole) await readWholeLibrary(entry, lang, opts.show);
    if (opts.whole && category === 'uploads') await sharpenUploads(entry, lang);
    return withOverrides(entry.sections);
  } catch (e) {
    const status = failureStatus(e);
    // pusta lista po błędzie sieci to nie pusta biblioteka
    if (opts.strict && status !== null)
      throw status === 401 ? new SessionExpiredError() : new Error(`library ${status}`);
    return [];
  }
}

export async function getUserPlaylists(lang: Language): Promise<Track[]> {
  if (!(await isLoggedIn())) return [];
  const [playlistSections, landingSections] = await Promise.all([
    // „Dodaj do playlisty” musi znać wszystkie playlisty, nie tylko pierwszą stronę biblioteki
    getLibrary('playlists', lang, { whole: true }),
    getLibrary('landing', lang),
  ]);
  const out: Track[] = [];
  const seen = new Set<string>();
  const pushPlaylist = (item: Track) => {
    if (item.type !== 'playlist' || seen.has(item.id)) return;
    seen.add(item.id);
    out.push(item);
  };
  for (const section of [...playlistSections, ...landingSections]) {
    for (const item of section.items) pushPlaylist(item);
  }
  if (!out.some((p) => p.title.toLowerCase().includes('liked'))) {
    for (const section of landingSections) {
      for (const item of section.items) {
        if (
          item.id.startsWith('VL') &&
          (item.title.toLowerCase().includes('liked') ||
            item.title.toLowerCase().includes('ulubione'))
        ) {
          pushPlaylist({ ...item, type: 'playlist' });
        }
      }
    }
  }
  return out;
}
