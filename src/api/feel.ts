import { invoke } from '@tauri-apps/api/core';
import type { Track } from './youtube';

export type QueueSortBy = 'tempo' | 'genre';
export type TrackFeel = { bpm: number | null; genre: string | null };

// każdy utwór to pobranie minuty dźwięku, więc dalsza część kolejki zostaje jak była
export const QUEUE_SORT_MAX = 30;

/** Tempo i gatunek kolejnych utworów; `onStep` dostaje null, gdy danego nie udało się sprawdzić. */
export async function readFeel(
  tracks: Track[],
  want: QueueSortBy[],
  onStep: (track: Track, feel: TrackFeel | null) => void,
  stopped: () => boolean = () => false
): Promise<void> {
  let next = 0;
  // trzy naraz: każdy utwór to pobranie minuty dźwięku albo dwa zapytania do Deezera
  await Promise.all(
    Array.from({ length: 3 }, async () => {
      while (next < tracks.length && !stopped()) {
        const track = tracks[next++];
        const feel = await invoke<TrackFeel>('track_feel', {
          id: track.id,
          artist: track.artist ?? '',
          title: track.title ?? '',
          duration: track.durationSec ?? 0,
          tempo: want.includes('tempo'),
          genre: want.includes('genre'),
        }).catch(() => null);
        onStep(track, feel);
      }
    })
  );
}

/** Utwory po bieżącym: tempo rosnąco albo gatunkami w kolejności pierwszego wystąpienia; nieznane idą na koniec. */
export function sortUpcoming<T extends { id: string }>(
  queue: T[],
  index: number,
  feel: Map<string, TrackFeel>,
  by: QueueSortBy
): T[] {
  const start = index + 1;
  const part = queue.slice(start, start + QUEUE_SORT_MAX);
  const genres: string[] = [];
  for (const t of part) {
    const g = feel.get(t.id)?.genre;
    if (g && !genres.includes(g)) genres.push(g);
  }
  const key = (t: T) => {
    const f = feel.get(t.id);
    const k = by === 'tempo' ? f?.bpm : f?.genre ? genres.indexOf(f.genre) : null;
    return k ?? Infinity;
  };
  const sorted = part
    .map((t, i) => ({ t, i, k: key(t) }))
    .sort((a, b) => a.k - b.k || a.i - b.i)
    .map((x) => x.t);
  return [...queue.slice(0, start), ...sorted, ...queue.slice(start + QUEUE_SORT_MAX)];
}
