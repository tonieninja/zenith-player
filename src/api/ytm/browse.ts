import type { Language } from '../../i18n';
import { pruneOldest } from '../../utils/cache';
import type { ArtistHeader } from './artist';
import { isLoggedIn } from './auth';
import {
  BROWSE_CACHE_LIMIT,
  browseCache,
  browseEpoch,
  homeChips,
  homeMore,
  homeNext,
  homeQuick,
  isHomeExploreCacheKey,
  isLibraryBrowseKey,
  libraryEpoch,
  subpageVisitor,
} from './cache';
import { splitBrowseId } from './ids';
import { invokeWithTimeout, labels } from './labels';
import type { Section } from './types';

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

export const browsePage = (lang: Language, args: BrowseArgs, ms = 12000) =>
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

export function dedupeSections(sections: Section[]): Section[] {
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

export async function fetchBrowse(browseId: string, lang: Language): Promise<Section[]> {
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
export function failureStatus(e: unknown): number | null {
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
