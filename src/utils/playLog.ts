import { invoke } from '@tauri-apps/api/core';
import type { Track } from '../api/youtube';
import { pluginManager } from '../plugins';
import { isPrivate } from '../plugins/privateSession';
import { isEpisode, rememberEpisode } from './episodes';
import { ownPlaysChanged } from './ownPlays';

let cur: {
  track: Track;
  at: number;
  pos: number;
  wall: number;
  heard: number;
  saved: number;
} | null = null;

const MAX_RATE = 2;

export function playLogTick(id: string, t: number, playing = true, length = 0) {
  if (!cur || cur.track.id !== id) return;
  if (length > 0 && Math.abs(t - cur.saved) >= 5 && isEpisode(cur.track) && !isPrivate()) {
    cur.saved = t;
    rememberEpisode(cur.track, t, length);
  }
  const now = Date.now();
  const step = Math.min(t - cur.pos, ((now - cur.wall) / 1000) * MAX_RATE + 1);
  if (playing && step > 0) cur.heard += step;
  cur.pos = t;
  cur.wall = now;
}

export function playLogRepeat() {
  const track = cur?.track;
  if (!track) return;
  void playLogSwitch(null);
  void playLogSwitch(track);
}

export function playLogSwitch(next: Track | null, duration?: number): Promise<unknown> {
  const prev = cur;
  if (prev && next && prev.track.id === next.id) return Promise.resolve();
  const now = Date.now();
  cur = next ? { track: next, at: now, pos: 0, wall: now, heard: 0, saved: -1e9 } : null;
  if (!prev || !pluginManager.isEnabled('play-history')) return Promise.resolve();
  return invoke('db_log_play', {
    play: {
      videoId: prev.track.id,
      title: prev.track.title,
      artist: prev.track.artist,
      album: prev.track.album ?? null,
      duration: prev.track.durationSec ?? duration ?? null,
      listened: Math.round(prev.heard),
      at: prev.at,
    },
  }).then(
    () => ownPlaysChanged(prev.track),
    () => undefined
  );
}
