import { invoke } from '@tauri-apps/api/core';
import { translations, type Language } from '../i18n';
import { readBlocked } from '../plugins/blockArtists';
import {
  getRadioTracks,
  searchFilterPage,
  VIDEOS_PARAMS,
  type Section,
  type Track,
} from './youtube';

// filtr wyszukiwania YouTube Music „Albumy” (ten sam zapis co filtr utworów)
const ALBUMS_PARAMS = 'EgWKAQIYAWoKEAMQBBAJEAoQBQ==';
/** Poniżej tylu odsłuchań z 90 dni gust jest jeszcze zgadywaniem. */
export const MIN_TASTE_PLAYS = 15;

export interface TasteProfile {
  plays: number;
  seeds: string[];
  artists: string[];
}

export function getTasteProfile(): Promise<TasteProfile> {
  return invoke<TasteProfile>('taste_profile');
}

const norm = (s: string) =>
  s
    .normalize('NFKD')
    .replace(/[^\p{L}\p{N}]/gu, '')
    .toLowerCase();

/** Po kolei z każdej listy, żeby jeden wykonawca nie zajął całej półki. */
export function interleave<T extends { id: string }>(lists: T[][], limit: number): T[] {
  const out: T[] = [];
  const seen = new Set<string>();
  for (let i = 0; out.length < limit && lists.some((l) => i < l.length); i++) {
    for (const l of lists) {
      const x = l[i];
      if (x && !seen.has(x.id) && out.length < limit) {
        seen.add(x.id);
        out.push(x);
      }
    }
  }
  return out;
}

const byArtist = (items: Track[], artist: string, type: Track['type']) =>
  items.filter((x) => x.type === type && norm(x.artist).includes(norm(artist)));

// Rust zostawia tylko to, czego nie było w historii z 90 dni, i układa według ulubionych wykonawców
async function fresh(list: Track[], limit: number): Promise<Track[]> {
  const pick = (t: Track) => ({ id: t.id, title: t.title, artist: t.artist });
  const ids = await invoke<string[]>('taste_discover', {
    candidates: list.map(pick),
    blockedArtists: readBlocked(),
    limit,
  });
  const byId = new Map(list.map((t) => [t.id, t]));
  return ids.flatMap((id) => byId.get(id) ?? []);
}

/** Miks do słuchania bez sieci: najczęściej grane utwory i ich radia, po kolei z każdego. */
export async function getOfflineMix(lang: Language, limit: number): Promise<Track[]> {
  const { seeds } = await getTasteProfile();
  const radios = seeds.map((id) => getRadioTracks(id, lang, true).catch(() => []));
  return interleave(await Promise.all(radios), limit);
}

/** Półki liczone na urządzeniu z historii odsłuchań; działają też bez konta YouTube Music. */
export async function getLocalRecs(lang: Language): Promise<Section[]> {
  const p = await getTasteProfile();
  if (p.plays < MIN_TASTE_PLAYS) return [];
  const t = translations[lang];
  const artists = p.artists.slice(0, 4);
  const search = (params: string) =>
    Promise.all(
      artists.map((a) =>
        searchFilterPage(a, params, lang).then(
          (r) => r.items,
          () => []
        )
      )
    );
  const [radios, albums, videos] = await Promise.all([
    Promise.all(p.seeds.slice(0, 3).map((id) => getRadioTracks(id, lang).catch(() => []))),
    search(ALBUMS_PARAMS),
    search(VIDEOS_PARAMS),
  ]);
  const [songs, clips] = await Promise.all([
    fresh(interleave(radios, 150), 24),
    fresh(
      interleave(
        videos.map((v, i) => byArtist(v, artists[i], 'track')),
        60
      ),
      16
    ),
  ]);
  const albumShelf = interleave(
    albums.map((a, i) => byArtist(a, artists[i], 'album').slice(0, 4)),
    16
  );
  const out: Section[] = [
    { id: 'local-recs-songs', title: t.recsSongs, items: songs },
    { id: 'local-recs-albums', title: t.recsAlbums, items: albumShelf },
    { id: 'local-recs-videos', title: t.recsVideos, items: clips },
  ];
  return out.filter((s) => s.items.length > 0);
}
