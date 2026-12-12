import { useSyncExternalStore } from 'react';

const KEY = 'zenith_lyrics_scale';
export const LYRICS_SCALE_MIN = 80;
export const LYRICS_SCALE_MAX = 180;
const listeners = new Set<() => void>();

const clamp = (v: number) => Math.max(LYRICS_SCALE_MIN, Math.min(LYRICS_SCALE_MAX, v));

/** Rozmiar tekstu w panelu odtwarzacza, w procentach. */
export const getLyricsScale = (): number => clamp(Number(localStorage.getItem(KEY)) || 100);

export function setLyricsScale(percent: number) {
  localStorage.setItem(KEY, String(clamp(percent)));
  for (const l of listeners) l();
}

const subscribe = (cb: () => void) => {
  listeners.add(cb);
  return () => listeners.delete(cb);
};

export const useLyricsScale = () => useSyncExternalStore(subscribe, getLyricsScale, () => 100);
