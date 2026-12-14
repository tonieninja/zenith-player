import { type RefObject, useCallback, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { ageBypass, findOtherVersions, type Track } from '../api/youtube';
import { isNativeAudio } from '../audio/engine';
import { exclusiveNote, type ExclusiveNote } from '../components/AudioOutputSettings';
import { pushToast } from '../components/Toast';
import { PREFETCH_PAUSE_AFTER_FAIL_MS } from '../constants/playback';
import { castErrorText, castLoad } from '../hooks/useCast';
import { useLatest } from '../hooks/useLatest';
import {
  currentLang,
  isDefiniteStreamFailure,
  type Language,
  streamStuckAsksSignIn,
  streamStuckMessage,
  translations,
} from '../i18n';
import { getCrossfadeSeconds } from '../plugins/crossfade';
import { cancelRamps } from '../plugins/smoothVolume';
import { knownDurationSec, pushPlayHistory } from '../utils/playback';
import { episodeStart } from '../utils/episodes';
import { playLogRepeat, playLogSwitch } from '../utils/playLog';
import { MANUAL_FADE_SECS } from './shared';
import type { Account } from './useAccount';
import type { CastState } from './useCastState';
import type { LibraryState } from './useLibraryState';
import type { LyricsLoader } from './useLyricsLoader';
import type { LyricsState } from './useLyricsState';
import type { PlayerState } from './usePlayerState';
import type { ProgressUi } from './useProgressPaint';
import type { Streams } from './useStreams';

interface PlaybackDeps {
  player: PlayerState;
  syncDurationFromAudioRef: RefObject<() => void>;
  castState: CastState;
  lyricsState: LyricsState;
  library: LibraryState;
  langRef: RefObject<Language>;
  crossfadeEnabled: boolean;
  streams: Streams;
  account: Account;
  lyricsLoader: LyricsLoader;
  progressUi: ProgressUi;
}

export function usePlayback({
  player,
  syncDurationFromAudioRef,
  castState,
  lyricsState,
  library,
  langRef,
  crossfadeEnabled,
  streams,
  account,
  lyricsLoader,
  progressUi,
}: PlaybackDeps) {
  const { libAuthedRef } = library;
  const { handleLogin } = account;
  const { castBusyRef, castActiveRef, castStatusRef } = castState;
  const {
    setBuffering,
    loadGenRef,
    setIsPlaying,
    currentTrackIdRef,
    durationRef,
    setCurrentTrack,
    isPlayingRef,
    audio,
    trackSwitchingRef,
    audioDurationTrackIdRef,
    setDuration,
    progressRef,
    streamFailStreakRef,
    streamErrorRetryRef,
    autoFadePendingRef,
    queueIndexRef,
    queueRef,
    autoFadeTrackRef,
    forceBlendRef,
    volumeRef,
    playHistoryRef,
    setQueueIndex,
    loopModeRef,
  } = player;
  const { lyricsProviderRef, setLyricsProvider, lastHydrateKeyRef } = lyricsState;
  const { hydratePanels } = lyricsLoader;
  const { paintProgressUiRef } = progressUi;
  const {
    prefetchPausedUntilRef,
    foregroundResolvingRef,
    resolveStreamUrl,
    prefetchPendingRef,
    prefetchStreamRef,
  } = streams;

  const showStreamStuck = useCallback(
    async (L: Language, videoId: string | null, firstFail = false) => {
      const kind = await invoke<string | null>('stream_last_failure', { videoId }).catch(
        () => null
      );
      if (firstFail && !isDefiniteStreamFailure(kind)) {
        pushToast(translations[L].streamUnavailable, 'error');
        return;
      }
      const msg = streamStuckMessage(translations[L], kind, libAuthedRef.current);
      const askSignIn = streamStuckAsksSignIn(kind, libAuthedRef.current);
      pushToast(
        msg,
        'error',
        undefined,
        askSignIn
          ? { label: translations[L].signIn, labelKey: 'signIn', onClick: () => void handleLogin() }
          : undefined
      );
    },
    [libAuthedRef, handleLogin]
  );
  const playByIndexRef = useRef<(index: number, fadeSeconds?: number) => Promise<void>>(() =>
    Promise.resolve()
  );
  const extendRadioRef = useRef<() => Promise<number>>(() => Promise.resolve(0));

  const castTrack = useCallback(
    async (track: Track, startAt: number, autoPlay: boolean, gen: number) => {
      castBusyRef.current = true;
      setBuffering(true);
      try {
        await castLoad(track, startAt, autoPlay);
        if (gen === loadGenRef.current) setIsPlaying(autoPlay);
      } catch (e) {
        // nowszy utwór przejął telewizor albo sesja się kończy; komunikat da zakończenie sesji
        if (gen !== loadGenRef.current || !castActiveRef.current) return;
        setIsPlaying(false);
        setBuffering(false);
        const tr = translations[currentLang()];
        const device = castStatusRef.current?.device ?? '';
        pushToast(
          String(e) === 'not castable'
            ? tr.castNotCastable
            : castErrorText(String(e), device, tr.castLoadFailed, tr),
          'error'
        );
      } finally {
        if (gen === loadGenRef.current) castBusyRef.current = false;
      }
    },
    [castActiveRef, castBusyRef, castStatusRef, loadGenRef, setBuffering, setIsPlaying]
  );

  const loadTrack = useCallback(
    async (track: Track, autoPlay = true, fadeSeconds?: number, startAt = 0, adopt = false) => {
      const gen = ++loadGenRef.current;
      // ręczny wybór wygrywa z przejściem, które Rust właśnie zaczyna
      if (!adopt && isNativeAudio()) void invoke('zaudio_manual').catch(() => undefined);
      cancelRamps();
      const switchingTrack = currentTrackIdRef.current !== track.id;
      if (switchingTrack && startAt <= 0) startAt = episodeStart(track);
      currentTrackIdRef.current = track.id;
      void playLogSwitch(track, durationRef.current);
      setCurrentTrack(track);
      setBuffering(true);
      const stale = () => gen !== loadGenRef.current;
      const scheduleOutputCheck = (g: number) => {
        window.setTimeout(() => {
          if (g !== loadGenRef.current || !isPlayingRef.current) return;
          audio.ensureOutput(true);
        }, 1200);
      };

      trackSwitchingRef.current = true;
      if (switchingTrack) {
        if (lyricsProviderRef.current !== 'Auto') {
          lyricsProviderRef.current = 'Auto';
          setLyricsProvider('Auto');
        }
      }
      if (switchingTrack) {
        audioDurationTrackIdRef.current = null;
        const knownDuration = knownDurationSec(track);
        durationRef.current = knownDuration;
        setDuration(knownDuration);
        progressRef.current = startAt > 0 ? startAt : 0;
      }
      if (lastHydrateKeyRef.current.split('|')[0] !== track.id) hydratePanels(track);
      const knownDuration = knownDurationSec(track, switchingTrack ? 0 : durationRef.current);
      const paintKnown = (pos: number) => {
        const d = knownDurationSec(track, switchingTrack ? 0 : durationRef.current);
        durationRef.current = d;
        setDuration(d);
        paintProgressUiRef.current(pos, d);
      };
      if (switchingTrack || startAt > 0 || knownDuration > 0) {
        progressRef.current = startAt > 0 ? startAt : switchingTrack ? 0 : progressRef.current;
        paintKnown(progressRef.current);
      }
      if (castActiveRef.current) {
        trackSwitchingRef.current = false;
        audio.abortAll();
        await castTrack(track, startAt, autoPlay, gen);
        return;
      }
      if (adopt) {
        // silnik już gra ten utwór (przejście zrobił Rust), więc zostaje tylko stan okna
        trackSwitchingRef.current = false;
        setIsPlaying(true);
        setBuffering(false);
        streamFailStreakRef.current = 0;
        streamErrorRetryRef.current = null;
        autoFadePendingRef.current = false;
        syncDurationFromAudioRef.current();
        if (startAt > 0) audio.currentTime = startAt;
        return;
      }
      try {
        await loadTrackInner();
      } finally {
        if (!stale()) {
          trackSwitchingRef.current = false;
          syncDurationFromAudioRef.current();
        }
      }
      return;

      async function loadTrackInner() {
        const skipOnFail = () => {
          const L = currentLang();
          // po starcie bez autoodtwarzania i bez sieci zostajemy na utworze, żeby kolejka nie uciekła
          if (!autoPlay || !navigator.onLine) {
            setBuffering(false);
            setIsPlaying(false);
            void showStreamStuck(L, track.id, navigator.onLine);
            return;
          }
          prefetchPausedUntilRef.current = Date.now() + PREFETCH_PAUSE_AFTER_FAIL_MS;
          streamFailStreakRef.current += 1;
          const streak = streamFailStreakRef.current;
          const qi = queueIndexRef.current;
          const q = queueRef.current;
          if (streak >= 3) {
            void showStreamStuck(L, track.id);
            autoFadeTrackRef.current = null;
            window.setTimeout(() => {
              autoFadePendingRef.current = false;
            }, 8000);
            return;
          }
          void showStreamStuck(L, track.id, true);
          autoFadeTrackRef.current = null;
          if (autoFadePendingRef.current) {
            autoFadePendingRef.current = false;
            window.setTimeout(() => {
              if (loadGenRef.current !== gen) return;
              void playByIndexRef.current(qi);
            }, 700);
            return;
          }
          if (qi < q.length - 1) {
            window.setTimeout(() => {
              if (loadGenRef.current !== gen) return;
              void playByIndexRef.current(qi + 1);
            }, 700 * streak);
          } else {
            void extendRadioRef.current().then((added) => {
              if (added > 0 && loadGenRef.current === gen) void playByIndexRef.current(qi + 1);
            });
          }
        };

        const baseFade = fadeSeconds ?? Math.min(MANUAL_FADE_SECS, getCrossfadeSeconds());
        const fadeDur = audio.isCrossfading ? Math.min(0.55, baseFade) : baseFade;
        const forceBlend = forceBlendRef.current;
        forceBlendRef.current = false;
        const wantFade =
          (crossfadeEnabled || forceBlend) &&
          autoPlay &&
          audio.hasSource &&
          fadeDur > 0 &&
          startAt <= 0;

        if (!wantFade) {
          audio.abortAll();
          setIsPlaying(false);
          progressRef.current = startAt > 0 ? startAt : 0;
          paintKnown(progressRef.current);
        }

        try {
          foregroundResolvingRef.current = true;
          let streamUrl: string | null;
          try {
            streamUrl = await resolveStreamUrl(track);
          } finally {
            foregroundResolvingRef.current = false;
            window.setTimeout(() => {
              for (let k = 0; k < 3; k++) {
                const next = prefetchPendingRef.current.shift();
                if (!next) break;
                prefetchStreamRef.current?.(next);
              }
            }, 0);
          }
          if (stale()) return;
          if (!streamUrl) {
            try {
              streamUrl = await invoke<string | null>('resolve_alternate_stream', {
                videoId: track.id,
                query: `${track.title} ${track.artist}`,
                title: track.title,
                // teledysk bywa dłuższy od wersji audio o więcej niż 7 s, więc filtr długości odrzucałby dobre wydania
                duration: null,
                ageBypass: ageBypass.get(),
                candidates: await findOtherVersions(track, currentLang()),
              });
            } catch {
              streamUrl = null;
            }
            if (stale()) return;
          }
          if (!streamUrl) {
            audio.abortAll();
            audioDurationTrackIdRef.current = null;
            setIsPlaying(false);
            setBuffering(false);
            const kind = await invoke<string | null>('stream_last_failure', {
              videoId: track.id,
            }).catch(() => null);
            if (stale()) return;
            // limit albo „not a bot” dotyczy całego połączenia; przeskakiwanie kolejki tylko przedłużałoby blokadę
            if (kind === 'ratelimit' || kind === 'bot') {
              void showStreamStuck(currentLang(), track.id);
              return;
            }
            skipOnFail();
            return;
          }
          if (wantFade) {
            try {
              await audio.crossfadeTo(streamUrl, fadeDur);
              if (stale()) return;
              setIsPlaying(true);
              progressRef.current = 0;
              paintProgressUiRef.current(0);
              streamFailStreakRef.current = 0;
              streamErrorRetryRef.current = null;
              autoFadePendingRef.current = false;
              setBuffering(false);
              audio.releaseInactive();
              scheduleOutputCheck(gen);
              return;
            } catch (e) {
              if (stale()) return;
              // przejęte przez pauzę albo inny utwór: ratowanie twardym startem zagrałoby wbrew pauzie
              if (/superseded/.test(String(e))) {
                setBuffering(false);
                return;
              }
              audio.abortAll();
              progressRef.current = 0;
              paintKnown(0);
              streamUrl = await resolveStreamUrl(track, true);
              if (stale() || !streamUrl) {
                setBuffering(false);
                if (!streamUrl) skipOnFail();
                return;
              }
            }
          }
          if (stale()) return;
          audio.src = streamUrl;
          audio.volume = volumeRef.current;
          audio.releaseInactive();
          if (startAt > 0) {
            audio.currentTime = startAt;
            progressRef.current = startAt;
            paintProgressUiRef.current(startAt);
          }
          if (autoPlay) {
            try {
              await audio.play();
              if (stale()) return;
              setIsPlaying(true);
              scheduleOutputCheck(gen);
              streamFailStreakRef.current = 0;
              streamErrorRetryRef.current = null;
              autoFadePendingRef.current = false;
              setBuffering(false);
              return;
            } catch {
              audio.load();
              const ready = await audio.waitReady(5000);
              if (stale()) return;
              if (!ready) {
                const fresh = await resolveStreamUrl(track, true);
                if (fresh && gen === loadGenRef.current) {
                  audio.src = fresh;
                  audio.volume = volumeRef.current;
                  const played = await audio.play().then(
                    () => true,
                    () => false
                  );
                  if (played) {
                    if (stale()) return;
                    setIsPlaying(true);
                    streamFailStreakRef.current = 0;
                    streamErrorRetryRef.current = null;
                    autoFadePendingRef.current = false;
                    setBuffering(false);
                    return;
                  }
                }
                setIsPlaying(false);
                setBuffering(false);
                skipOnFail();
                return;
              }
              if (autoPlay) {
                await audio.play();
                if (stale()) return;
                setIsPlaying(true);
              }
            }
          }
          streamFailStreakRef.current = 0;
          streamErrorRetryRef.current = null;
          autoFadePendingRef.current = false;
          setBuffering(false);
        } catch {
          if (stale()) return;
          setIsPlaying(false);
          setBuffering(false);
          skipOnFail();
        }
      }
    },
    [
      loadGenRef,
      currentTrackIdRef,
      durationRef,
      setCurrentTrack,
      setBuffering,
      trackSwitchingRef,
      lastHydrateKeyRef,
      hydratePanels,
      castActiveRef,
      isPlayingRef,
      audio,
      lyricsProviderRef,
      setLyricsProvider,
      audioDurationTrackIdRef,
      setDuration,
      progressRef,
      paintProgressUiRef,
      castTrack,
      setIsPlaying,
      streamFailStreakRef,
      streamErrorRetryRef,
      autoFadePendingRef,
      forceBlendRef,
      crossfadeEnabled,
      queueIndexRef,
      queueRef,
      showStreamStuck,
      autoFadeTrackRef,
      volumeRef,
      resolveStreamUrl,
      foregroundResolvingRef,
      prefetchPausedUntilRef,
      prefetchPendingRef,
      prefetchStreamRef,
      syncDurationFromAudioRef,
    ]
  );

  const playByIndex = useCallback(
    async (
      index: number,
      fadeSeconds?: number,
      recordHistory = true,
      startAt = 0,
      autoPlay = true
    ) => {
      const q = queueRef.current;
      if (index < 0 || index >= q.length) return;
      const nextTrack = q[index];
      const manualFade =
        fadeSeconds ??
        (crossfadeEnabled ? Math.min(MANUAL_FADE_SECS, getCrossfadeSeconds()) : undefined);
      if (fadeSeconds === undefined) {
        autoFadePendingRef.current = false;
        autoFadeTrackRef.current = currentTrackIdRef.current;
        forceBlendRef.current = false;
      }
      if (recordHistory) {
        playHistoryRef.current = pushPlayHistory(playHistoryRef.current, currentTrackIdRef.current);
      }
      queueIndexRef.current = index;
      setQueueIndex(index);
      await loadTrack(nextTrack, autoPlay, manualFade, startAt);
    },
    [
      queueRef,
      crossfadeEnabled,
      queueIndexRef,
      setQueueIndex,
      loadTrack,
      autoFadePendingRef,
      autoFadeTrackRef,
      currentTrackIdRef,
      forceBlendRef,
      playHistoryRef,
    ]
  );
  playByIndexRef.current = playByIndex;

  const adoptByIndex = useCallback(
    (index: number, track: Track) => {
      let i = index;
      const q = queueRef.current;
      // plan w Ruście mógł być sprzed zmiany kolejki; szukamy utworu po id w pobliżu
      if (q[i]?.id !== track.id) {
        const near = q.findIndex((t, k) => t.id === track.id && Math.abs(k - index) <= 200);
        if (near < 0) return;
        i = near;
      }
      if (i === queueIndexRef.current && currentTrackIdRef.current === track.id) {
        // Rust zapętlił utwór przenikaniem w samego siebie, więc zdarzenie ended nie przyszło
        if (loopModeRef.current !== 'off') playLogRepeat();
        return;
      }
      playHistoryRef.current = pushPlayHistory(playHistoryRef.current, currentTrackIdRef.current);
      queueIndexRef.current = i;
      setQueueIndex(i);
      void loadTrack(q[i], true, undefined, 0, true);
    },
    [
      queueRef,
      queueIndexRef,
      currentTrackIdRef,
      playHistoryRef,
      setQueueIndex,
      loadTrack,
      loopModeRef,
    ]
  );
  const adoptByIndexRef = useLatest(adoptByIndex);

  useEffect(() => {
    if (!isNativeAudio()) return;
    const advanced = listen<{ index: number; track: Track }>('zaudio-advanced', (e) => {
      if (e.payload?.track?.id) adoptByIndexRef.current(e.payload.index, e.payload.track);
    });
    // Rust nie dostał adresu; okno spróbuje innych wydań utworu i pominie go dopiero po nich
    const failed = listen<{ index: number; id: string }>('zaudio-advance-failed', (e) => {
      const q = queueRef.current;
      const i =
        q[e.payload.index]?.id === e.payload.id
          ? e.payload.index
          : q.findIndex((t) => t.id === e.payload.id);
      if (i >= 0) void playByIndexRef.current(i);
    });
    const output = listen<ExclusiveNote>('zaudio-output', (e) => {
      pushToast(exclusiveNote(translations[langRef.current], e.payload), 'info');
    });
    return () => {
      void advanced.then((off) => off());
      void failed.then((off) => off());
      void output.then((off) => off());
    };
  }, [adoptByIndexRef, queueRef, langRef]);

  return { showStreamStuck, playByIndexRef, extendRadioRef, loadTrack, playByIndex };
}

export type Playback = ReturnType<typeof usePlayback>;
