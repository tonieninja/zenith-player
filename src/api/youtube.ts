import { invoke } from '@tauri-apps/api/core';
import { storedFlag } from '../lyrics/flag';
import { Language, LANGUAGES, translations } from '../i18n';
import { getExploreLayout, moodLabel } from '../i18n/plugins';
import { pruneOldest } from '../utils/cache';
import { pickForYou } from '../utils/feed';
import { forgetPlaylist } from '../utils/playlists';
import { clearLyricsCache } from '../lyrics/fetch';
import { isYouTubeVideoId } from '../utils/covers';

// ciasteczko konta zna tylko backend, więc tu pamiętamy sam fakt zalogowania
let signedInCache: { value: boolean; ts: number } | null = null;
const SIGNED_IN_TTL = 45 * 1000;

export function clearAuthCache() {
  signedInCache = null;
}

// null = IPC nie odpowiedział; takiego wyniku nie zapamiętujemy, bo udawałby wylogowanie przez 45 s
const readSignedIn = () =>
  Promise.race([
    invoke<boolean>('ytm_signed_in'),
    new Promise<null>((resolve) => window.setTimeout(() => resolve(null), 8000)),
  ]).catch(() => null);

export async function isLoggedIn(): Promise<boolean> {
  if (signedInCache && Date.now() - signedInCache.ts < SIGNED_IN_TTL) return signedInCache.value;
  const value = await readSignedIn();
  if (typeof value !== 'boolean') return false;
  signedInCache = { value, ts: Date.now() };
  return value;
}

let lastVerifyNetworkError = false;
let lastVerifyInconclusive = false;
export function lastSessionCheckWasNetworkError(): boolean {
  return lastVerifyNetworkError;
}
export function lastSessionCheckWasInconclusive(): boolean {
  return lastVerifyInconclusive;
}

export async function verifyYtmSession(lang: Language): Promise<boolean> {
  lastVerifyNetworkError = false;
  lastVerifyInconclusive = false;
  if (!(await isLoggedIn())) return false;
  const state = await invoke<string>('ytm_session', { lang }).catch(() => 'network');
  lastVerifyNetworkError = state === 'network';
  lastVerifyInconclusive = state === 'inconclusive';
  return state === 'in';
}

export async function resolveLoginState(lang: Language, force = false): Promise<boolean> {
  if (force) clearAuthCache();
  if (!(await isLoggedIn())) return false;
  return verifyYtmSession(lang);
}

export async function waitForLogin(lang: Language, attempts = 5, gapMs = 700): Promise<boolean> {
  for (let i = 0; i < attempts; i += 1) {
    clearAuthCache();
    if (await resolveLoginState(lang)) return true;
    if (i < attempts - 1) await new Promise((r) => setTimeout(r, gapMs));
  }
  return false;
}

// tłumaczenia ma tylko frontend, a parser w backendzie potrzebuje kilku tekstów zastępczych
export const labels = (lang: Language) => {
  const t = translations[lang];
  return {
    unknownTrack: t.unknownTrack,
    variousArtists: t.variousArtists,
    sectionTitle: t.defaultSectionTitle,
    searchResults: t.searchResults,
  };
};

export interface Track {
  id: string;
  type: 'track' | 'album' | 'playlist' | 'artist' | 'profile' | 'podcast';
  title: string;
  artist: string;
  cover: string;
  coverSmall?: string;
  coverLarge?: string;
  durationSec?: number;
  artistId?: string;
  albumId?: string;
  album?: string;
  explicit?: boolean;
  /** Tylko w kolejce: dołożony przez użytkownika, więc gra przed resztą źródła. */
  added?: boolean;
  /** Tylko w kolejce: dociągnięty z radia, gdy źródło się skończyło. */
  similar?: boolean;
  /** „1,2 mld odtworzeń”, gotowy napis YouTube. */
  playCount?: string;
  /** Tylko w historii konta: token, którym wpis z niej znika. */
  historyToken?: string;
  /** Tylko w kolejce: propozycja wpleciona między utwory listy przy losowaniu. */
  suggested?: boolean;
  /** Dopisek po wykonawcy na karcie, np. „Singiel • wczoraj”. */
  note?: string;
}

export interface Section {
  /** Stały klucz półki, której tytuł zależy od języka, a YTM nie daje jej celu „Więcej”. */
  id?: string;
  title: string;
  items: Track[];
  more?: { browseId: string; params?: string };
  strapline?: string;
  layout?: 'list' | 'grid';
}

export interface LyricsLine {
  time: number;
  text: string;
  /** Drugi głos w duecie, rysowany po prawej. */
  right?: boolean;
  /** Chórki śpiewane w tle tej linii. */
  bg?: string;
}

export interface LyricsFailure {
  provider: string;
  reason: string;
}

export interface LyricsResult {
  provider: string;
  text: string | null;
  synced?: LyricsLine[];
  matchScore?: number;
  failures?: LyricsFailure[];
  via?: string;
  upgradedFrom?: string;
  /** Żadne źródło nie odpowiedziało (brak sieci, limity), więc to nie znaczy „brak tekstu”. */
  unreachable?: boolean;
  /** Utwór ma tekst we własnym pliku: w `.lrc` obok albo w tagach. */
  ownFile?: boolean;
}

export type LyricsProvider =
  | 'Auto'
  | 'File'
  | 'LRCLib'
  | 'Musixmatch'
  | 'YouTube Music'
  | 'LyricsGenius'
  | 'Lyrics.ovh'
  | 'LyricsPlus'
  | 'Boidu'
  | 'Unison'
  | 'Netease'
  | 'QQ Music'
  | 'Kugou';

export { getLyrics } from '../lyrics/fetch';

export const MOOD_BROWSE_ID = 'FEmusic_moods_and_genres_category';
const BROWSE_PARAMS_SEP = '::';
const moodBrowse = (params: string) => `${MOOD_BROWSE_ID}${BROWSE_PARAMS_SEP}${params}`;

export const moreBrowseId = (m: { browseId: string; params?: string }) =>
  m.params ? `${m.browseId}${BROWSE_PARAMS_SEP}${m.params}` : m.browseId;

function splitBrowseId(id: string): { browseId: string; params?: string } {
  const at = id.indexOf(BROWSE_PARAMS_SEP);
  if (at < 0) return { browseId: id };
  return { browseId: id.slice(0, at), params: id.slice(at + BROWSE_PARAMS_SEP.length) };
}

export function moodBrowseIdFor(categoryId: string): string | null {
  // kategorie pobrane na żywo i chipy Głównej mają za id samo zapytanie
  if (categoryId.includes(BROWSE_PARAMS_SEP)) return categoryId;
  const hit = [...MOODS_AND_MOMENTS, ...GENRES].find((c) => c.id === categoryId);
  return hit ? hit.browseId : null;
}

export const MOODS_AND_MOMENTS = [
  {
    id: 'chill',
    title: 'Chill',
    browseId: moodBrowse('ggMPOg1uX1JOQWZFeDByc2Jm'),
    color: '#4285F4',
  },
  {
    id: 'christmas',
    title: 'Christmas',
    browseId: moodBrowse('ggMPOg1uX280STVTNVQwRGZ0'),
    color: '#0F9D58',
  },
  {
    id: 'commute',
    title: 'Commute',
    browseId: moodBrowse('ggMPOg1uX044Z2o5WERLckpU'),
    color: '#F4B400',
  },
  {
    id: 'energize',
    title: 'Energize',
    browseId: moodBrowse('ggMPOg1uX2lRZUZiMnNrQnJW'),
    color: '#F4B400',
  },
  {
    id: 'feelgood',
    title: 'Feel good',
    browseId: moodBrowse('ggMPOg1uXzZQbDB5eThLRTQ3'),
    color: '#0F9D58',
  },
  {
    id: 'focus',
    title: 'Focus',
    browseId: moodBrowse('ggMPOg1uX0NvNGNhWThMYWRh'),
    color: '#9C27B0',
  },
  {
    id: 'gaming',
    title: 'Gaming',
    browseId: moodBrowse('ggMPOg1uX3NmUVV4Vzl3WGQ0'),
    color: '#009688',
  },
  {
    id: 'party',
    title: 'Party',
    browseId: moodBrowse('ggMPOg1uX2w1aW1CRDFTSUNo'),
    color: '#9C27B0',
  },
  {
    id: 'romance',
    title: 'Romance',
    browseId: moodBrowse('ggMPOg1uX1JCQnB2QXVYVEIz'),
    color: '#DB4437',
  },
  { id: 'sad', title: 'Sad', browseId: moodBrowse('ggMPOg1uX3NISTh4UmtWcFgz'), color: '#607D8B' },
  {
    id: 'sleep',
    title: 'Sleep',
    browseId: moodBrowse('ggMPOg1uX1MxaFQ3Z0JMZkN4'),
    color: '#673AB7',
  },
  {
    id: 'workout',
    title: 'Workout',
    browseId: moodBrowse('ggMPOg1uXzIxYkNac21YZ2Z0'),
    color: '#FF5722',
  },
];

export const GENRES = [
  {
    id: 'african',
    title: 'African',
    browseId: moodBrowse('ggMPOg1uX0UzWGxlRE5jMDVk'),
    color: '#0F9D58',
  },
  {
    id: 'arabic',
    title: 'Arabic',
    browseId: moodBrowse('ggMPOg1uX3VOQWxsblVZTFNE'),
    color: '#FF9800',
  },
  {
    id: 'autumn',
    title: 'Autumn',
    browseId: moodBrowse('ggMPOg1uXzl4dDJmbUJXVGVU'),
    color: '#795548',
  },
  {
    id: 'blues',
    title: 'Blues',
    browseId: moodBrowse('ggMPOg1uX2NXUkgxdW0zUHJp'),
    color: '#2196F3',
  },
  {
    id: 'bollywood',
    title: 'Bollywood & Indian',
    browseId: moodBrowse('ggMPOg1uX0JrcUJGUHhxaTFV'),
    color: '#9C27B0',
  },
  {
    id: 'classical',
    title: 'Classical',
    browseId: moodBrowse('ggMPOg1uX1N4VmduTmdUR3dm'),
    color: '#E0E0E0',
  },
  {
    id: 'country',
    title: 'Country & Americana',
    browseId: moodBrowse('ggMPOg1uX1RXcFlyZEpRb1d3'),
    color: '#2196F3',
  },
  {
    id: 'dance',
    title: 'Dance & electronic',
    browseId: moodBrowse('ggMPOg1uX1NPTld3SDN3WGs4'),
    color: '#00BCD4',
  },
  {
    id: 'decades',
    title: 'Decades',
    browseId: moodBrowse('ggMPOg1uX1V4cTVVT0JjY0xI'),
    color: '#4CAF50',
  },
  {
    id: 'family',
    title: 'Family',
    browseId: moodBrowse('ggMPOg1uXzMyY3J2SGM0bVh5'),
    color: '#03A9F4',
  },
  {
    id: 'folk',
    title: 'Folk & acoustic',
    browseId: moodBrowse('ggMPOg1uXzBTRFBmQ3N4b0R6'),
    color: '#00E676',
  },
  {
    id: 'hiphop',
    title: 'Hip-hop',
    browseId: moodBrowse('ggMPOg1uX2E4aVJuU05GOVQ0'),
    color: '#FF5722',
  },
  {
    id: 'indie',
    title: 'Indie & alternative',
    browseId: moodBrowse('ggMPOg1uX21NWWpBbU01SDgy'),
    color: '#9E9E9E',
  },
  {
    id: 'jpop',
    title: 'J-Pop',
    browseId: moodBrowse('ggMPOg1uXzAwSjVITDBZckJR'),
    color: '#E91E63',
  },
  { id: 'jazz', title: 'Jazz', browseId: moodBrowse('ggMPOg1uX3lPcDFRaE9wM1BS'), color: '#3F51B5' },
  {
    id: 'kpop',
    title: 'K-Pop',
    browseId: moodBrowse('ggMPOg1uX0JrbjBDOFFPSzJW'),
    color: '#AB47BC',
  },
  {
    id: 'latin',
    title: 'Latin',
    browseId: moodBrowse('ggMPOg1uX29wWTRjMHV1dWN5'),
    color: '#FFC107',
  },
  {
    id: 'mandopop',
    title: 'Mandopop & cantopop',
    browseId: moodBrowse('ggMPOg1uX2hXVUQwc0JTNXlE'),
    color: '#F44336',
  },
  {
    id: 'metal',
    title: 'Metal',
    browseId: moodBrowse('ggMPOg1uXzdlSXhKZ0hMV1Z4'),
    color: '#9E9E9E',
  },
  { id: 'pop', title: 'Pop', browseId: moodBrowse('ggMPOg1uX1BmNzc2V2p0YXJ5'), color: '#E040FB' },
  {
    id: 'rnb',
    title: 'R&B & soul',
    browseId: moodBrowse('ggMPOg1uX2JxQ2hxc2J5UFhR'),
    color: '#7E57C2',
  },
  {
    id: 'reggae',
    title: 'Reggae & caribbean',
    browseId: moodBrowse('ggMPOg1uX1JUc2lFcDFuUUth'),
    color: '#FFEB3B',
  },
  { id: 'rock', title: 'Rock', browseId: moodBrowse('ggMPOg1uXzJKTm5jUEZ5Uzlu'), color: '#F44336' },
  {
    id: 'soundtracks',
    title: 'Soundtracks & musicals',
    browseId: moodBrowse('ggMPOg1uX2tWZXBsRm05cHNR'),
    color: '#00BCD4',
  },
];

const browseCache = new Map<string, { data: Section[]; ts: number }>();
interface LibraryEntry {
  at: number;
  sections: Section[];
  next: string | null;
  rest?: Promise<void>;
}
const librarySectionCache = new Map<string, LibraryEntry>();
const searchCache = new Map<string, { data: SearchPage; ts: number }>();
const suggestCache = new Map<string, SearchSuggestions>();
const BROWSE_CACHE_LIMIT = 6;
const SEARCH_CACHE_LIMIT = 8;

// TTL sprawdzany tylko przy odczycie zostawiał wygasłe listy w pamięci, dopóki nie wypchnął ich limit
function dropExpired<T extends { ts: number }>(cache: Map<string, T>, ttl: number) {
  const now = Date.now();
  for (const [k, v] of cache) if (now - v.ts >= ttl) cache.delete(k);
}

let browseEpoch = 0;

export function clearCaches() {
  browseCache.clear();
  searchCache.clear();
  suggestCache.clear();
  void clearLyricsCache();
  browseEpoch += 1;
  // po wylogowaniu kolejne konto nie może dostać biblioteki ani playlist poprzedniego
  invalidateLibraryCache();
  deletedPlaylists.clear();
  renamedPlaylists.clear();
  artistCache.clear();
  savedNow.clear();
  // klucz nastrojów zna tylko „zalogowany czy nie”, więc grupa „Dla Ciebie” przeszłaby na inne konto
  moodGroupsCache.clear();
  lastMoodGroups.clear();
}

export function clearHomeBrowseCache() {
  browseEpoch += 1;
  for (const key of browseCache.keys()) {
    if (isHomeExploreCacheKey(key)) browseCache.delete(key);
  }
}

const isLibraryBrowseKey = (key: string) =>
  key.startsWith('FEmusic_liked_') ||
  key.startsWith('FEmusic_library_') ||
  key.startsWith('FEmusic_history');

// zapytanie biblioteki rozpoczęte przed wylogowaniem lub edycją nie może zapisać starych danych do cache
let libraryEpoch = 0;

export function invalidateLibraryCache() {
  libraryEpoch += 1;
  for (const key of browseCache.keys()) {
    if (isLibraryBrowseKey(key)) browseCache.delete(key);
  }
  librarySectionCache.clear();
  // odpowiedź w drodze pokazuje konto sprzed zmiany
  libraryHeads.clear();
  playlistCache.clear();
  playlistHeads.clear();
}

const PLAYLIST_OVERRIDE_MS = 10 * 60 * 1000;
const deletedPlaylists = new Map<string, number>();
const renamedPlaylists = new Map<string, { title: string; ts: number }>();

export function applyPlaylistOverrides<T extends { id: string; title: string }>(
  list: T[],
  now = Date.now()
): T[] {
  const out: T[] = [];
  for (const item of list) {
    const plain = toPlainPlaylistId(item.id);
    const del = deletedPlaylists.get(plain);
    if (del && now - del < PLAYLIST_OVERRIDE_MS) continue;
    const ren = renamedPlaylists.get(plain);
    out.push(ren && now - ren.ts < PLAYLIST_OVERRIDE_MS ? { ...item, title: ren.title } : item);
  }
  return out;
}

export function rememberPlaylistDeleted(id: string, now = Date.now()) {
  deletedPlaylists.set(toPlainPlaylistId(id), now);
  renamedPlaylists.delete(toPlainPlaylistId(id));
}

export function rememberPlaylistRenamed(id: string, title: string, now = Date.now()) {
  renamedPlaylists.set(toPlainPlaylistId(id), { title, ts: now });
}

async function invokeWithTimeout<T>(
  cmd: string,
  args?: Record<string, unknown>,
  ms = 15000
): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      invoke<T>(cmd, args),
      new Promise<T>((_, reject) => {
        timer = setTimeout(() => reject(new Error(`invoke ${cmd} timed out`)), ms);
      }),
    ]);
  } finally {
    if (timer) clearTimeout(timer);
  }
}

export interface HomeChip {
  id: string;
  title: string;
  browseId: string;
}

export interface HomeFeed {
  key: string;
  sections: Section[];
  quickPicks: Track[];
  chips: HomeChip[];
  more: boolean;
}

export interface HomePage {
  key: string;
  sections: Section[];
  quickPicks: Track[];
  more: boolean;
}

// YTM zmienia nazwę tej półki; samo „składanki” złapałoby też „Składanki dla Ciebie”
const QUICK_PICK_TITLES = [
  'quick picks',
  'song mixes',
  'szybki wybór',
  'szybkie wybory',
  'składanki na bazie utworu',
  'song-mixe',
  'mixes de canciones',
  'selecciones rápidas',
  'mix de titres',
  'mix brani',
  'scelte rapide',
  'mixes de músicas',
  'escolhas rápidas',
];
const homeNext = new Map<string, { token: string | null; visitor: string | null }>();
const homeMore = new Map<string, Section[]>();
const homeQuick = new Map<string, Track[]>();
const homeChips = new Map<string, { title: string; params: string }[]>();
const homePending = new Map<string, Promise<HomePage>>();

export async function homeFeedKey(lang: Language): Promise<string> {
  return `FEmusic_home:${lang}:${(await isLoggedIn()) ? '1' : '0'}`;
}

function splitQuickPicks(sections: Section[]): { sections: Section[]; quickPicks: Track[] } {
  const at = sections.findIndex(
    (s) =>
      QUICK_PICK_TITLES.some((k) => s.title.toLowerCase().includes(k)) &&
      s.items.some((i) => i.type === 'track')
  );
  if (at < 0) return { sections, quickPicks: [] };
  return {
    sections: sections.filter((_, i) => i !== at),
    quickPicks: sections[at].items.filter((i) => i.type === 'track'),
  };
}

// nazwy chipów YTM różnią się od nazw kategorii o tych samych params; chipy mają tę samą kolejność w każdym języku
const CHIP_ALIASES: Record<string, string> = {
  relax: 'chill',
  relaks: 'chill',
  'na drogę': 'commute',
  koncentracja: 'focus',
  smutna: 'sad',
  romans: 'romance',
  power: 'energize',
  entspannung: 'chill',
  arbeitsweg: 'commute',
  einschlafen: 'sleep',
  'desplazamientos diarios': 'commute',
  'sentirse bien': 'feelgood',
  amor: 'romance',
  détente: 'chill',
  'pour la route': 'commute',
  'energia pura': 'energize',
  'attività fisica': 'workout',
  'tragitto giornaliero': 'commute',
  benessere: 'feelgood',
  romantico: 'romance',
  malinconico: 'sad',
  riposo: 'sleep',
  'para treinar': 'workout',
  'para ouvir no trânsito': 'commute',
  positividade: 'feelgood',
  'para dormir': 'sleep',
};

function guestChipCategory(title: string): string | null {
  const name = title.trim().toLowerCase();
  const alias = CHIP_ALIASES[name];
  const hit = MOODS_AND_MOMENTS.find(
    (c) =>
      c.id === alias ||
      c.title.toLowerCase() === name ||
      LANGUAGES.some(
        ({ code }) => moodLabel(code, c.id, c.title, translations[code]).toLowerCase() === name
      )
  );
  return hit?.browseId ?? null;
}

function homeChipTargets(key: string): HomeChip[] {
  const authed = key.endsWith(':1');
  return (homeChips.get(key) ?? []).map(({ title, params }) => {
    // gość dostaje w kanale chipu półki po 10 pozycji, a strona kategorii ma ich więcej i „Więcej”
    const browseId =
      (!authed && guestChipCategory(title)) || `FEmusic_home${BROWSE_PARAMS_SEP}${params}`;
    return { id: browseId, title, browseId };
  });
}

export async function getHomeFeed(lang: Language): Promise<HomeFeed> {
  const key = await homeFeedKey(lang);
  let sections = await fetchBrowse('FEmusic_home', lang);
  if (sections.length === 0) {
    const landing = await getLibrary('landing', lang);
    if (landing.length) sections = landing;
  }
  const first = splitQuickPicks(sections);
  return {
    key,
    sections: dedupeSections([...first.sections, ...(homeMore.get(key) ?? [])]),
    quickPicks: first.quickPicks.length ? first.quickPicks : (homeQuick.get(key) ?? []),
    chips: homeChipTargets(key),
    more: Boolean(homeNext.get(key)?.token),
  };
}

/** Kolejna strona Głównej; równoległe wywołania dostają to samo zapytanie, bo token jest jednorazowy. */
export async function getHomeNextPage(lang: Language): Promise<HomePage> {
  const key = await homeFeedKey(lang);
  let run = homePending.get(key);
  if (!run) {
    run = fetchHomePage(key, lang).finally(() => homePending.delete(key));
    homePending.set(key, run);
  }
  return run;
}

async function fetchHomePage(key: string, lang: Language): Promise<HomePage> {
  const next = homeNext.get(key);
  if (!next?.token) return { key, sections: [], quickPicks: [], more: false };
  const cont = await browsePage(lang, { continuation: next.token, visitor: next.visitor });
  // Główna pobrana w międzyczasie od nowa ma własny token, a ta strona należy do poprzedniej
  if (homeNext.get(key) !== next) {
    return { key, sections: [], quickPicks: [], more: Boolean(homeNext.get(key)?.token) };
  }
  next.token = cont.next;
  const page = splitQuickPicks(dedupeSections(cont.sections));
  homeMore.set(key, dedupeSections([...(homeMore.get(key) ?? []), ...page.sections]));
  if (page.quickPicks.length && !homeQuick.has(key)) homeQuick.set(key, page.quickPicks);
  return { key, ...page, more: Boolean(next.token) };
}

/** Półki Głównej zależne od konta zebrane z kolejnych stron; gość dostaje pustą listę. */
export async function getForYou(
  lang: Language,
  onUpdate: (sections: Section[]) => void,
  cancelled: () => boolean
): Promise<Section[]> {
  const feed = await getHomeFeed(lang);
  if (!feed.key.endsWith(':1')) return [];
  let quick = feed.quickPicks;
  const pick = () =>
    pickForYou(
      dedupeSections([...feed.sections, ...(homeMore.get(feed.key) ?? [])]),
      quick.length ? { title: translations[lang].quickPicks, items: quick } : null,
      translations[lang]
    );
  onUpdate(pick());
  // limit, żeby jedno wejście w zakładkę nie pobierało całego kanału Głównej
  for (let i = 0, more = feed.more; more && i < 8 && !cancelled(); i++) {
    const page = await getHomeNextPage(lang).catch(() => null);
    if (!page) break;
    if (!quick.length) quick = page.quickPicks;
    more = page.more;
    if (page.sections.length || page.quickPicks.length) onUpdate(pick());
  }
  return pick();
}

const EXPLORE_ORDER = ['albums', 'trending', 'videos', 'carousel'] as const;

function orderExploreSectionsData(sections: Section[]): Section[] {
  return [...sections]
    .map((section, index) => {
      const priority = EXPLORE_ORDER.indexOf(getExploreLayout(section.title));
      return { section, index, priority };
    })
    .sort((a, b) => a.priority - b.priority || a.index - b.index)
    .map((e) => e.section);
}

export interface ChartsPage {
  sections: Section[];
  countries: string[];
  /** Kraj, dla którego YouTube dał listy; bez własnych list kraj dostaje światowe. */
  country: string;
}

/** Listy przebojów kraju, z pierwszą rozłożoną od razu na utwory. */
export async function getCharts(lang: Language, country: string): Promise<ChartsPage> {
  const page = await browsePage(lang, { browseId: 'FEmusic_charts', params: country || null });
  const lists = page.sections.flatMap((s) => s.items).filter((i) => i.type === 'playlist');
  const top = lists.find(isTrending20) ?? lists[0];
  const songs = top ? (await loadPlaylistItems(top.id, lang).catch(() => null))?.items : null;
  return {
    sections: [...(songs?.length ? [{ title: top.title, items: songs }] : []), ...page.sections],
    countries: page.countries,
    country: page.country ?? '',
  };
}

// „Trending 20 Germany”, „20 utworów na czasie – Niemcy”: w każdym języku zgadza się tylko liczba
const isTrending20 = (i: Track) => /\b20\b/.test(i.title);

export const getNewReleases = (lang: Language) => fetchBrowse('FEmusic_new_releases', lang);

// „Na czasie” w Odkrywaj idzie za krajem łącza, więc wybrany kraj ma swoją listę ze strony przebojów
async function chosenCountryTop(lang: Language): Promise<Track[]> {
  if (!localStorage.getItem('zenith_region')) return [];
  const charts = await fetchBrowse('FEmusic_charts', lang);
  const top = charts.flatMap((s) => s.items).find(isTrending20);
  return top ? (await loadPlaylistItems(top.id, lang)).items : [];
}

export async function getExplore(lang: Language): Promise<Section[]> {
  const [page, top] = await Promise.all([
    fetchBrowse('FEmusic_explore', lang),
    chosenCountryTop(lang).catch(() => []),
  ]);
  let explore = top.length
    ? page.map((s) =>
        getExploreLayout(s.title) === 'trending' ? { title: s.title, items: top } : s
      )
    : page;
  if (explore.length === 0) {
    explore = await fetchBrowse('FEmusic_new_releases', lang);
  }
  const merged = dedupeSections(explore);
  return orderExploreSectionsData(merged.filter((s) => s.items.length > 0));
}

export async function getMoodPlaylist(browseId: string, lang: Language): Promise<Section[]> {
  try {
    return await fetchBrowse(browseId, lang);
  } catch {
    return [];
  }
}

const isPersonalMix = (t: Track) => /^(VL)?RDTMAK/.test(t.id);

// Supermix i miksy nastroju zalogowany dostaje tylko w kanale Głównej z chipem o tej samej nazwie
async function getMoodMixes(name: string, lang: Language): Promise<Track[]> {
  const key = await homeFeedKey(lang);
  if (!key.endsWith(':1')) return [];
  if (!homeChips.has(key)) await fetchBrowse('FEmusic_home', lang);
  const want = name.trim().toLowerCase();
  const chip = homeChips.get(key)?.find((c) => c.title.trim().toLowerCase() === want);
  if (!chip) return [];
  const feed = await fetchBrowse(`FEmusic_home${BROWSE_PARAMS_SEP}${chip.params}`, lang);
  return feed.find((s) => s.items.some(isPersonalMix))?.items.filter(isPersonalMix) ?? [];
}

/** Strona nastroju; bez własnej półki miksów dostaje na górze miksy z chipu Głównej. */
export async function getMoodPage(
  browseId: string,
  name: string | undefined,
  lang: Language
): Promise<Section[]> {
  const withMixes = Boolean(name) && !browseId.startsWith('FEmusic_home');
  const [page, mixes] = await Promise.all([
    getMoodPlaylist(browseId, lang),
    withMixes ? getMoodMixes(name!, lang).catch(() => []) : Promise.resolve([]),
  ]);
  if (!mixes.length || page.some((s) => s.items.some(isPersonalMix))) return page;
  return [{ title: translations[lang].mixesForYou, items: mixes }, ...page];
}

export interface MoodCategory {
  id: string;
  title: string;
  browseId: string;
  color: string;
}

export interface MoodGroup {
  title: string;
  items: MoodCategory[];
}

const moodGroupsCache = new Map<string, { at: number; groups: MoodGroup[] }>();
const lastMoodGroups = new Map<Language, MoodGroup[]>();

export function peekMoodGroups(lang: Language): MoodGroup[] | null {
  return lastMoodGroups.get(lang) ?? null;
}

/** Nastroje i gatunki z YTM w języku interfejsu, z grupą „Dla Ciebie” po zalogowaniu; null przy błędzie. */
export async function getMoodGroups(lang: Language): Promise<MoodGroup[] | null> {
  const key = await homeFeedKey(lang);
  const hit = moodGroupsCache.get(key);
  if (hit && Date.now() - hit.at < 30 * 60_000) return hit.groups;
  const groups = await invokeWithTimeout<MoodGroup[]>('ytm_mood_groups', { lang }, 12000).catch(
    () => []
  );
  if (!groups.length) return null;
  moodGroupsCache.set(key, { at: Date.now(), groups });
  lastMoodGroups.set(lang, groups);
  return groups;
}

export interface ArtistHeader {
  name: string;
  description: string;
  subscribers: string;
  listeners: string;
  banner: string;
  songsId: string | null;
  songsTitle: string;
  shuffleId: string | null;
  radioId: string | null;
  channelId: string | null;
  subscribed: boolean;
}

export type ArtistPage = { header: ArtistHeader | null; sections: Section[] };

/** Strona browse rozłożona przez backend; chips to chipy Głównej, a header nagłówek wykonawcy. */
type BrowsePage = {
  sections: Section[];
  next: string | null;
  visitor: string | null;
  chips: { title: string; params: string }[];
  header: ArtistHeader | null;
  countries: string[];
  country: string | null;
};

type BrowseArgs = {
  browseId?: string;
  params?: string | null;
  continuation?: string;
  visitor?: string | null;
};

const browsePage = (lang: Language, args: BrowseArgs, ms = 12000) =>
  invokeWithTimeout<BrowsePage>(
    'ytm_browse_page',
    {
      lang,
      labels: labels(lang),
      browseId: null,
      params: null,
      continuation: null,
      visitor: null,
      ...args,
    },
    ms
  );

const artistCache = new Map<string, { data: ArtistPage; ts: number }>();
const ARTIST_CACHE_MS = 120_000;
// najechanie na kartę wykonawcy i klik chwilę później dzielą jedno zapytanie
const artistInflight = new Map<string, Promise<ArtistPage>>();
// gość bez ciasteczek dostaje „Więcej” z params kanału tylko z visitorData odpowiedzi, która dała ten link
const subpageVisitor = new Map<string, string>();

export async function getArtistPage(browseId: string, lang: Language): Promise<ArtistPage> {
  const key = `${browseId}:${lang}`;
  const cached = artistCache.get(key);
  if (cached && Date.now() - cached.ts < ARTIST_CACHE_MS) return cached.data;
  let task = artistInflight.get(key);
  if (!task) {
    task = fetchArtistPage(browseId, lang, key).finally(() => artistInflight.delete(key));
    artistInflight.set(key, task);
  }
  return task;
}

async function fetchArtistPage(browseId: string, lang: Language, key: string): Promise<ArtistPage> {
  // jak getMoodPlaylist: błąd daje pustą stronę z przyciskiem „Ponów”, nie wyjątek
  const raw = await browsePage(lang, { browseId }).catch(() => null);
  const page: ArtistPage = {
    header: raw?.header ?? null,
    sections: dedupeSections(raw?.sections ?? []),
  };
  const visitor = raw?.visitor;
  if (typeof visitor === 'string') {
    for (const s of page.sections) {
      if (s.more?.params) subpageVisitor.set(moreBrowseId(s.more), visitor);
    }
    pruneOldest(subpageVisitor, 60);
  }
  if (page.sections.length) {
    dropExpired(artistCache, ARTIST_CACHE_MS);
    artistCache.set(key, { data: page, ts: Date.now() });
    pruneOldest(artistCache, 20);
  }
  return page;
}

function dedupeSections(sections: Section[]): Section[] {
  const seen = new Set<string>();
  return sections
    .filter((s) => {
      const key = s.title.toLowerCase().trim();
      if (!key) return false;
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    })
    .map((s) => {
      // YouTube potrafi dać ten sam utwór dwa razy w półce; zdublowany klucz React gubi kafelki
      const ids = new Set<string>();
      const items = s.items.filter((i) => {
        if (ids.has(i.id)) return false;
        ids.add(i.id);
        return true;
      });
      return items.length === s.items.length ? s : { ...s, items };
    });
}

function isHomeExploreCacheKey(cacheKey: string): boolean {
  return (
    cacheKey.startsWith('FEmusic_home:') ||
    cacheKey.startsWith('FEmusic_explore:') ||
    cacheKey.startsWith('FEmusic_charts:') ||
    cacheKey.startsWith('FEmusic_new_releases:')
  );
}

async function fetchBrowse(browseId: string, lang: Language): Promise<Section[]> {
  const authed = (await isLoggedIn()) ? '1' : '0';
  const cacheKey = `${browseId}:${lang}:${authed}`;
  const cached = browseCache.get(cacheKey);
  const ttl =
    browseId.startsWith('FEmusic_home') || browseId.startsWith('FEmusic_explore') ? 180000 : 120000;
  if (cached && Date.now() - cached.ts < ttl) {
    // przy limicie 6 wpisów kilka stron nastrojów wypychałoby Główną, choć wraca się do niej najczęściej
    browseCache.delete(cacheKey);
    browseCache.set(cacheKey, cached);
    return cached.data;
  }
  const epoch = browseEpoch;

  return Promise.race([
    fetchBrowseUncached(browseId, lang, cacheKey, epoch),
    new Promise<Section[]>((resolve) => window.setTimeout(() => resolve([]), 14000)),
  ]).catch(() => [] as Section[]);
}

// kod HTTP z błędu backendu; null to odpowiedź z kluczem error, a 0 brak odpowiedzi
function failureStatus(e: unknown): number | null {
  const text = e instanceof Error ? e.message : String(e);
  const http = /^HTTP (\d{3})/.exec(text);
  if (http) return Number(http[1]);
  return text.startsWith('ytm error') ? null : 0;
}

async function fetchBrowseUncached(
  rawBrowseId: string,
  lang: Language,
  cacheKey: string,
  epoch = browseEpoch
): Promise<Section[]> {
  const { browseId, params } = splitBrowseId(rawBrowseId);

  const libEpoch = libraryEpoch;
  const store = (result: Section[]) => {
    if (isHomeExploreCacheKey(cacheKey) && epoch !== browseEpoch) return result;
    if (isLibraryBrowseKey(cacheKey) && libEpoch !== libraryEpoch) return result;
    browseCache.set(cacheKey, { data: result, ts: Date.now() });
    pruneOldest(browseCache, BROWSE_CACHE_LIMIT);
    return result;
  };

  let page: BrowsePage;
  try {
    page = await browsePage(
      lang,
      { browseId, params: params ?? null, visitor: subpageVisitor.get(rawBrowseId) ?? null },
      12000
    );
  } catch {
    return [];
  }
  if (browseId === 'FEmusic_home' && !params) {
    homeNext.set(cacheKey, { token: page.next, visitor: page.visitor });
    homeMore.delete(cacheKey);
    homeQuick.delete(cacheKey);
    homeChips.set(cacheKey, page.chips);
  }
  const result = dedupeSections(page.sections);
  return result.length ? store(result) : [];
}

const SONGS_PARAMS = 'EgWKAQIIAWoKEAMQBBAJEAoQBQ==';
export const VIDEOS_PARAMS = 'EgWKAQIQAWoKEAMQBBAJEAoQBQ==';

export interface SearchChip {
  title: string;
  params: string;
}

export interface SearchPage {
  sections: Section[];
  chips: SearchChip[];
}

export interface SearchSuggestion {
  query: string;
  runs: { text: string; bold: boolean }[];
}

export interface SearchSuggestions {
  texts: SearchSuggestion[];
  items: Track[];
}

// backend odrzuca zapytanie samym tekstem, a wywołujący czytają e.message
const ytm = <T>(cmd: string, args: Record<string, unknown>) =>
  invoke<T>(cmd, args).catch((e: unknown) => {
    throw e instanceof Error ? e : new Error(String(e));
  });

type SearchResult = SearchPage & { next: string | null };

const searchRequest = (
  lang: Language,
  query: string | null,
  params?: string | null,
  continuation?: string | null
) =>
  ytm<SearchResult>('ytm_search', {
    lang,
    labels: labels(lang),
    query,
    params: params ?? null,
    continuation: continuation ?? null,
  });

export async function getSearchSuggestions(
  input: string,
  lang: Language
): Promise<SearchSuggestions> {
  const q = input.trim();
  const key = `${q.toLowerCase()}:${lang}`;
  const hit = suggestCache.get(key);
  if (hit) return hit;
  const data = await ytm<SearchSuggestions>('ytm_suggestions', {
    lang,
    labels: labels(lang),
    input: q,
  });
  suggestCache.set(key, data);
  pruneOldest(suggestCache, 60);
  return data;
}

/** Strona wyników jednego chipa; `next` to token kolejnej strony albo null na końcu listy. */
export async function searchFilterPage(
  query: string,
  params: string,
  lang: Language,
  continuation?: string | null
): Promise<{ items: Track[]; next: string | null }> {
  const page = continuation
    ? await searchRequest(lang, null, null, continuation)
    : await searchRequest(lang, query.trim(), params);
  return { items: page.sections.flatMap((s) => s.items), next: page.next };
}

// import listy: 429 albo strona weryfikacji ma zatrzymać import, a nie liczyć się jako brak dopasowania
export async function searchSongsStrict(query: string, lang: Language): Promise<Track[]> {
  const { sections } = await searchRequest(lang, query.trim(), SONGS_PARAMS);
  return sections.flatMap((s) => s.items).filter((i) => i.type === 'track');
}

const VIDEO_NOISE =
  /\b(official|music|lyrics?|video|audio|visuali[sz]er|hd|hq|4k|explicit|uncensored|fixed|english|cc|mv)\b/gi;
const letters = (s: string) =>
  s
    .normalize('NFKD')
    .replace(/[^\p{L}\p{N}]/gu, '')
    .toLowerCase();

// wrzutka fana ma w tytule „Wykonawca - Utwór (Official Video)”, a ta sama piosenka w YouTube Music tylko „Utwór”
export function songOfVideo(title: string, uploader: string): { song: string; artist: string }[] {
  const parts = title
    .replace(/\([^)]*\)|\[[^\]]*\]|【[^】]*】/g, ' ')
    .replace(/["'“”‘’`]+/g, ' ')
    .split(/\s[-–—|]\s/)
    .map((s) => s.replace(VIDEO_NOISE, ' ').replace(/\s+/g, ' ').trim())
    .filter(Boolean);
  if (parts.length >= 2) {
    return [
      { artist: parts[0], song: parts[1] },
      { artist: parts[1], song: parts[0] },
    ];
  }
  return [{ artist: uploader.replace(/\s*-\s*Topic$|VEVO$/i, '').trim(), song: parts[0] ?? title }];
}

function sameSong(track: Track, found: Track[]): Track[] {
  const wants = songOfVideo(track.title, track.artist).map((w) => ({
    s: letters(w.song),
    a: letters(w.artist),
  }));
  return found.filter((f) => {
    const t = letters(f.title);
    const fa = letters(f.artist);
    return (
      f.id !== track.id &&
      wants.some(
        ({ s, a }) =>
          (t === s || (s.length >= 3 && t.startsWith(s)) || (t.length >= 3 && s.startsWith(t))) &&
          (!a || fa.includes(a) || (fa.length >= 3 && a.includes(fa)))
      )
    );
  });
}

export const pickSongTwins = (track: Track, found: Track[]): string[] =>
  sameSong(track, found)
    .map((f) => f.id)
    .slice(0, 3);

export async function findSongTwins(track: Track, lang: Language): Promise<string[]> {
  const [w] = songOfVideo(track.title, track.artist);
  try {
    return pickSongTwins(track, await searchSongsStrict(`${w.song} ${w.artist}`, lang));
  } catch {
    return [];
  }
}

// koncert, cover albo sam napis z tekstem to nie teledysk tej piosenki
const OTHER_TAKE =
  /\b(live|lyrics?|karaoke|cover|remix|acoustic|instrumental|slowed|sped|nightcore|reaction|teaser|trailer|audio|na żywo|akustycz\w*|en vivo|ao vivo|en directo|dal vivo|unplugged)\b/i;

export function pickVideoTwin(song: Track, found: Track[]): Track | undefined {
  const twins = sameSong(song, found).filter(
    (f) => !OTHER_TAKE.test(f.title) || OTHER_TAKE.test(song.title)
  );
  return twins.find((f) => letters(f.title) === letters(song.title)) ?? twins[0];
}

/** Teledysk piosenki, która sama ma tylko okładkę; gość nie dostaje od YouTube pary piosenka–teledysk. */
export async function findVideoTwin(song: Track, lang: Language): Promise<Track | undefined> {
  const [w] = songOfVideo(song.title, song.artist);
  const { items } = await searchFilterPage(`${w.song} ${w.artist}`, VIDEOS_PARAMS, lang);
  return pickVideoTwin(
    song,
    items.filter((i) => i.type === 'track')
  );
}

/** Inne nagrania zablokowanego utworu: najpierw piosenka, potem teledysk, bo mają osobne licencje i blokady. */
export async function findOtherVersions(track: Track, lang: Language): Promise<string[]> {
  const [songs, video] = await Promise.all([
    findSongTwins(track, lang),
    findVideoTwin(track, lang).catch(() => undefined),
  ]);
  const ids = [songs[0], video?.id, ...songs.slice(1)];
  return [...new Set(ids.filter((id) => id !== undefined))];
}

// Enter, zmiana języka i ponowienie potrafią zapytać o to samo naraz; drugie wywołanie czeka na pierwsze
const searchInflight = new Map<string, Promise<SearchPage>>();

export async function searchMusic(query: string, lang: Language): Promise<Section[]> {
  return (await searchMusicPage(query, lang)).sections;
}

export async function searchMusicPage(query: string, lang: Language): Promise<SearchPage> {
  const q = query.trim();
  if (!q) return { sections: [], chips: [] };
  const cacheKey = `${q.toLowerCase()}:${lang}`;
  const cached = searchCache.get(cacheKey);
  if (cached && Date.now() - cached.ts < 60000) return cached.data;
  let task = searchInflight.get(cacheKey);
  if (!task) {
    task = runSearch(q, lang, cacheKey).finally(() => searchInflight.delete(cacheKey));
    searchInflight.set(cacheKey, task);
  }
  return task;
}

async function runSearch(q: string, lang: Language, cacheKey: string): Promise<SearchPage> {
  const t = translations[lang];
  let failed = 0;
  let chips: SearchChip[] = [];
  const run = (params?: string) =>
    searchRequest(lang, q, params).then(
      (page) => {
        if (!params) chips = page.chips;
        return page.sections;
      },
      () => {
        failed += 1;
        return [] as Section[];
      }
    );
  const [mixed, songs] = await Promise.all([run(), run(SONGS_PARAMS)]);
  const merged = mergeSearchSections(mixed, songs, t);
  const sections = merged.length > 0 ? merged : await searchFallback(q, t);
  // bez sieci oba zapytania padają i lista jest pusta; „brak wyników” wmówiłby, że utworu nie ma
  if (!sections.length && failed === 2) throw new Error('search failed');
  const data = { sections, chips };
  if (sections.length > 0) {
    searchCache.set(cacheKey, { data, ts: Date.now() });
    pruneOldest(searchCache, SEARCH_CACHE_LIMIT);
  }
  return data;
}

function mergeSearchSections(a: Section[], b: Section[], t: TranslationBundle): Section[] {
  const out: Section[] = [];
  const seenTitles = new Set<string>();
  const seenIds = new Set<string>();
  // karta najlepszego wyniku poza kartą wykonawcy nie podaje wykonawcy, a filtr utworów go zna
  const songs = new Map(b.flatMap((s) => s.items).map((i) => [i.id, i.artist]));
  const push = (section: Section) => {
    const items = section.items
      .filter((item) => {
        if (seenIds.has(item.id)) return false;
        seenIds.add(item.id);
        return true;
      })
      .map((item) => (item.artist ? item : { ...item, artist: songs.get(item.id) ?? '' }));
    if (!items.length) return;
    const title = section.title || t.searchResults;
    if (seenTitles.has(title)) {
      const existing = out.find((s) => s.title === title);
      if (existing) existing.items.push(...items);
      return;
    }
    seenTitles.add(title);
    out.push({ title, items });
  };
  a.forEach(push);
  b.forEach(push);
  return out;
}

const inflightStreams = new Map<string, Promise<string | null>>();

function normalizeStreamUrl(raw: unknown): string | null {
  if (typeof raw !== 'string' || !raw.trim()) return null;
  const line = raw
    .split(/\r?\n/)
    .map((s) => s.trim())
    .find((s) => s.startsWith('http://') || s.startsWith('https://'));
  if (!line) return null;
  if (line.startsWith('http://127.0.0.1/') || line.startsWith('http://localhost/')) {
    return line;
  }
  return line;
}

const STREAM_INVOKE_TIMEOUT_MS = 125_000;

/** Adres utworu; z tytułem i wykonawcą Rust najpierw szuka go w lokalnej bibliotece. */
export async function getAudioStream(
  track: Pick<Track, 'id'> & Partial<Track>,
  fresh = false
): Promise<string | null> {
  const videoId = track.id;
  // plik z dysku też idzie przez Rust, który poda adres do niego
  if (!videoId?.trim() || !/^[\w-]{11}$/.test(videoId)) return null;

  if (!fresh) {
    const existing = inflightStreams.get(videoId);
    if (existing) return existing;
  }

  const { title, artist = '', durationSec } = track;
  const hint = title ? { title, artist, duration: durationSec ?? null } : null;
  const task: Promise<string | null> = (async () => {
    for (let attempt = 0; attempt < 2; attempt += 1) {
      const started = Date.now();
      try {
        const raw = await invokeWithTimeout<unknown>(
          'track_stream_url',
          { videoId, track: hint, fresh: fresh || null },
          STREAM_INVOKE_TIMEOUT_MS
        );
        return normalizeStreamUrl(raw);
      } catch {
        if (Date.now() - started > 5000) return null;
      }
      if (attempt < 1) {
        await new Promise((r) => setTimeout(r, 400));
      }
    }
    return null;
  })().finally(() => {
    // starsze zapytanie kończące się po nowszym (fresh) nie może skasować jego wpisu
    if (inflightStreams.get(videoId) === task) inflightStreams.delete(videoId);
  });

  inflightStreams.set(videoId, task);
  return task;
}

export function isGeneratedMixId(id: string): boolean {
  return toPlainPlaylistId(id).startsWith('RD');
}

export function toPlaylistBrowseId(id: string): string {
  const raw = (id || '').trim();
  if (!raw) return raw;
  if (
    raw.startsWith('VL') ||
    raw.startsWith('FE') ||
    raw.startsWith('UC') ||
    raw.startsWith('MPRE') ||
    raw.startsWith('MPSP')
  ) {
    return raw;
  }
  if (/^(PL|OL|LM|UU|RD)/.test(raw)) return `VL${raw}`;
  return raw;
}

export function playlistBrowseCandidates(browseId: string): string[] {
  const raw = (browseId || '').trim();
  if (!raw) return [];
  if (isGeneratedMixId(raw)) return [toPlaylistBrowseId(toPlainPlaylistId(raw))];
  return Array.from(new Set([toPlaylistBrowseId(raw), raw].filter(Boolean)));
}

/** To, co o liście mówi nagłówek jej strony. */
export type PlaylistInfo = {
  /** Kolekcja otwarta z linku nie ma nazwy skąd indziej. */
  title?: string;
  /** Pod tym id lista trafia do biblioteki; album ma tu listę audio, nie swoje MPRE…. */
  playlistId?: string;
  /** Brak, gdy YouTube nie pozwala zapisać: własna playlista albo miks. */
  saved?: boolean;
  /** Token propozycji, tylko przy własnej playliście. */
  suggest?: string;
};

/** `partial`: strona opuszczona w trakcie wczytywania, więc „Wstecz” otwiera ją od nowa. */
export type OpenedCollection = Track & PlaylistInfo & { partial?: boolean };

export type PlaylistLoad = PlaylistInfo & {
  items: Track[];
  status: 'ok' | 'empty' | 'failed';
  /** Któraś kolejna strona nie doszła, więc to nie jest cała lista. */
  cut?: boolean;
};

/** Przełącznik strojenia radia nad „Następne” (Wszystko, Popularne…) z endpointem nowej kolejki. */
export type RadioChip = { label: string; playlistId: string; params: string; selected: boolean };
export type RadioTune = Pick<RadioChip, 'playlistId' | 'params'>;

type NextQueue = { tracks: Track[]; chips: RadioChip[] };

const nextQueue = (lang: Language, playlistId: string, videoId?: string, params?: string) =>
  invoke<NextQueue>('ytm_next_queue', {
    lang,
    labels: labels(lang),
    videoId: videoId ?? null,
    playlistId,
    params: params ?? null,
  });

const fetchRadio = (videoId: string, lang: Language, tune: RadioTune) =>
  nextQueue(lang, tune.playlistId, videoId, tune.params);

export async function getRadioTracks(
  videoId: string,
  lang: Language,
  keepSeed = false,
  tune: RadioTune = { playlistId: `RDAMVM${videoId}`, params: 'wAEB' }
): Promise<Track[]> {
  if (!isYouTubeVideoId(videoId)) return [];
  const { tracks } = await fetchRadio(videoId, lang, tune);
  return tracks.filter((t) => t.type === 'track' && (keepSeed || t.id !== videoId));
}

/** Przełączniki radia lub miksu w języku interfejsu; album i zwykła playlista ich nie mają. */
export async function getRadioChips(
  videoId: string,
  playlistId: string,
  lang: Language
): Promise<RadioChip[]> {
  if (!isYouTubeVideoId(videoId)) return [];
  return (await fetchRadio(videoId, lang, { playlistId, params: 'wAEB' })).chips;
}

const refsCache = new Map<string, Pick<Track, 'artistId' | 'albumId' | 'album'>>();

// wykonawca i album dla utworu z pamięci, kolejki albo historii, które nie mają ich id
export async function getTrackRefs(
  videoId: string,
  lang: Language
): Promise<Pick<Track, 'artistId' | 'albumId' | 'album'>> {
  const hit = refsCache.get(videoId);
  if (hit) return hit;
  const list = await getRadioTracks(videoId, lang, true);
  // pierwsza pozycja to ten utwór albo, dla teledysku, jego wersja audio
  const seed = list.find((x) => x.id === videoId) ?? list[0];
  const refs = seed ? { artistId: seed.artistId, albumId: seed.albumId, album: seed.album } : {};
  if (seed) {
    refsCache.set(videoId, refs);
    pruneOldest(refsCache, 200);
  }
  return refs;
}

const MIX_CONTINUATION_PAGES = 2;
const PLAYLIST_CONTINUATION_PAGES = 50;

async function loadWatchQueue(playlistId: string, lang: Language): Promise<Track[]> {
  return (await nextQueue(lang, playlistId)).tracks;
}

/** Strona albumu lub playlisty z backendu; `empty` to lista bez utworów, a nie błąd. */
type PlaylistPage = {
  tracks: Track[];
  next: string | null;
  empty: boolean;
  albumArtist: string;
  title?: string;
  playlistId?: string | null;
  saved?: boolean | null;
  suggest?: string | null;
};

const playlistPage = (lang: Language, browseId: string | null, continuation: string | null) =>
  invoke<PlaylistPage>('ytm_playlist_page', {
    lang,
    labels: labels(lang),
    browseId,
    continuation,
  });

export const playlistSuggestions = (token: string, lang: Language) =>
  invoke<{ tracks: Track[]; next: string | null }>('ytm_playlist_suggestions', {
    lang,
    labels: labels(lang),
    continuation: token,
  });

// ponowne wejście w album lub playlistę nie czeka na YouTube; listy LM, SE, WL i miksy RD zmieniają się same
const playlistCache = new Map<string, { res: PlaylistLoad; ts: number }>();
// pierwsza strona pobrana po najechaniu na kartę; klik czeka na nią zamiast wysyłać to samo zapytanie
const playlistHeads = new Map<string, { task: Promise<PlaylistPage | null>; ts: number }>();
const PLAYLIST_CACHE_MS = 120_000;

async function fetchPlaylistHead(id: string, lang: Language): Promise<PlaylistPage> {
  const key = `${id}:${lang}`;
  const pre = playlistHeads.get(key);
  playlistHeads.delete(key);
  const early = pre && Date.now() - pre.ts < PLAYLIST_CACHE_MS ? await pre.task : null;
  return early ?? playlistPage(lang, id, null);
}

/** Najechanie na kartę albumu lub playlisty: pierwsza strona rusza, zanim padnie klik. */
export function prefetchPlaylist(browseId: string, lang: Language) {
  const hit = playlistCache.get(`${browseId}:${lang}`);
  if (!isEditablePlaylist(browseId) || (hit && Date.now() - hit.ts < PLAYLIST_CACHE_MS)) return;
  const id = playlistBrowseCandidates(browseId)[0];
  if (!id || playlistHeads.has(`${id}:${lang}`)) return;
  const key = `${id}:${lang}`;
  const task = fetchPlaylistHead(id, lang).catch(() => null);
  playlistHeads.set(key, { task, ts: Date.now() });
  pruneOldest(playlistHeads, 8);
  // nieklikniętą kartę trzymałby całą stronę albumu do końca sesji
  setTimeout(() => {
    if (playlistHeads.get(key)?.task === task) playlistHeads.delete(key);
  }, PLAYLIST_CACHE_MS);
}

export async function loadPlaylistItems(
  browseId: string,
  lang: Language,
  onPage?: (items: Track[], info?: PlaylistInfo) => void,
  isStale?: () => boolean,
  fresh = false
): Promise<PlaylistLoad> {
  const cacheKey = `${browseId}:${lang}`;
  const cacheable = isEditablePlaylist(browseId);
  const hit = cacheable && !fresh ? playlistCache.get(cacheKey) : undefined;
  if (hit && Date.now() - hit.ts < PLAYLIST_CACHE_MS) {
    onPage?.(hit.res.items.slice(), hit.res);
    return hit.res;
  }
  const epoch = libraryEpoch;
  const ids = playlistBrowseCandidates(browseId);
  const generated = isGeneratedMixId(browseId);
  const maxPages = generated ? MIX_CONTINUATION_PAGES : PLAYLIST_CONTINUATION_PAGES;
  let sawEmpty = false;
  for (let attempt = 0; attempt < 2; attempt += 1) {
    if (attempt > 0) {
      await new Promise((r) => setTimeout(r, 450));
    }
    for (const id of ids) {
      try {
        const head = await fetchPlaylistHead(id, lang);
        if (head.empty) {
          sawEmpty = true;
          continue;
        }
        const tracks: Track[] = [];
        const seen = new Set<string>();
        const various = translations[lang].variousArtists;
        const { albumArtist } = head;
        const addFrom = (page: Track[]) => {
          let added = 0;
          for (const t of page) {
            if (!seen.has(t.id)) {
              seen.add(t.id);
              tracks.push(albumArtist && t.artist === various ? { ...t, artist: albumArtist } : t);
              added += 1;
            }
          }
          return added;
        };
        addFrom(head.tracks);
        const info: PlaylistInfo = {
          title: head.title || undefined,
          playlistId: head.playlistId ?? undefined,
          saved: head.saved ?? undefined,
          suggest: head.suggest ?? undefined,
        };
        if (tracks.length) onPage?.(tracks.slice(), info);
        let token = head.next;
        let cut = false;
        // porzucony widok nie musi ściągać i parsować kolejnych 50 stron
        for (let round = 0; token && round < maxPages && !isStale?.(); round += 1) {
          let cont: PlaylistPage;
          try {
            cont = await playlistPage(lang, null, token);
          } catch {
            cut = true;
            break;
          }
          if (!addFrom(cont.tracks)) break;
          onPage?.(tracks.slice(), info);
          token = cont.next !== token ? cont.next : null;
        }
        if (tracks.length) {
          const res: PlaylistLoad = { items: tracks, status: 'ok', cut, ...info };
          // lista ucięta przez porzucony widok, błąd strony albo edycję w trakcie nie może udawać całej
          if (cacheable && !cut && !isStale?.() && epoch === libraryEpoch) {
            dropExpired(playlistCache, PLAYLIST_CACHE_MS);
            playlistCache.set(cacheKey, { res, ts: Date.now() });
            pruneOldest(playlistCache, 20);
          }
          return res;
        }
        sawEmpty = true;
      } catch {
        continue;
      }
    }
    if (generated) {
      const queue = await loadWatchQueue(toPlainPlaylistId(browseId), lang).catch(() => []);
      if (queue.length) {
        onPage?.(queue);
        return { items: queue, status: 'ok' };
      }
    }
  }
  return { items: [], status: sawEmpty ? 'empty' : 'failed' };
}

export type LibraryCategory =
  | 'local'
  | 'landing'
  | 'playlists'
  | 'songs'
  | 'albums'
  | 'artists'
  | 'subscriptions'
  | 'history'
  | 'podcasts';

/** Kategorie z konta YouTube Music; „local” to pliki z dysku i nie ma odpowiednika w YTM. */
export type YtLibraryCategory = Exclude<LibraryCategory, 'local'>;

export const LIBRARY_BROWSE_IDS: Record<YtLibraryCategory, string> = {
  landing: 'FEmusic_library_landing',
  playlists: 'FEmusic_liked_playlists',
  songs: 'FEmusic_liked_videos',
  albums: 'FEmusic_liked_albums',
  artists: 'FEmusic_library_corpus_track_artists',
  subscriptions: 'FEmusic_library_corpus_artists',
  history: 'FEmusic_history',
  podcasts: 'FEmusic_library_non_music_audio_list',
};

// limit chroni tylko przed pętlą bez końca
const LIBRARY_PAGE_LIMIT = 40;
const LIBRARY_CACHE_TTL_MS = 10 * 60 * 1000;

function libraryCacheKey(category: LibraryCategory, lang: Language) {
  return `${category}:${lang}`;
}

// token leży przy swojej liście: wspólny dla kategorii zabierał ten, kto pierwszy sięgnął po drugą stronę
async function appendLibraryPage(entry: LibraryEntry, lang: Language) {
  const token = entry.next;
  if (!token) return;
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
  await appendLibraryPage(entry, lang).catch(() => undefined);
  if (epoch === libraryEpoch) librarySectionCache.set(libraryCacheKey(category, lang), entry);
  return entry;
}

// prefetch, Biblioteka i listy konta pytają o tę samą kategorię naraz
const libraryHeads = new Map<string, Promise<LibraryEntry>>();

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

function readWholeLibrary(entry: LibraryEntry, lang: Language): Promise<void> {
  if (!entry.next || !entry.sections.length) return Promise.resolve();
  const epoch = libraryEpoch;
  entry.rest ??= (async () => {
    for (let i = 0; entry.next && i < LIBRARY_PAGE_LIMIT && epoch === libraryEpoch; i += 1)
      await appendLibraryPage(entry, lang);
  })()
    // zostaje to, co przyszło; następne pytanie o całość zacznie od tej samej strony
    .catch(() => undefined)
    .finally(() => (entry.rest = undefined));
  return entry.rest;
}

/** Reszta kategorii pokazanej z pierwszych stron. */
export async function extendLibrarySections(
  category: YtLibraryCategory,
  lang: Language,
  sections: Section[]
): Promise<Section[]> {
  if (!sections.length) return sections;
  const whole = await getLibrary(category, lang, { whole: true });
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
  opts: { whole?: boolean; bypassCache?: boolean; strict?: boolean } = {}
): Promise<Section[]> {
  if (!(await isLoggedIn())) return [];
  const hit = opts.bypassCache ? null : librarySectionCache.get(libraryCacheKey(category, lang));
  try {
    const entry =
      hit && Date.now() - hit.at < LIBRARY_CACHE_TTL_MS ? hit : await libraryHead(category, lang);
    if (opts.whole) await readWholeLibrary(entry, lang);
    return withOverrides(entry.sections);
  } catch (e) {
    const status = failureStatus(e);
    // pusta lista po błędzie sieci to nie pusta biblioteka
    if (opts.strict && status !== null)
      throw status === 401 ? new SessionExpiredError() : new Error(`library ${status}`);
    return [];
  }
}

export interface AccountProfile {
  name: string;
  email?: string;
  avatarUrl?: string;
}

export async function getAccountProfile(lang: Language): Promise<AccountProfile | null> {
  return invoke<AccountProfile | null>('ytm_account', { lang }).catch(() => null);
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

export type PlaylistPrivacy = 'PRIVATE' | 'PUBLIC' | 'UNLISTED';

export class SessionExpiredError extends Error {
  constructor() {
    super('session expired');
    this.name = 'SessionExpiredError';
  }
}

/** Komenda, która zmienia coś na koncie; wygasła sesja ma własny błąd, bo prosi o ponowne logowanie. */
export async function accountCall<T>(cmd: string, args: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    if (message === 'session expired') throw new SessionExpiredError();
    throw new Error(message, { cause: e });
  }
}

/** Zmiana na koncie; zwraca id utworzonej playlisty albo link z zaproszeniem, jeśli odpowiedź go podała. */
export const ytmAction = (endpoint: string, body: Record<string, unknown>, lang: Language) =>
  accountCall<string | null>('ytm_action', { lang, endpoint, body });

// nagłówek strony bywa z pamięci podręcznej albo z historii, więc zmiana z tej sesji ma pierwszeństwo
const savedNow = new Map<string, boolean>();
const savedListeners = new Set<() => void>();

export function subscribeSaved(cb: () => void): () => void {
  savedListeners.add(cb);
  return () => void savedListeners.delete(cb);
}

// zapisane bez konta; po zalogowaniu pusto, bo liczy się już biblioteka konta
let savedAsGuest: Record<string, unknown> = {};

export function setSavedAsGuest(items: Record<string, unknown>) {
  savedAsGuest = items;
  savedListeners.forEach((cb) => cb());
}

export const guestArtists = () => Object.values(savedAsGuest) as Track[];

export const inLibrary = (id: string, onPage = false) =>
  savedNow.get(id) ?? (onPage || id in savedAsGuest);

/** Zapis listy w bibliotece konta albo, dla id kanału, subskrypcja wykonawcy. */
export async function setSaved(id: string, on: boolean, lang: Language): Promise<void> {
  const was = savedNow.get(id);
  const mark = (v: boolean | undefined) => {
    if (v === undefined) savedNow.delete(id);
    else savedNow.set(id, v);
    savedListeners.forEach((cb) => cb());
  };
  mark(on);
  try {
    if (id.startsWith('UC'))
      await ytmAction(
        on ? 'subscription/subscribe' : 'subscription/unsubscribe',
        { channelIds: [id] },
        lang
      );
    else
      await ytmAction(on ? 'like/like' : 'like/removelike', { target: { playlistId: id } }, lang);
  } catch (e) {
    mark(was);
    throw e;
  }
  invalidateLibraryCache();
}

export function toPlainPlaylistId(id: string): string {
  return id.startsWith('VL') ? id.slice(2) : id;
}

export function isEditablePlaylist(id: string): boolean {
  const plain = toPlainPlaylistId(id);
  return Boolean(plain) && !['LM', 'WL', 'SE', 'LL'].includes(plain) && !plain.startsWith('RD');
}

export async function createPlaylist(
  title: string,
  description: string,
  privacy: PlaylistPrivacy,
  lang: Language
): Promise<string | null> {
  const name = title.trim().slice(0, 150);
  if (!name) throw new Error('empty title');
  const id = await ytmAction(
    'playlist/create',
    { title: name, description: description.slice(0, 5000), privacyStatus: privacy },
    lang
  );
  if (!id) throw new Error('no playlist id');
  invalidateLibraryCache();
  return id;
}

export async function renamePlaylist(id: string, title: string, lang: Language): Promise<void> {
  const name = title.trim().slice(0, 150);
  if (!name) throw new Error('empty title');
  if (!isEditablePlaylist(id)) throw new Error('playlist not editable');
  await ytmAction(
    'browse/edit_playlist',
    {
      playlistId: toPlainPlaylistId(id),
      actions: [{ action: 'ACTION_SET_PLAYLIST_NAME', playlistName: name }],
    },
    lang
  );
  rememberPlaylistRenamed(id, name);
  invalidateLibraryCache();
}

export async function deletePlaylist(id: string, lang: Language): Promise<void> {
  if (!isEditablePlaylist(id)) throw new Error('playlist not editable');
  await ytmAction('playlist/delete', { playlistId: toPlainPlaylistId(id) }, lang);
  rememberPlaylistDeleted(id);
  forgetPlaylist(id);
  invalidateLibraryCache();
}

export class AlreadyInPlaylistError extends Error {
  constructor() {
    super('already in playlist');
    this.name = 'AlreadyInPlaylistError';
  }
}

export async function addToPlaylist(
  playlistId: string,
  videoId: string,
  lang: Language,
  opts: { allowDuplicate?: boolean } = {}
): Promise<void> {
  if (!isYouTubeVideoId(videoId)) throw new Error('not a track');
  if (!opts.allowDuplicate) {
    const current = await loadPlaylistItems(
      toPlaylistBrowseId(toPlainPlaylistId(playlistId)),
      lang,
      undefined,
      undefined,
      true
    );
    if (current.items.some((t) => t.id === videoId)) throw new AlreadyInPlaylistError();
  }
  const action: Record<string, unknown> = { action: 'ACTION_ADD_VIDEO', addedVideoId: videoId };
  // SKIP znaczy: pomiń sprawdzanie duplikatów, czyli dodaj mimo to
  if (opts.allowDuplicate) action.dedupeOption = 'DEDUPE_OPTION_SKIP';
  await ytmAction(
    'browse/edit_playlist',
    { playlistId: toPlainPlaylistId(playlistId), actions: [action] },
    lang
  );
  invalidateLibraryCache();
}

export type TrackLikeStatus = 'LIKE' | 'DISLIKE' | 'INDIFFERENT';

export function likeEndpointFor(status: TrackLikeStatus): string {
  if (status === 'LIKE') return 'like/like';
  if (status === 'DISLIKE') return 'like/dislike';
  return 'like/removelike';
}

export function nextLikeStatus(
  current: TrackLikeStatus,
  action: 'like' | 'dislike'
): TrackLikeStatus {
  if (action === 'like') return current === 'LIKE' ? 'INDIFFERENT' : 'LIKE';
  return current === 'DISLIKE' ? 'INDIFFERENT' : 'DISLIKE';
}

export async function setTrackRating(
  videoId: string,
  status: TrackLikeStatus,
  lang: Language
): Promise<void> {
  if (!isYouTubeVideoId(videoId)) throw new Error('not a track');
  await ytmAction(likeEndpointFor(status), { target: { videoId } }, lang);
  invalidateLibraryCache();
}

export async function getTrackLikeStatus(
  videoId: string,
  lang: Language
): Promise<TrackLikeStatus | null> {
  if (!isYouTubeVideoId(videoId)) return null;
  return invoke<TrackLikeStatus | null>('ytm_like_status', { lang, videoId });
}

export interface RelatedResult {
  sections: Section[];
  about: string | null;
}

/** Odrzuca przy braku sieci lub odmowie YouTube, żeby panel nie pokazał tego jako „brak powiązanych”. */
export async function getWatchRelated(videoId: string, lang: Language): Promise<RelatedResult> {
  return invoke<RelatedResult>('ytm_related', { lang, labels: labels(lang), videoId });
}

export async function getRelatedTracks(
  query: string,
  lang: Language,
  excludeId?: string
): Promise<Track[]> {
  const sections = await searchMusic(query, lang);
  return sections
    .flatMap((s) => s.items)
    .filter((i) => i.type === 'track')
    .filter((i) => (excludeId ? i.id !== excludeId : true))
    .slice(0, 14);
}

type TranslationBundle = (typeof translations)[Language];

async function searchFallback(query: string, t: TranslationBundle): Promise<Section[]> {
  try {
    const results = await invoke<any[]>('search_videos', { query, limit: 24 });
    const items: Track[] = (results || []).map((r: any) => ({
      id: r.id,
      type: 'track',
      title: r.title || t.unknownTrack,
      artist: r.artist || t.variousArtists,
      cover: r.cover,
      coverSmall: r.cover_small,
      coverLarge: r.cover_large,
    }));
    if (!items.length) return [];
    return [{ title: t.searchResults, items }];
  } catch {
    return [];
  }
}

const REMEMBER_LOGIN_KEY = 'zenith_remember_login';

export function getRememberLogin(): boolean {
  const v = localStorage.getItem(REMEMBER_LOGIN_KEY);
  if (v === null) return true;
  return v === '1';
}

export function setRememberLogin(enabled: boolean): void {
  localStorage.setItem(REMEMBER_LOGIN_KEY, enabled ? '1' : '0');
}

export const ageBypass = storedFlag('zenith_age_bypass', () => true);
