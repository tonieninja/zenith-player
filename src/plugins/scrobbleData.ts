import { invoke } from '@tauri-apps/api/core';
import { storedFlag } from '../lyrics/flag';

// te trzy klucze czyta Rust z bazy ustawień, więc obowiązują też, gdy kolejka gra bez okna
export const scrobbleMainArtist = storedFlag('zenith_scrobble_main');
export const lastfmLove = storedFlag('zenith_lastfm_love');
const KEY = 'zenith_scrobble_fixes';

export type ScrobbleFix = { artist?: string; track?: string; album?: string };

function all(): Record<string, ScrobbleFix> {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) || '{}');
    return v && typeof v === 'object' && !Array.isArray(v)
      ? (v as Record<string, ScrobbleFix>)
      : {};
  } catch {
    return {};
  }
}

export const getScrobbleFix = (id: string): ScrobbleFix => all()[id] ?? {};

/** Puste pole zostaje automatyczne; poprawka bez żadnego pola znika. */
export function saveScrobbleFix(id: string, fix: ScrobbleFix) {
  const songs = all();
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
