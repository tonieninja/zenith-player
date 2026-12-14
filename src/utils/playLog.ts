import { invoke } from '@tauri-apps/api/core';
import type { Track } from '../api/youtube';
import { pluginManager } from '../plugins';
import { isPrivate } from '../plugins/privateSession';
import { isEpisode, rememberEpisode } from './episodes';
import { ownPlaysChanged } from './ownPlays';

// pos i wall to ostatni odczyt; heard to sekundy faktycznie zagrane, bez przewinięć
let cur: {
  track: Track;
  at: number;
  pos: number;
  wall: number;
  heard: number;
  saved: number;
} | null = null;

// najszybsza prędkość odtwarzania to 2×, a sekunda zapasu pokrywa nierówne odczyty
const MAX_RATE = 2;

export function playLogTick(id: string, t: number, playing = true, length = 0) {
  if (!cur || cur.track.id !== id) return;
  // co 5 s wystarczy, żeby po zamknięciu aplikacji wrócić w to samo miejsce
  if (length > 0 && Math.abs(t - cur.saved) >= 5 && isEpisode(cur.track) && !isPrivate()) {
    cur.saved = t;
    rememberEpisode(cur.track, t, length);
  }
  const now = Date.now();
  // skok dalej, niż zdążyłby zagrać czas od poprzedniego odczytu, to przewinięcie; schowane okno czyta rzadko, ale równo
  const step = Math.min(t - cur.pos, ((now - cur.wall) / 1000) * MAX_RATE + 1);
  // przewinięcie w pauzie też przychodzi jako odczyt, a w pauzie nic nie gra
  if (playing && step > 0) cur.heard += step;
  cur.pos = t;
  cur.wall = now;
}

/** Powtórka w trybie „jeden utwór” to nowe odtworzenie, choć id się nie zmienia. */
export function playLogRepeat() {
  const track = cur?.track;
  if (!track) return;
  void playLogSwitch(null);
  void playLogSwitch(track);
}

/** Zapisuje w bazie poprzedni utwór, gdy zaczyna się następny; Rust liczy z tego gust i pomijane. */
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
