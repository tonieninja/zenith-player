import { useSyncExternalStore } from 'react';
import type { Track } from '../api/youtube';
import { reorder } from './reorder';

export interface PlaylistFolder {
  id: string;
  name: string;
  collapsed?: boolean;
}
export interface FolderState {
  folders: PlaylistFolder[];
  assign: Record<string, string>;
  pins?: Pin[];
  hidden?: string[];
  /** Własna kolejność; listy, której tu nie ma, szukać na górze. */
  order?: string[];
}

/** Przypięta playlista, album, wykonawca albo, z id `lib:<numer>`, kolekcja z tego komputera. */
export type Pin = Pick<Track, 'id' | 'type' | 'title' | 'artist' | 'cover'>;
export const MAX_PINS = 6;

// biblioteka podaje id z przedrostkiem VL, a strona playlisty bywa otwarta bez niego
const bare = (id: string) => (id.startsWith('VL') ? id.slice(2) : id);

const KEY = 'zenith.playlistFolders';

export function loadFolders(): FolderState {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) || 'null');
    if (v && Array.isArray(v.folders) && v.assign && typeof v.assign === 'object') return v;
  } catch {
    return { folders: [], assign: {} };
  }
  return { folders: [], assign: {} };
}

let shelf: FolderState | null = null;
const listeners = new Set<() => void>();

/** Foldery, przypięcia, ukryte i kolejność playlist; tylko na tym komputerze. */
export const playlistShelf = {
  get: () => (shelf ??= loadFolders()),
  set(next: FolderState) {
    shelf = next;
    localStorage.setItem(KEY, JSON.stringify(next));
    listeners.forEach((l) => l());
  },
  useValue: () =>
    useSyncExternalStore((cb) => {
      listeners.add(cb);
      return () => void listeners.delete(cb);
    }, playlistShelf.get),
};

export const isPinned = (s: FolderState, id: string) =>
  !!s.pins?.some((p) => bare(p.id) === bare(id));

/** Null, gdy nie ma już miejsca na kolejne przypięcie. */
export function togglePin(s: FolderState, item: Pin): FolderState | null {
  const pins = s.pins ?? [];
  if (isPinned(s, item.id)) return { ...s, pins: pins.filter((p) => bare(p.id) !== bare(item.id)) };
  if (pins.length >= MAX_PINS) return null;
  const { id, type, title, artist, cover } = item;
  return { ...s, pins: [...pins, { id, type, title, artist, cover }] };
}

export const movePin = (s: FolderState, from: number, to: number): FolderState => ({
  ...s,
  pins: reorder(s.pins ?? [], from, to),
});

export const isHidden = (s: FolderState, id: string) => !!s.hidden?.includes(bare(id));

export function setHidden(s: FolderState, id: string, on: boolean): FolderState {
  const rest = (s.hidden ?? []).filter((h) => h !== bare(id));
  return { ...s, hidden: on ? [...rest, bare(id)] : rest };
}

/** Playlista usunięta z konta; bez tego przypięcie zostałoby i prowadziło do pustej strony. */
export function forgetPlaylist(id: string) {
  const s = playlistShelf.get();
  if (!isPinned(s, id) && !isHidden(s, id)) return;
  const open = setHidden(s, id, false);
  playlistShelf.set({ ...open, pins: open.pins?.filter((p) => bare(p.id) !== bare(id)) });
}

/**
 * Pasek idzie za zmianą nazwy i usunięciem kolekcji. Numer usuniętej dostaje następna nowa,
 * więc nic po starej nie może zostać.
 */
export function syncCollections(cols: { id: number; name: string }[]) {
  const s = playlistShelf.get();
  const names = new Map(cols.map((c) => [`lib:${c.id}`, c.name]));
  const keep = (id: string) => !id.startsWith('lib:') || names.has(id);
  const next: FolderState = {
    ...s,
    assign: Object.fromEntries(Object.entries(s.assign).filter(([id]) => keep(id))),
    pins: s.pins
      ?.filter((p) => keep(p.id))
      .map((p) => ({ ...p, title: names.get(p.id) ?? p.title })),
    hidden: s.hidden?.filter(keep),
    order: s.order?.filter(keep),
  };
  if (JSON.stringify(next) !== JSON.stringify(s)) playlistShelf.set(next);
}

/** Kolekcje miały kiedyś własne foldery z samej nazwy; trafiają do folderów playlist. */
export const adoptFolders = (
  shelf: FolderState,
  cols: { id: number; folder: string }[]
): FolderState =>
  cols.reduce((s, c) => {
    const known = s.folders.find((f) => f.name === c.folder.trim());
    const [next, folder] = known ? [s, known.id] : addFolder(s, c.folder);
    return moveToFolder(next, `lib:${c.id}`, folder);
  }, shelf);

/** Playlisty z konta i kolekcje z tego komputera na jednej liście, jak w pasku bocznym. */
export const sidebarLists = (
  playlists: Track[],
  collections: { id: number; name: string }[]
): Track[] => [
  // „Polubione” z konta to te same utwory co Ulubione
  ...playlists.filter((p) => p.id !== 'VLLM' && p.id !== 'LM'),
  ...collections.map((c) => ({
    id: `lib:${c.id}`,
    type: 'playlist' as const,
    title: c.name,
    artist: '',
    cover: '',
  })),
];

/** „Praca / Skupienie”, bo w menu dodawania nie widać folderów. */
export function collectionLabel(s: FolderState, c: { id: number; name: string }): string {
  const folder = s.folders.find((f) => f.id === s.assign[`lib:${c.id}`]);
  return folder ? `${folder.name} / ${c.name}` : c.name;
}

/** Własna kolejność; nowej listy w niej nie ma, więc staje na górze, jak w YouTube Music. */
export function arrangePlaylists<T extends { id: string }>(s: FolderState, items: T[]): T[] {
  if (!s.order) return items;
  const pos = new Map(s.order.map((id, i) => [id, i]));
  const at = (x: T) => pos.get(bare(x.id)) ?? -1;
  return [...items].sort((a, b) => at(a) - at(b));
}

/** Przestawia wiersz w widocznej liście (folderze albo reszcie), a kolejność zapisuje dla wszystkich. */
export function movePlaylist<T extends { id: string }>(
  s: FolderState,
  all: T[],
  shown: T[],
  from: number,
  to: number
): FolderState {
  const moved = shown[from];
  if (!moved || !shown[to] || from === to) return s;
  const list = reorder(shown, from, to);
  const order = arrangePlaylists(s, all)
    .map((x) => bare(x.id))
    .filter((id) => id !== bare(moved.id));
  const next = list[to + 1];
  const at = next ? order.indexOf(bare(next.id)) : order.indexOf(bare(list[to - 1].id)) + 1;
  order.splice(at, 0, bare(moved.id));
  return { ...s, order };
}

/** Biblioteka: przypięte na górze, ukryte playlisty znikają, a lista playlist ma własną kolejność. */
export function arrangeLibrary<S extends { items: Track[] }>(
  s: FolderState,
  sections: S[],
  category: string
): S[] {
  if (!s.pins?.length && !s.hidden?.length && !s.order) return sections;
  if (sections.every((x) => x.items[0]?.type === 'track')) return sections;
  const rank = (x: Track) => {
    const i = s.pins?.findIndex((p) => bare(p.id) === bare(x.id)) ?? -1;
    return i < 0 ? MAX_PINS : i;
  };
  return sections
    .map((sec) => {
      const seen = sec.items.filter((x) => x.type !== 'playlist' || !isHidden(s, x.id));
      // pierwsza strona pokazuje ostatnio używane, więc jej kolejności własna nie zmienia
      if (category === 'landing') return { ...sec, items: seen };
      const own = category === 'playlists' ? arrangePlaylists(s, seen) : seen;
      return { ...sec, items: [...own].sort((a, b) => rank(a) - rank(b)) };
    })
    .filter((sec) => sec.items.length);
}

export function addFolder(s: FolderState, name: string): [FolderState, string] {
  const id = `f${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`;
  return [{ ...s, folders: [...s.folders, { id, name: name.trim().slice(0, 80) }] }, id];
}

export function renameFolder(s: FolderState, id: string, name: string): FolderState {
  return {
    ...s,
    folders: s.folders.map((f) => (f.id === id ? { ...f, name: name.trim().slice(0, 80) } : f)),
  };
}

export function removeFolder(s: FolderState, id: string): FolderState {
  const assign = Object.fromEntries(Object.entries(s.assign).filter(([, f]) => f !== id));
  return { ...s, folders: s.folders.filter((f) => f.id !== id), assign };
}

export function toggleFolder(s: FolderState, id: string): FolderState {
  return {
    ...s,
    folders: s.folders.map((f) => (f.id === id ? { ...f, collapsed: !f.collapsed } : f)),
  };
}

export function moveToFolder(
  s: FolderState,
  playlistId: string,
  folderId: string | null
): FolderState {
  const assign = { ...s.assign };
  if (folderId && s.folders.some((f) => f.id === folderId)) assign[playlistId] = folderId;
  else delete assign[playlistId];
  return { ...s, assign };
}

/** Podział paska bocznego; przypięte stoją osobno na górze, więc tu ich nie ma. */
export function groupPlaylists<T extends { id: string }>(
  s: FolderState,
  items: T[]
): { root: T[]; byFolder: Map<string, T[]>; hidden: T[] } {
  const byFolder = new Map<string, T[]>(s.folders.map((f) => [f.id, []]));
  const root: T[] = [];
  const hidden: T[] = [];
  for (const it of arrangePlaylists(s, items)) {
    if (isPinned(s, it.id)) continue;
    if (isHidden(s, it.id)) {
      hidden.push(it);
      continue;
    }
    const f = s.assign[it.id];
    const bucket = f ? byFolder.get(f) : undefined;
    if (bucket) bucket.push(it);
    else root.push(it);
  }
  return { root, byFolder, hidden };
}

const TITLE_MAX = 150;
const DESC_MAX = 5000;

export function committedPlaylistTitle(stateValue: string, inputValue?: string | null): string {
  const fromInput = (inputValue ?? '').trim();
  if (fromInput) return fromInput.slice(0, TITLE_MAX);
  return (stateValue ?? '').trim().slice(0, TITLE_MAX);
}

export function committedPlaylistDescription(
  stateValue: string,
  inputValue?: string | null
): string {
  const raw = (inputValue ?? stateValue ?? '').slice(0, DESC_MAX);
  return raw;
}

export function isCommitKey(e: { key: string; isComposing?: boolean; keyCode?: number }): boolean {
  if (e.key !== 'Enter') return false;
  if (e.isComposing || e.keyCode === 229) return false;
  return true;
}

export function tracksLabel(
  n: number,
  L: { pmTracks: string; pmTracksOne: string; pmTracksFew: string }
): string {
  if (n === 1) return L.pmTracksOne;
  const tens = n % 100;
  const few = n % 10 >= 2 && n % 10 <= 4 && (tens < 12 || tens > 14);
  return (few ? L.pmTracksFew : L.pmTracks).replace('{n}', String(n));
}

export const fmtTotal = (sec: number) => {
  // zaokrąglenie całości, bo reszta z godziny zaokrąglona osobno dawała „1 h 60 min”
  const all = Math.round(sec / 60);
  const h = Math.floor(all / 60);
  const m = all % 60;
  return h ? `${h} h ${m} min` : `${m} min`;
};
