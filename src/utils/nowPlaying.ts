import { useSyncExternalStore } from 'react';

let cur: { id: string | null; playing: boolean } = { id: null, playing: false };
let toggle: () => void = () => undefined;
const listeners = new Set<() => void>();

const subscribe = (fn: () => void) => {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
};

export function setNowPlaying(id: string | null, playing: boolean, onToggle: () => void) {
  toggle = onToggle;
  if (cur.id === id && cur.playing === playing) return;
  cur = { id, playing };
  for (const fn of listeners) fn();
}

export function toggleNowPlaying() {
  toggle();
}

/** Stan utworu w wierszu listy; wiersz renderuje się od nowa tylko wtedy, gdy zmienia się jego własny stan. */
export function useNowPlaying(id: string): 'playing' | 'paused' | null {
  return useSyncExternalStore(subscribe, () =>
    cur.id === id ? (cur.playing ? 'playing' : 'paused') : null
  );
}
