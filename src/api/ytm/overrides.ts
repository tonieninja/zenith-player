import { deletedPlaylists, renamedPlaylists } from './cache';
import { toPlainPlaylistId } from './ids';

const PLAYLIST_OVERRIDE_MS = 10 * 60 * 1000;

export function applyPlaylistOverrides<T extends { id: string; title: string }>(
  list: T[],
  now = Date.now()
): T[] {
  const out: T[] = [];
  for (const item of list) {
    const plain = toPlainPlaylistId(item.id);
    const del = deletedPlaylists.get(plain);
    if (del && now - del < PLAYLIST_OVERRIDE_MS) continue;
    const ren = renamedPlaylists.get(plain);
    out.push(ren && now - ren.ts < PLAYLIST_OVERRIDE_MS ? { ...item, title: ren.title } : item);
  }
  return out;
}

export function rememberPlaylistDeleted(id: string, now = Date.now()) {
  deletedPlaylists.set(toPlainPlaylistId(id), now);
  renamedPlaylists.delete(toPlainPlaylistId(id));
}

export function rememberPlaylistRenamed(id: string, title: string, now = Date.now()) {
  renamedPlaylists.set(toPlainPlaylistId(id), { title, ts: now });
}
