import { invoke } from '@tauri-apps/api/core';
import type { Track } from '../api/youtube';
import { isVideoTrackId } from '../utils/tracks';
import { skipCurrent } from './blockArtists';
import { ZenithPlugin } from './types';

const MAX_SKIPS = 10;
const found = new Set<string>();
let on = false;
let skips = 0;
let skipped = '';

const unwanted = (t: Track) => on && (!!t.explicit || found.has(t.id));

export const dropExplicit = (list: Track[]) => list.filter((t) => !unwanted(t));

export async function checkExplicit(list: Track[]): Promise<boolean> {
  const songs = list.filter((t) => isVideoTrackId(t.id) && !unwanted(t));
  if (!on || !songs.length) return false;
  const ids = await invoke<string[]>('ytm_explicit', {
    songs: songs.map(({ id, title, artist }) => ({ id, title, artist })),
  }).catch(() => []);
  ids.forEach((id) => found.add(id));
  return ids.length > 0;
}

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
  onEnable() {
    on = true;
  },
  onDisable() {
    on = false;
  },
};
