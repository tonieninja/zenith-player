import type { Track } from '../api/youtube';
import { storedFlag } from '../lyrics/flag';

export const autoplaySimilar = storedFlag('zenith_autoplay_similar', () => true);

type Item = { id: string; added?: boolean; similar?: boolean };

export function addedEnd(queue: Item[], index: number): number {
  let i = index + 1;
  while (i < queue.length && queue[i].added) i += 1;
  return Math.min(i, queue.length);
}

export function insertAdded(queue: Track[], index: number, tracks: Track[], next: boolean) {
  const at = next ? Math.min(index + 1, queue.length) : addedEnd(queue, index);
  return [
    ...queue.slice(0, at),
    ...tracks.map((t) => ({ ...t, added: true, similar: undefined })),
    ...queue.slice(at),
  ];
}

export const asSource = (tracks: Track[]): Track[] =>
  tracks.map((t) => (t.added || t.similar ? { ...t, added: undefined, similar: undefined } : t));

export function dropFromQueue(queue: Track[], index: number, gone: number[]) {
  const out = new Set(gone);
  const next = queue.filter((_, i) => !out.has(i));
  const before = queue.filter((_, i) => i < index && !out.has(i)).length;
  const at = Math.max(0, Math.min(before, next.length - 1));
  return { queue: next, index: at, swapped: out.has(index), follows: before < next.length };
}

export function moveInQueue(queue: Track[], index: number, from: number, to: number) {
  const next = queue.slice();
  const [moved] = next.splice(from, 1);
  next.splice(to, 0, moved);
  let at = index;
  if (from === index) at = to;
  else if (from < index && to >= index) at = index - 1;
  else if (from > index && to <= index) at = index + 1;
  const added =
    to > at &&
    (!!next[to + 1]?.added || (!!moved.added && (to === at + 1 || !!next[to - 1].added)));
  if (added !== !!moved.added) next[to] = { ...moved, added: added || undefined };
  return { queue: next, index: at };
}

export function shuffleUpcoming(
  queue: Track[],
  index: number,
  shuffle: (tracks: Track[]) => Track[]
): Track[] {
  const end = addedEnd(queue, index);
  const now = queue.slice(index, end);
  return [...now, ...shuffle([...queue.slice(0, index), ...queue.slice(end)])];
}

export function unshuffle(queue: Track[], index: number, original: Track[]) {
  const current = queue[index];
  const run = queue.slice(index + 1, addedEnd(queue, index));
  const runIds = new Set(run.map((t) => t.id));
  const now = new Set(queue.map((t) => t.id));
  const kept = original.filter((t) => now.has(t.id) && !runIds.has(t.id));
  const keptIds = new Set(kept.map((t) => t.id));
  const rest = queue.filter((t) => !keptIds.has(t.id) && !runIds.has(t.id));
  const merged = [...kept, ...rest];
  const at = Math.max(
    0,
    merged.findIndex((t) => t.id === current?.id)
  );
  return { queue: [...merged.slice(0, at + 1), ...run, ...merged.slice(at + 1)], index: at };
}

export type QueueSection = { at: number; kind: 'played' | 'now' | 'added' | 'next' | 'similar' };

export function queueSections(queue: Item[], index: number): QueueSection[] {
  if (!queue[index]) return [];
  const end = addedEnd(queue, index);
  let similar = queue.length;
  while (similar > end && queue[similar - 1].similar) similar -= 1;
  const all: QueueSection[] = [
    { at: 0, kind: 'played' },
    { at: index, kind: 'now' },
    { at: index + 1, kind: 'added' },
    { at: end, kind: 'next' },
    { at: similar, kind: 'similar' },
  ];
  const stops = [index, index + 1, end, similar, queue.length];
  return all.filter((s, i) => s.at < stops[i]);
}
