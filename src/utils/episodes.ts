import { useSyncExternalStore } from 'react';
import type { Track } from '../api/youtube';

type Spot = [at: number, length: number, show: string];

const KEY = 'zenith_episodes';
const KEEP = 300;
const STARTED = 30;
const ENDING = 60;

function load(): Record<string, Spot> {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) || '{}');
    return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, Spot>) : {};
  } catch {
    return {};
  }
}

let spots: Record<string, Spot> | null = null;
const listeners = new Set<() => void>();
const get = () => (spots ??= load());

type Ref = Pick<Track, 'id' | 'show'>;

export const isEpisode = (t: Ref | null | undefined) =>
  !!t && (t.show !== undefined || t.id in get());

export const showOf = (t: Ref) => t.show || get()[t.id]?.[2] || '';

export function rememberEpisode(t: Ref, at = 0, length = 0) {
  const { [t.id]: had, ...rest } = get();
  const done = length > 0 && length - at < ENDING;
  const spot: Spot = [done ? length : at < STARTED ? 0 : Math.floor(at), length, showOf(t)];
  if (had && had.every((v, i) => v === spot[i])) return;
  const all = [...Object.entries(rest), [t.id, spot] as const];
  spots = Object.fromEntries(all.slice(-KEEP));
  localStorage.setItem(KEY, JSON.stringify(spots));
  listeners.forEach((l) => l());
}

export function episodeStart(t: Ref): number {
  const [at, length] = get()[t.id] ?? [0, 0];
  return length && at >= length ? 0 : at;
}

export function minutesLeft(id: string): number | null {
  const [at, length] = get()[id] ?? [0, 0];
  if (!at || !length) return null;
  return at >= length ? 0 : Math.max(1, Math.round((length - at) / 60));
}

export const useMinutesLeft = (id: string) =>
  useSyncExternalStore(
    (cb) => {
      listeners.add(cb);
      return () => void listeners.delete(cb);
    },
    () => minutesLeft(id)
  );
