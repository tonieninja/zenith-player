import { invoke } from '@tauri-apps/api/core';
import type { Language } from '../../i18n';
import { pruneOldest } from '../../utils/cache';
import { isYouTubeVideoId } from '../../utils/covers';
import { labels } from './labels';
import { searchMusic } from './search';
import type { Section, Track } from './types';

/** Przełącznik strojenia radia nad „Następne” (Wszystko, Popularne…) z endpointem nowej kolejki. */
export type RadioChip = { label: string; playlistId: string; params: string; selected: boolean };
export type RadioTune = Pick<RadioChip, 'playlistId' | 'params'>;

type NextQueue = { tracks: Track[]; chips: RadioChip[] };

export const nextQueue = (lang: Language, playlistId: string, videoId?: string, params?: string) =>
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
