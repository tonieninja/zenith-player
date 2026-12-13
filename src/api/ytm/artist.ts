import type { Language } from '../../i18n';
import { pruneOldest } from '../../utils/cache';
import { browsePage, dedupeSections } from './browse';
import { artistCache, dropExpired, subpageVisitor } from './cache';
import { moreBrowseId } from './ids';
import type { Section } from './types';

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

const ARTIST_CACHE_MS = 120_000;
// najechanie na kartę wykonawcy i klik chwilę później dzielą jedno zapytanie
const artistInflight = new Map<string, Promise<ArtistPage>>();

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
