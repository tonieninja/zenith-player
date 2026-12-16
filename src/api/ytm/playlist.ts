import { invoke } from '@tauri-apps/api/core';
import { Language, translations } from '../../i18n';
import { pruneOldest } from '../../utils/cache';
import { dropExpired, libraryEpoch, playlistCache, playlistHeads } from './cache';
import {
  isEditablePlaylist,
  isGeneratedMixId,
  isOwnMix,
  playlistBrowseCandidates,
  toPlainPlaylistId,
} from './ids';
import { nextQueue } from './radio';
import type { Track } from './types';

export type PlaylistInfo = {
  title?: string;
  playlistId?: string;
  saved?: boolean;
  suggest?: string;
};

export type OpenedCollection = Track & PlaylistInfo & { partial?: boolean };

export type PlaylistLoad = PlaylistInfo & {
  items: Track[];
  status: 'ok' | 'empty' | 'failed';
  cut?: boolean;
};

const MIX_CONTINUATION_PAGES = 2;
const PLAYLIST_CONTINUATION_PAGES = 50;

async function loadWatchQueue(playlistId: string, lang: Language): Promise<Track[]> {
  return (await nextQueue(lang, playlistId)).tracks;
}

export type PlaylistPage = {
  tracks: Track[];
  next: string | null;
  empty: boolean;
  albumArtist: string;
  title?: string;
  playlistId?: string | null;
  saved?: boolean | null;
  suggest?: string | null;
};

const playlistPage = (lang: Language, browseId: string | null, continuation: string | null) =>
  invoke<PlaylistPage>('ytm_playlist_page', {
    lang,
    browseId,
    continuation,
  });

export async function newestEpisodes(show: string, n: number, lang: Language): Promise<Track[]> {
  const { tracks, albumArtist } = await playlistPage(lang, show, null);
  return tracks.slice(0, n).map((t) => ({ ...t, artist: albumArtist || t.artist, show }));
}

export const playlistSuggestions = (token: string, lang: Language) =>
  invoke<{ tracks: Track[]; next: string | null }>('ytm_playlist_suggestions', {
    lang,
    continuation: token,
  });

const PLAYLIST_CACHE_MS = 120_000;

async function fetchPlaylistHead(id: string, lang: Language): Promise<PlaylistPage> {
  const key = `${id}:${lang}`;
  const pre = playlistHeads.get(key);
  playlistHeads.delete(key);
  const early = pre && Date.now() - pre.ts < PLAYLIST_CACHE_MS ? await pre.task : null;
  return early ?? playlistPage(lang, id, null);
}

export function prefetchPlaylist(browseId: string, lang: Language) {
  const hit = playlistCache.get(`${browseId}:${lang}`);
  if (!isEditablePlaylist(browseId) || (hit && Date.now() - hit.ts < PLAYLIST_CACHE_MS)) return;
  const id = playlistBrowseCandidates(browseId)[0];
  if (!id || playlistHeads.has(`${id}:${lang}`)) return;
  const key = `${id}:${lang}`;
  const task = fetchPlaylistHead(id, lang).catch(() => null);
  playlistHeads.set(key, { task, ts: Date.now() });
  pruneOldest(playlistHeads, 8);
  setTimeout(() => {
    if (playlistHeads.get(key)?.task === task) playlistHeads.delete(key);
  }, PLAYLIST_CACHE_MS);
}

export async function loadPlaylistItems(
  browseId: string,
  lang: Language,
  onPage?: (items: Track[], info?: PlaylistInfo) => void,
  isStale?: () => boolean,
  fresh = false
): Promise<PlaylistLoad> {
  if (isOwnMix(browseId)) {
    const items = await (await import('../ownMixes')).ownMixTracks(browseId, lang);
    onPage?.(items);
    return { items, status: items.length ? 'ok' : 'empty' };
  }
  const cacheKey = `${browseId}:${lang}`;
  const cacheable = isEditablePlaylist(browseId);
  const hit = cacheable && !fresh ? playlistCache.get(cacheKey) : undefined;
  if (hit && Date.now() - hit.ts < PLAYLIST_CACHE_MS) {
    onPage?.(hit.res.items.slice(), hit.res);
    return hit.res;
  }
  const epoch = libraryEpoch;
  const ids = playlistBrowseCandidates(browseId);
  const generated = isGeneratedMixId(browseId);
  const maxPages = generated ? MIX_CONTINUATION_PAGES : PLAYLIST_CONTINUATION_PAGES;
  let sawEmpty = false;
  for (let attempt = 0; attempt < 2; attempt += 1) {
    if (attempt > 0) {
      await new Promise((r) => setTimeout(r, 450));
    }
    for (const id of ids) {
      try {
        const head = await fetchPlaylistHead(id, lang);
        if (head.empty) {
          sawEmpty = true;
          continue;
        }
        const tracks: Track[] = [];
        const seen = new Set<string>();
        const various = translations[lang].variousArtists;
        const { albumArtist } = head;
        const addFrom = (page: Track[]) => {
          let added = 0;
          for (const t of page) {
            if (!seen.has(t.id)) {
              seen.add(t.id);
              tracks.push(
                albumArtist && t.artist === various
                  ? { ...t, artist: albumArtist, ...(t.show === '' && { show: id }) }
                  : t
              );
              added += 1;
            }
          }
          return added;
        };
        addFrom(head.tracks);
        const info: PlaylistInfo = {
          title: head.title || undefined,
          playlistId: head.playlistId ?? undefined,
          saved: head.saved ?? undefined,
          suggest: head.suggest ?? undefined,
        };
        if (tracks.length) onPage?.(tracks.slice(), info);
        let token = head.next;
        let cut = false;
        for (let round = 0; token && round < maxPages && !isStale?.(); round += 1) {
          let cont: PlaylistPage;
          try {
            cont = await playlistPage(lang, null, token);
          } catch {
            cut = true;
            break;
          }
          if (!addFrom(cont.tracks)) break;
          onPage?.(tracks.slice(), info);
          token = cont.next !== token ? cont.next : null;
        }
        if (tracks.length) {
          const res: PlaylistLoad = { items: tracks, status: 'ok', cut, ...info };
          if (cacheable && !cut && !isStale?.() && epoch === libraryEpoch) {
            dropExpired(playlistCache, PLAYLIST_CACHE_MS);
            playlistCache.set(cacheKey, { res, ts: Date.now() });
            pruneOldest(playlistCache, 20);
          }
          return res;
        }
        sawEmpty = true;
      } catch {
        continue;
      }
    }
    if (generated) {
      const queue = await loadWatchQueue(toPlainPlaylistId(browseId), lang).catch(() => []);
      if (queue.length) {
        onPage?.(queue);
        return { items: queue, status: 'ok' };
      }
    }
  }
  return { items: [], status: sawEmpty ? 'empty' : 'failed' };
}
