import { invoke } from '@tauri-apps/api/core';
import { Language, translations } from '../../i18n';
import { pruneOldest } from '../../utils/cache';
import { missesQuery } from '../../utils/similar';
import { SEARCH_CACHE_LIMIT, searchCache, suggestCache } from './cache';
import { invokeWithTimeout, ytm } from './call';
import type { Section, Track, TranslationBundle } from './types';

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

type SearchResult = SearchPage & { next: string | null };

const searchRequest = (
  lang: Language,
  query: string | null,
  params?: string | null,
  continuation?: string | null
) =>
  ytm<SearchResult>('ytm_search', {
    lang,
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
  const found = merged.length > 0 ? merged : await searchFallback(q, t);
  const sections = failed < 2 ? await withGuess(q, lang, found) : found;
  // bez sieci oba zapytania padają i lista jest pusta; „brak wyników” wmówiłby, że utworu nie ma
  if (!sections.length && failed === 2) throw new Error('search failed');
  const data = { sections, chips };
  if (sections.length > 0) {
    searchCache.set(cacheKey, { data, ts: Date.now() });
    pruneOldest(searchCache, SEARCH_CACHE_LIMIT);
  }
  return data;
}

/** Opis albo bełkot ze słuchu dostaje na górze utwory, na które wskazują pasujące filmy z YouTube. */
async function withGuess(q: string, lang: Language, found: Section[]): Promise<Section[]> {
  if (
    !missesQuery(
      q,
      found.flatMap((s) => s.items)
    )
  )
    return found;
  const items = await invokeWithTimeout<Track[]>('ytm_guess', { lang, query: q }, 8000).catch(
    () => []
  );
  if (!items.length) return found;
  return [{ title: translations[lang].searchGuess, items }, ...found];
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
