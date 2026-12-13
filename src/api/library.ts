import { useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { Language } from '../i18n';
import { isYouTubeVideoId } from '../utils/covers';
import { adoptFolders, playlistShelf, syncCollections } from '../utils/playlists';
import type { SmartRule } from '../utils/smartRule';
import { createWithTracks } from './playlistManager';
import type { Section, Track } from './youtube';

export interface Collection {
  id: number;
  name: string;
  /** Folder sprzed wspólnych folderów; niepusty czeka na przeniesienie do paska. */
  folder: string;
  count: number;
  /** Reguła inteligentnej playlisty; zwykła kolekcja jej nie ma. */
  rule?: SmartRule | null;
}

/** Kolekcje i tagi z tego komputera; każda zmiana daje nowy obiekt. */
export interface OwnShelf {
  collections: Collection[];
  tags: { tag: string; count: number }[];
}

export const trackIn = (t: Track) => ({
  id: t.id,
  title: t.title,
  artist: t.artist,
  album: t.album ?? null,
  durationSec: t.durationSec ?? null,
  cover: t.coverSmall || t.cover || null,
});

let shelf: OwnShelf = { collections: [], tags: [] };
const listeners = new Set<() => void>();
const subscribe = (cb: () => void) => {
  listeners.add(cb);
  return () => void listeners.delete(cb);
};

export const useOwnShelf = () => useSyncExternalStore(subscribe, () => shelf);

let reads = 0;
/** Czyta kolekcje i tagi od nowa; foldery sprzed tej wersji przechodzą przy okazji do paska. */
export async function refreshShelf(): Promise<void> {
  const read = ++reads;
  const [collections, tags] = await Promise.all([
    invoke<Collection[]>('lib_collections').catch(() => null),
    invoke<OwnShelf['tags']>('lib_tags').catch(() => []),
  ]);
  // nieudany odczyt nie może odpiąć kolekcji z paska
  if (!collections || read !== reads) return;
  const filed = collections.filter((c) => c.folder);
  if (filed.length) {
    playlistShelf.set(adoptFolders(playlistShelf.get(), filed));
    for (const { id, name, rule } of filed)
      await invoke('lib_collection_save', { id, name, rule: rule ?? null }).catch(() => undefined);
  }
  syncCollections(collections);
  shelf = { collections, tags };
  listeners.forEach((l) => l());
}

/** Zmiana jest widoczna w pasku, menu i otwartej liście dopiero po ponownym odczycie. */
async function changed<R>(job: Promise<R>): Promise<R> {
  try {
    return await job;
  } finally {
    await refreshShelf();
  }
}

export const saveCollection = (id: number | null, name: string, rule?: SmartRule | null) =>
  changed(invoke<number>('lib_collection_save', { id, name, rule: rule ?? null }));

/** Sama nazwa; reguła inteligentnej playlisty zostaje. */
export const renameCollection = (id: number, name: string) =>
  saveCollection(id, name, shelf.collections.find((c) => c.id === id)?.rule);

export const deleteCollection = (id: number) => changed(invoke('lib_collection_delete', { id }));

export const addToCollection = (id: number, tracks: Track[]) =>
  changed(
    (async () => {
      for (const t of tracks) await invoke('lib_collection_add', { id, track: trackIn(t) });
    })()
  );

export const removeFromCollection = (id: number, tracks: Track[]) =>
  changed(
    (async () => {
      for (const t of tracks) await invoke('lib_collection_remove', { id, videoId: t.id });
    })()
  );

export const setTrackTags = (track: Track, tags: string[]) =>
  changed(invoke('lib_set_tags', { track: trackIn(track), tags }));

export const importM3u = () =>
  changed(
    invoke<{ id: number | null; name: string; added: number; total: number } | null>('m3u_import')
  );

/** Prywatna playlista na koncie, a bez niego kolekcja na tym komputerze, która przyjmie też pliki z dysku. */
export async function saveAsPlaylist(
  name: string,
  tracks: Track[],
  authed: boolean,
  lang: Language
) {
  const online = tracks.filter((x) => isYouTubeVideoId(x.id)).map((x) => x.id);
  if (authed && online.length) {
    await createWithTracks(name, '', 'PRIVATE', online, lang);
    return;
  }
  await addToCollection(await saveCollection(null, name), tracks);
}

export interface LibTrack {
  id: string;
  title: string;
  artist: string;
  album?: string | null;
  durationSec?: number | null;
  cover?: string | null;
  plays: number;
  lastPlayed?: number | null;
  tags: string[];
}

export const toTrack = (t: LibTrack): Track => ({
  id: t.id,
  type: 'track',
  title: t.title,
  artist: t.artist,
  album: t.album ?? undefined,
  durationSec: t.durationSec ?? undefined,
  cover: t.cover ?? '',
  note: t.tags.map((g) => `#${g}`).join(' '),
  own: { plays: t.plays, last: t.lastPlayed ?? null },
});

/** Otwarta lista z „Kolekcji i tagów”: „lib:5”, „tag:nauka” albo „all”. */
export type ShelfView = `lib:${number}` | `tag:${string}` | 'all';

export const collectionOf = (view: string | null | undefined) =>
  view?.startsWith('lib:') ? Number(view.slice(4)) : null;

export const tagOf = (view: string | null | undefined) =>
  view?.startsWith('tag:') ? view.slice(4) : null;

// tyle wierszy wystarcza na pierwszy ekran, a wczytują się wielokrotnie szybciej niż cała biblioteka
const FIRST_ROWS = 200;

/** Utwory otwartej listy: najpierw pierwszy ekran, potem całość; `show` zwraca false, gdy nikt nie patrzy. */
export async function loadShelfTracks(
  view: ShelfView,
  title: string,
  show: (sections: Section[], done: boolean) => boolean
) {
  for (const limit of [FIRST_ROWS, null]) {
    const rows = await invoke<LibTrack[]>('lib_query', {
      query: { collection: collectionOf(view), tag: tagOf(view), limit },
    });
    const done = rows.length !== limit;
    if (!show([{ id: view, title, items: rows.map(toTrack) }], done) || done) return;
  }
}

/** Utwory, których tempa albo gatunku reguła jeszcze nie zna. */
export const pendingTracks = (id: number) =>
  invoke<LibTrack[]>('lib_smart_pending', { id }).then(
    (l) => l.map(toTrack),
    () => []
  );
