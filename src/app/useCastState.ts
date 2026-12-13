import { useCallback, useRef } from 'react';
import { playbackPosition, useCast } from '../hooks/useCast';
import { useLatest } from '../hooks/useLatest';
import type { PlayerState } from './usePlayerState';

interface CastStateDeps {
  player: PlayerState;
}

export function useCastState({ player }: CastStateDeps) {
  const { audioRef, progressRef, volume, isMuted } = player;
  const castEndRef = useRef<(error: string) => void>(() => undefined);
  const cast = useCast((error) => castEndRef.current(error));
  const {
    activeRef: castActiveRef,
    connect: castConnect,
    seek: castSeek,
    setVolume: castSetVolume,
    setMuted: castSetMuted,
  } = cast;
  const castStatusRef = useLatest(cast.status);
  // w trakcie wczytywania na telewizorze stan poprzedniego utworu nie może trafić na pasek ani do wtyczek
  const castBusyRef = useRef(false);
  const playbackTime = useCallback(
    () =>
      playbackPosition(
        castActiveRef.current,
        castBusyRef.current ? null : castStatusRef.current,
        audioRef.current?.currentTime ?? 0,
        progressRef.current
      ),
    [audioRef, castActiveRef, castStatusRef, progressRef]
  );
  const playbackRunning = useCallback(() => {
    if (castActiveRef.current) return castStatusRef.current?.player === 'PLAYING';
    return !!audioRef.current && !audioRef.current.paused;
  }, [audioRef, castActiveRef, castStatusRef]);
  const castPlayer = cast.status?.player ?? '';
  const shownVolume = cast.status ? cast.status.volume : volume;
  const shownMuted = cast.status ? cast.status.muted : isMuted;

  return {
    castEndRef,
    cast,
    castActiveRef,
    castConnect,
    castSeek,
    castSetVolume,
    castSetMuted,
    castStatusRef,
    castBusyRef,
    playbackTime,
    playbackRunning,
    castPlayer,
    shownVolume,
    shownMuted,
  };
}

export type CastState = ReturnType<typeof useCastState>;
