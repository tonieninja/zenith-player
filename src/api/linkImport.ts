import { invoke } from '@tauri-apps/api/core';
import { canReadSpotifyPlaylists, spotifyPlaylistTracks, type SpotifyTrack } from './spotify';

export type LinkService = 'spotify' | 'deezer' | 'apple' | 'tidal';

export interface LinkList {
  service: LinkService;
  kind: 'playlist' | 'album';
  id: string;
  name: string;
  tracks: SpotifyTrack[];
  total: number | null;
  partial: boolean;
}

export const SERVICE_NAMES: Record<LinkService, string> = {
  spotify: 'Spotify',
  deezer: 'Deezer',
  apple: 'Apple Music',
  tidal: 'TIDAL',
};

/** Kody błędów z Rusta, które okno importu tłumaczy na własny tekst. */
export const LINK_ERRORS = ['unsupported', 'amazon', 'not_found', 'empty', 'network'] as const;

export async function readPlaylistLink(url: string): Promise<LinkList> {
  const list = await invoke<LinkList>('playlist_import_link', { url });
  // embed Spotify kończy się na 100 utworach; resztę da tylko API połączonego konta
  if (list.service === 'spotify' && list.partial && canReadSpotifyPlaylists()) {
    const full = await spotifyPlaylistTracks(list.id).catch(() => []);
    if (full.length > list.tracks.length) return { ...list, tracks: full, partial: false };
  }
  return list;
}

const SEP = /\s+[-–—]\s+|\t/;

/** Wklejona lista „Wykonawca – Tytuł”, po jednym utworze w linii; numeracja i czas na końcu są pomijane. */
export function parseTrackList(text: string): SpotifyTrack[] {
  const lines = text.split(/\r?\n/).filter((l) => l.trim());
  // liczba bez kropki to numeracja tylko przy kolejnych 1, 2, 3…; inaczej to „50 Cent” albo „21 Savage”
  const bare = lines.map((l) => Number(/^\s*(\d+) /.exec(l)?.[1] ?? NaN));
  const numbered = lines.length > 1 && bare.every((n, i) => n === bare[0] + i);
  return lines
    .map((l) =>
      l
        .replace(numbered ? /^\s*\d+[.)]?\s+/ : /^\s*\d+(?:[.)]\s+|\t)/, '')
        .replace(/\s+\(?\d{1,2}:\d{2}(:\d{2})?\)?\s*$/, '')
        .trim()
    )
    .filter(Boolean)
    .map((l) => {
      const parts = l.split(SEP);
      if (parts.length < 2) return { title: l, artist: '', durationSec: null };
      return {
        artist: parts[0].trim(),
        title: parts.slice(1).join(' - ').trim(),
        durationSec: null,
      };
    })
    .filter((t) => t.title)
    .slice(0, 5000);
}

const LINK = /^(https?:\/\/|spotify:|[\w-]+(\.[\w-]+)+\/)\S*$/i;

/** Link to jedna linia wyglądająca jak adres; wszystko inne traktujemy jak wklejoną listę utworów. */
export function isTrackListText(text: string): boolean {
  return !LINK.test(text.trim());
}
