import { invoke } from '@tauri-apps/api/core';
import { isNativeAudio } from '../audio/engine';
import { isLocalTrackId, isYouTubeVideoId } from '../utils/covers';
import { NowPlayingInfo, ZenithPlugin } from './types';

let last: NowPlayingInfo | null = null;

export interface MprisExtras {
  volume: number;
  rate: number;
  loopMode: 'off' | 'all' | 'one';
  shuffle: boolean;
}
let extras: MprisExtras | null = null;

// pozycja przychodzi od wołającego, bo `last` pamięta ją tylko z ostatniej zmiany utworu lub pauzy
export function setMprisExtras(e: MprisExtras, position: number) {
  extras = e;
  if (last) pushNative({ ...last, position });
}

// okładkę z tagów pliku system dostaje jako plik, bo z naszego lokalnego serwera jej nie pobierze
let fileArtOf: { id: string; url: string | null } | null = null;

function fileArt(id?: string): string | null {
  if (!id || !isLocalTrackId(id)) return null;
  if (fileArtOf?.id === id) return fileArtOf.url;
  const mine: typeof fileArtOf = { id, url: null };
  fileArtOf = mine;
  void invoke<string | null>('local_art', { id }).then(
    (url) => {
      mine.url = url;
      if (url && last?.id === id) pushNative(last);
    },
    () => undefined
  );
  return null;
}

// zmiana utworu zgłasza się dwa razy w tej samej chwili: jako nowy utwór i jako zmiana odtwarzania
let queued = false;

function pushNative(info: NowPlayingInfo | null) {
  if (!isNativeAudio()) return;
  last = info;
  if (queued) return;
  queued = true;
  queueMicrotask(() => {
    queued = false;
    send(last);
  });
}

function send(info: NowPlayingInfo | null) {
  void invoke('mpris_update', {
    title: info?.title ?? null,
    artist: info?.artist ?? null,
    // systemowy panel multimediów pobiera okładkę sam, więc adres data: nic by mu nie dał
    art: info?.coverUrl?.startsWith('https') ? info.coverUrl : fileArt(info?.id),
    playing: info?.isPlaying ?? false,
    position: info?.position ?? 0,
    duration: info?.duration ?? 0,
    volume: extras?.volume ?? null,
    rate: extras?.rate ?? null,
    loopMode: extras?.loopMode ?? null,
    shuffle: extras?.shuffle ?? null,
    trackId: info?.id ?? null,
    album: info?.album || null,
    url: isYouTubeVideoId(info?.id) ? `https://music.youtube.com/watch?v=${info?.id}` : null,
  });
}

let handlers: {
  play?: () => void;
  pause?: () => void;
  next?: () => void;
  prev?: () => void;
  seek?: (t: number) => void;
} = {};

export function registerMediaSessionHandlers(h: typeof handlers) {
  handlers = h;
}

function syncMetadata(info: NowPlayingInfo | null) {
  pushNative(info);
  if (!('mediaSession' in navigator)) return;
  if (!info) {
    navigator.mediaSession.metadata = null;
    navigator.mediaSession.playbackState = 'none';
    return;
  }
  navigator.mediaSession.metadata = new MediaMetadata({
    title: info.title,
    artist: info.artist,
    artwork: info.coverUrl
      ? [
          { src: info.coverUrl, sizes: '512x512', type: 'image/jpeg' },
          { src: info.coverUrl, sizes: '256x256', type: 'image/jpeg' },
        ]
      : [],
  });
  navigator.mediaSession.playbackState = info.isPlaying ? 'playing' : 'paused';
  if (Number.isFinite(info.duration) && info.duration > 0) {
    navigator.mediaSession.setPositionState?.({
      duration: info.duration,
      position: Math.max(0, Math.min(info.position || 0, info.duration)),
      playbackRate: 1,
    });
  }
}

function wireActions() {
  if (!('mediaSession' in navigator)) return;
  navigator.mediaSession.setActionHandler('play', () => handlers.play?.());
  navigator.mediaSession.setActionHandler('pause', () => handlers.pause?.());
  navigator.mediaSession.setActionHandler('previoustrack', () => handlers.prev?.());
  navigator.mediaSession.setActionHandler('nexttrack', () => handlers.next?.());
  navigator.mediaSession.setActionHandler('seekto', (details) => {
    if (typeof details.seekTime === 'number') handlers.seek?.(details.seekTime);
  });
}

export const mediaSessionPlugin: ZenithPlugin = {
  id: 'media-session',
  name: 'Media session',
  description: 'OS Now Playing / lock-screen controls and media keys integration.',
  defaultEnabled: true,
  always: true,
  onEnable() {
    wireActions();
  },
  onDisable() {
    syncMetadata(null);
    if (!('mediaSession' in navigator)) return;
    for (const action of ['play', 'pause', 'previoustrack', 'nexttrack', 'seekto'] as const) {
      navigator.mediaSession.setActionHandler(action, null);
    }
  },
  onNowPlaying(info) {
    if (!info) {
      syncMetadata(null);
      return;
    }
    syncMetadata(info);
  },
  // bez tego pasek postępu w panelu systemu zostaje w starym miejscu po przewinięciu w aplikacji
  onSeek(position) {
    if (last) pushNative({ ...last, position });
  },
  onPlayStateChange(isPlaying) {
    if (last) pushNative({ ...last, isPlaying });
    if (!('mediaSession' in navigator)) return;
    navigator.mediaSession.playbackState = isPlaying ? 'playing' : 'paused';
  },
};
