import { invoke } from '@tauri-apps/api/core';
import type { Section, Track } from './youtube';

interface LocalFile {
  id: string;
  title: string;
  artist: string;
  album: string | null;
  duration: number | null;
}

export function localSections(files: LocalFile[], title: string): Section[] {
  if (!files.length) return [];
  const items: Track[] = files.map((f) => ({
    id: f.id,
    type: 'track',
    title: f.title,
    artist: f.artist,
    cover: '',
    ...(f.album ? { album: f.album } : {}),
    ...(f.duration ? { durationSec: Math.round(f.duration) } : {}),
  }));
  return [{ id: 'local', title, items, layout: 'list' }];
}

export async function getLocalLibrary(title: string): Promise<Section[]> {
  return localSections(await invoke<LocalFile[]>('local_list'), title);
}
