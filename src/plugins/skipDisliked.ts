import { invoke } from '@tauri-apps/api/core';
import { skipCurrent } from './blockArtists';
import { ZenithPlugin } from './types';

// kolejka z samymi ocenionymi w dół nie może przewijać się bez końca
const MAX_SKIPS = 10;
const disliked = new Set<string>();
let skips = 0;

export function isDisliked(id: string): boolean {
  return disliked.has(id);
}

/** Ocena z okna albo odczytana z konta; baza zna tylko oceny dane w Zenicie. */
export function markDisliked(id: string, on: boolean) {
  if (on) disliked.add(id);
  else disliked.delete(id);
}

export function skipIfDisliked(id: string) {
  if (!disliked.has(id)) {
    skips = 0;
    return;
  }
  skips += 1;
  if (skips <= MAX_SKIPS) skipCurrent();
}

export const skipDislikedPlugin: ZenithPlugin = {
  id: 'skip-disliked',
  name: 'Skip disliked songs',
  category: 'playback',
  description:
    "Disliking the song that's playing skips it right away, and songs you disliked are skipped in every queue.",
  defaultEnabled: true,
  core: 'toggle',
  onEnable() {
    void invoke<string[]>('db_disliked')
      .then((ids) => ids.forEach((id) => disliked.add(id)))
      .catch(() => undefined);
  },
  onTrackChange(info) {
    if (info) skipIfDisliked(info.id);
  },
};
