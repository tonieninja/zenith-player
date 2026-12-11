const KEY = 'zenith_last_playlist';

/** Klucz to id playlisty z konta albo `collection:<id>` dla kolekcji z Mojej biblioteki. */
export const rememberPlaylist = (key: string) => localStorage.setItem(KEY, key);

// menu czyta to raz przy otwarciu, żeby pozycje nie przeskakiwały pod kursorem po wyborze
export const lastPlaylist = () => localStorage.getItem(KEY);

/** Ostatnio wybrana na początek; z `groupOf` jej grupa idzie przed pozostałe, a kolejność w grupach zostaje. */
export function lastFirst<T>(
  items: T[],
  last: string | null | undefined,
  keyOf: (x: T) => string,
  groupOf?: (x: T) => unknown
): T[] {
  const i = last ? items.findIndex((x) => keyOf(x) === last) : -1;
  if (i < 0) return items;
  const moved = [items[i], ...items.slice(0, i), ...items.slice(i + 1)];
  if (!groupOf) return moved;
  const top = groupOf(moved[0]);
  return [...moved.filter((x) => groupOf(x) === top), ...moved.filter((x) => groupOf(x) !== top)];
}
