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

export function localSections(files: LocalFile[], title: string): Section[] {
  if (!files.length) return [];
  return [{ id: 'local', title, items: files.map(toTrack), layout: 'list' }];
}

/** Ścieżki upuszczone na okno: pliki audio do zagrania i foldery, które Rust rozpoznał. */
export async function openDropped(
  paths: string[]
): Promise<{ tracks: Track[]; folders: string[] }> {
  const r = await invoke<{ tracks: LocalFile[]; folders: string[] }>('local_open_dropped', {
    paths,
  });
  return { tracks: r.tracks.map(toTrack), folders: r.folders };
}

export async function getLocalLibrary(title: string): Promise<Section[]> {
  return localSections(await invoke<LocalFile[]>('local_list'), title);
}
