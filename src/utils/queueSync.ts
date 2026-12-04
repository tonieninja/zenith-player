export interface QueueSplice<T> {
  start: number;
  delete: number;
  insert: T[];
}

/** Jedna wymiana fragmentu zamiast całej kolejki; porównuje obiekty, więc łapie też zmienione dane utworu. */
export function queueSplice<T>(prev: readonly T[], next: readonly T[]): QueueSplice<T> | null {
  const max = Math.min(prev.length, next.length);
  let a = 0;
  while (a < max && prev[a] === next[a]) a += 1;
  if (a === prev.length && a === next.length) return null;
  let b = 0;
  while (b < max - a && prev[prev.length - 1 - b] === next[next.length - 1 - b]) b += 1;
  return { start: a, delete: prev.length - a - b, insert: next.slice(a, next.length - b) };
}
