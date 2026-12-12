import type { Section, Track } from '../api/youtube';
import { isBlocked, readBlocked, skipCurrent } from './blockArtists';

const KEY = 'zenith_hidden_tracks';
// kolejka z samymi ukrytymi nie może przewijać się bez końca
const MAX_SKIPS = 10;

/** `in` to playlista, w której utwór jest ukryty; bez niego jest ukryty wszędzie. */
export interface HiddenTrack {
  id: string;
  title: string;
  artist: string;
  in?: string;
  inTitle?: string;
}

function read(): HiddenTrack[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(KEY) || '[]');
    return Array.isArray(v)
      ? v.filter((x): x is HiddenTrack => typeof x?.id === 'string' && typeof x?.title === 'string')
      : [];
  } catch {
    return [];
  }
}

let list = read();
const listeners = new Set<() => void>();
export interface Filters {
  hidden: HiddenTrack[];
  blocked: string[];
}
let snap: Filters = { hidden: list, blocked: readBlocked() };

/** Zmiana ukrytych albo zablokowanych wykonawców: listy i plan dla Rusta liczą się od nowa. */
export function filtersChanged() {
  snap = { hidden: list, blocked: readBlocked() };
  for (const fn of listeners) fn();
}

export const filtersSnapshot = () => snap;

export function subscribeFilters(fn: () => void): () => void {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
  };
}

const hiddenIn = (hidden: HiddenTrack[], id: string, playlistId?: string | null) =>
  hidden.some((h) => h.id === id && (!h.in || h.in === playlistId));

export const isHidden = (id: string, playlistId?: string | null) => hiddenIn(list, id, playlistId);

function save(next: HiddenTrack[]) {
  list = next;
  localStorage.setItem(KEY, JSON.stringify(next));
  filtersChanged();
}

export function hideTrack(t: Pick<Track, 'id' | 'title' | 'artist'>, playlist?: Track | null) {
  const entry: HiddenTrack = { id: t.id, title: t.title, artist: t.artist };
  if (playlist) Object.assign(entry, { in: playlist.id, inTitle: playlist.title });
  save([...list.filter((h) => !(h.id === t.id && h.in === entry.in)), entry]);
}

export function unhideTrack(h: HiddenTrack) {
  save(list.filter((x) => !(x.id === h.id && x.in === h.in)));
}

let skips = 0;

export function skipIfHidden(id: string, playlistId: string | null) {
  if (!isHidden(id, playlistId)) {
    skips = 0;
    return;
  }
  skips += 1;
  if (skips <= MAX_SKIPS) skipCurrent();
}

/** Filtr list na ekranie: ukryte utwory i, gdy włączone, zablokowani wykonawcy i utwory z „E”. */
export function trackFilter(
  f: Filters,
  on: { block: boolean; explicit: boolean },
  playlistId?: string | null
) {
  const blocked = on.block ? f.blocked : [];
  return (t: Track) =>
    !hiddenIn(f.hidden, t.id, playlistId) &&
    !(on.explicit && t.explicit) &&
    !(blocked.length && isBlocked(t.type === 'artist' ? t.title : t.artist, blocked));
}

export function filterSections(sections: Section[], keep: (t: Track) => boolean): Section[] {
  return sections.flatMap((s) => {
    const items = s.items.filter(keep);
    if (items.length === s.items.length) return [s];
    return items.length ? [{ ...s, items }] : [];
  });
}
