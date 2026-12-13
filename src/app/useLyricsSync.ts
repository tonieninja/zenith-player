import { type RefObject, useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import { MINI_PLAYER_SYNC_MS } from '../constants/playback';
import { getActiveLyricIndex, secondsUntilLyricChange, setActiveLyricLine } from '../lyrics/active';
import {
  getLyricsSyncOffset,
  OVERLAY_SETTINGS_EVENT,
  pushLyricsOverlay,
  setMiniLyricsTarget,
} from '../plugins/lyricsOverlay';
import { pushMiniPlayerState } from '../plugins/miniPlayer';
import { trackCover } from '../utils/covers';
import type { CastState } from './useCastState';
import type { LyricsState } from './useLyricsState';
import type { Navigation } from './useNavigation';
import type { PlayerState } from './usePlayerState';
import type { PluginStatesBag } from './usePluginStates';

interface LyricsSyncDeps {
  nav: Navigation;
  plugins: PluginStatesBag;
  player: PlayerState;
  lyricsState: LyricsState;
  castState: CastState;
  miniLyricsActive: boolean;
  isSaved: boolean;
  isSavedRef: RefObject<boolean>;
}

export function useLyricsSync({
  nav,
  plugins,
  player,
  lyricsState,
  castState,
  miniLyricsActive,
  isSaved,
  isSavedRef,
}: LyricsSyncDeps) {
  const { activeTab, activeTabRef } = nav;
  const { pluginStates } = plugins;
  const { currentTrack, progressRef, isPlayingRef, durationRef, currentTrackIdRef, audio } = player;
  const isPlaying = player.playing.useValue();
  const {
    lyrics,
    overlayPluginsOnRef,
    secondScreenLyricsRef,
    activeLyricLineRef,
    lyricsSyncOffsetRef,
    overlayMetaRef,
    lyricsRef,
  } = lyricsState;
  const { playbackTime, playbackRunning, castPlayer } = castState;
  useEffect(() => {
    const idx = getActiveLyricIndex(
      lyrics?.synced,
      progressRef.current,
      lyricsSyncOffsetRef.current
    );
    activeLyricLineRef.current = idx;
    if (activeTabRef.current === 'player') {
      setActiveLyricLine(idx);
    }
  }, [lyrics, activeTabRef, progressRef, lyricsSyncOffsetRef, activeLyricLineRef]);

  useEffect(() => {
    const onSyncOffset = () => {
      lyricsSyncOffsetRef.current = getLyricsSyncOffset(currentTrackIdRef.current);
      const synced = lyricsRef.current?.synced;
      const t = progressRef.current;
      const idx = synced?.length ? getActiveLyricIndex(synced, t, lyricsSyncOffsetRef.current) : -1;
      activeLyricLineRef.current = idx;
      setActiveLyricLine(idx);
      if (!overlayPluginsOnRef.current) return;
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
          activeLyricIndex: idx,
          isPlaying: isPlayingRef.current,
          synced: lyr?.synced,
          text: lyr?.text,
        },
        { secondScreen: secondScreenLyricsRef.current, force: true }
      );
    };
    window.addEventListener('zenith-lyrics-sync-changed', onSyncOffset);
    return () => window.removeEventListener('zenith-lyrics-sync-changed', onSyncOffset);
  }, [
    activeLyricLineRef,
    audio,
    currentTrackIdRef,
    isPlayingRef,
    lyricsRef,
    lyricsSyncOffsetRef,
    overlayMetaRef,
    overlayPluginsOnRef,
    progressRef,
    secondScreenLyricsRef,
  ]);

  useEffect(() => {
    if (!isPlaying || !lyrics?.synced?.length) return;
    let raf = 0;
    let lastOverlayAt = 0;
    const tick = () => {
      const t = playbackTime();
      const synced = lyricsRef.current?.synced;
      const idx = synced?.length ? getActiveLyricIndex(synced, t, lyricsSyncOffsetRef.current) : -1;
      if (idx !== activeLyricLineRef.current) {
        activeLyricLineRef.current = idx;
        if (
          !document.hidden &&
          (activeTabRef.current === 'player' || overlayPluginsOnRef.current)
        ) {
          setActiveLyricLine(idx);
        }
        if (overlayPluginsOnRef.current) {
          lastOverlayAt = Date.now();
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
              activeLyricIndex: idx,
              isPlaying: true,
              synced: lyr?.synced,
              text: lyr?.text,
            },
            { secondScreen: secondScreenLyricsRef.current }
          );
        }
      } else if (overlayPluginsOnRef.current && Date.now() - lastOverlayAt > 2200) {
        lastOverlayAt = Date.now();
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
            activeLyricIndex: idx,
            isPlaying: true,
            synced: lyr?.synced,
            text: lyr?.text,
          },
          { secondScreen: secondScreenLyricsRef.current }
        );
      }
      schedule();
    };
    let timer = 0;
    const schedule = () => {
      const visible =
        !document.hidden && (activeTabRef.current === 'player' || overlayPluginsOnRef.current);
      // linię i nakładki prowadzi wtedy timeupdate; powrót budzi visibilitychange albo zmiana karty (activeTab)
      if (!visible) return;
      const rate = audio.playbackRate > 0 ? audio.playbackRate : 1;
      const wait =
        (secondsUntilLyricChange(
          lyricsRef.current?.synced,
          playbackTime(),
          activeLyricLineRef.current,
          lyricsSyncOffsetRef.current
        ) /
          rate) *
          1000 -
        40;
      if (wait > 8) timer = window.setTimeout(tick, Math.min(wait, 250));
      else raf = requestAnimationFrame(tick);
    };
    const kick = () => {
      cancelAnimationFrame(raf);
      window.clearTimeout(timer);
      tick();
    };
    const onVisible = () => {
      if (!document.hidden) kick();
    };
    audio.addEventListener('seeked', kick);
    audio.addEventListener('ratechange', kick);
    document.addEventListener('visibilitychange', onVisible);
    schedule();
    return () => {
      audio.removeEventListener('seeked', kick);
      audio.removeEventListener('ratechange', kick);
      document.removeEventListener('visibilitychange', onVisible);
      cancelAnimationFrame(raf);
      window.clearTimeout(timer);
    };
  }, [
    isPlaying,
    lyrics,
    audio,
    activeTabRef,
    lyricsRef,
    activeTab,
    playbackTime,
    lyricsSyncOffsetRef,
    activeLyricLineRef,
    overlayPluginsOnRef,
    overlayMetaRef,
    secondScreenLyricsRef,
  ]);

  useEffect(() => {
    setMiniLyricsTarget(miniLyricsActive);
    const overlayOn =
      pluginStates['lyrics-overlay'] || pluginStates['second-screen-lyrics'] || miniLyricsActive;
    if (!overlayOn || !currentTrack?.id) return;
    const m = overlayMetaRef.current;
    const lyr = lyricsRef.current;
    pushLyricsOverlay(
      {
        title: m.title,
        artist: m.artist,
        coverUrl: m.coverUrl,
        trackId: m.trackId,
        progress: progressRef.current,
        activeLyricIndex: activeLyricLineRef.current,
        isPlaying,
        synced: lyr?.synced,
        text: lyr?.text,
      },
      { secondScreen: secondScreenLyricsRef.current, force: true }
    );
  }, [
    isPlaying,
    pluginStates,
    currentTrack?.id,
    lyricsRef,
    miniLyricsActive,
    overlayMetaRef,
    progressRef,
    activeLyricLineRef,
    secondScreenLyricsRef,
  ]);

  useEffect(() => {
    if (!currentTrack) return;
    const meta = overlayMetaRef.current;
    const syncedLen = lyrics?.synced?.length ?? 0;
    const textLen = lyrics?.text?.length ?? 0;
    const provider = lyrics?.provider ?? '';
    // podmiana źródła przy tej samej liczbie linii też musi od razu trafić do nakładki i drugiego ekranu
    const changed =
      meta.trackId !== currentTrack.id ||
      meta.syncedLen !== syncedLen ||
      meta.textLen !== textLen ||
      meta.provider !== provider;
    meta.trackId = currentTrack.id;
    meta.title = currentTrack.title;
    meta.artist = currentTrack.artist;
    meta.coverUrl = trackCover(currentTrack);
    // okładka mini ma 56 px; inny adres w kolejnych wysyłkach to drugi obraz do pobrania i dekodowania na utwór
    meta.miniCover = trackCover(currentTrack, true);
    meta.syncedLen = syncedLen;
    meta.textLen = textLen;
    meta.provider = provider;

    const overlayOn =
      pluginStates['lyrics-overlay'] || pluginStates['second-screen-lyrics'] || miniLyricsActive;
    if (overlayOn && changed) {
      pushLyricsOverlay(
        {
          title: currentTrack.title,
          artist: currentTrack.artist,
          coverUrl: meta.coverUrl,
          trackId: currentTrack.id,
          progress: progressRef.current,
          activeLyricIndex: activeLyricLineRef.current,
          isPlaying: isPlayingRef.current,
          synced: lyrics?.synced,
          text: lyrics?.text,
        },
        { secondScreen: Boolean(pluginStates['second-screen-lyrics']), force: true }
      );
    }
    if (pluginStates['mini-player'] && changed) {
      pushMiniPlayerState({
        liked: isSavedRef.current,
        title: currentTrack.title,
        artist: currentTrack.artist,
        trackId: currentTrack.id,
        coverUrl: trackCover(currentTrack, true),
        progress: progressRef.current,
        duration: durationRef.current,
        isPlaying: isPlayingRef.current,
      });
    }
  }, [
    pluginStates,
    currentTrack,
    lyrics,
    isPlaying,
    durationRef,
    isPlayingRef,
    isSavedRef,
    miniLyricsActive,
    overlayMetaRef,
    progressRef,
    activeLyricLineRef,
  ]);

  useEffect(() => {
    const overlayOn =
      pluginStates['lyrics-overlay'] || pluginStates['second-screen-lyrics'] || miniLyricsActive;
    overlayPluginsOnRef.current = overlayOn;
    secondScreenLyricsRef.current = Boolean(pluginStates['second-screen-lyrics']);
    const miniOn = pluginStates['mini-player'];
    if (!miniOn) return;

    const send = () => {
      const track = currentTrackIdRef.current;
      if (!track) return;
      const m = overlayMetaRef.current;
      pushMiniPlayerState({
        liked: isSavedRef.current,
        title: m.title,
        artist: m.artist,
        coverUrl: m.miniCover,
        trackId: m.trackId,
        progress: playbackTime() || progressRef.current,
        duration: durationRef.current,
        isPlaying: playbackRunning(),
        rate: audio.playbackRate,
      });
    };
    let iv = 0;
    // w pauzie zegar mini stoi, więc odświeżanie co 4 s tylko budziłoby oba procesy
    const sync = () => {
      send();
      window.clearInterval(iv);
      iv = playbackRunning() ? window.setInterval(send, MINI_PLAYER_SYNC_MS) : 0;
    };
    sync();
    const evs = ['play', 'playing', 'pause', 'seeked', 'ratechange'] as const;
    evs.forEach((ev) => audio.addEventListener(ev, sync));
    return () => {
      window.clearInterval(iv);
      evs.forEach((ev) => audio.removeEventListener(ev, sync));
    };
  }, [
    pluginStates,
    audio,
    currentTrackIdRef,
    durationRef,
    isSaved,
    isSavedRef,
    miniLyricsActive,
    playbackTime,
    playbackRunning,
    castPlayer,
    overlayPluginsOnRef,
    secondScreenLyricsRef,
    overlayMetaRef,
    progressRef,
  ]);

  useEffect(() => {
    const pushOverlayNow = () => {
      if (!overlayPluginsOnRef.current || !currentTrackIdRef.current) return;
      const m = overlayMetaRef.current;
      const lyr = lyricsRef.current;
      void pushLyricsOverlay(
        {
          title: m.title,
          artist: m.artist,
          coverUrl: m.coverUrl,
          trackId: m.trackId,
          progress: progressRef.current,
          activeLyricIndex: activeLyricLineRef.current,
          isPlaying: isPlayingRef.current,
          synced: lyr?.synced,
          text: lyr?.text,
        },
        { secondScreen: secondScreenLyricsRef.current, force: true }
      );
    };
    const pushMiniNow = () => {
      if (!currentTrackIdRef.current) return;
      const m = overlayMetaRef.current;
      void pushMiniPlayerState({
        liked: isSavedRef.current,
        title: m.title,
        artist: m.artist,
        coverUrl: m.miniCover,
        trackId: m.trackId,
        progress: progressRef.current,
        duration: durationRef.current,
        isPlaying: isPlayingRef.current,
      });
    };
    const unlisteners: Array<() => void> = [];
    let disposed = false;
    const keep = (fn: () => void) => {
      if (disposed) fn();
      else unlisteners.push(fn);
    };
    listen('zenith-overlay-ready', pushOverlayNow).then(keep);
    listen('zenith-mini-ready', () => {
      pushMiniNow();
      pushOverlayNow();
    }).then(keep);
    window.addEventListener(OVERLAY_SETTINGS_EVENT, pushOverlayNow);
    return () => {
      disposed = true;
      unlisteners.forEach((fn) => fn());
      window.removeEventListener(OVERLAY_SETTINGS_EVENT, pushOverlayNow);
    };
  }, [
    activeLyricLineRef,
    currentTrackIdRef,
    durationRef,
    isPlayingRef,
    isSavedRef,
    lyricsRef,
    overlayMetaRef,
    overlayPluginsOnRef,
    progressRef,
    secondScreenLyricsRef,
  ]);
}
