import type { Track } from '../api/youtube';

export type ListSort = 'order' | 'title' | 'artist' | 'album' | 'time';
export type ListView = { query: string; by: ListSort; desc: boolean };
export const PLAIN_VIEW: ListView = { query: '', by: 'order', desc: false };

const fold = (s: string) =>
  s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replaceAll('ł', 'l');

const field = (t: Track, by: ListSort): string | number | undefined =>
  by === 'title' ? t.title : by === 'artist' ? t.artist : by === 'album' ? t.album : t.durationSec;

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

export function filterList(items: Track[], query: string): Track[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (!words.length) return items;
  return items.filter((t) => {
    const text = fold(`${t.title} ${t.artist} ${t.album ?? ''}`);
    return words.every((w) => text.includes(w));
  });
}
