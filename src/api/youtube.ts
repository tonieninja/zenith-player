import { fetch } from '@tauri-apps/plugin-http';
import { invoke } from '@tauri-apps/api/core';
import { acceptLanguage, Language, LANGUAGES, regionOf, translations } from '../i18n';
import { moodLabel } from '../i18n/plugins';
import { resolveFeedItem, bylineFromRuns, refsFromRuns, pickForYou } from '../utils/feed';
import { clearLyricsCache } from '../lyrics/fetch';
import { isPlaceholderCover, isYouTubeVideoId, letterCover, localCover } from '../utils/covers';

const DEFAULT_YTM_KEY = 'AIzaSyC9XL3ZjWddXya6X74dJoCTL-WEYFDNX30';
let ytmKey = DEFAULT_YTM_KEY;

const ytmUrl = (action: string) =>
  `https://music.youtube.com/youtubei/v1/${action}?prettyPrint=false&key=${ytmKey}`;

const dateClientVersion = () => {
  const d = new Date();
  const y = d.getUTCFullYear();
  const m = String(d.getUTCMonth() + 1).padStart(2, '0');
  const day = String(d.getUTCDate()).padStart(2, '0');
  return `1.${y}${m}${day}.01.00`;
};

const CLIENT_BASE = {
  context: {
    client: {
      clientName: 'WEB_REMIX',
      clientVersion: dateClientVersion(),
    },
  },
};

export function applyInnertubeConfig(cfg?: {
  clientVersion?: string | null;
  apiKey?: string | null;
  innertubeVersion?: string | null;
  innertubeKey?: string | null;
}) {
  if (!cfg) return;
  const version = (cfg.clientVersion || cfg.innertubeVersion || '').trim();
  const key = (cfg.apiKey || cfg.innertubeKey || '').trim();
  if (version.startsWith('1.') && version.length >= 12) {
    CLIENT_BASE.context.client.clientVersion = version;
  }
  if (key.startsWith('AIza') && key.length >= 20) {
    ytmKey = key;
  }
}

const buildClientContext = (lang: Language) => {
  const client: Record<string, string> = {
    ...CLIENT_BASE.context.client,
    ...regionOf(lang),
  };
  return {
    ...CLIENT_BASE,
    context: { client },
  };
};

const buildHeaders = (lang: Language) => ({
  'Content-Type': 'application/json',
  Origin: 'https://music.youtube.com',
  'User-Agent':
    'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
  Accept: '*/*',
  'Accept-Language': acceptLanguage(lang),
});

let ytCookieCache: { cookie: string; ts: number } | null = null;
const YT_COOKIE_TTL = 45 * 1000;

export function clearAuthCache() {
  ytCookieCache = null;
}

// null = IPC nie odpowiedział; takiego wyniku nie zapamiętujemy, bo udawałby wylogowanie przez 45 s
const readYtmCookie = () =>
  Promise.race([
    invoke<string>('get_ytm_cookies'),
    new Promise<null>((resolve) => window.setTimeout(() => resolve(null), 8000)),
  ]).catch(() => null);

async function getYtmCookie(): Promise<string> {
  if (ytCookieCache && Date.now() - ytCookieCache.ts < YT_COOKIE_TTL) return ytCookieCache.cookie;
  let cookie = await readYtmCookie();
  const hasSapi = Boolean(cookie && extractSapisid(cookie));
  const hasPsid = Boolean(
    cookie && (cookie.includes('__Secure-1PSID=') || cookie.includes('__Secure-3PSID='))
  );
  if (hasSapi && !hasPsid) {
    clearAuthCache();
    cookie = await readYtmCookie();
  }
  if (cookie == null) return '';
  ytCookieCache = { cookie, ts: Date.now() };
  return cookie;
}

function cookieValue(cookie: string, name: string): string | null {
  const esc = name.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const m = cookie.match(new RegExp(`(?:^|;\\s*)${esc}=([^;]+)`));
  const value = m?.[1]?.trim();
  return value ? value : null;
}

function extractSapisid(cookie: string): string | null {
  return (
    cookieValue(cookie, 'SAPISID') ||
    cookieValue(cookie, '__Secure-3PAPISID') ||
    cookieValue(cookie, '__Secure-1PAPISID')
  );
}

const YTM_ORIGIN = 'https://music.youtube.com';

export async function sapisidAuthorization(cookie: string, ts: number): Promise<string> {
  const parts: string[] = [];
  const sapi = cookieValue(cookie, 'SAPISID') || cookieValue(cookie, '__Secure-3PAPISID');
  if (sapi) parts.push(`SAPISIDHASH ${ts}_${await sha1Hex(`${ts} ${sapi} ${YTM_ORIGIN}`)}`);
  const p1 = cookieValue(cookie, '__Secure-1PAPISID');
  if (p1) parts.push(`SAPISID1PHASH ${ts}_${await sha1Hex(`${ts} ${p1} ${YTM_ORIGIN}`)}`);
  const p3 = cookieValue(cookie, '__Secure-3PAPISID');
  if (p3) parts.push(`SAPISID3PHASH ${ts}_${await sha1Hex(`${ts} ${p3} ${YTM_ORIGIN}`)}`);
  return parts.join(' ');
}

export async function isLoggedIn(): Promise<boolean> {
  return Boolean(extractSapisid(await getYtmCookie()));
}

let lastVerifyNetworkError = false;
let lastVerifyInconclusive = false;
export function lastSessionCheckWasNetworkError(): boolean {
  return lastVerifyNetworkError;
}
export function lastSessionCheckWasInconclusive(): boolean {
  return lastVerifyInconclusive;
}

function loggedInFlag(raw: string): '0' | '1' | null {
  const m = raw.match(/"key":"logged_in"\s*,\s*"value":\s*"(0|1)"/);
  return m ? (m[1] as '0' | '1') : null;
}

function responseSaysLoggedOut(raw: string): boolean {
  return loggedInFlag(raw) === '0';
}

function responseHasAccount(raw: string): boolean {
  return (
    raw.includes('activeAccountHeaderRenderer') ||
    raw.includes('accountItemRenderer') ||
    raw.includes('"accountItem"')
  );
}

function responseSaysLoggedIn(raw: string): boolean {
  if (responseSaysLoggedOut(raw)) return false;
  return loggedInFlag(raw) === '1' || responseHasAccount(raw);
}

export async function verifyYtmSession(lang: Language): Promise<boolean> {
  lastVerifyNetworkError = false;
  lastVerifyInconclusive = false;
  if (!(await isLoggedIn())) return false;
  const headers = await buildAuthHeaders(lang);
  if (!headers.Authorization) return false;
  try {
    const response = await fetchWithTimeout(
      ytmUrl('account/account_menu'),
      {
        method: 'POST',
        headers,
        body: JSON.stringify(buildClientContext(lang)),
      },
      6000
    );
    const raw = await response.text();
    if (responseSaysLoggedOut(raw)) return false;
    if (!response.ok) {
      if (response.status === 401) return false;
      if (response.status === 403) {
        lastVerifyInconclusive = true;
        return false;
      }
      lastVerifyNetworkError = true;
      return false;
    }
    let data: unknown = null;
    try {
      data = raw ? JSON.parse(raw) : null;
    } catch {
      lastVerifyNetworkError = true;
      return false;
    }
    if (data && typeof data === 'object' && (data as { error?: unknown }).error) return false;
    return responseSaysLoggedIn(raw);
  } catch {
    lastVerifyNetworkError = true;
    return false;
  }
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

async function sha1Hex(input: string): Promise<string> {
  const buf = await crypto.subtle.digest('SHA-1', new TextEncoder().encode(input));
  return Array.from(new Uint8Array(buf))
    .map((b) => b.toString(16).padStart(2, '0'))
    .join('');
}

async function buildAuthHeaders(lang: Language): Promise<Record<string, string>> {
  const headers: Record<string, string> = { ...buildHeaders(lang) };
  const cookie = await getYtmCookie();
  const ts = Math.floor(Date.now() / 1000);
  const authorization = await sapisidAuthorization(cookie, ts);
  if (!authorization) return headers;
  headers.Cookie = cookie;
  headers.Authorization = authorization;
  headers['X-Origin'] = YTM_ORIGIN;
  headers['X-Goog-AuthUser'] = '0';
  return headers;
}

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
}

export type LyricsProvider =
  | 'Auto'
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

const imageCache = new Map<string, number>();
const browseCache = new Map<string, { data: Section[]; ts: number }>();
const librarySectionCache = new Map<string, { at: number; sections: Section[] }>();
const searchCache = new Map<string, { data: SearchPage; ts: number }>();
const suggestCache = new Map<string, SearchSuggestions>();
const IMAGE_CACHE_LIMIT = 12;
const BROWSE_CACHE_LIMIT = 6;
const SEARCH_CACHE_LIMIT = 8;
const IMAGE_CACHE_TTL = 30 * 60 * 1000;
const YTIMG_BASE = 'https://i.ytimg.com/vi/';

// TTL sprawdzany tylko przy odczycie zostawiał wygasłe listy w pamięci, dopóki nie wypchnął ich limit
function dropExpired<T extends { ts: number }>(cache: Map<string, T>, ttl: number) {
  const now = Date.now();
  for (const [k, v] of cache) if (now - v.ts >= ttl) cache.delete(k);
}

function pruneOldest<T>(cache: Map<string, T>, limit: number) {
  while (cache.size > limit) {
    const oldestKey = cache.keys().next().value as string | undefined;
    if (!oldestKey) break;
    cache.delete(oldestKey);
  }
}

export function preloadImage(url: string): Promise<void> {
  if (!url) return Promise.resolve();
  const cached = imageCache.get(url);
  if (cached && Date.now() - cached < IMAGE_CACHE_TTL) return Promise.resolve();
  if (cached) imageCache.delete(url);
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.decoding = 'async';
    img.fetchPriority = 'low';
    img.onload = () => {
      imageCache.set(url, Date.now());
      pruneOldest(imageCache, IMAGE_CACHE_LIMIT);
      resolve();
    };
    img.onerror = () => {
      if (url.includes('maxresdefault')) {
        const fallback = url.replace('maxresdefault', 'hqdefault');
        const img2 = new Image();
        img2.decoding = 'async';
        img2.fetchPriority = 'low';
        img2.onload = () => {
          imageCache.set(fallback, Date.now());
          pruneOldest(imageCache, IMAGE_CACHE_LIMIT);
          resolve();
        };
        img2.onerror = reject;
        img2.src = fallback;
      } else {
        reject(new Error('img load failed'));
      }
    };
    img.src = url;
  });
}

let browseEpoch = 0;

export function clearCaches() {
  imageCache.clear();
  browseCache.clear();
  searchCache.clear();
  suggestCache.clear();
  clearLyricsCache();
  browseEpoch += 1;
  // po wylogowaniu kolejne konto nie może dostać biblioteki ani playlist poprzedniego
  invalidateLibraryCache();
  deletedPlaylists.clear();
  renamedPlaylists.clear();
}

export function clearHomeBrowseCache() {
  browseEpoch += 1;
  for (const key of browseCache.keys()) {
    if (
      key.startsWith('FEmusic_home:') ||
      key.startsWith('FEmusic_explore:') ||
      key.startsWith('FEmusic_new_releases:')
    ) {
      browseCache.delete(key);
    }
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
  // stary token kontynuacji dokleiłby strony z poprzedniej wersji listy
  libraryContinuations.clear();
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

export function getOptimizedCover(
  url: string | undefined,
  size: 'small' | 'medium' | 'large'
): string {
  if (!url) return '';
  if (isPlaceholderCover(url)) return localCover(url);
  let u = url;
  if (u.startsWith('//')) u = 'https:' + u;
  if (u.includes('ytimg.com/vi')) {
    const res = size === 'small' ? 'mqdefault' : 'hqdefault';
    return u.replace(/\/[a-z0-9_]+\.jpg(\?.*)?$/i, `/${res}.jpg`);
  }
  const px = size === 'small' ? 120 : size === 'medium' ? 226 : 544;
  if (/=w\d+-h\d+/i.test(u)) {
    return u.replace(/=w\d+-h\d+/i, `=w${px}-h${px}`);
  }
  if (/=s\d+/i.test(u)) {
    return u.replace(/=s\d+/i, `=s${px}`);
  }
  return u;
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
];
const homeNext = new Map<string, { token: string | null; visitor: string | null }>();
const homeMore = new Map<string, Section[]>();
const homeQuick = new Map<string, Track[]>();
const homeChips = new Map<string, { title: string; params: string }[]>();
const homePending = new Map<string, Promise<HomePage>>();

export async function homeFeedKey(lang: Language): Promise<string> {
  return `FEmusic_home:${lang}:${extractSapisid(await getYtmCookie()) ? '1' : '0'}`;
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

function parseHomeChips(data: any): { title: string; params: string }[] {
  const cloud = findRenderer(data?.contents, 'sectionListRenderer')?.header?.chipCloudRenderer;
  const out: { title: string; params: string }[] = [];
  for (const chip of cloud?.chips ?? []) {
    const r = chip?.chipCloudChipRenderer;
    const ep = r?.navigationEndpoint?.browseEndpoint;
    const title = runsText(r?.text);
    if (title && ep?.browseId === 'FEmusic_home' && typeof ep.params === 'string') {
      out.push({ title, params: ep.params });
    }
  }
  return out;
}

// nazwy chipów YTM różnią się od nazw kategorii o tych samych params
const CHIP_ALIASES: Record<string, string> = {
  relax: 'chill',
  relaks: 'chill',
  'na drogę': 'commute',
  koncentracja: 'focus',
  smutna: 'sad',
  romans: 'romance',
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
    const landing = await fetchBrowse('FEmusic_library_landing', lang);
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
  const json = JSON.parse(
    await invokeWithTimeout<string>(
      'ytm_browse',
      {
        browseId: 'FEmusic_home',
        ...regionOf(lang),
        params: null,
        continuation: next.token,
        visitor: next.visitor,
      },
      12000
    )
  );
  if (json?.error) throw new Error('home continuation failed');
  // Główna pobrana w międzyczasie od nowa ma własny token, a ta strona należy do poprzedniej
  if (homeNext.get(key) !== next) {
    return { key, sections: [], quickPicks: [], more: Boolean(homeNext.get(key)?.token) };
  }
  next.token = findContinuationToken(json);
  const page = splitQuickPicks(dedupeSections(parseShelves(json, translations[lang])));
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

function orderExploreSectionsData(sections: Section[]): Section[] {
  const groups = [
    ['new album', 'nowe albumy', 'singles', 'single', 'new release', 'nowości'],
    ['trending', 'trendy', 'na czasie', 'chart', 'charts', 'top'],
    ['new music video', 'nowe teledyski', 'music video', 'teledyski'],
  ];
  return [...sections]
    .map((section, index) => {
      const title = section.title.toLowerCase();
      const priority = groups.findIndex((g) => g.some((k) => title.includes(k)));
      return { section, index, priority: priority === -1 ? groups.length : priority };
    })
    .sort((a, b) => a.priority - b.priority || a.index - b.index)
    .map((e) => e.section);
}

export async function getExplore(lang: Language): Promise<Section[]> {
  let explore = await fetchBrowse('FEmusic_explore', lang);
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

export function parseMoodGroups(data: unknown): MoodGroup[] {
  const groups: MoodGroup[] = [];
  const walk = (n: any) => {
    if (!n || typeof n !== 'object') return;
    if (Array.isArray(n)) {
      n.forEach(walk);
      return;
    }
    const grid = n.gridRenderer;
    if (!grid) {
      Object.values(n).forEach(walk);
      return;
    }
    const items: MoodCategory[] = [];
    for (const it of grid.items ?? []) {
      const b = it?.musicNavigationButtonRenderer;
      const ep = b?.clickCommand?.browseEndpoint;
      const title = runsText(b?.buttonText);
      if (!title || typeof ep?.browseId !== 'string') continue;
      const browseId = ep.params ? `${ep.browseId}${BROWSE_PARAMS_SEP}${ep.params}` : ep.browseId;
      const stripe = b.solid?.leftStripeColor;
      // kolor przychodzi jako ARGB w jednej liczbie
      const color =
        typeof stripe === 'number'
          ? `#${(stripe & 0xffffff).toString(16).padStart(6, '0')}`
          : '#607D8B';
      items.push({ id: browseId, title, browseId, color });
    }
    if (items.length)
      groups.push({ title: runsText(grid.header?.gridHeaderRenderer?.title), items });
  };
  walk(data);
  return groups;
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
  const groups = await invokeWithTimeout<string>(
    'ytm_browse',
    {
      browseId: 'FEmusic_moods_and_genres',
      ...regionOf(lang),
      params: null,
    },
    12000
  )
    .then((text) => parseMoodGroups(JSON.parse(text)))
    .catch(() => []);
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
}

export type ArtistPage = { header: ArtistHeader | null; sections: Section[] };

export function parseArtistHeader(data: any): ArtistHeader | null {
  const h = data?.header?.musicImmersiveHeaderRenderer || data?.header?.musicVisualHeaderRenderer;
  if (!h) return null;
  const thumbs: { url?: string; width?: number }[] =
    h.thumbnail?.musicThumbnailRenderer?.thumbnail?.thumbnails || [];
  // baner ma proporcje 2,4:1, a getOptimizedCover przycina do kwadratu, więc bierzemy gotowy rozmiar do 1920 px
  const byWidth = [...thumbs].sort((a, b) => (a.width || 0) - (b.width || 0));
  const banner =
    byWidth.filter((t) => (t.width || 0) <= 1920).at(-1)?.url || byWidth.at(-1)?.url || '';
  const watch = (b: any) => b?.buttonRenderer?.navigationEndpoint?.watchEndpoint;
  const shelf = findRenderer(data?.contents, 'musicShelfRenderer');
  const songsId =
    shelf?.bottomEndpoint?.browseEndpoint?.browseId ||
    shelf?.title?.runs?.[0]?.navigationEndpoint?.browseEndpoint?.browseId;
  return {
    name: runsText(h.title),
    description: runsText(h.description),
    subscribers: runsText(h.subscriptionButton?.subscribeButtonRenderer?.subscriberCountText),
    listeners: runsText(h.monthlyListenerCount),
    banner,
    songsId: typeof songsId === 'string' && songsId.startsWith('VL') ? songsId : null,
    // ten sam tytuł co w parseShelves, żeby App znalazł sekcję najpopularniejszych utworów
    songsTitle:
      extractFirstText(shelf?.header?.musicShelfHeaderRenderer?.title) ||
      extractFirstText(shelf?.title) ||
      '',
    shuffleId: watch(h.playButton)?.playlistId || null,
    radioId: watch(h.startRadioButton)?.playlistId || null,
  };
}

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
  const raw = await invokeWithTimeout<string>(
    'ytm_browse',
    { browseId, ...regionOf(lang), params: null },
    12000
  )
    .then((text) => JSON.parse(text))
    // jak getMoodPlaylist: błąd daje pustą stronę z przyciskiem „Ponów”, nie wyjątek
    .catch(() => ytmBrowseRaw({ browseId }, lang).catch(() => null));
  const page: ArtistPage = {
    header: parseArtistHeader(raw),
    sections: dedupeSections(parseShelves(raw, translations[lang])),
  };
  const visitor = raw?.responseContext?.visitorData;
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

function findContinuationToken(node: any): string | null {
  let found: string | null = null;
  const walk = (n: any) => {
    if (!n || found) return;
    if (Array.isArray(n)) {
      n.forEach(walk);
      return;
    }
    if (typeof n !== 'object') return;
    const modern = n.continuationItemRenderer?.continuationEndpoint?.continuationCommand?.token;
    if (typeof modern === 'string' && modern) {
      found = modern;
      return;
    }
    const legacy = n.nextContinuationData?.continuation;
    if (typeof legacy === 'string' && legacy) {
      found = legacy;
      return;
    }
    Object.values(n).forEach(walk);
  };
  walk(node);
  return found;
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

async function fetchWithTimeout(
  url: string,
  init: RequestInit,
  timeoutMs = 14000
): Promise<Response> {
  const controller = new AbortController();
  const timer = window.setTimeout(() => controller.abort(), timeoutMs);
  try {
    return await fetch(url, { ...init, signal: controller.signal });
  } finally {
    window.clearTimeout(timer);
  }
}

export async function ytmBrowseRaw(
  body: { browseId?: string; continuation?: string },
  lang: Language
): Promise<any> {
  const response = await fetchWithTimeout(ytmUrl('browse'), {
    method: 'POST',
    headers: await buildAuthHeaders(lang),
    body: JSON.stringify({ ...buildClientContext(lang), ...body }),
  });
  if (!response.ok) throw new Error(`browse HTTP ${response.status}`);
  return JSON.parse(await response.text());
}

export { findContinuationToken };

async function fetchPlaylistContinuation(
  token: string,
  lang: Language
): Promise<{ data: unknown; next: string | null }> {
  const response = await fetchWithTimeout(ytmUrl('browse'), {
    method: 'POST',
    headers: await buildAuthHeaders(lang),
    body: JSON.stringify({ ...buildClientContext(lang), continuation: token }),
  });
  if (!response.ok) throw new Error(`browse continuation HTTP ${response.status}`);
  const data = JSON.parse(await response.text());
  return { data, next: findContinuationToken(data) };
}

function isHomeExploreCacheKey(cacheKey: string): boolean {
  return (
    cacheKey.startsWith('FEmusic_home:') ||
    cacheKey.startsWith('FEmusic_explore:') ||
    cacheKey.startsWith('FEmusic_new_releases:')
  );
}

async function fetchBrowse(browseId: string, lang: Language): Promise<Section[]> {
  const cookie = await getYtmCookie();
  const authed = extractSapisid(cookie) ? '1' : '0';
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

async function fetchBrowseUncached(
  rawBrowseId: string,
  lang: Language,
  cacheKey: string,
  epoch = browseEpoch
): Promise<Section[]> {
  const { browseId, params } = splitBrowseId(rawBrowseId);
  const t = translations[lang];

  const libEpoch = libraryEpoch;
  const store = (result: Section[]) => {
    if (isHomeExploreCacheKey(cacheKey) && epoch !== browseEpoch) return result;
    if (isLibraryBrowseKey(cacheKey) && libEpoch !== libraryEpoch) return result;
    browseCache.set(cacheKey, { data: result, ts: Date.now() });
    pruneOldest(browseCache, BROWSE_CACHE_LIMIT);
    return result;
  };

  const parsePayload = (data: unknown): Section[] => {
    if (!data || typeof data !== 'object') return [];
    if ((data as Record<string, unknown>).error) return [];
    let result = parseShelves(data, t);
    if (!result.length && browseId === 'FEmusic_home') {
      result = parseRichHome(data, t);
    }
    return dedupeSections(result);
  };

  const isLibrary =
    browseId.includes('library') ||
    browseId.includes('liked') ||
    browseId.startsWith('FEmusic_library') ||
    browseId.startsWith('FEmusic_liked');

  if (!isLibrary) {
    const result = await invokeWithTimeout<string>(
      'ytm_browse',
      {
        browseId,
        ...regionOf(lang),
        params: params ?? null,
        visitor: subpageVisitor.get(rawBrowseId) ?? null,
      },
      12000
    )
      .then((rawText) => {
        const json = JSON.parse(rawText);
        if (browseId === 'FEmusic_home' && !params) {
          homeNext.set(cacheKey, {
            token: findContinuationToken(json),
            visitor: json?.responseContext?.visitorData ?? null,
          });
          homeMore.delete(cacheKey);
          homeQuick.delete(cacheKey);
          homeChips.set(cacheKey, parseHomeChips(json));
        }
        return parsePayload(json);
      })
      .catch(() => []);
    if (result.length) return store(result);
  }

  const headers = await buildAuthHeaders(lang);
  try {
    const response = await fetchWithTimeout(
      ytmUrl('browse'),
      {
        method: 'POST',
        headers,
        body: JSON.stringify({
          ...buildClientContext(lang),
          browseId,
          ...(params ? { params } : {}),
        }),
      },
      8000
    );
    if (isLibrary) libraryFailures.set(browseId, response.ok ? null : response.status);
    if (response.ok) {
      const json = JSON.parse(await response.text());
      if (isLibrary) {
        libraryContinuations.delete(`${browseId}:${lang}:pending`);
        libraryContinuations.set(cacheKey, findContinuationToken(json));
      }
      const result = parsePayload(json);
      if (result.length) return store(result);
    }
  } catch {
    if (isLibrary) libraryFailures.set(browseId, 0);
    return [];
  }

  return [];
}

const SONGS_PARAMS = 'EgWKAQIIAWoKEAMQBBAJEAoQBQ==';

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

async function ytmPost(action: string, lang: Language, body: Record<string, unknown>, ms: number) {
  const response = await fetchWithTimeout(
    ytmUrl(action),
    {
      method: 'POST',
      headers: await buildAuthHeaders(lang),
      body: JSON.stringify({ ...buildClientContext(lang), ...body }),
    },
    ms
  );
  if (!response.ok) throw new Error(`${action} HTTP ${response.status}`);
  const data = JSON.parse(await response.text());
  if (data?.error) throw new Error(`${action}: ${data.error.message || 'api error'}`);
  return data;
}

const searchBody = (q: string, params?: string) => (params ? { query: q, params } : { query: q });

async function searchRequest(q: string, lang: Language, params?: string): Promise<Section[]> {
  return parseShelves(
    await ytmPost('search', lang, searchBody(q, params), 10000),
    translations[lang]
  );
}

// chip „Wyczyść filtry” nie ma ani tekstu, ani params, więc odpada sam
export function parseSearchChips(data: unknown): SearchChip[] {
  const chips = findRenderer(data, 'chipCloudRenderer')?.chips;
  return (Array.isArray(chips) ? chips : []).flatMap((c: any) => {
    const r = c?.chipCloudChipRenderer;
    const title = extractFirstText(r?.text);
    const params = r?.navigationEndpoint?.searchEndpoint?.params;
    return title && typeof params === 'string' && params ? [{ title, params }] : [];
  });
}

export function parseSearchSuggestions(data: any, lang: Language): SearchSuggestions {
  const texts: SearchSuggestion[] = [];
  const rows: unknown[] = [];
  for (const section of data?.contents ?? []) {
    for (const c of section?.searchSuggestionsSectionRenderer?.contents ?? []) {
      // historia konta przychodzi jako historySuggestionRenderer o tym samym kształcie
      const s = c?.searchSuggestionRenderer ?? c?.historySuggestionRenderer;
      const query = s?.navigationEndpoint?.searchEndpoint?.query;
      if (typeof query === 'string' && query) {
        const runs = (s.suggestion?.runs ?? []).map((r: any) => ({
          text: String(r?.text ?? ''),
          bold: Boolean(r?.bold),
        }));
        texts.push({ query, runs: runs.length ? runs : [{ text: query, bold: false }] });
      } else if (c?.musicResponsiveListItemRenderer) rows.push(c);
    }
  }
  const items = parseShelves({ musicShelfRenderer: { contents: rows } }, translations[lang]);
  return { texts, items: items.flatMap((s) => s.items) };
}

export async function getSearchSuggestions(
  input: string,
  lang: Language
): Promise<SearchSuggestions> {
  const q = input.trim();
  const key = `${q.toLowerCase()}:${lang}`;
  const hit = suggestCache.get(key);
  if (hit) return hit;
  const data = parseSearchSuggestions(
    await ytmPost('music/get_search_suggestions', lang, { input: q }, 6000),
    lang
  );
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
  const data = await ytmPost(
    'search',
    lang,
    continuation ? { continuation } : searchBody(query.trim(), params),
    10000
  );
  // odpowiedź na token powtarza w `contents` nagłówek pierwszej strony, wyniki są tylko w continuationContents
  const root = continuation ? data?.continuationContents : data;
  const sections = parseShelves(root, translations[lang]);
  return { items: sections.flatMap((s) => s.items), next: findContinuationToken(root) };
}

// import listy: 429 albo strona weryfikacji ma zatrzymać import, a nie liczyć się jako brak dopasowania
export async function searchSongsStrict(query: string, lang: Language): Promise<Track[]> {
  const sections = await searchRequest(query.trim(), lang, SONGS_PARAMS);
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

export function pickSongTwins(track: Track, found: Track[]): string[] {
  const wants = songOfVideo(track.title, track.artist).map((w) => ({
    s: letters(w.song),
    a: letters(w.artist),
  }));
  return found
    .filter((f) => {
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
    })
    .map((f) => f.id)
    .slice(0, 3);
}

export async function findSongTwins(track: Track, lang: Language): Promise<string[]> {
  const [w] = songOfVideo(track.title, track.artist);
  try {
    return pickSongTwins(track, await searchSongsStrict(`${w.song} ${w.artist}`, lang));
  } catch {
    return [];
  }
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
    ytmPost('search', lang, searchBody(q, params), 10000).then(
      (json) => {
        if (!params) chips = parseSearchChips(json);
        return parseShelves(json, t);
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

export async function getAudioStream(
  videoId: string,
  _lang: Language,
  fresh = false
): Promise<string | null> {
  // plik z dysku też idzie przez Rust, który poda adres do niego
  if (!videoId?.trim() || !/^[\w-]{11}$/.test(videoId)) return null;

  if (!fresh) {
    const existing = inflightStreams.get(videoId);
    if (existing) return existing;
  }

  const task = (async () => {
    for (let attempt = 0; attempt < 2; attempt += 1) {
      const started = Date.now();
      try {
        const raw = await invokeWithTimeout<unknown>(
          'get_stream_url',
          { videoId, fresh: fresh || null },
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
    inflightStreams.delete(videoId);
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

const EMPTY_PLAYLIST = Symbol('empty-playlist');

function findRenderer(node: any, key: string, depth = 0): any {
  if (!node || typeof node !== 'object' || depth > 24) return null;
  if (Array.isArray(node)) {
    for (const n of node) {
      const hit = findRenderer(n, key, depth + 1);
      if (hit) return hit;
    }
    return null;
  }
  if (node[key]) return node[key];
  for (const v of Object.values(node)) {
    const hit = findRenderer(v, key, depth + 1);
    if (hit) return hit;
  }
  return null;
}

export function playlistContentRoot(data: any, browseId: string): any {
  const shelf = findRenderer(data, 'musicPlaylistShelfRenderer');
  if (shelf) return shelf;
  if (browseId.startsWith('VL') && !isGeneratedMixId(browseId)) {
    if (browseId === 'VLSE') {
      const plain = findRenderer(data, 'musicShelfRenderer');
      if (plain) return plain;
    }
    return EMPTY_PLAYLIST;
  }
  return findRenderer(data, 'musicShelfRenderer') ?? data;
}

export type PlaylistLoad = { items: Track[]; status: 'ok' | 'empty' | 'failed' };

/** Przełącznik strojenia radia nad „Następne” (Wszystko, Popularne…) z endpointem nowej kolejki. */
export type RadioChip = { label: string; playlistId: string; params: string; selected: boolean };
type RadioTune = Pick<RadioChip, 'playlistId' | 'params'>;

export function parseRadioChips(data: unknown): RadioChip[] {
  const chips = findRenderer(data, 'musicQueueRenderer')?.subHeaderChipCloud?.chipCloudRenderer
    ?.chips;
  if (!Array.isArray(chips)) return [];
  return chips.flatMap((c: any) => {
    const r = c?.chipCloudChipRenderer;
    const ep = r?.navigationEndpoint?.queueUpdateCommand?.fetchContentsCommand?.watchEndpoint;
    const label = runsText(r?.text);
    if (!label || typeof ep?.playlistId !== 'string') return [];
    return [
      { label, playlistId: ep.playlistId, params: ep.params ?? '', selected: !!r.isSelected },
    ];
  });
}

async function fetchRadio(videoId: string, lang: Language, tune: RadioTune): Promise<unknown> {
  const response = await fetchWithTimeout(
    ytmUrl('next'),
    {
      method: 'POST',
      headers: await buildAuthHeaders(lang),
      body: JSON.stringify({
        ...buildClientContext(lang),
        videoId,
        playlistId: tune.playlistId,
        params: tune.params,
        enablePersistentPlaylistPanel: true,
        isAudioOnly: true,
      }),
    },
    15000
  );
  return response.ok ? JSON.parse(await response.text()) : null;
}

export async function getRadioTracks(
  videoId: string,
  lang: Language,
  keepSeed = false,
  tune: RadioTune = { playlistId: `RDAMVM${videoId}`, params: 'wAEB' }
): Promise<Track[]> {
  if (!isYouTubeVideoId(videoId)) return [];
  const data = await fetchRadio(videoId, lang, tune);
  if (!data) return [];
  return extractAllTracks(data, translations[lang]).filter(
    (t) => t.type === 'track' && (keepSeed || t.id !== videoId)
  );
}

/** Przełączniki radia lub miksu w języku interfejsu; album i zwykła playlista ich nie mają. */
export async function getRadioChips(
  videoId: string,
  playlistId: string,
  lang: Language
): Promise<RadioChip[]> {
  if (!isYouTubeVideoId(videoId)) return [];
  return parseRadioChips(await fetchRadio(videoId, lang, { playlistId, params: 'wAEB' }));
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
  const response = await fetchWithTimeout(
    ytmUrl('next'),
    {
      method: 'POST',
      headers: await buildAuthHeaders(lang),
      body: JSON.stringify({
        ...buildClientContext(lang),
        playlistId,
        enablePersistentPlaylistPanel: true,
        isAudioOnly: true,
      }),
    },
    15000
  );
  if (!response.ok) return [];
  return extractAllTracks(JSON.parse(await response.text()), translations[lang]);
}

// ponowne wejście w album lub playlistę nie czeka na YouTube; listy LM, SE, WL i miksy RD zmieniają się same
const playlistCache = new Map<string, { res: PlaylistLoad; ts: number }>();
// pierwsza strona pobrana po najechaniu na kartę; klik czeka na nią zamiast wysyłać to samo zapytanie
const playlistHeads = new Map<string, { task: Promise<any>; ts: number }>();
const PLAYLIST_CACHE_MS = 120_000;

async function fetchPlaylistHead(id: string, lang: Language, timeoutMs: number): Promise<any> {
  const key = `${id}:${lang}`;
  const pre = playlistHeads.get(key);
  playlistHeads.delete(key);
  const early = pre && Date.now() - pre.ts < PLAYLIST_CACHE_MS ? await pre.task : null;
  if (early) return early;
  const response = await fetchWithTimeout(
    ytmUrl('browse'),
    {
      method: 'POST',
      headers: await buildAuthHeaders(lang),
      body: JSON.stringify({ ...buildClientContext(lang), browseId: id }),
    },
    timeoutMs
  );
  if (!response.ok) return null;
  return JSON.parse(await response.text());
}

/** Najechanie na kartę albumu lub playlisty: pierwsza strona rusza, zanim padnie klik. */
export function prefetchPlaylist(browseId: string, lang: Language) {
  const hit = playlistCache.get(`${browseId}:${lang}`);
  if (!isEditablePlaylist(browseId) || (hit && Date.now() - hit.ts < PLAYLIST_CACHE_MS)) return;
  const id = playlistBrowseCandidates(browseId)[0];
  if (!id || playlistHeads.has(`${id}:${lang}`)) return;
  const key = `${id}:${lang}`;
  const task = fetchPlaylistHead(id, lang, 20000).catch(() => null);
  playlistHeads.set(key, { task, ts: Date.now() });
  pruneOldest(playlistHeads, 8);
  // nieklikniętą kartę trzymałby cały surowy JSON albumu do końca sesji
  setTimeout(() => {
    if (playlistHeads.get(key)?.task === task) playlistHeads.delete(key);
  }, PLAYLIST_CACHE_MS);
}

export async function loadPlaylistItems(
  browseId: string,
  lang: Language,
  onPage?: (items: Track[]) => void,
  isStale?: () => boolean,
  fresh = false
): Promise<PlaylistLoad> {
  const cacheKey = `${browseId}:${lang}`;
  const cacheable = isEditablePlaylist(browseId);
  const hit = cacheable && !fresh ? playlistCache.get(cacheKey) : undefined;
  if (hit && Date.now() - hit.ts < PLAYLIST_CACHE_MS) {
    onPage?.(hit.res.items.slice());
    return hit.res;
  }
  const epoch = libraryEpoch;
  const ids = playlistBrowseCandidates(browseId);
  const generated = isGeneratedMixId(browseId);
  const timeoutMs = generated ? 15000 : 20000;
  const maxPages = generated ? MIX_CONTINUATION_PAGES : PLAYLIST_CONTINUATION_PAGES;
  let sawEmpty = false;
  for (let attempt = 0; attempt < 2; attempt += 1) {
    if (attempt > 0) {
      await new Promise((r) => setTimeout(r, 450));
    }
    for (const id of ids) {
      try {
        const data = await fetchPlaylistHead(id, lang, timeoutMs);
        if (!data || data.error || !data.contents) continue;
        const root = playlistContentRoot(data, id);
        if (root === EMPTY_PLAYLIST) {
          sawEmpty = true;
          continue;
        }
        const tracks: Track[] = [];
        const seen = new Set<string>();
        const various = translations[lang].variousArtists;
        // utwory albumu nie mają wykonawcy, a karta z artysty bywa samym „Album • 2019”; nagłówek go zna
        const albumArtist = id.startsWith('MPRE')
          ? runsText(findRenderer(data, 'musicResponsiveHeaderRenderer')?.straplineTextOne)
          : '';
        const addFrom = (payload: unknown) => {
          let added = 0;
          for (const t of extractAllTracks(payload, translations[lang])) {
            if (!seen.has(t.id)) {
              seen.add(t.id);
              tracks.push(albumArtist && t.artist === various ? { ...t, artist: albumArtist } : t);
              added += 1;
            }
          }
          return added;
        };
        addFrom(root);
        if (tracks.length) onPage?.(tracks.slice());
        let token = findContinuationToken(root);
        let cut = false;
        // porzucony widok nie musi ściągać i parsować kolejnych 50 stron
        for (let round = 0; token && round < maxPages && !isStale?.(); round += 1) {
          let cont: { data: unknown; next: string | null };
          try {
            cont = await fetchPlaylistContinuation(token, lang);
          } catch {
            cut = true;
            break;
          }
          if (!addFrom(cont.data)) break;
          onPage?.(tracks.slice());
          token = cont.next !== token ? cont.next : null;
        }
        if (tracks.length) {
          const res: PlaylistLoad = { items: tracks, status: 'ok' };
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

const libraryContinuations = new Map<string, string | null>();
// status ostatniego pobrania biblioteki: pusta lista po błędzie sieci to nie pusta biblioteka
const libraryFailures = new Map<string, number | null>();
const LIBRARY_INITIAL_PAGE_LIMIT = 1;
const LIBRARY_BACKGROUND_PAGE_LIMIT = 40;

const LIBRARY_CACHE_TTL_MS = 10 * 60 * 1000;

function libraryCacheKey(category: LibraryCategory, lang: Language) {
  return `${category}:${lang}`;
}

async function appendLibraryPages(
  browseId: string,
  lang: Language,
  sections: Section[],
  maxPages: number = LIBRARY_INITIAL_PAGE_LIMIT
) {
  if (!sections.length) return sections;
  const key = [...libraryContinuations.keys()].find((k) => k.startsWith(`${browseId}:${lang}:`));
  let token = key ? libraryContinuations.get(key) : null;
  if (key) libraryContinuations.delete(key);
  const target = sections[sections.length - 1];
  const seen = new Set(target.items.map((i) => i.id));
  const t = translations[lang];
  for (let round = 0; token && round < maxPages; round += 1) {
    try {
      const cont = await fetchPlaylistContinuation(token, lang);
      for (const sec of parseShelves(cont.data, t)) {
        for (const item of sec.items) {
          if (!seen.has(item.id)) {
            seen.add(item.id);
            target.items.push(item);
          }
        }
      }
      token = cont.next && cont.next !== token ? cont.next : null;
    } catch {
      break;
    }
  }
  if (token) libraryContinuations.set(`${browseId}:${lang}:pending`, token);
  else libraryContinuations.delete(`${browseId}:${lang}:pending`);
  return sections;
}

export async function extendLibrarySections(
  category: YtLibraryCategory,
  lang: Language,
  sections: Section[],
  maxPages: number = LIBRARY_BACKGROUND_PAGE_LIMIT
): Promise<Section[]> {
  if (!sections.length) return sections;
  const id = LIBRARY_BROWSE_IDS[category];
  const cloned = sections.map((s) => ({ ...s, items: s.items.slice() }));
  const epoch = libraryEpoch;
  await appendLibraryPages(id, lang, cloned, maxPages);
  if (epoch !== libraryEpoch) return cloned;
  // bez nowych stron ta sama referencja, żeby Biblioteka nie renderowała się drugi raz po nic
  const count = (list: Section[]) => list.reduce((n, s) => n + s.items.length, 0);
  if (count(cloned) === count(sections)) return sections;
  const cacheKey = libraryCacheKey(category, lang);
  // doczytanie stron nie odświeża danych, więc nie może przesuwać ich wygaśnięcia
  const at = librarySectionCache.get(cacheKey)?.at ?? Date.now();
  librarySectionCache.set(cacheKey, { at, sections: cloned });
  return cloned;
}

export function peekLibraryCache(category: LibraryCategory, lang: Language): Section[] | null {
  const hit = librarySectionCache.get(libraryCacheKey(category, lang));
  if (!hit?.sections?.length) return null;
  return hit.sections.map((sec) => ({ ...sec, items: applyPlaylistOverrides(sec.items) }));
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

// prefetch, Biblioteka i listy konta pytają o tę samą kategorię naraz, a token kontynuacji jest jeden
const libraryInflight = new Map<string, Promise<Section[]>>();

export async function getLibrary(
  category: YtLibraryCategory,
  lang: Language,
  opts: { maxPages?: number; bypassCache?: boolean; strict?: boolean } = {}
): Promise<Section[]> {
  if (!(await isLoggedIn())) return [];
  const cacheKey = libraryCacheKey(category, lang);
  if (!opts.bypassCache) {
    const hit = librarySectionCache.get(cacheKey);
    if (hit && Date.now() - hit.at < LIBRARY_CACHE_TTL_MS) {
      return hit.sections.map((sec) => ({ ...sec, items: applyPlaylistOverrides(sec.items) }));
    }
  }
  const flightKey = `${cacheKey}:${opts.maxPages ?? LIBRARY_INITIAL_PAGE_LIMIT}:${!!opts.strict}`;
  const pending = !opts.bypassCache && libraryInflight.get(flightKey);
  if (pending) return pending;
  const run = getLibraryUncached(category, lang, cacheKey, opts);
  libraryInflight.set(flightKey, run);
  void run.finally(() => libraryInflight.delete(flightKey)).catch(() => undefined);
  return run;
}

async function getLibraryUncached(
  category: YtLibraryCategory,
  lang: Language,
  cacheKey: string,
  opts: { maxPages?: number; strict?: boolean }
): Promise<Section[]> {
  try {
    const id = LIBRARY_BROWSE_IDS[category];
    const maxPages = opts.maxPages ?? LIBRARY_INITIAL_PAGE_LIMIT;
    const epoch = libraryEpoch;
    const sections = await appendLibraryPages(id, lang, await fetchBrowse(id, lang), maxPages);
    const mapped = sections.map((sec) => ({ ...sec, items: applyPlaylistOverrides(sec.items) }));
    if (mapped.length && epoch === libraryEpoch)
      librarySectionCache.set(cacheKey, { at: Date.now(), sections: mapped });
    const failed = libraryFailures.get(id);
    if (opts.strict && !mapped.length && failed != null) {
      throw failed === 401 ? new SessionExpiredError() : new Error(`library ${failed}`);
    }
    return mapped;
  } catch (e) {
    if (opts.strict) throw e;
    return [];
  }
}

export interface AccountProfile {
  name: string;
  email?: string;
  avatarUrl?: string;
}

function runsText(node: unknown): string {
  if (!node || typeof node !== 'object') return '';
  const o = node as { runs?: { text?: string }[]; simpleText?: string };
  if (Array.isArray(o.runs))
    return o.runs
      .map((r) => r?.text || '')
      .join('')
      .trim();
  return typeof o.simpleText === 'string' ? o.simpleText.trim() : '';
}

function walkAccountProfile(node: unknown, depth = 0): AccountProfile | null {
  if (!node || depth > 14) return null;
  if (typeof node !== 'object') return null;
  const o = node as Record<string, unknown>;

  const active = o.activeAccountHeaderRenderer as Record<string, unknown> | undefined;
  if (active) {
    const name = runsText(active.accountName) || runsText(active.title);
    if (name) {
      const email = runsText(active.email) || runsText(active.accountByline) || undefined;
      const thumbs = (active.accountPhoto as { thumbnails?: { url?: string }[] } | undefined)
        ?.thumbnails;
      const avatarUrl = thumbs?.[thumbs.length - 1]?.url;
      return { name, email, avatarUrl };
    }
  }

  const header = o.musicResponsiveHeaderRenderer as Record<string, unknown> | undefined;
  if (header?.title) {
    const runs = (header.title as { runs?: { text?: string }[] }).runs;
    const name = runs?.[0]?.text?.trim();
    if (name) {
      const thumbs = (
        header.thumbnail as {
          musicThumbnailRenderer?: { thumbnail?: { thumbnails?: { url?: string }[] } };
        }
      )?.musicThumbnailRenderer?.thumbnail?.thumbnails;
      const avatarUrl = thumbs?.[thumbs.length - 1]?.url;
      return { name, avatarUrl };
    }
  }

  const settings = o.accountSettingsPage as Record<string, unknown> | undefined;
  if (settings?.title) {
    const runs = (settings.title as { runs?: { text?: string }[] }).runs;
    const name = runs?.[0]?.text?.trim();
    if (name) return { name };
  }

  for (const v of Object.values(o)) {
    if (Array.isArray(v)) {
      for (const item of v) {
        const found = walkAccountProfile(item, depth + 1);
        if (found) return found;
      }
    } else {
      const found = walkAccountProfile(v, depth + 1);
      if (found) return found;
    }
  }
  return null;
}

export async function getAccountProfile(lang: Language): Promise<AccountProfile | null> {
  const headers = await buildAuthHeaders(lang);
  if (!headers.Authorization) return null;
  try {
    const response = await fetchWithTimeout(
      ytmUrl('account/account_menu'),
      {
        method: 'POST',
        headers,
        body: JSON.stringify(buildClientContext(lang)),
      },
      8000
    );
    if (!response.ok) return null;
    const data = JSON.parse(await response.text());
    if (data?.error) return null;
    return walkAccountProfile(data);
  } catch {
    return null;
  }
}

export async function getUserPlaylists(lang: Language): Promise<Track[]> {
  if (!(await isLoggedIn())) return [];
  const [playlistSections, landingSections] = await Promise.all([
    // „Dodaj do playlisty” musi znać wszystkie playlisty, nie tylko pierwszą stronę biblioteki
    getLibrary('playlists', lang, { maxPages: LIBRARY_BACKGROUND_PAGE_LIMIT }),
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

export function extractCreatedPlaylistId(data: unknown): string | null {
  const walk = (node: unknown, depth: number): string | null => {
    if (!node || depth > 8 || typeof node !== 'object') return null;
    if (Array.isArray(node)) {
      for (const item of node) {
        const found = walk(item, depth + 1);
        if (found) return found;
      }
      return null;
    }
    const rec = node as Record<string, unknown>;
    for (const key of ['playlistId', 'playlist_id']) {
      const value = rec[key];
      if (typeof value === 'string' && value.trim()) return toPlainPlaylistId(value.trim());
    }
    for (const value of Object.values(rec)) {
      const found = walk(value, depth + 1);
      if (found) return found;
    }
    return null;
  };
  return walk(data, 0);
}

export async function ytmAction(endpoint: string, body: Record<string, unknown>, lang: Language) {
  const headers = await buildAuthHeaders(lang);
  if (!headers.Authorization) throw new SessionExpiredError();
  const response = await fetchWithTimeout(
    ytmUrl(endpoint),
    {
      method: 'POST',
      headers,
      body: JSON.stringify({ ...buildClientContext(lang), ...body }),
    },
    12000
  );
  const text = await response.text();
  if (responseSaysLoggedOut(text)) throw new SessionExpiredError();
  if (!response.ok) {
    if (response.status === 401) throw new SessionExpiredError();
    throw new Error(`${endpoint} HTTP ${response.status}`);
  }
  let data: any;
  try {
    data = text ? JSON.parse(text) : {};
  } catch {
    throw new Error(`${endpoint}: bad response`);
  }
  if (data?.error) throw new Error(`${endpoint}: ${data.error.message || 'api error'}`);
  if (typeof data?.status === 'string' && data.status !== 'STATUS_SUCCEEDED') {
    throw new Error(`${endpoint}: ${data.status}`);
  }
  return data;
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
  const data = await ytmAction(
    'playlist/create',
    { title: name, description: description.slice(0, 5000), privacyStatus: privacy },
    lang
  );
  const id = extractCreatedPlaylistId(data);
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

export function findLikeStatus(data: unknown): TrackLikeStatus | null {
  let found: TrackLikeStatus | null = null;
  const walk = (node: any, depth: number) => {
    if (found || !node || typeof node !== 'object' || depth > 40) return;
    if (Array.isArray(node)) {
      for (const n of node) walk(n, depth + 1);
      return;
    }
    const st = node.likeButtonRenderer?.likeStatus ?? node.likeStatus;
    if (st === 'LIKE' || st === 'DISLIKE' || st === 'INDIFFERENT') {
      found = st;
      return;
    }
    for (const v of Object.values(node)) walk(v, depth + 1);
  };
  walk(data, 0);
  return found;
}

export async function getTrackLikeStatus(
  videoId: string,
  lang: Language
): Promise<TrackLikeStatus | null> {
  if (!isYouTubeVideoId(videoId)) return null;
  const headers = await buildAuthHeaders(lang);
  if (!headers.Authorization) return null;
  const response = await fetchWithTimeout(
    ytmUrl('next'),
    {
      method: 'POST',
      headers,
      body: JSON.stringify({ ...buildClientContext(lang), videoId, isAudioOnly: true }),
    },
    12000
  );
  if (!response.ok) return null;
  const text = await response.text();
  if (responseSaysLoggedOut(text)) return null;
  try {
    const data = JSON.parse(text);
    return findLikeStatus(data?.playerOverlays);
  } catch {
    return null;
  }
}

export interface RelatedResult {
  sections: Section[];
  about: string | null;
}

function findRelatedBrowseId(data: any): string | null {
  let found: string | null = null;
  const walk = (node: any) => {
    if (!node || found) return;
    if (Array.isArray(node)) {
      node.forEach(walk);
      return;
    }
    if (typeof node !== 'object') return;
    const id = node.tabRenderer?.endpoint?.browseEndpoint?.browseId;
    if (typeof id === 'string' && id.startsWith('MPTRt')) {
      found = id;
      return;
    }
    Object.values(node).forEach(walk);
  };
  walk(data);
  return found;
}

function extractAboutText(data: any): string | null {
  let about: string | null = null;
  const walk = (node: any) => {
    if (!node || about) return;
    if (Array.isArray(node)) {
      node.forEach(walk);
      return;
    }
    if (typeof node !== 'object') return;
    const shelf = node.musicDescriptionShelfRenderer;
    if (shelf?.description) {
      const text = extractFirstText(shelf.description);
      if (text) {
        about = text;
        return;
      }
    }
    Object.values(node).forEach(walk);
  };
  walk(data);
  return about;
}

export async function getWatchRelated(videoId: string, lang: Language): Promise<RelatedResult> {
  try {
    const headers = await buildAuthHeaders(lang);
    const nextRes = await fetchWithTimeout(ytmUrl('next'), {
      method: 'POST',
      headers,
      body: JSON.stringify({ ...buildClientContext(lang), videoId }),
    });
    if (!nextRes.ok) return { sections: [], about: null };
    const nextData = JSON.parse(await nextRes.text());
    const browseId = findRelatedBrowseId(nextData);
    if (!browseId) return { sections: [], about: null };
    const relRes = await fetchWithTimeout(ytmUrl('browse'), {
      method: 'POST',
      headers,
      body: JSON.stringify({ ...buildClientContext(lang), browseId }),
    });
    if (!relRes.ok) return { sections: [], about: null };
    const relData = JSON.parse(await relRes.text());
    return {
      sections: parseShelves(relData, translations[lang]),
      about: extractAboutText(relData),
    };
  } catch {
    return { sections: [], about: null };
  }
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

function extractFirstText(node: any): string | null {
  if (!node) return null;
  if (typeof node === 'string') return node.trim() || null;
  if (Array.isArray(node)) {
    for (const item of node) {
      const text = extractFirstText(item);
      if (text) return text;
    }
    return null;
  }
  if (typeof node !== 'object') return null;

  if (typeof node.simpleText === 'string' && node.simpleText.trim()) return node.simpleText.trim();
  if (typeof node.text === 'string' && node.text.trim()) return node.text.trim();
  if (Array.isArray(node.runs)) {
    const joined = node.runs
      .map((run: any) => run?.text || '')
      .join('')
      .trim();
    if (joined) return joined;
  }

  for (const value of Object.values(node)) {
    const text = extractFirstText(value);
    if (text) return text;
  }

  return null;
}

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

function pickBestThumbnail(
  thumbs: Array<{ url?: string; width?: number; height?: number }>
): string | null {
  const valid = thumbs.filter((t) => t?.url);
  if (!valid.length) return null;
  const best = valid.reduce(
    (a, b) => ((b.width || 0) * (b.height || 0) > (a.width || 0) * (a.height || 0) ? b : a),
    valid[0]
  );
  return best?.url || valid[valid.length - 1]?.url || null;
}

type Thumb = { url?: string; width?: number; height?: number };

function asThumbList(v: unknown): Thumb[] {
  if (!v) return [];
  if (typeof v === 'string') return [{ url: v }];
  if (Array.isArray(v)) {
    const out: Thumb[] = [];
    for (const item of v) {
      if (typeof item === 'string' && item) out.push({ url: item });
      else if (item && typeof item === 'object' && typeof (item as Thumb).url === 'string') {
        out.push(item as Thumb);
      }
    }
    return out;
  }
  if (typeof v === 'object') {
    const o = v as Record<string, unknown>;
    if (Array.isArray(o.thumbnails)) return asThumbList(o.thumbnails);
    if (typeof o.url === 'string') return [o as Thumb];
  }
  return [];
}

function extractThumbnails(r: any): Thumb[] {
  const paths = [
    r?.thumbnailRenderer?.musicThumbnailRenderer?.thumbnail?.thumbnails,
    r?.thumbnailRenderer?.musicThumbnailRenderer?.thumbnail,
    r?.thumbnailRenderer?.thumbnail?.thumbnails,
    r?.thumbnail?.musicThumbnailRenderer?.thumbnail?.thumbnails,
    r?.thumbnail?.thumbnails,
    r?.thumbnailRenderer?.thumbnails,
    r?.customThumbnail?.thumbnails,
    r?.thumbnail,
    r?.thumbnails,
  ];
  for (const p of paths) {
    const list = asThumbList(p);
    if (list.length) return list;
  }
  return [];
}

function extractVideoId(r: any): string | undefined {
  const candidates = [
    r?.playlistItemData?.videoId,
    r?.videoId,
    r?.navigationEndpoint?.watchEndpoint?.videoId,
    r?.playNavigationEndpoint?.watchEndpoint?.videoId,
    r?.doubleTapCommand?.watchEndpoint?.videoId,
    r?.onTap?.watchEndpoint?.videoId,
    r?.overlay?.musicItemThumbnailOverlayRenderer?.content?.musicPlayButtonRenderer
      ?.playNavigationEndpoint?.watchEndpoint?.videoId,
  ];
  for (const id of candidates) {
    if (typeof id === 'string' && /^[\w-]{11}$/.test(id)) return id;
  }
  const runLists = [
    r?.title?.runs,
    r?.subtitle?.runs,
    ...((r?.flexColumns as any[]) || []).map(
      (c) => c?.musicResponsiveListItemFlexColumnRenderer?.text?.runs
    ),
  ];
  for (const runs of runLists) {
    if (!Array.isArray(runs)) continue;
    for (const run of runs) {
      const id = run?.navigationEndpoint?.watchEndpoint?.videoId;
      if (typeof id === 'string' && /^[\w-]{11}$/.test(id)) return id;
    }
  }
  return undefined;
}

export function parseClockDuration(text: string): number | undefined {
  const raw = text.trim();
  if (!/^\d+:\d{2}(:\d{2})?$/.test(raw)) return undefined;
  const parts = raw.split(':').map((n) => Number(n));
  if (parts.some((n) => !Number.isFinite(n))) return undefined;
  if (parts.length === 2) return parts[0] * 60 + parts[1];
  if (parts.length === 3) return parts[0] * 3600 + parts[1] * 60 + parts[2];
  return undefined;
}

function overlayTimeTexts(r: any): string[] {
  const out: string[] = [];
  const overlays = r?.thumbnailOverlays;
  if (!Array.isArray(overlays)) return out;
  for (const overlay of overlays) {
    const node = overlay?.thumbnailOverlayTimeStatusRenderer?.text;
    const simple = node?.simpleText;
    if (typeof simple === 'string') out.push(simple);
    const run = node?.runs?.[0]?.text;
    if (typeof run === 'string') out.push(run);
  }
  return out;
}

function extractDurationSec(r: any): number | undefined {
  const texts = [
    r?.lengthText?.runs?.[0]?.text,
    r?.lengthText?.simpleText,
    r?.fixedColumns?.[0]?.musicResponsiveListItemFixedColumnRenderer?.text?.runs?.[0]?.text,
    r?.fixedColumns?.[0]?.musicResponsiveListItemFixedColumnRenderer?.text?.simpleText,
    r?.fixedColumns?.[1]?.musicResponsiveListItemFixedColumnRenderer?.text?.runs?.[0]?.text,
    r?.fixedColumns?.[1]?.musicResponsiveListItemFixedColumnRenderer?.text?.simpleText,
    ...overlayTimeTexts(r),
    // wiersz piosenki w wyszukiwarce ma czas tylko w podpisie „Wykonawca • Album • 3:43”
    r?.flexColumns?.[1]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs?.at(-1)?.text,
  ];
  for (const t of texts) {
    if (typeof t === 'string') {
      const sec = parseClockDuration(t);
      if (sec) return sec;
    }
  }
  const ms = Number(r?.lengthMs ?? r?.durationMs ?? r?.length?.milliseconds);
  if (Number.isFinite(ms) && ms > 0) return Math.round(ms / 1000);
  const sec = Number(r?.lengthSeconds ?? r?.duration?.seconds);
  if (Number.isFinite(sec) && sec > 0) return sec;
  return undefined;
}

function coversForItem(
  thumbs: Thumb[],
  videoId: string | undefined,
  title: string
): { cover: string; coverSmall: string; coverLarge: string } {
  const bestThumb = thumbs.length > 0 ? pickBestThumbnail(thumbs) : null;
  if (bestThumb) {
    return {
      cover: getOptimizedCover(bestThumb, 'medium') || bestThumb,
      coverSmall: getOptimizedCover(bestThumb, 'small') || bestThumb,
      coverLarge: getOptimizedCover(bestThumb, 'large') || bestThumb,
    };
  }
  return buildFallbackCovers(videoId, title);
}

function buildFallbackCovers(
  videoId: string | undefined,
  title: string
): { cover: string; coverSmall: string; coverLarge: string } {
  if (videoId && videoId !== 'undefined' && videoId !== 'null') {
    return {
      cover: `${YTIMG_BASE}${videoId}/hqdefault.jpg`,
      coverSmall: `${YTIMG_BASE}${videoId}/mqdefault.jpg`,
      coverLarge: `${YTIMG_BASE}${videoId}/hqdefault.jpg`,
    };
  }
  const cover = letterCover(title || '?');
  return { cover, coverSmall: cover, coverLarge: cover };
}

// album wiersza playlisty siedzi w 2. lub 3. kolumnie, nie w podtytule
function rowRuns(r: any): any[] {
  const cols = (r.flexColumns || []).slice(1);
  return [
    ...(r.subtitle?.runs || []),
    ...cols.flatMap((c: any) => c?.musicResponsiveListItemFlexColumnRenderer?.text?.runs || []),
  ];
}

function extractAllTracks(data: any, t: TranslationBundle): Track[] {
  const items: Track[] = [];

  function walk(obj: any) {
    if (!obj) return;
    if (Array.isArray(obj)) {
      obj.forEach(walk);
      return;
    }
    if (typeof obj !== 'object') return;

    // para utwór/teledysk: drugi ma inne videoId, więc radio zagrałoby tę samą piosenkę dwa razy
    const wrapped = obj.playlistPanelVideoWrapperRenderer;
    if (wrapped) {
      walk(wrapped.primaryRenderer);
      return;
    }

    const panel = obj.playlistPanelVideoRenderer;
    if (panel) {
      const videoId = extractVideoId(panel);
      if (videoId) {
        const trackTitle =
          (panel.title?.runs || []).map((x: any) => x.text).join('') || t.unknownTrack;
        const bylineRuns = panel.longBylineText?.runs || panel.shortBylineText?.runs || [];
        const byline = bylineRuns.map((x: any) => x.text).join('');
        const artist = byline.split(' • ')[0]?.trim() || t.variousArtists;
        items.push({
          id: videoId,
          type: 'track',
          title: trackTitle,
          artist,
          ...coversForItem(extractThumbnails(panel), videoId, trackTitle),
          durationSec: extractDurationSec(panel),
          ...refsFromRuns(bylineRuns),
        });
      }
      return;
    }

    const r =
      obj.musicResponsiveListItemRenderer ||
      obj.musicTwoRowItemRenderer ||
      obj.musicMultiRowListItemRenderer;
    if (r) {
      const videoId = extractVideoId(r);
      if (videoId) {
        const titleRuns =
          r.title?.runs ||
          r.flexColumns?.[0]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs ||
          [];
        const trackTitle = titleRuns.map((x: any) => x.text).join('') || t.unknownTrack;

        const subtitleRuns =
          r.subtitle?.runs ||
          r.flexColumns?.[1]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs ||
          [];
        const artist = bylineFromRuns(subtitleRuns) || t.variousArtists;

        const { cover, coverSmall, coverLarge } = coversForItem(
          extractThumbnails(r),
          videoId,
          trackTitle
        );
        items.push({
          id: videoId,
          type: 'track',
          title: trackTitle,
          artist,
          cover,
          coverSmall,
          coverLarge,
          durationSec: extractDurationSec(r),
          ...refsFromRuns(rowRuns(r)),
        });
      }
    }
    Object.values(obj).forEach(walk);
  }

  walk(data);

  const unique = new Map<string, Track>();
  for (const item of items) {
    if (!unique.has(item.id)) unique.set(item.id, item);
  }
  return Array.from(unique.values());
}

function parseShelves(data: any, t: TranslationBundle): Section[] {
  const sections: Section[] = [];

  function extractItems(contents: any[]): Track[] {
    const items: Track[] = [];
    for (const content of contents || []) {
      const episode = content.musicMultiRowListItemRenderer;
      const nested =
        content.richItemRenderer?.content ||
        content.musicResponsiveListItemRenderer ||
        content.musicTwoRowItemRenderer ||
        content.gridVideoRenderer ||
        null;
      // odcinek podcastu (chip „Podcasty”) ma nazwę audycji w secondTitle, a w subtitle tylko wyświetlenia i datę
      const r =
        (episode && { ...episode, subtitle: episode.secondTitle ?? episode.subtitle }) ||
        nested?.musicResponsiveListItemRenderer ||
        nested?.musicTwoRowItemRenderer ||
        nested?.gridVideoRenderer ||
        content.musicResponsiveListItemRenderer ||
        content.musicTwoRowItemRenderer ||
        content.gridVideoRenderer ||
        (nested && !nested.musicTwoRowItemRenderer ? nested : null);
      if (!r || typeof r !== 'object') continue;

      const videoId = extractVideoId(r);
      if (
        !videoId &&
        r.navigationEndpoint?.watchPlaylistEndpoint &&
        Array.isArray(r.flexColumns) &&
        r.flexColumns.length < 2
      ) {
        continue;
      }
      const playlistId =
        r.navigationEndpoint?.watchPlaylistEndpoint?.playlistId ||
        r.playNavigationEndpoint?.watchPlaylistEndpoint?.playlistId ||
        r.overlay?.musicItemThumbnailOverlayRenderer?.content?.musicPlayButtonRenderer
          ?.playNavigationEndpoint?.watchPlaylistEndpoint?.playlistId ||
        r.doubleTapCommand?.watchPlaylistEndpoint?.playlistId ||
        r.playlistId;
      let browseId =
        r.navigationEndpoint?.browseEndpoint?.browseId ||
        r.title?.runs?.[0]?.navigationEndpoint?.browseEndpoint?.browseId ||
        r.flexColumns?.[0]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs?.[0]
          ?.navigationEndpoint?.browseEndpoint?.browseId ||
        r.browseEndpoint?.browseId;
      if (!browseId && playlistId) {
        browseId = toPlaylistBrowseId(String(playlistId));
      }
      if (typeof browseId === 'string' && browseId.startsWith('MPLAUC')) {
        browseId = browseId.slice(4);
      }

      if (!videoId && !browseId) continue;

      const titleRuns =
        r.title?.runs ||
        r.flexColumns?.[0]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs ||
        [];
      const trackTitle = titleRuns.map((x: any) => x.text).join('') || t.unknownTrack;

      const subtitleRuns =
        r.subtitle?.runs ||
        r.flexColumns?.[1]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs ||
        [];
      const artist = bylineFromRuns(subtitleRuns) || t.variousArtists;

      const { cover, coverSmall, coverLarge } = coversForItem(
        extractThumbnails(r),
        videoId,
        trackTitle
      );
      const rowBrowse =
        r.navigationEndpoint?.browseEndpoint ||
        r.title?.runs?.[0]?.navigationEndpoint?.browseEndpoint ||
        r.flexColumns?.[0]?.musicResponsiveListItemFlexColumnRenderer?.text?.runs?.[0]
          ?.navigationEndpoint?.browseEndpoint ||
        r.browseEndpoint;
      const pageType =
        rowBrowse?.browseEndpointContextSupportedConfigs?.browseEndpointContextMusicConfig
          ?.pageType;
      const resolved = resolveFeedItem({
        videoId,
        browseId,
        pageType,
        subtitle: artist,
        primaryIsBrowse: Boolean(rowBrowse?.browseId),
      });
      if (!resolved) continue;
      const type = resolved.type;
      items.push({
        id: resolved.id,
        type,
        title: trackTitle,
        artist,
        cover,
        coverSmall,
        coverLarge,
        durationSec: extractDurationSec(r),
        ...(type === 'track' ? refsFromRuns(rowRuns(r)) : {}),
      });
    }
    return items;
  }

  function findShelves(obj: any) {
    if (!obj) return;
    if (Array.isArray(obj)) {
      obj.forEach(findShelves);
      return;
    }
    if (typeof obj !== 'object') return;

    const renderer =
      obj.musicCarouselShelfRenderer ||
      obj.musicShelfRenderer ||
      obj.musicCardShelfRenderer ||
      obj.musicImmersiveCarouselShelfRenderer ||
      obj.musicPlaylistShelfRenderer ||
      obj.musicGridRenderer ||
      obj.gridRenderer ||
      obj.richShelfRenderer ||
      obj.musicShelfContinuation ||
      obj.gridContinuation;
    if (renderer) {
      const head = renderer.header?.musicCarouselShelfBasicHeaderRenderer;
      const title =
        extractFirstText(head?.title) ||
        extractFirstText(renderer.header?.musicShelfHeaderRenderer?.title) ||
        extractFirstText(renderer.header?.gridHeaderRenderer?.title) ||
        extractFirstText(renderer.title) ||
        extractFirstText(renderer.header?.title) ||
        t.defaultSectionTitle;
      const meta: Partial<Section> = {};
      const moreEp =
        head?.moreContentButton?.buttonRenderer?.navigationEndpoint?.browseEndpoint ??
        head?.title?.runs?.[0]?.navigationEndpoint?.browseEndpoint;
      if (typeof moreEp?.browseId === 'string') {
        meta.more = moreEp.params
          ? { browseId: moreEp.browseId, params: moreEp.params }
          : { browseId: moreEp.browseId };
      }
      const strapline = extractFirstText(head?.strapline);
      if (strapline) meta.strapline = strapline;
      const contents: any[] = renderer.contents || [];
      if (
        obj.musicCarouselShelfRenderer &&
        contents.length > 0 &&
        contents.every((c) => c?.musicResponsiveListItemRenderer)
      ) {
        meta.layout = 'list';
      } else if (obj.gridRenderer || obj.musicGridRenderer) {
        meta.layout = 'grid';
      }
      if (obj.musicCardShelfRenderer) {
        const card = obj.musicCardShelfRenderer;
        const self = extractItems([
          {
            musicTwoRowItemRenderer: {
              title: card.title,
              subtitle: card.subtitle,
              thumbnailRenderer: card.thumbnail,
              thumbnail: card.thumbnail,
              navigationEndpoint: card.onTap || card.navigationEndpoint,
              overlay: card.thumbnailOverlay || card.overlay,
              playlistItemData: card.playlistItemData,
              playNavigationEndpoint:
                card.onTap ||
                card.thumbnailOverlay?.musicItemThumbnailOverlayRenderer?.content
                  ?.musicPlayButtonRenderer?.playNavigationEndpoint,
            },
          },
        ]);
        const more = extractItems(card.contents || []);
        // utwory w karcie wykonawcy mają podpis „Utwór • 1:36”, więc parser brał czas za wykonawcę
        const owner = self[0]?.type === 'artist' ? self[0].title : '';
        for (const m of more) if (parseClockDuration(m.artist) !== undefined) m.artist = owner;
        const all = [...self, ...more];
        if (all.length > 0) sections.push({ title, items: all, ...meta });
      } else {
        const items = extractItems(renderer.contents || renderer.items);
        if (items.length > 0) sections.push({ title, items, ...meta });
      }
    }

    if (obj.itemSectionRenderer?.contents && !renderer) {
      const nestedItems = extractItems(obj.itemSectionRenderer.contents);
      if (nestedItems.length > 0) {
        sections.push({ title: t.searchResults, items: nestedItems });
      }
    }

    if (obj.richSectionRenderer?.content) {
      findShelves(obj.richSectionRenderer.content);
    }

    const shelfKeys = [
      'musicCarouselShelfRenderer',
      'musicShelfRenderer',
      'musicCardShelfRenderer',
      'musicImmersiveCarouselShelfRenderer',
      'musicPlaylistShelfRenderer',
      'musicGridRenderer',
      'gridRenderer',
      'richShelfRenderer',
      'musicShelfContinuation',
      'gridContinuation',
    ];
    for (const key of Object.keys(obj)) {
      if (!shelfKeys.includes(key)) {
        findShelves(obj[key]);
      }
    }
  }

  findShelves(data);

  const merged: Section[] = [];
  const byTitle = new Map<string, Section>();
  for (const section of sections) {
    const existing = byTitle.get(section.title);
    if (!existing) {
      byTitle.set(section.title, section);
      merged.push(section);
      continue;
    }
    const seen = new Set(existing.items.map((i) => i.id));
    for (const item of section.items) {
      if (!seen.has(item.id)) {
        seen.add(item.id);
        existing.items.push(item);
      }
    }
  }
  return merged;
}

function parseRichHome(data: any, t: TranslationBundle): Section[] {
  return parseShelves(data, t);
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

const AGE_BYPASS_KEY = 'zenith_age_bypass';

export function getAgeBypass(): boolean {
  return localStorage.getItem(AGE_BYPASS_KEY) !== '0';
}

export function setAgeBypass(enabled: boolean): void {
  localStorage.setItem(AGE_BYPASS_KEY, enabled ? '1' : '0');
}
