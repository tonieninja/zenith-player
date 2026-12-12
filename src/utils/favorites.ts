import type { Track } from '../api/youtube';
import { tidyByline } from './feed';
import { invoke } from '@tauri-apps/api/core';

export function readSavedTracks(raw: string | null): Track[] {
  try {
    const list = JSON.parse(raw || '[]');
    if (!Array.isArray(list)) return [];
    return list
      .filter(
        (x): x is Track =>
          Boolean(x) && typeof x.id === 'string' && x.id.length > 0 && typeof x.title === 'string'
      )
      .map((x) => ({ ...x, artist: tidyByline(String(x.artist || '')) }));
  } catch {
    return [];
  }
}

export function mergeFavoriteTracks(local: Track[], account: Track[]): Track[] {
  const seen = new Set<string>();
  const out: Track[] = [];
  for (const track of [...local, ...account]) {
    if (!track?.id || seen.has(track.id)) continue;
    if (track.type && track.type !== 'track') continue;
    seen.add(track.id);
    out.push(track.type ? track : { ...track, type: 'track' });
  }
  return out;
}

const KEY = 'zenith_saved_tracks';
// ten sam limit sprawdza Rust w prefs.rs; starsze ulubione ponad niego odpadają przy zapisie
export const FAVORITES_MAX = 2000;

export async function initFavoritesStore(): Promise<void> {
  const disk = await invoke<string>('favorites_load').catch(() => null);
  if (disk === null) return;
  const fromDisk = readSavedTracks(disk);
  const local = readSavedTracks(localStorage.getItem(KEY));
  if (local.length === 0 && fromDisk.length > 0) {
    try {
      localStorage.setItem(KEY, JSON.stringify(fromDisk));
    } catch {
      /* pełny localStorage: ulubione zostają na dysku i wrócą przy następnym starcie */
    }
  } else if (local.length > 0 && fromDisk.length === 0) {
    persistFavorites(JSON.stringify(local.slice(0, FAVORITES_MAX))).catch(() => undefined);
  }
}

let lastSave: Promise<unknown> = Promise.resolve();

export function persistFavorites(tracksJson: string): Promise<void> {
  const save = invoke<void>('favorites_save', { body: tracksJson });
  lastSave = save.catch(() => undefined);
  return save;
}

export const favoritesSaved = () => lastSave;
