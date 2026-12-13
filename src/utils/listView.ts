import { useState } from 'react';
import type { Track } from '../api/youtube';

export type ListSort = 'order' | 'title' | 'artist' | 'album' | 'time' | 'plays' | 'recent';
export type ListView = { query: string; by: ListSort; desc: boolean };
const PLAIN_VIEW: ListView = { query: '', by: 'order', desc: false };

// „ł” nie rozkłada się w NFD na literę i znak, a „lodz” ma znaleźć „Łódź”
const fold = (s: string) =>
  s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replaceAll('ł', 'l');

const FIELDS: Record<
  Exclude<ListSort, 'order'>,
  (t: Track) => string | number | null | undefined
> = {
  title: (t) => t.title,
  artist: (t) => t.artist,
  album: (t) => t.album,
  time: (t) => t.durationSec,
  plays: (t) => t.own?.plays,
  recent: (t) => t.own?.last,
};

/** Wiersze bez albumu, czasu albo odsłuchów idą na koniec w obie strony; przy remisie zostaje kolejność. */
export function sortList(items: Track[], by: ListSort, desc: boolean, lang?: string): Track[] {
  if (by === 'order') return desc ? [...items].reverse() : items;
  const { compare } = new Intl.Collator(lang, { numeric: true, sensitivity: 'base' });
  // przy odsłuchach ciekawe są te największe, więc to one są kolejnością zwykłą
  const dir = desc !== (by === 'plays' || by === 'recent') ? -1 : 1;
  const field = FIELDS[by];
  return [...items].sort((x, y) => {
    const [a, b] = [field(x), field(y)];
    if (!a || !b) return Number(!a) - Number(!b);
    return dir * (typeof a === 'number' ? a - Number(b) : compare(a, String(b)));
  });
}

/** Każde słowo zapytania musi być w tytule, wykonawcy albo albumie. */
export function filterList(items: Track[], query: string): Track[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (!words.length) return items;
  return items.filter((t) => {
    const text = fold(`${t.title} ${t.artist} ${t.album ?? ''}`);
    return words.every((w) => text.includes(w));
  });
}

// powrót z wykonawcy na długą listę ma ją pokazać tak, jak została
const views = new Map<string, ListView>();

/** Wyszukiwanie i kolejność listy o tym id; nowe id wymaga nowego `key` komponentu. */
export function useListView(id: string): [ListView, (patch: Partial<ListView>) => void] {
  const [view, setView] = useState(() => views.get(id) ?? PLAIN_VIEW);
  return [
    view,
    (patch) => {
      const next = { ...view, ...patch };
      views.set(id, next);
      setView(next);
    },
  ];
}
