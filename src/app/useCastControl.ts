import { useCallback, useEffect, useRef } from 'react';
import { pushToast } from '../components/Toast';
import { type CastDevice, castErrorText, castPosition } from '../hooks/useCast';
import { useLatest } from '../hooks/useLatest';
import { currentLang, translations } from '../i18n';
import { sleepStopsHere } from '../plugins/sleepTimer';
import { playLogTick } from '../utils/playLog';
import type { CastState } from './useCastState';
import type { LyricsState } from './useLyricsState';
import type { Playback } from './usePlayback';
import type { PlayerState } from './usePlayerState';
import type { ProgressUi } from './useProgressPaint';
import type { Transport } from './useTransport';

interface CastControlDeps {
  player: PlayerState;
  castState: CastState;
  lyricsState: LyricsState;
  progressUi: ProgressUi;
  playback: Playback;
  transport: Transport;
}

export function useCastControl({
  player,
  castState,
  lyricsState,
  progressUi,
  playback,
  transport,
}: CastControlDeps) {
  const { castEndRef, castStatusRef, castBusyRef, castConnect, cast } = castState;
  const {
    setIsPlaying,
    setBuffering,
    currentTrack,
    progressRef,
    loopMode,
    queueIndex,
    queue,
    isPlayingRef,
    audio,
    durationRef,
    setDuration,
    currentTrackIdRef,
  } = player;
  const { loadTrack } = playback;
  const { playNext } = transport;
  const { progressScrubRef, paintProgressUiRef } = progressUi;
  const { lyricsAtRef } = lyricsState;

  castEndRef.current = (error: string) => {
    const last = castStatusRef.current;
    if (error && last) {
      const tr = translations[currentLang()];
      const msg = last.conn === 'connecting' ? tr.castConnectFailed : tr.castLost;
      pushToast(castErrorText(error, last.device, msg, tr), 'error');
    }
    castBusyRef.current = false;
    setIsPlaying(false);
    setBuffering(false);
    // jak w YouTube Music: po rozłączeniu utwór czeka na komputerze w tym samym miejscu, spauzowany
    if (currentTrack) void loadTrack(currentTrack, false, undefined, progressRef.current);
  };
  const castAdvanceRef = useLatest(() => {
    if (sleepStopsHere(loopMode === 'one' || queueIndex >= queue.length - 1)) return;
    if (loopMode !== 'one') playNext(true);
    else if (currentTrack) void loadTrack(currentTrack, true);
  });
  const startCast = useCallback(
    async (device: CastDevice) => {
      try {
        await castConnect(device);
      } catch {
        pushToast(
          translations[currentLang()].castConnectFailed.replace('{device}', () => device.name),
          'error'
        );
        return;
      }
      if (!currentTrack) return;
      const wasPlaying = isPlayingRef.current;
      audio.pause();
      void loadTrack(currentTrack, wasPlaying, undefined, progressRef.current);
    },
    [audio, castConnect, currentTrack, isPlayingRef, loadTrack, progressRef]
  );
  // telewizor powtarza ten sam stan co kilka sekund, więc koniec utworu i błąd obsługujemy raz
  const castIdleRef = useRef('');
  useEffect(() => {
    const s = cast.status;
    if (!s || castBusyRef.current) return;
    const idle = s.player === 'IDLE' ? s.idle : '';
    const idleBefore = castIdleRef.current;
    castIdleRef.current = idle;
    if (idle === 'FINISHED') {
      if (idleBefore === 'FINISHED') return;
      setIsPlaying(false);
      setBuffering(false);
      castAdvanceRef.current();
      return;
    }
    // IDLE bez powodu to wczytywanie po LOAD; przycisk zostaje, jak był
    if (s.player === 'PLAYING' || s.player === 'BUFFERING' || s.player === 'PAUSED') {
      setIsPlaying(s.player !== 'PAUSED');
      setBuffering(s.player === 'BUFFERING' || s.conn !== 'connected');
    } else if (idle) {
      setIsPlaying(false);
      setBuffering(false);
      if (idle === 'ERROR' && idleBefore !== 'ERROR') {
        pushToast(
          translations[currentLang()].castLoadFailed.replace('{device}', () => s.device),
          'error'
        );
      }
    }
    if (s.duration > 0 && Math.abs(s.duration - durationRef.current) > 0.5) {
      durationRef.current = s.duration;
      setDuration(s.duration);
    }
    if (!s.player || s.player === 'IDLE') return;
    const paint = () => {
      if (progressScrubRef.current || castBusyRef.current) return;
      const t = castPosition(s);
      progressRef.current = t;
      paintProgressUiRef.current(t);
      playLogTick(currentTrackIdRef.current ?? '', t, s.player === 'PLAYING');
      lyricsAtRef.current(t);
    };
    paint();
    if (s.player !== 'PLAYING') return;
    const iv = window.setInterval(paint, 500);
    return () => window.clearInterval(iv);
  }, [
    cast.status,
    castAdvanceRef,
    durationRef,
    paintProgressUiRef,
    currentTrackIdRef,
    lyricsAtRef,
    setIsPlaying,
    setBuffering,
    setDuration,
    progressRef,
    castBusyRef,
    progressScrubRef,
  ]);

  return { startCast };
}
