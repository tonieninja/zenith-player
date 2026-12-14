import { useCallback, useRef } from 'react';
import { getAudioStream, type Track } from '../api/youtube';
import {
  PREFETCH_PAUSE_AFTER_FAIL_MS,
  STREAM_CACHE_LIMIT,
  STREAM_CACHE_TTL,
} from '../constants/playback';
import { useLatest } from '../hooks/useLatest';
import { streamCacheSet } from '../utils/streamCache';
import type { PlayerState } from './usePlayerState';

interface StreamsDeps {
  player: PlayerState;
}

export function useStreams({ player }: StreamsDeps) {
  const { streamCacheRef } = player;

  const prefetchInflightRef = useRef(0);
  const prefetchPausedUntilRef = useRef(0);
  const prefetchPendingRef = useRef<Track[]>([]);
  const foregroundResolvingRef = useRef(false);
  const prefetchStreamRef = useRef<((t: Track | undefined) => void) | null>(null);
  const prefetchStream = useCallback(
    (track: Track | undefined) => {
      if (!track) return;
      const now = Date.now();
      if (now < prefetchPausedUntilRef.current) return;
      const cached = streamCacheRef.current.get(track.id);
      if (cached && now - cached.ts < STREAM_CACHE_TTL) return;
      if (prefetchInflightRef.current >= 3 || foregroundResolvingRef.current) {
        const pending = prefetchPendingRef.current.filter((t) => t.id !== track.id);
        pending.unshift(track);
        prefetchPendingRef.current = pending.slice(0, 6);
        return;
      }
      prefetchInflightRef.current += 1;
      void getAudioStream(track)
        .then((url) => {
          if (!url) {
            prefetchPausedUntilRef.current = Date.now() + PREFETCH_PAUSE_AFTER_FAIL_MS;
            return;
          }
          streamCacheSet(streamCacheRef.current, track.id, url, STREAM_CACHE_LIMIT);
        })
        .finally(() => {
          prefetchInflightRef.current = Math.max(0, prefetchInflightRef.current - 1);
          const next = prefetchPendingRef.current.shift();
          if (next) prefetchStreamRef.current?.(next);
        });
    },
    [streamCacheRef]
  );
  prefetchStreamRef.current = prefetchStream;

  const resolveStreamUrl = useCallback(
    async (track: Parameters<typeof getAudioStream>[0], forceFresh = false) => {
      const url = await getAudioStream(track, forceFresh);
      if (url) streamCacheSet(streamCacheRef.current, track.id, url, STREAM_CACHE_LIMIT);
      return url;
    },
    [streamCacheRef]
  );
  const resolveStreamUrlRef = useLatest(async (track: Track) => {
    const c = streamCacheRef.current.get(track.id);
    if (c && Date.now() - c.ts < STREAM_CACHE_TTL) return c.url;
    return resolveStreamUrl(track);
  });

  return {
    prefetchPausedUntilRef,
    prefetchPendingRef,
    foregroundResolvingRef,
    prefetchStreamRef,
    prefetchStream,
    resolveStreamUrl,
    resolveStreamUrlRef,
  };
}

export type Streams = ReturnType<typeof useStreams>;
