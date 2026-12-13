import { invoke } from '@tauri-apps/api/core';
import { storedFlag } from '../lyrics/flag';

// te klucze czyta Rust z bazy ustawień, więc obowiązują też, gdy kolejka gra bez okna
export const scrobbleMainArtist = storedFlag('zenith_scrobble_main');
export const lastfmLove = storedFlag('zenith_lastfm_love');
const KEY = 'zenith_scrobble_fixes';
const APPS = 'zenith_scrobble_apps';

export type ScrobbleFix = { artist?: string; track?: string; album?: string };

function read<T>(key: string): Record<string, T> {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(key) || '{}');
    return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, T>) : {};
  } catch {
    return {};
  }
}

export const getScrobbleFix = (id: string): ScrobbleFix => read<ScrobbleFix>(KEY)[id] ?? {};

/** Puste pole zostaje automatyczne; poprawka bez żadnego pola znika. */
export function saveScrobbleFix(id: string, fix: ScrobbleFix) {
  const songs = read<ScrobbleFix>(KEY);
  const kept = Object.entries(fix).flatMap(([k, v]) => (v?.trim() ? [[k, v.trim()]] : []));
  if (kept.length) songs[id] = Object.fromEntries(kept) as ScrobbleFix;
  else delete songs[id];
  localStorage.setItem(KEY, JSON.stringify(songs));
}

/** Co poszłoby do Last.fm i ListenBrainz bez poprawki. */
export const scrobblePreview = (t: { id: string; title: string; artist: string; album?: string }) =>
  invoke<Required<ScrobbleFix>>('scrobble_preview', {
    t: { video_id: t.id, track: t.title, artist: t.artist, album: t.album },
  });

/** Inny program z muzyką na tym komputerze. */
export interface OtherPlayer {
  app: string;
  name: string;
  title: string;
  artist: string;
}
export const otherPlayers = () => invoke<OtherPlayer[]>('other_players');

/** Programy wybrane do scrobblowania: id z systemu i nazwa do pokazania. */
export const scrobbledApps = () => read<string>(APPS);
export function scrobbleApp(app: string, name: string, on: boolean) {
  const next = { ...scrobbledApps(), [app]: name };
  if (!on) delete next[app];
  localStorage.setItem(APPS, JSON.stringify(next));
  return next;
}
