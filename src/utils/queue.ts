import type { Track } from '../api/youtube';
import { storedFlag } from '../lyrics/flag';

/** Gdy kolejka się kończy, dokładamy radio ostatniego utworu. */
export const autoplaySimilar = storedFlag('zenith_autoplay_similar', () => true);

type Item = { id: string; added?: boolean; similar?: boolean; suggested?: boolean };

/** Pierwsze miejsce za bieżącym i za tym, co użytkownik dołożył sam; dalej czeka reszta źródła. */
export function addedEnd(queue: Item[], index: number): number {
  let i = index + 1;
  while (i < queue.length && queue[i].added) i += 1;
  return Math.min(i, queue.length);
}

/** „Następny” wchodzi zaraz po bieżącym, „do kolejki” za wcześniej dołożone, a przed resztę źródła. */
export function insertAdded(queue: Track[], index: number, tracks: Track[], next: boolean) {
  const at = next ? Math.min(index + 1, queue.length) : addedEnd(queue, index);
  return [
    ...queue.slice(0, at),
    ...tracks.map((t) => ({ ...t, added: true, similar: undefined, suggested: undefined })),
    ...queue.slice(at),
  ];
}

/** Utwór z kolejki trafia też na listy, z których rusza nowa; tam jest już zwykłym utworem źródła. */
export const asSource = (tracks: Track[]): Track[] =>
  tracks.map((t) =>
    t.added || t.similar || t.suggested
      ? { ...t, added: undefined, similar: undefined, suggested: undefined }
      : t
  );

/** Usunięty bieżący oddaje miejsce następnemu; gdy za nim nic nie zostało, wybrany jest ostatni i sam nie rusza. */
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
  // upuszczony między dołożone należy do nich, a wyniesiony w resztę źródła już nie
  const added =
    to > at &&
    (!!next[to + 1]?.added || (!!moved.added && (to === at + 1 || !!next[to - 1].added)));
  if (added !== !!moved.added) next[to] = { ...moved, added: added || undefined };
  return { queue: next, index: at };
}

/** Losowanie miesza tylko źródło: to, co użytkownik dołożył, dalej gra pierwsze i w jego kolejności. */
export function shuffleUpcoming(
  queue: Track[],
  index: number,
  shuffle: (tracks: Track[]) => Track[]
): Track[] {
  const end = addedEnd(queue, index);
  const now = queue.slice(index, end);
  return [...now, ...shuffle([...queue.slice(0, index), ...queue.slice(end)])];
}

/** Co tyle utworów źródła wchodzi jedna propozycja. */
export const MIX_EVERY = 4;

/** Odtworzona kolejka z propozycjami wraca od razu w trybie, który je dokładał. */
export const hasMix = (queue: Item[]) => queue.some((t) => t.suggested);

/** Czy warto pytać o propozycje: poprzednie już zagrały, a przed końcem źródła jest na nie miejsce. */
export function wantsMix(queue: Item[], index: number): boolean {
  const left = queue.slice(addedEnd(queue, index)).filter((t) => !t.similar);
  return left.length >= MIX_EVERY && !left.some((t) => t.suggested);
}

/** Propozycje co kilka utworów źródła; dołożone przez użytkownika grają przed nimi, a radio na końcu zostaje całe. */
export function mixIn(queue: Track[], index: number, picks: Track[]): Track[] {
  const end = addedEnd(queue, index);
  const fresh = [...picks];
  let run = 0;
  return queue.flatMap((t, i) => {
    if (i < end || t.similar) return [t];
    run = t.suggested ? 0 : run + 1;
    if (run < MIX_EVERY || !fresh.length || queue[i + 1]?.suggested) return [t];
    run = 0;
    return [t, { ...fresh.shift()!, suggested: true }];
  });
}

/** Kolejność sprzed losowania; dodane po nim zostają, a propozycje i usunięte z kolejki nie wracają. */
export function unshuffle(all: Track[], at0: number, original: Track[]) {
  const current = all[at0];
  const queue = all.filter((t, i) => !t.suggested || i === at0);
  const index = queue.indexOf(current);
  const run = queue.slice(index + 1, addedEnd(queue, index));
  const runIds = new Set(run.map((t) => t.id));
  const now = new Set(queue.map((t) => t.id));
  const kept = original.filter((t) => now.has(t.id) && !runIds.has(t.id));
  const keptIds = new Set(kept.map((t) => t.id));
  const rest = queue.filter((t) => !keptIds.has(t.id) && !runIds.has(t.id) && !t.suggested);
  const merged = [...kept, ...rest];
  // grająca propozycja nie ma miejsca na liście, więc zostaje za utworem, po którym weszła
  const from = current?.suggested ? queue[index - 1] : current;
  let at = merged.findIndex((t) => t.id === from?.id);
  if (current?.suggested) merged.splice((at += 1), 0, current);
  at = Math.max(0, at);
  return { queue: [...merged.slice(0, at + 1), ...run, ...merged.slice(at + 1)], index: at };
}

export type QueueSection = { at: number; kind: 'played' | 'now' | 'added' | 'next' | 'similar' };

/** Nagłówki listy: indeks wiersza, nad którym stoi nagłówek, i jego rodzaj. */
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
