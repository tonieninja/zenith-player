import { useEffect, useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { Track } from '../api/youtube';
import { pruneOldest } from './cache';

export type OwnPlays = { plays: number; last: number | null };
type Song = Pick<Track, 'id' | 'title' | 'artist'>;

const known = new Map<string, OwnPlays & { song: Song }>();
const wanted = new Map<string, Song>();
const listeners = new Set<() => void>();
let timer = 0;

const tell = () => {
  for (const fn of listeners) fn();
};
const subscribe = (fn: () => void) => {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
};

// wiersze listy pojawiają się naraz, więc pytają bazę jednym wspólnym zapytaniem
function ask(song: Song) {
  wanted.set(song.id, song);
  timer ||= window.setTimeout(() => {
    timer = 0;
    const songs = [...wanted.values()].map(({ id, title, artist }) => ({ id, title, artist }));
    wanted.clear();
    void invoke<OwnPlays[]>('db_own_plays', { songs }).then(
      (rows) => {
        songs.forEach((s, i) => known.set(s.id, { ...rows[i], song: s }));
        pruneOldest(known, 3000);
        tell();
      },
      () => undefined
    );
  });
}

/** Po zapisaniu odtworzenia; ta sama piosenka bywa na liście pod innym id, więc liczy się tytuł. */
export function ownPlaysChanged(song: Song) {
  const title = song.title.toLowerCase();
  for (const k of known.values())
    if (k.song.id === song.id || k.song.title.toLowerCase() === title) ask(k.song);
}

/** Po skasowaniu albo wczytaniu całej historii. */
export function ownPlaysReset() {
  known.clear();
  tell();
}

export function useOwnPlays(song: Song): OwnPlays | undefined {
  const own = useSyncExternalStore(subscribe, () => known.get(song.id));
  useEffect(() => {
    if (!own) ask(song);
  }, [own, song]);
  return own;
}
