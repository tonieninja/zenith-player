import type { Language } from '../../i18n';
import { clearLyricsCache } from '../../lyrics/fetch';
import type { ArtistPage } from './artist';
import type { HomePage } from './home';
import type { MoodGroup } from './moods';
import type { PlaylistLoad, PlaylistPage } from './playlist';
import type { SearchPage, SearchSuggestions } from './search';
import type { Section, Track } from './types';

export const browseCache = new Map<string, { data: Section[]; ts: number }>();
export interface LibraryEntry {
  at: number;
  sections: Section[];
  next: string | null;
  rest?: Promise<void>;
  /** Dostaje to, co już doczytano, zanim przyjdzie całość. */
  show?: (sections: Section[]) => void;
}
export const librarySectionCache = new Map<string, LibraryEntry>();
export const searchCache = new Map<string, { data: SearchPage; ts: number }>();
export const suggestCache = new Map<string, SearchSuggestions>();
export const BROWSE_CACHE_LIMIT = 6;
export const SEARCH_CACHE_LIMIT = 8;

// TTL sprawdzany tylko przy odczycie zostawiał wygasłe listy w pamięci, dopóki nie wypchnął ich limit
export function dropExpired<T extends { ts: number }>(cache: Map<string, T>, ttl: number) {
  const now = Date.now();
  for (const [k, v] of cache) if (now - v.ts >= ttl) cache.delete(k);
}

export let browseEpoch = 0;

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

export const isLibraryBrowseKey = (key: string) =>
  key.startsWith('FEmusic_liked_') ||
  key.startsWith('FEmusic_library_') ||
  key.startsWith('FEmusic_history');

// zapytanie biblioteki rozpoczęte przed wylogowaniem lub edycją nie może zapisać starych danych do cache
export let libraryEpoch = 0;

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

export const deletedPlaylists = new Map<string, number>();
export const renamedPlaylists = new Map<string, { title: string; ts: number }>();

export const homeNext = new Map<string, { token: string | null; visitor: string | null }>();
export const homeMore = new Map<string, Section[]>();
export const homeQuick = new Map<string, Track[]>();
export const homeChips = new Map<string, { title: string; params: string }[]>();
export const homePending = new Map<string, Promise<HomePage>>();

export const moodGroupsCache = new Map<string, { at: number; groups: MoodGroup[] }>();
export const lastMoodGroups = new Map<Language, MoodGroup[]>();

export const artistCache = new Map<string, { data: ArtistPage; ts: number }>();

// gość bez ciasteczek dostaje „Więcej” z params kanału tylko z visitorData odpowiedzi, która dała ten link
export const subpageVisitor = new Map<string, string>();

export function isHomeExploreCacheKey(cacheKey: string): boolean {
  return (
    cacheKey.startsWith('FEmusic_home:') ||
    cacheKey.startsWith('FEmusic_explore:') ||
    cacheKey.startsWith('FEmusic_charts:') ||
    cacheKey.startsWith('FEmusic_new_releases:')
  );
}

// ponowne wejście w album lub playlistę nie czeka na YouTube; listy LM, SE, WL i miksy RD zmieniają się same
export const playlistCache = new Map<string, { res: PlaylistLoad; ts: number }>();
// pierwsza strona pobrana po najechaniu na kartę; klik czeka na nią zamiast wysyłać to samo zapytanie
export const playlistHeads = new Map<string, { task: Promise<PlaylistPage | null>; ts: number }>();

// prefetch, Biblioteka i listy konta pytają o tę samą kategorię naraz
export const libraryHeads = new Map<string, Promise<LibraryEntry>>();

// nagłówek strony bywa z pamięci podręcznej albo z historii, więc zmiana z tej sesji ma pierwszeństwo
export const savedNow = new Map<string, boolean>();
