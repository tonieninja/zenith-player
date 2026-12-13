import { useCallback, useEffect } from 'react';
import { castCmd } from '../hooks/useCast';
import { pluginManager } from '../plugins';
import { getFadePauseMs } from '../plugins/fadeOnPause';
import { rampVolumeAsync } from '../plugins/smoothVolume';
import { setNowPlaying } from '../utils/nowPlaying';
import { decidePrevious, pickPrevPosition, popPlayHistory } from '../utils/playback';
import type { AutoplayRadio } from './useAutoplayRadio';
import type { CastState } from './useCastState';
import type { Playback } from './usePlayback';
import type { PlayerState } from './usePlayerState';
import type { ProgressUi } from './useProgressPaint';

interface TransportDeps {
  player: PlayerState;
  castState: CastState;
  progressUi: ProgressUi;
  playback: Playback;
  autoplay: AutoplayRadio;
}

export function useTransport({ player, castState, progressUi, playback, autoplay }: TransportDeps) {
  const {
    currentTrack,
    setIsPlaying,
    isPlaying,
    progressRef,
    loadGenRef,
    audio,
    volume,
    collectionReqRef,
    queueIndexRef,
    queueRef,
    loopMode,
    audioRef,
    shuffleOn,
    playHistoryRef,
  } = player;
  const { castActiveRef, castStatusRef, castSeek } = castState;
  const { loadTrack, playByIndex, playByIndexRef } = playback;
  const { extendQueueWithRadio } = autoplay;
  const { paintProgressUiRef } = progressUi;

  const togglePlay = useCallback(async () => {
    if (!currentTrack) return;
    if (castActiveRef.current) {
      const player = castStatusRef.current?.player;
      setIsPlaying(!isPlaying);
      if (isPlaying) castCmd('pause');
      else if (player === 'PAUSED') castCmd('play');
      // po końcu utworu albo błędzie telewizor nie ma już czego wznowić
      else void loadTrack(currentTrack, true, undefined, progressRef.current);
      return;
    }
    const fadeMs = pluginManager.isEnabled('fade-on-pause') ? getFadePauseMs() : 0;
    if (isPlaying) {
      if (fadeMs > 0) {
        const gen = loadGenRef.current;
        await rampVolumeAsync(audio, 0, fadeMs);
        // utwór zmieniony w trakcie wyciszania gra dalej; pauza trafiłaby już w nowy
        if (gen !== loadGenRef.current) {
          audio.volume = volume;
          return;
        }
        audio.pause();
        audio.volume = volume;
      } else {
        audio.pause();
      }
      setIsPlaying(false);
    } else {
      const deadAudio =
        !audio.hasSource ||
        !audio.isReady ||
        !Number.isFinite(audio.duration) ||
        audio.duration <= 0;
      if (deadAudio) {
        await loadTrack(currentTrack, true, undefined, progressRef.current);
        return;
      }
      try {
        if (fadeMs > 0) {
          audio.volume = 0;
          await audio.play();
          await rampVolumeAsync(audio, volume, fadeMs);
        } else {
          audio.volume = volume;
          await audio.play();
        }
        setIsPlaying(true);
      } catch {
        audio.volume = volume;
        await loadTrack(currentTrack, true, undefined, progressRef.current);
      }
    }
  }, [
    currentTrack,
    castActiveRef,
    isPlaying,
    castStatusRef,
    setIsPlaying,
    loadTrack,
    progressRef,
    loadGenRef,
    audio,
    volume,
  ]);

  useEffect(() => {
    setNowPlaying(currentTrack?.id ?? null, isPlaying, () => void togglePlay());
  }, [currentTrack?.id, isPlaying, togglePlay]);

  const playNext = useCallback(
    (auto?: boolean) => {
      if (auto !== true) ++collectionReqRef.current;
      const idx = queueIndexRef.current;
      const q = queueRef.current;
      if (idx < q.length - 1) playByIndex(idx + 1);
      else if (loopMode === 'all' && q.length > 0) playByIndex(0);
      else if (q.length > 0) {
        const at = q.length;
        void extendQueueWithRadio().then((added) => {
          if (added > 0 && queueIndexRef.current === idx) void playByIndexRef.current(at);
        });
      }
    },
    [
      collectionReqRef,
      queueIndexRef,
      queueRef,
      playByIndex,
      loopMode,
      extendQueueWithRadio,
      playByIndexRef,
    ]
  );

  const playPrev = useCallback(() => {
    if (!currentTrack) return;
    ++collectionReqRef.current;
    const positionSec = pickPrevPosition(progressRef.current, audioRef.current?.currentTime);
    const q = queueRef.current;
    const decision = decidePrevious({
      positionSec,
      queueIndex: queueIndexRef.current,
      queueLength: q.length,
      loopMode,
      shuffleOn,
      historyIds: playHistoryRef.current,
      queueIds: q.map((t) => t.id),
    });
    if (decision.kind === 'restart') {
      if (castActiveRef.current) castSeek(0);
      else audio.currentTime = 0;
      progressRef.current = 0;
      paintProgressUiRef.current(0);
      return;
    }
    if (decision.kind === 'goto') {
      const popped = popPlayHistory(playHistoryRef.current, currentTrack.id);
      playHistoryRef.current = popped.history;
      playByIndex(decision.index, undefined, false);
    }
  }, [
    currentTrack,
    collectionReqRef,
    progressRef,
    audioRef,
    queueRef,
    queueIndexRef,
    loopMode,
    shuffleOn,
    playHistoryRef,
    castActiveRef,
    castSeek,
    audio,
    paintProgressUiRef,
    playByIndex,
  ]);

  return { togglePlay, playNext, playPrev };
}

export type Transport = ReturnType<typeof useTransport>;
