import type { PlaylistEntry } from '../../api/playlistManager';
import type { Track } from '../../api/youtube';

export const fill = (s: string, vars: Record<string, string | number>) =>
  s.replace(/\{(\w+)\}/g, (_, k) => String(vars[k] ?? ''));

export const fmtDur = (s: number | null) =>
  s === null ? '' : `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;

export const asTracks = (list: PlaylistEntry[]): Track[] =>
  list.map((e) => ({
    id: e.videoId,
    type: 'track',
    title: e.title,
    artist: e.artist,
    cover: e.cover,
  }));
