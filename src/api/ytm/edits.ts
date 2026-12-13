import { invoke } from '@tauri-apps/api/core';
import type { Language } from '../../i18n';
import { isYouTubeVideoId } from '../../utils/covers';
import { forgetPlaylist } from '../../utils/playlists';
import { ytmAction } from './auth';
import { invalidateLibraryCache, savedNow } from './cache';
import { isEditablePlaylist, toPlainPlaylistId, toPlaylistBrowseId } from './ids';
import { rememberPlaylistDeleted, rememberPlaylistRenamed } from './overrides';
import { loadPlaylistItems } from './playlist';
import type { Track } from './types';

export type PlaylistPrivacy = 'PRIVATE' | 'PUBLIC' | 'UNLISTED';

const savedListeners = new Set<() => void>();

export function subscribeSaved(cb: () => void): () => void {
  savedListeners.add(cb);
  return () => void savedListeners.delete(cb);
}

// zapisane bez konta; po zalogowaniu pusto, bo liczy się już biblioteka konta
let savedAsGuest: Record<string, unknown> = {};

export function setSavedAsGuest(items: Record<string, unknown>) {
  savedAsGuest = items;
  savedListeners.forEach((cb) => cb());
}

export const guestArtists = () => Object.values(savedAsGuest) as Track[];

export const inLibrary = (id: string, onPage = false) =>
  savedNow.get(id) ?? (onPage || id in savedAsGuest);

/** Zapis listy w bibliotece konta albo, dla id kanału, subskrypcja wykonawcy. */
export async function setSaved(id: string, on: boolean, lang: Language): Promise<void> {
  const was = savedNow.get(id);
  const mark = (v: boolean | undefined) => {
    if (v === undefined) savedNow.delete(id);
    else savedNow.set(id, v);
    savedListeners.forEach((cb) => cb());
  };
  mark(on);
  try {
    if (id.startsWith('UC'))
      await ytmAction(
        on ? 'subscription/subscribe' : 'subscription/unsubscribe',
        { channelIds: [id] },
        lang
      );
    else
      await ytmAction(on ? 'like/like' : 'like/removelike', { target: { playlistId: id } }, lang);
  } catch (e) {
    mark(was);
    throw e;
  }
  invalidateLibraryCache();
}

export async function createPlaylist(
  title: string,
  description: string,
  privacy: PlaylistPrivacy,
  lang: Language
): Promise<string | null> {
  const name = title.trim().slice(0, 150);
  if (!name) throw new Error('empty title');
  const id = await ytmAction(
    'playlist/create',
    { title: name, description: description.slice(0, 5000), privacyStatus: privacy },
    lang
  );
  if (!id) throw new Error('no playlist id');
  invalidateLibraryCache();
  return id;
}

export async function renamePlaylist(id: string, title: string, lang: Language): Promise<void> {
  const name = title.trim().slice(0, 150);
  if (!name) throw new Error('empty title');
  if (!isEditablePlaylist(id)) throw new Error('playlist not editable');
  await ytmAction(
    'browse/edit_playlist',
    {
      playlistId: toPlainPlaylistId(id),
      actions: [{ action: 'ACTION_SET_PLAYLIST_NAME', playlistName: name }],
    },
    lang
  );
  rememberPlaylistRenamed(id, name);
  invalidateLibraryCache();
}

export async function deletePlaylist(id: string, lang: Language): Promise<void> {
  if (!isEditablePlaylist(id)) throw new Error('playlist not editable');
  await ytmAction('playlist/delete', { playlistId: toPlainPlaylistId(id) }, lang);
  rememberPlaylistDeleted(id);
  forgetPlaylist(id);
  invalidateLibraryCache();
}

export class AlreadyInPlaylistError extends Error {
  constructor() {
    super('already in playlist');
    this.name = 'AlreadyInPlaylistError';
  }
}

export async function addToPlaylist(
  playlistId: string,
  videoId: string,
  lang: Language,
  opts: { allowDuplicate?: boolean } = {}
): Promise<void> {
  if (!isYouTubeVideoId(videoId)) throw new Error('not a track');
  if (!opts.allowDuplicate) {
    const current = await loadPlaylistItems(
      toPlaylistBrowseId(toPlainPlaylistId(playlistId)),
      lang,
      undefined,
      undefined,
      true
    );
    if (current.items.some((t) => t.id === videoId)) throw new AlreadyInPlaylistError();
  }
  const action: Record<string, unknown> = { action: 'ACTION_ADD_VIDEO', addedVideoId: videoId };
  // SKIP znaczy: pomiń sprawdzanie duplikatów, czyli dodaj mimo to
  if (opts.allowDuplicate) action.dedupeOption = 'DEDUPE_OPTION_SKIP';
  await ytmAction(
    'browse/edit_playlist',
    { playlistId: toPlainPlaylistId(playlistId), actions: [action] },
    lang
  );
  invalidateLibraryCache();
}

export type TrackLikeStatus = 'LIKE' | 'DISLIKE' | 'INDIFFERENT';

export function likeEndpointFor(status: TrackLikeStatus): string {
  if (status === 'LIKE') return 'like/like';
  if (status === 'DISLIKE') return 'like/dislike';
  return 'like/removelike';
}

export function nextLikeStatus(
  current: TrackLikeStatus,
  action: 'like' | 'dislike'
): TrackLikeStatus {
  if (action === 'like') return current === 'LIKE' ? 'INDIFFERENT' : 'LIKE';
  return current === 'DISLIKE' ? 'INDIFFERENT' : 'DISLIKE';
}

export async function setTrackRating(
  videoId: string,
  status: TrackLikeStatus,
  lang: Language
): Promise<void> {
  if (!isYouTubeVideoId(videoId)) throw new Error('not a track');
  await ytmAction(likeEndpointFor(status), { target: { videoId } }, lang);
  invalidateLibraryCache();
}

export async function getTrackLikeStatus(
  videoId: string,
  lang: Language
): Promise<TrackLikeStatus | null> {
  if (!isYouTubeVideoId(videoId)) return null;
  return invoke<TrackLikeStatus | null>('ytm_like_status', { lang, videoId });
}
