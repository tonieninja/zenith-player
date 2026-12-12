import { invoke } from '@tauri-apps/api/core';

/** Początek i koniec w sekundach oraz głośność w dB, ustawione jednemu utworowi. */
export type SongTweak = { from?: number; to?: number; db?: number };

export const TWEAK_MAX_DB = 12;
const KEY = 'zenith_song_tweaks';

function all(): Record<string, SongTweak> {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) || '{}');
    return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, SongTweak>) : {};
  } catch {
    return {};
  }
}

export const getSongTweak = (id: string): SongTweak => all()[id] ?? {};

/** Silnik trzyma ustawienia wszystkich utworów, bo w zasobniku gra kolejkę bez okna. */
export const pushSongTweaks = () =>
  void invoke('zaudio_song_tweaks', { songs: all() }).catch(() => undefined);

export function saveSongTweak(id: string, { from, to, db }: SongTweak) {
  const songs = all();
  const kept = { ...(from ? { from } : {}), ...(to ? { to } : {}), ...(db ? { db } : {}) };
  if (Object.keys(kept).length) songs[id] = kept;
  else delete songs[id];
  localStorage.setItem(KEY, JSON.stringify(songs));
  pushSongTweaks();
}

/** `1:05`, `1:02:05` albo same sekundy; puste pole to null, a nieczytelne NaN. */
export function parseClock(text: string): number | null {
  const s = text.trim().replace(',', '.');
  if (!s) return null;
  if (!/^(\d+:){0,2}\d+(\.\d+)?$/.test(s)) return NaN;
  return s.split(':').reduce((sum, part) => sum * 60 + Number(part), 0);
}
