import { invoke } from '@tauri-apps/api/core';
import type { Language } from '../i18n';
import {
  accountCall,
  createPlaylist,
  getUserPlaylists,
  invalidateLibraryCache,
  isEditablePlaylist,
  rememberPlaylistRenamed,
  toPlainPlaylistId,
  toPlaylistBrowseId,
  ytmAction,
  type PlaylistPrivacy,
  type Track,
} from './youtube';

export type PlaylistKind = 'liked' | 'own' | 'saved' | 'generated';

export interface PlaylistSummary {
  id: string;
  title: string;
  subtitle: string;
  cover: string;
  // kafelek listy ma 44 px, a okładka 544 px dekoduje się ~20 razy większa
  thumb?: string;
  count: number | null;
  kind: PlaylistKind;
  editable: boolean;
}

export interface PlaylistEntry {
  videoId: string;
  setVideoId: string | null;
  title: string;
  artist: string;
  album: string;
  durationSec: number | null;
  cover: string;
}

export interface PlaylistDetails {
  title: string;
  description: string;
  privacy: PlaylistPrivacy | null;
  owned: boolean;
  entries: PlaylistEntry[];
}

// słowa z liczników YTM w 7 językach interfejsu
const COUNT_RE =
  /(\d[\d,.\s]*)\s*(tracks?|songs?|utw\S*|piosen\S*|pozycj\S*|episodes?|odcin\S*|titel|pistas?|titres?|tracc[ei]|itens?)/i;

export function parseTrackCount(subtitle: string): number | null {
  const m = COUNT_RE.exec(subtitle);
  if (!m) return null;
  const n = Number(m[1].replace(/[\s,.]/g, ''));
  return Number.isFinite(n) ? n : null;
}

export function classifyPlaylist(
  item: Pick<Track, 'id' | 'artist' | 'title'>,
  owner: string | null
): PlaylistKind {
  const plain = toPlainPlaylistId(item.id);
  if (plain === 'LM' || plain === 'LL') return 'liked';
  if (plain.startsWith('RD') || /youtube music/i.test(item.artist)) return 'generated';
  if (owner && item.artist.toLowerCase().includes(owner.toLowerCase())) return 'own';
  return 'saved';
}

export async function listAllPlaylists(
  lang: Language,
  owner: string | null
): Promise<PlaylistSummary[]> {
  const items = await getUserPlaylists(lang);
  return items.map((p) => {
    const kind = classifyPlaylist(p, owner);
    return {
      id: p.id,
      title: p.title,
      subtitle: p.artist,
      cover: p.coverLarge || p.cover,
      thumb: p.coverSmall || p.cover,
      count: parseTrackCount(p.artist),
      kind,
      editable: kind === 'own' && isEditablePlaylist(p.id),
    };
  });
}

export type PlaylistSort = 'default' | 'title' | 'count';

export function filterAndSort(
  list: PlaylistSummary[],
  query: string,
  sort: PlaylistSort,
  kinds?: PlaylistKind[]
): PlaylistSummary[] {
  const q = query.trim().toLowerCase();
  let out = list.filter(
    (p) =>
      (!kinds || kinds.length === 0 || kinds.includes(p.kind)) &&
      (!q || p.title.toLowerCase().includes(q) || p.subtitle.toLowerCase().includes(q))
  );
  if (sort === 'title') out = [...out].sort((a, b) => a.title.localeCompare(b.title));
  if (sort === 'count') out = [...out].sort((a, b) => (b.count ?? -1) - (a.count ?? -1));
  return out;
}

// wpisy z id slotów rozkłada backend; półka propozycji pod playlistą do nich nie trafia
const detailsPage = (lang: Language, browseId: string | null, continuation: string | null) =>
  invoke<PlaylistDetails & { next: string | null }>('ytm_playlist_details', {
    lang,
    browseId,
    continuation,
  }).catch((e: unknown) => {
    throw e instanceof Error ? e : new Error(String(e));
  });

export async function loadPlaylistDetails(
  id: string,
  lang: Language,
  maxPages = 60,
  onPage?: (partial: PlaylistDetails) => void,
  stop?: () => boolean
): Promise<PlaylistDetails> {
  const first = await detailsPage(lang, toPlaylistBrowseId(toPlainPlaylistId(id)), null);
  const { next: firstNext, entries, ...head } = first;
  let token = firstNext;
  if (token) onPage?.({ ...head, entries: [...entries] });
  for (let i = 0; token && i < maxPages && !stop?.(); i += 1) {
    const page = await detailsPage(lang, null, token);
    entries.push(...page.entries);
    onPage?.({ ...head, entries: [...entries] });
    token = page.next && page.next !== token ? page.next : null;
  }
  return { ...head, entries };
}

async function edit(id: string, actions: Record<string, unknown>[], lang: Language) {
  if (!actions.length) return null;
  if (!isEditablePlaylist(id)) throw new Error('playlist not editable');
  const playlistId = toPlainPlaylistId(id);
  const got = await ytmAction('browse/edit_playlist', { playlistId, actions }, lang);
  invalidateLibraryCache();
  return got;
}

/** Link, z którym ktoś inny dopisuje się do listy; prywatną trzeba najpierw otworzyć, bo inaczej jej nie zobaczy. */
export async function inviteLink(id: string, isPrivate: boolean, lang: Language): Promise<string> {
  if (isPrivate) await edit(id, detailActions({ privacy: 'UNLISTED' }), lang);
  const url = await edit(id, [{ action: 'ACTION_CREATE_COLLABORATION_INVITE_LINK' }], lang);
  if (!url?.startsWith('https://')) throw new Error('no invite link');
  return url;
}

export const closeInvites = (id: string, lang: Language) =>
  edit(id, [{ action: 'ACTION_SET_CLOSED_TO_CONTRIBUTIONS', closedToContributions: true }], lang);

export const joinPlaylist = (id: string, token: string, lang: Language) =>
  edit(id, [{ action: 'ACTION_JOIN_COLLABORATION', joinCollaborationToken: token }], lang);

export function detailActions(change: {
  title?: string;
  description?: string;
  privacy?: PlaylistPrivacy;
}): Record<string, unknown>[] {
  const actions: Record<string, unknown>[] = [];
  if (change.title !== undefined) {
    const name = change.title.trim().slice(0, 150);
    if (!name) throw new Error('empty title');
    actions.push({ action: 'ACTION_SET_PLAYLIST_NAME', playlistName: name });
  }
  if (change.description !== undefined) {
    actions.push({
      action: 'ACTION_SET_PLAYLIST_DESCRIPTION',
      playlistDescription: change.description.slice(0, 5000),
    });
  }
  if (change.privacy) {
    actions.push({ action: 'ACTION_SET_PLAYLIST_PRIVACY', playlistPrivacy: change.privacy });
  }
  return actions;
}

/** Okładka z pliku wybranego w oknie systemu albo znów ta z YouTube; null, gdy okno wyboru zamknięto. */
export async function changeCover(id: string, remove: boolean, lang: Language) {
  if (!isEditablePlaylist(id)) throw new Error('playlist not editable');
  const cover = await accountCall<string | null>('playlist_cover', {
    id: toPlainPlaylistId(id),
    remove,
    lang,
  });
  if (cover !== null) invalidateLibraryCache();
  return cover;
}

export async function updatePlaylistDetails(
  id: string,
  change: { title?: string; description?: string; privacy?: PlaylistPrivacy },
  lang: Language
) {
  await edit(id, detailActions(change), lang);
  if (change.title) rememberPlaylistRenamed(id, change.title.trim());
}

// setki zmian w jednym zapytaniu YouTube potrafi odrzucić w całości
function batches<T>(list: T[]): T[][] {
  const out: T[][] = [];
  for (let i = 0; i < list.length; i += 100) out.push(list.slice(i, i + 100));
  return out;
}

export async function addTracks(
  id: string,
  videoIds: string[],
  lang: Language,
  allowDuplicates = false
) {
  for (const batch of batches(videoIds)) {
    await edit(
      id,
      batch.map((v) => ({
        action: 'ACTION_ADD_VIDEO',
        addedVideoId: v,
        ...(allowDuplicates && { dedupeOption: 'DEDUPE_OPTION_SKIP' }),
      })),
      lang
    );
  }
}

/** Lista „Odcinki na później” ma stałe id i nie jest zwykłą playlistą do edycji. */
export async function saveEpisode(videoId: string, lang: Language) {
  const actions = [{ action: 'ACTION_ADD_VIDEO', addedVideoId: videoId }];
  await ytmAction('browse/edit_playlist', { playlistId: 'SE', actions }, lang);
  invalidateLibraryCache();
}

// jeden utwór, który już jest na liście docelowej, sprawia, że YouTube odrzuca całą paczkę
export async function addMissingTracks(id: string, videoIds: string[], lang: Language) {
  const have = new Set((await loadPlaylistDetails(id, lang)).entries.map((e) => e.videoId));
  const missing = [...new Set(videoIds)].filter((v) => !have.has(v));
  await addTracks(id, missing, lang);
  return missing.length;
}

// zwraca tylko faktycznie usunięte: wpis bez setVideoId YouTube pomija, a komunikat liczyłby i jego
export async function removeEntries(
  id: string,
  entries: PlaylistEntry[],
  lang: Language
): Promise<PlaylistEntry[]> {
  const removed: PlaylistEntry[] = [];
  for (const batch of batches(entries.filter((e) => e.setVideoId))) {
    const actions = batch.map((e) => ({
      action: 'ACTION_REMOVE_VIDEO',
      setVideoId: e.setVideoId,
      removedVideoId: e.videoId,
    }));
    try {
      await edit(id, actions, lang);
    } catch (e) {
      // wcześniejsze paczki już zniknęły z konta, więc lista na ekranie musi się o tym dowiedzieć
      if (!removed.length) throw e;
      break;
    }
    removed.push(...batch);
  }
  return removed;
}

/** Usuwa po jednym, pierwszym wystąpieniu na każde podane id; zwraca te, które były na liście. */
export async function removeTracks(id: string, videoIds: string[], lang: Language) {
  let found: PlaylistEntry[] = [];
  const look = (d: PlaylistDetails) => {
    const left = new Map<string, number>();
    for (const v of videoIds) left.set(v, (left.get(v) ?? 0) + 1);
    found = d.entries.filter((e) => {
      const n = left.get(e.videoId) ?? 0;
      left.set(e.videoId, n - 1);
      return n > 0;
    });
  };
  look(await loadPlaylistDetails(id, lang, undefined, look, () => found.length >= videoIds.length));
  return (await removeEntries(id, found, lang)).map((e) => e.videoId);
}

export function moveAction(
  entries: PlaylistEntry[],
  from: number,
  to: number
): Record<string, unknown> | null {
  if (from === to || from < 0 || to < 0 || from >= entries.length || to >= entries.length)
    return null;
  const moved = entries[from];
  if (!moved.setVideoId) return null;
  const rest = entries.filter((_, i) => i !== from);
  const successor = rest[to];
  const action: Record<string, unknown> = {
    action: 'ACTION_MOVE_VIDEO_BEFORE',
    setVideoId: moved.setVideoId,
  };
  if (successor?.setVideoId) action.movedSetVideoIdSuccessor = successor.setVideoId;
  return action;
}

export async function moveEntry(
  id: string,
  entries: PlaylistEntry[],
  from: number,
  to: number,
  lang: Language
) {
  const action = moveAction(entries, from, to);
  if (action) await edit(id, [action], lang);
}

export async function createWithTracks(
  title: string,
  description: string,
  privacy: PlaylistPrivacy,
  videoIds: string[],
  lang: Language
): Promise<string | null> {
  const unique = [...new Set(videoIds)];
  const newId = await createPlaylist(title, description, privacy, lang);
  if (newId) await addTracks(newId, unique, lang);
  return newId;
}

const csvCell = (v: string | number | null) => {
  const raw = v === null ? '' : String(v);
  // Excel i Calc liczą komórkę od =, +, -, @ albo tabulatora jako formułę, a tytuł pisze ktokolwiek
  const s = /^[=+\-@\t\r]/.test(raw) ? `'${raw}` : raw;
  return /[",\n\r]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
};

type ExportEntry = Pick<PlaylistEntry, 'videoId' | 'title' | 'artist' | 'album' | 'durationSec'>;
export type PlaylistFile = 'csv' | 'json' | 'm3u';

/** Plik z listą w folderze Pobrane; zwraca jego ścieżkę. */
export function exportPlaylist(
  ext: PlaylistFile,
  name: string,
  entries: ExportEntry[]
): Promise<string> {
  if (ext === 'm3u')
    return invoke<string>('m3u_export', {
      name,
      tracks: entries.map((e) => ({
        id: e.videoId,
        title: e.title,
        artist: e.artist,
        album: e.album || null,
        durationSec: e.durationSec,
        cover: null,
      })),
    });
  const contents = ext === 'csv' ? toCsv(name, entries) : toJson(name, entries);
  return invoke<string>('save_playlist_export', { name, ext, contents });
}

export function toCsv(title: string, entries: ExportEntry[]): string {
  const rows = [['title', 'artist', 'album', 'duration_sec', 'youtube_url']];
  for (const e of entries) {
    rows.push([
      e.title,
      e.artist,
      e.album,
      e.durationSec === null ? '' : String(e.durationSec),
      `https://music.youtube.com/watch?v=${e.videoId}`,
    ]);
  }
  return (
    `# ${title.replace(/[\r\n]+/g, ' ')}\n` +
    rows.map((r) => r.map(csvCell).join(',')).join('\n') +
    '\n'
  );
}

export function toJson(title: string, entries: ExportEntry[]): string {
  return JSON.stringify(
    {
      title,
      exportedAt: new Date().toISOString(),
      tracks: entries.map((e) => ({
        title: e.title,
        artist: e.artist,
        album: e.album,
        durationSec: e.durationSec,
        videoId: e.videoId,
      })),
    },
    null,
    2
  );
}

export function samePlaylist(a: string, b: string): boolean {
  return toPlainPlaylistId(a) === toPlainPlaylistId(b);
}

export function markOwned(list: PlaylistSummary[], id: string): PlaylistSummary[] {
  return list.map((p) =>
    samePlaylist(p.id, id) && isEditablePlaylist(p.id) ? { ...p, kind: 'own', editable: true } : p
  );
}

export function preserveOwned(
  fresh: PlaylistSummary[],
  prev?: PlaylistSummary[] | null,
  extraIds: string[] = []
): PlaylistSummary[] {
  const owned = new Set(extraIds.map((id) => toPlainPlaylistId(id)));
  for (const p of prev ?? []) {
    if (p.kind === 'own' || p.editable) owned.add(toPlainPlaylistId(p.id));
  }
  if (!owned.size) return fresh;
  return extraIds.reduce(
    (acc, id) => markOwned(acc, id),
    fresh.map((p) =>
      owned.has(toPlainPlaylistId(p.id)) && isEditablePlaylist(p.id)
        ? { ...p, kind: 'own' as const, editable: true }
        : p
    )
  );
}
