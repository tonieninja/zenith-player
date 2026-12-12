import type { Track } from '../api/youtube';

export type ListSort = 'order' | 'title' | 'artist' | 'album' | 'time';
export type ListView = { query: string; by: ListSort; desc: boolean };
export const PLAIN_VIEW: ListView = { query: '', by: 'order', desc: false };

// „ł” nie rozkłada się w NFD na literę i znak, a „lodz” ma znaleźć „Łódź”
const fold = (s: string) =>
  s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replaceAll('ł', 'l');

const field = (t: Track, by: ListSort): string | number | undefined =>
  by === 'title' ? t.title : by === 'artist' ? t.artist : by === 'album' ? t.album : t.durationSec;

/** Utwory bez albumu albo czasu idą na koniec w obie strony; przy remisie zostaje kolejność listy. */
export function sortList(items: Track[], by: ListSort, desc: boolean, lang?: string): Track[] {
  if (by === 'order') return desc ? [...items].reverse() : items;
  const { compare } = new Intl.Collator(lang, { numeric: true, sensitivity: 'base' });
  const dir = desc ? -1 : 1;
  return [...items].sort((x, y) => {
    const [a, b] = [field(x, by), field(y, by)];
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
