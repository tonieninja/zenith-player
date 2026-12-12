import { invoke } from '@tauri-apps/api/core';
import type { Language } from '../i18n';
import { isYouTubeVideoId } from '../utils/covers';
import { createWithTracks } from './playlistManager';
import type { Track } from './youtube';
import type { SmartRule } from '../utils/smartRule';

export interface Collection {
  id: number;
  name: string;
  folder: string;
  count: number;
  /** Reguła inteligentnej playlisty; zwykła kolekcja jej nie ma. */
  rule?: SmartRule | null;
}

export const trackIn = (t: Track) => ({
  id: t.id,
  title: t.title,
  artist: t.artist,
  album: t.album ?? null,
  durationSec: t.durationSec ?? null,
  cover: t.coverSmall || t.cover || null,
});

export const allCollections = () => invoke<Collection[]>('lib_collections').catch(() => []);

/** Kolekcje, do których można dodać utwór; inteligentne playlisty układa reguła. */
export const listCollections = () => allCollections().then((all) => all.filter((c) => !c.rule));

export const addToCollection = (id: number, t: Track) =>
  invoke('lib_collection_add', { id, track: trackIn(t) });

/** Prywatna playlista na koncie, a bez niego kolekcja w „Mojej bibliotece”, która przyjmie też pliki z dysku. */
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
  const id = await invoke<number>('lib_collection_save', { id: null, name, folder: '' });
  for (const t of tracks) await addToCollection(id, t);
}
