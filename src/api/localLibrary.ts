import { invoke } from '@tauri-apps/api/core';
import type { Section, Track } from './youtube';

interface LocalFile {
  id: string;
  title: string;
  artist: string;
  album: string | null;
  duration: number | null;
}

const toTrack = (f: LocalFile): Track => ({
  id: f.id,
  type: 'track',
  title: f.title,
  artist: f.artist,
  cover: '',
  ...(f.album ? { album: f.album } : {}),
  ...(f.duration ? { durationSec: Math.round(f.duration) } : {}),
});

/** Ścieżki upuszczone na okno: pliki audio do zagrania i foldery, które Rust rozpoznał. */
export async function openDropped(
  paths: string[]
): Promise<{ tracks: Track[]; folders: string[] }> {
  const r = await invoke<{ tracks: LocalFile[]; folders: string[] }>('local_open_dropped', {
    paths,
  });
  return { tracks: r.tracks.map(toTrack), folders: r.folders };
}

export interface FileTags {
  title: string;
  artist: string;
  album: string;
  genre: string;
  year: number | null;
  track: number | null;
}

export const readFileTags = (id: string) => invoke<FileTags>('local_tags', { id });

/** Zapisuje tagi w pliku i oddaje utwór z nowymi danymi. */
export const saveFileTags = async (id: string, tags: FileTags) =>
  toTrack(await invoke<LocalFile>('local_tags_save', { id, tags }));

const FIRST = 200;
const PAGE = 5000;

/** Pierwsza strona od razu, reszta porcjami; `show` zwraca false, gdy nikt już na listę nie patrzy. */
export async function loadLocalLibrary(
  title: string,
  show: (sections: Section[], done: boolean) => boolean
): Promise<void> {
  let items: Track[] = [];
  for (let limit = FIRST; ; limit = PAGE) {
    const page = await invoke<LocalFile[]>('local_list', { offset: items.length, limit });
    items = items.concat(page.map(toTrack));
    const done = page.length < limit;
    const more = show(items.length ? [{ id: 'local', title, items, layout: 'list' }] : [], done);
    if (done || !more) return;
  }
}
