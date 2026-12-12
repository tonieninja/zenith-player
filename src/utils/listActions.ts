import type { Track } from '../api/youtube';
import type { translations } from '../i18n';

export type ListTarget = {
  key: string;
  section: string;
  label: string;
  /** Playlista z konta: plików z dysku nie przyjmie. */
  online?: boolean;
  /** false, gdy się nie udało; zaznaczenie wtedy zostaje. */
  add: (tracks: Track[]) => Promise<boolean>;
};

export type ListActions = {
  t: (typeof translations)['en'];
  enqueue: (tracks: Track[]) => void;
  targets: ListTarget[];
  /** Kolekcje mogły się zmienić od ostatniego otwarcia menu. */
  refresh: () => void;
};

let now: ListActions | null = null;
const subs = new Set<() => void>();

export const listActions = () => now;

// App podaje akcje przez magazyn, bo listy siedzą w czterech osobnych gałęziach drzewa
export function setListActions(next: ListActions) {
  now = next;
  subs.forEach((f) => f());
}

export function subscribeListActions(f: () => void) {
  subs.add(f);
  return () => void subs.delete(f);
}
