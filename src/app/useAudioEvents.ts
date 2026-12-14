import { type RefObject, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { ageBypass, findOtherVersions, getLyrics } from '../api/youtube';
import { isNativeAudio } from '../audio/engine';
import { PREFETCH_PAUSE_AFTER_FAIL_MS, UI_PROGRESS_MS } from '../constants/playback';
import { currentLang, type Language } from '../i18n';
import { getActiveLyricIndex, setActiveLyricLine } from '../lyrics/active';
import { pluginManager } from '../plugins';
import { getAbLoop } from '../plugins/abLoop';
import {
  GAPLESS_LEAD_SECS,
  GAPLESS_PREROLL_SECS,
  gaplessAlbums,
  getCrossfadeSeconds,
  otherAlbum,
  planAutoTransition,
} from '../plugins/crossfade';
import { broadcastRoom, getRoomCode, isRoomHost } from '../plugins/listeningRoom';
import { pushLyricsOverlay } from '../plugins/lyricsOverlay';
import { sleepHolds, sleepStopsHere } from '../plugins/sleepTimer';
import { sponsorBlockJump } from '../plugins/sponsorBlock';
import { barDurationForTrack, formatTime } from '../utils/playback';
import { playLogRepeat, playLogTick } from '../utils/playLog';
import type { AutoplayRadio } from './useAutoplayRadio';
import type { CastState } from './useCastState';
import type { LyricsState } from './useLyricsState';
import type { Navigation } from './useNavigation';
import type { Playback } from './usePlayback';
import type { PlayerState } from './usePlayerState';
import type { ProgressUi } from './useProgressPaint';
import type { SeekControls } from './useSeek';
import type { Streams } from './useStreams';
import type { Transport } from './useTransport';

interface AudioEventsDeps {
  seek: SeekControls;
  player: PlayerState;
  syncDurationFromAudioRef: RefObject<() => void>;
  lastRoomPushRef: RefObject<number>;
  castState: CastState;
  lyricsState: LyricsState;
  langRef: RefObject<Language>;
  crossfadeEnabledRef: RefObject<boolean>;
  streams: Streams;
  nav: Navigation;
  progressUi: ProgressUi;
  playback: Playback;
  autoplay: AutoplayRadio;
  transport: Transport;
}

export function useAudioEvents({
  seek,
  player,
  syncDurationFromAudioRef,
  lastRoomPushRef,
  castState,
  lyricsState,
  langRef,
  crossfadeEnabledRef,
  streams,
  nav,
  progressUi,
  playback,
  autoplay,
  transport,
}: AudioEventsDeps) {
  const { seekTo } = seek;
  const {
    currentTrackIdRef,
    trackSwitchingRef,
    audio,
    audioDurationTrackIdRef,
    durationRef,
    setDuration,
    progressRef,
    isPlayingRef,
    loopModeRef,
    queueIndexRef,
    queueRef,
    prerollForRef,
    playingAlbumRef,
    autoFadeTrackRef,
    lastAutoFadeAtRef,
    autoFadePendingRef,
    forceBlendRef,
    duration,
    setQueue,
    loopMode,
    queueIndex,
    queue,
    setIsPlaying,
    setBuffering,
    streamFailStreakRef,
    streamAltTriedRef,
    volumeRef,
    streamErrorRetryRef,
  } = player;
  const { paintProgressUi, progressScrubRef, showRemainingRef, durationTimeElRef } = progressUi;
  const {
    lyricsRef,
    lyricsSyncOffsetRef,
    activeLyricLineRef,
    overlayPluginsOnRef,
    overlayMetaRef,
    secondScreenLyricsRef,
    lyricsAtRef,
    lyricsProviderRef,
  } = lyricsState;
  const { activeTabRef } = nav;
  const { radioForRef, extendQueueWithRadio, tailRef } = autoplay;
  const { resolveStreamUrlRef, prefetchPausedUntilRef, resolveStreamUrl } = streams;
  const { playByIndex, playByIndexRef, showStreamStuck, extendRadioRef } = playback;
  const { playNext } = transport;
  const { castActiveRef } = castState;

  useEffect(() => {
    let lastUiAt = 0;
    const syncDurationFromAudio = () => {
      const id = currentTrackIdRef.current;
      if (!id || trackSwitchingRef.current || !audio.hasSource) return;
      const ad = audio.duration;
      if (!Number.isFinite(ad) || ad <= 0) return;
      audioDurationTrackIdRef.current = id;
      const d = barDurationForTrack(durationRef.current, ad, true);
      if (d > 0 && Math.abs(d - durationRef.current) > 0.25) {
        durationRef.current = d;
        setDuration(d);
        paintProgressUi(progressRef.current, d);
      } else if (d > 0) {
        durationRef.current = d;
      }
    };
    syncDurationFromAudioRef.current = syncDurationFromAudio;
    const syncLyricsAt = (t: number) => {
      const synced = lyricsRef.current?.synced;
      const lyricIdx = synced?.length
        ? getActiveLyricIndex(synced, t, lyricsSyncOffsetRef.current)
        : -1;
      const lineChanged = lyricIdx !== activeLyricLineRef.current;
      if (lineChanged) {
        activeLyricLineRef.current = lyricIdx;
        if (
          !document.hidden &&
          (activeTabRef.current === 'player' || overlayPluginsOnRef.current)
        ) {
          setActiveLyricLine(lyricIdx);
        }
      }

      if (overlayPluginsOnRef.current && (lineChanged || document.hidden)) {
        const lyr = lyricsRef.current;
        const m = overlayMetaRef.current;
        void pushLyricsOverlay(
          {
            title: m.title,
            artist: m.artist,
            coverUrl: m.coverUrl,
            trackId: m.trackId,
            progress: t,
            rate: audio.playbackRate,
            activeLyricIndex: lyricIdx,
            isPlaying: isPlayingRef.current,
            synced: lyr?.synced,
            text: lyr?.text,
          },
          { secondScreen: secondScreenLyricsRef.current }
        );
      }
    };
    lyricsAtRef.current = syncLyricsAt;
    const onTimeUpdate = () => {
      if (trackSwitchingRef.current) return;
      const t = audio.currentTime;
      if (audioDurationTrackIdRef.current !== currentTrackIdRef.current) syncDurationFromAudio();
      const trusted = audioDurationTrackIdRef.current === currentTrackIdRef.current;
      const d = barDurationForTrack(durationRef.current, audio.duration, trusted);
      progressRef.current = t;
      if (d > 0) durationRef.current = d;
      playLogTick(currentTrackIdRef.current ?? '', t, !audio.paused, trusted ? d : 0);
      syncLyricsAt(t);

      const nearId = currentTrackIdRef.current;
      if (nearId && d > 0 && isPlayingRef.current && loopModeRef.current !== 'one') {
        const left = d - t;
        const cfsNow = getCrossfadeSeconds();
        if (
          left <= cfsNow + 30 &&
          radioForRef.current !== nearId &&
          loopModeRef.current !== 'all' &&
          queueIndexRef.current >= queueRef.current.length - 1 &&
          // i tak stajemy po tym utworze, a radio odsunęłoby koniec kolejki
          !sleepHolds(true)
        ) {
          radioForRef.current = nearId;
          void extendQueueWithRadio();
        }
        // silnik natywny sam mierzy koniec utworu przed przejściem; drugie pobranie końca tylko dubluje ruch
        if (
          !isNativeAudio() &&
          crossfadeEnabledRef.current &&
          left <= cfsNow + 25 &&
          tailRef.current?.id !== nearId
        ) {
          tailRef.current = { id: nearId, end: null };
          const src = audio.src;
          if (src) {
            void invoke<number | null>('zaudio_tail', { url: src, d })
              .catch(() => null)
              .then((end) => {
                if (tailRef.current?.id === nearId) tailRef.current = { id: nearId, end };
              });
          }
        }
      }

      // przejścia silnika natywnego prowadzi Rust (zaudio-advanced); tu zostaje tylko tekst następnego utworu
      if (isNativeAudio() && d > 0 && isPlayingRef.current) {
        const trackId = currentTrackIdRef.current;
        const q = queueRef.current;
        const qi = queueIndexRef.current;
        const ni = qi < q.length - 1 ? qi + 1 : loopModeRef.current === 'all' ? 0 : -1;
        const next = ni >= 0 && ni !== qi ? q[ni] : null;
        if (trackId && next && prerollForRef.current !== trackId && d - t <= GAPLESS_PREROLL_SECS) {
          prerollForRef.current = trackId;
          if (next.durationSec) {
            void getLyrics(next, langRef.current, lyricsProviderRef.current).catch(() => null);
          }
        }
      } else if (
        (crossfadeEnabledRef.current || playingAlbumRef.current || gaplessAlbums.get()) &&
        !audio.isCrossfading &&
        loopModeRef.current !== 'one' &&
        // pętla A-B przy końcu utworu nie może zostać przerwana przez przejście do następnego
        !getAbLoop().active &&
        !sleepHolds(queueIndexRef.current >= queueRef.current.length - 1) &&
        d > 0 &&
        isPlayingRef.current
      ) {
        const cfs = getCrossfadeSeconds();
        const q = queueRef.current;
        const qi = queueIndexRef.current;
        const trackId = currentTrackIdRef.current;
        // bez crossfade zszywa każde przejście; z nim tylko album, a dopięte po nim radio dostaje crossfade
        const gapless =
          gaplessAlbums.get() &&
          (!crossfadeEnabledRef.current ||
            (playingAlbumRef.current && !otherAlbum(q[qi], q[qi < q.length - 1 ? qi + 1 : 0])));
        const tail = tailRef.current;
        const end =
          !gapless && tail && tail.id === trackId && tail.end && tail.end > 0
            ? Math.min(d, tail.end)
            : d;
        const remaining = end - t;
        const plan = planAutoTransition({
          crossfadeOn: crossfadeEnabledRef.current,
          crossfadeSecs: cfs,
          gapless,
          remaining,
        });
        const early = gapless || !crossfadeEnabledRef.current;
        if (
          (gapless || crossfadeEnabledRef.current) &&
          trackId &&
          prerollForRef.current !== trackId &&
          remaining <= (early ? GAPLESS_PREROLL_SECS : cfs + 8) &&
          remaining > (early ? GAPLESS_LEAD_SECS : cfs)
        ) {
          const ni = qi < q.length - 1 ? qi + 1 : loopModeRef.current === 'all' ? 0 : -1;
          const next = ni >= 0 && ni !== qi ? q[ni] : null;
          if (next) {
            prerollForRef.current = trackId;
            void resolveStreamUrlRef.current(next).then((u) => {
              if (u && currentTrackIdRef.current === trackId) audio.preroll(u);
            });
            // tekst i tak pobierze się przy zmianie utworu; bez długości dopasowanie byłoby gorsze niż później
            if (next.durationSec) {
              void getLyrics(next, langRef.current, lyricsProviderRef.current).catch(() => null);
            }
          }
        }
        if (plan && trackId && autoFadeTrackRef.current !== trackId) {
          const spacing = gapless ? 1500 : Math.max(cfs * 1000 + 2000, 5000);
          if (Date.now() - lastAutoFadeAtRef.current >= spacing) {
            let nextIndex = -1;
            if (qi < q.length - 1) nextIndex = qi + 1;
            else if (loopModeRef.current === 'all' && q.length > 1) nextIndex = 0;
            if (nextIndex >= 0) {
              autoFadeTrackRef.current = trackId;
              autoFadePendingRef.current = true;
              lastAutoFadeAtRef.current = Date.now();
              forceBlendRef.current = gapless;
              void playByIndex(nextIndex, plan.fade).catch(() => {
                autoFadePendingRef.current = false;
              });
            }
          }
        }
      }

      if (progressScrubRef.current) return;

      // pętla A-B wygrywa, bo fragment wybrał człowiek; gość pokoju dostaje skok od gospodarza
      if (
        pluginManager.isEnabled('sponsorblock') &&
        isPlayingRef.current &&
        !getAbLoop().active &&
        !(pluginManager.isEnabled('listening-room') && getRoomCode() && !isRoomHost())
      ) {
        const jump = sponsorBlockJump(currentTrackIdRef.current ?? '', t, trusted ? d : 0);
        if (jump != null) {
          seekTo(jump);
          return;
        }
      }

      if (pluginManager.isEnabled('listening-room') && isRoomHost() && currentTrackIdRef.current) {
        const roomNow = Date.now();
        if (roomNow - lastRoomPushRef.current >= 5000) {
          lastRoomPushRef.current = roomNow;
          const m = overlayMetaRef.current;
          void broadcastRoom({
            trackId: currentTrackIdRef.current,
            title: m.title,
            artist: m.artist,
            coverUrl: m.coverUrl,
            position: t,
            isPlaying: isPlayingRef.current,
            hostId: getRoomCode(),
          });
        }
      }

      const now = performance.now();
      if (now - lastUiAt < UI_PROGRESS_MS) return;
      lastUiAt = now;
      paintProgressUi(t, d);
      pluginManager.notifyProgress(t, d);
      if (d > 0 && Math.abs(d - duration.get()) > 0.25) {
        setDuration(d);
        const idx = queueIndexRef.current;
        const cur = queueRef.current[idx];
        if (
          cur &&
          cur.id === currentTrackIdRef.current &&
          Math.abs((cur.durationSec || 0) - d) > 0.5
        ) {
          const next = queueRef.current.slice();
          next[idx] = { ...cur, durationSec: d };
          queueRef.current = next;
          setQueue(next);
        }
        if (showRemainingRef.current) {
          durationTimeElRef.current?.replaceChildren(
            document.createTextNode(`-${formatTime(Math.max(0, d - t))}`)
          );
        } else {
          durationTimeElRef.current?.replaceChildren(document.createTextNode(formatTime(d)));
        }
      }
    };
    const onEnded = () => {
      // stara ścieżka kończy się w trakcie ręcznego przełączania; bez tego przeskoczylibyśmy o dwa utwory
      if (trackSwitchingRef.current) return;
      if (audio.isCrossfading) return;
      if (autoFadePendingRef.current) {
        autoFadePendingRef.current = false;
        return;
      }
      // Rust stanął tu sam z tego samego powodu, więc okno tylko zdejmuje wybór i gasi przycisk
      if (sleepStopsHere(loopMode === 'one' || queueIndex >= queue.length - 1)) {
        setIsPlaying(false);
        return;
      }
      // natywny silnik powtarza utwór sam, więc advance() dla „jeden utwór” biegnie tylko awaryjnie
      if (loopMode === 'one') playLogRepeat();
      const advance = () => {
        if (loopMode === 'one') {
          audio.currentTime = 0;
          audio.play().catch(() => setIsPlaying(false));
          return;
        }
        if (queueIndex < queue.length - 1) playNext(true);
        else if (loopMode === 'all' && queue.length > 0) void playByIndex(0);
        else if (queue.length > 0) {
          const at = queueRef.current.length;
          const idx = queueIndexRef.current;
          void extendQueueWithRadio().then((added) => {
            if (added > 0 && queueIndexRef.current === idx) void playByIndexRef.current(at);
            else if (added === 0) setIsPlaying(false);
          });
        } else setIsPlaying(false);
      };
      // powtórkę i następny utwór zaczyna Rust; okno dokłada radio na końcu kolejki,
      // a gdy Rust miał nieaktualny plan i stoi, po chwili kończy przejście samo
      if (isNativeAudio() && (loopMode !== 'off' || queueIndex < queue.length - 1)) {
        const id = currentTrackIdRef.current;
        window.setTimeout(() => {
          if (
            currentTrackIdRef.current === id &&
            !isPlayingRef.current &&
            !trackSwitchingRef.current
          )
            advance();
        }, 2500);
        return;
      }
      advance();
    };
    // silnik lokalny zatrzymany na czas przesyłania; stan przycisku podaje telewizor
    const onPlay = () => {
      if (!castActiveRef.current) setIsPlaying(true);
    };
    let startTicker = 0;
    const onPlaying = () => {
      setIsPlaying(true);
      setBuffering(false);
      window.clearInterval(startTicker);
      const until = performance.now() + 1000;
      const tick = () => {
        if (performance.now() > until) window.clearInterval(startTicker);
        if (trackSwitchingRef.current) return;
        lastUiAt = 0;
        onTimeUpdate();
      };
      tick();
      startTicker = window.setInterval(tick, 100);
    };
    // spauzowany zastój nie dostanie już canplay, a kręcący się wskaźnik rysowałby klatki bez końca
    const onPause = () => {
      if (castActiveRef.current) return;
      setIsPlaying(false);
      setBuffering(false);
    };
    const onWaiting = () => setBuffering(true);
    const onCanPlay = () => setBuffering(false);
    const onDurationReady = () => {
      if (trackSwitchingRef.current) return;
      syncDurationFromAudio();
    };
    const onError = () => {
      // błąd startu obsługuje catch w loadTrack; dwie ścieżki naraz ścigałyby się o audio.src
      if (!audio.hasSource || trackSwitchingRef.current) return;
      const id = currentTrackIdRef.current;
      const resumeAt = progressRef.current;
      // silnik po błędzie sam się pauzuje, więc o tym, czy grało, mówi tylko stan sprzed zdarzenia
      const wasPlaying = isPlayingRef.current;
      // nasłuch zostaje, gdy odświeżony adres nie dojdzie do metadanych; nie może przewinąć następnego utworu
      const restore = () => {
        audio.removeEventListener('loadedmetadata', restore);
        if (currentTrackIdRef.current !== id) return;
        if (resumeAt > 0.4 && Number.isFinite(audio.duration) && audio.duration > 0) {
          audio.currentTime = Math.min(resumeAt, Math.max(0, audio.duration - 0.25));
        }
      };
      const skipAhead = () => {
        setIsPlaying(false);
        setBuffering(false);
        if (!navigator.onLine) {
          void showStreamStuck(currentLang(), id);
          return;
        }
        const qi = queueIndexRef.current;
        const q = queueRef.current;
        prefetchPausedUntilRef.current = Date.now() + PREFETCH_PAUSE_AFTER_FAIL_MS;
        streamFailStreakRef.current += 1;
        if (streamFailStreakRef.current >= 3) {
          const L = currentLang();
          void showStreamStuck(L, id);
          return;
        }
        if (qi < q.length - 1) {
          window.setTimeout(() => {
            if (currentTrackIdRef.current !== id) return;
            void playByIndexRef.current(qi + 1);
          }, 1200 * streamFailStreakRef.current);
        } else {
          void extendRadioRef.current().then((added) => {
            if (added > 0 && currentTrackIdRef.current === id) void playByIndexRef.current(qi + 1);
          });
        }
      };
      const tryAlternate = async (): Promise<boolean> => {
        if (!id || streamAltTriedRef.current === id) return false;
        streamAltTriedRef.current = id;
        const tr = queueRef.current[queueIndexRef.current];
        if (!tr || tr.id !== id) return false;
        const dur = Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : null;
        try {
          const alt = await invoke<string | null>('resolve_alternate_stream', {
            videoId: id,
            query: `${tr.title} ${tr.artist}`,
            title: tr.title,
            duration: dur,
            ageBypass: ageBypass.get(),
            candidates: await findOtherVersions(tr, currentLang()),
          });
          if (!alt || currentTrackIdRef.current !== id) return false;
          audio.src = alt;
          audio.volume = volumeRef.current;
          await audio.play();
          return true;
        } catch {
          return false;
        }
      };
      const giveUp = () => {
        audio.removeEventListener('loadedmetadata', restore);
        // wstrzymany utwór, np. przywrócony po starcie, zostaje: błąd nie może sam włączyć muzyki
        if (!wasPlaying) {
          setBuffering(false);
          void showStreamStuck(currentLang(), id, navigator.onLine);
          return;
        }
        void tryAlternate().then((ok) => {
          if (!ok) skipAhead();
        });
      };
      if (!id || streamErrorRetryRef.current === id) {
        giveUp();
        return;
      }
      streamErrorRetryRef.current = id;
      void resolveStreamUrl({ id }, true).then((url) => {
        if (!url || currentTrackIdRef.current !== id) {
          if (currentTrackIdRef.current === id) giveUp();
          return;
        }
        audio.src = url;
        audio.volume = volumeRef.current;
        audio.addEventListener('loadedmetadata', restore);
        if (wasPlaying) audio.play().catch(() => giveUp());
      });
    };

    audio.addEventListener('timeupdate', onTimeUpdate);
    audio.addEventListener('ended', onEnded);
    audio.addEventListener('play', onPlay);
    audio.addEventListener('playing', onPlaying);
    audio.addEventListener('pause', onPause);
    audio.addEventListener('waiting', onWaiting);
    audio.addEventListener('canplay', onCanPlay);
    audio.addEventListener('loadedmetadata', onDurationReady);
    audio.addEventListener('durationchange', onDurationReady);
    audio.addEventListener('error', onError);

    return () => {
      audio.removeEventListener('timeupdate', onTimeUpdate);
      audio.removeEventListener('ended', onEnded);
      audio.removeEventListener('play', onPlay);
      audio.removeEventListener('playing', onPlaying);
      window.clearInterval(startTicker);
      audio.removeEventListener('pause', onPause);
      audio.removeEventListener('waiting', onWaiting);
      audio.removeEventListener('canplay', onCanPlay);
      audio.removeEventListener('loadedmetadata', onDurationReady);
      audio.removeEventListener('durationchange', onDurationReady);
      audio.removeEventListener('error', onError);
    };
  }, [
    audio,
    castActiveRef,
    queueIndex,
    queue.length,
    playNext,
    playByIndex,
    langRef,
    loopMode,
    duration,
    paintProgressUi,
    resolveStreamUrl,
    extendQueueWithRadio,
    showStreamStuck,
    activeTabRef,
    crossfadeEnabledRef,
    currentTrackIdRef,
    durationRef,
    isPlayingRef,
    loopModeRef,
    lyricsRef,
    queueIndexRef,
    queueRef,
    resolveStreamUrlRef,
    showRemainingRef,
    volumeRef,
    seekTo,
    lyricsAtRef,
    lyricsSyncOffsetRef,
    activeLyricLineRef,
    overlayPluginsOnRef,
    overlayMetaRef,
    secondScreenLyricsRef,
    lyricsProviderRef,
    trackSwitchingRef,
    audioDurationTrackIdRef,
    setDuration,
    progressRef,
    playingAlbumRef,
    prerollForRef,
    autoFadeTrackRef,
    lastAutoFadeAtRef,
    autoFadePendingRef,
    forceBlendRef,
    setQueue,
    setIsPlaying,
    setBuffering,
    streamErrorRetryRef,
    streamFailStreakRef,
    streamAltTriedRef,
    durationTimeElRef,
    progressScrubRef,
    prefetchPausedUntilRef,
    extendRadioRef,
    playByIndexRef,
    radioForRef,
    tailRef,
    lastRoomPushRef,
    syncDurationFromAudioRef,
  ]);
}
