import type { Track } from '../api/youtube';
import type { translations } from '../i18n';

export type ListTarget = {
  key: string;
  section: string;
  label: string;
  online?: boolean;
  add: (tracks: Track[]) => Promise<boolean>;
};

export type ListActions = {
  t: (typeof translations)['en'];
  enqueue: (tracks: Track[]) => void;
  targets: ListTarget[];
  refresh: () => void;
};

let now: ListActions | null = null;
const subs = new Set<() => void>();

export const listActions = () => now;

export function setListActions(next: ListActions) {
  now = next;
  subs.forEach((f) => f());
}

export function subscribeListActions(f: () => void) {
  subs.add(f);
  return () => void subs.delete(f);
}
