import { invoke } from '@tauri-apps/api/core';
import type { Track } from '../api/youtube';
import { isVideoTrackId } from '../utils/tracks';
import { skipCurrent } from './blockArtists';
import { ZenithPlugin } from './types';

// kolejka z samymi oznaczonymi nie może przewijać się bez końca
const MAX_SKIPS = 10;
const found = new Set<string>();
let on = false;
let skips = 0;
let skipped = '';

/** Aplikacja ustawia to od pierwszej klatki; wtyczki startują później, gdy wznowiona kolejka już gra. */
export function setHideExplicit(value: boolean) {
  on = value;
}

const unwanted = (t: Track) => on && (!!t.explicit || found.has(t.id));

export const dropExplicit = (list: Track[]) => list.filter((t) => !unwanted(t));

/** Radio, filmy i stare playlisty nie niosą oznaczenia, więc resztę sprawdza wyszukiwarka; true, gdy coś doszło. */
export async function checkExplicit(list: Track[]): Promise<boolean> {
  const songs = list.filter((t) => isVideoTrackId(t.id) && !unwanted(t));
  if (!on || !songs.length) return false;
  const ids = await invoke<string[]>('ytm_explicit', {
    songs: songs.map(({ id, title, artist }) => ({ id, title, artist })),
  }).catch(() => []);
  ids.forEach((id) => found.add(id));
  return ids.length > 0;
}

/** Utwór z odnośnika, historii albo zapisanej kolejki omija listy, więc sprawdzamy go też w trakcie grania. */
export function skipIfExplicit(t: Track) {
  if (!unwanted(t)) {
    skips = 0;
    skipped = '';
    return;
  }
  if (t.id === skipped) return;
  skipped = t.id;
  skips += 1;
  if (skips <= MAX_SKIPS) skipCurrent();
}

export const hideExplicitPlugin: ZenithPlugin = {
  id: 'hide-explicit',
  name: 'Hide explicit songs',
  category: 'playback',
  description:
    'Songs and albums that YouTube Music marks with an E disappear from lists, search, the queue and radio.',
  defaultEnabled: false,
  core: 'toggle',
};

export const restrictedModePlugin: ZenithPlugin = {
  id: 'restricted-mode',
  name: 'Restricted Mode',
  category: 'playback',
  description:
    "YouTube's own filter for mature content, for kids and for work. It covers search, lists and playback, and hides explicit songs too. No filter catches everything.",
  defaultEnabled: false,
  core: 'toggle',
};
