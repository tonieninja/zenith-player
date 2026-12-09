const KEY = 'zenith_last_playlist';

export const rememberPlaylist = (key: string) => localStorage.setItem(KEY, key);

export const lastPlaylist = () => localStorage.getItem(KEY);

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
