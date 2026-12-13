import { type RefObject, useCallback, useEffect, useRef } from 'react';
import { chapterAt, useSongMarks } from '../audio/marks';
import { useLatest } from '../hooks/useLatest';
import { useScrubBar } from '../hooks/useScrubBar';
import { getActiveLyricIndex, setActiveLyricLine } from '../lyrics/active';
import { pluginManager } from '../plugins';
import { broadcastRoom, getRoomCode, isRoomHost } from '../plugins/listeningRoom';
import type { ViewTab } from '../types/views';
import { formatTime } from '../utils/playback';
import type { CastState } from './useCastState';
import type { LyricsState } from './useLyricsState';
import type { PlayerState } from './usePlayerState';

interface SeekDeps {
  player: PlayerState;
  castState: CastState;
  lyricsState: LyricsState;
  progressTimeElRef: RefObject<HTMLSpanElement | null>;
  lastRoomPushRef: RefObject<number>;
  activeTabRef: RefObject<ViewTab>;
  progressScrubRef: RefObject<boolean>;
  paintProgressUi: (t: number, d?: number) => void;
}

export function useSeek({
  player,
  castState,
  lyricsState,
  progressTimeElRef,
  lastRoomPushRef,
  activeTabRef,
  progressScrubRef,
  paintProgressUi,
}: SeekDeps) {
  const {
    currentTrack,
    progressRef,
    duration,
    isPlayingRef,
    durationRef,
    currentTrackIdRef,
    audio,
  } = player;
  const { castActiveRef, castSeek } = castState;
  const {
    overlayPluginsOnRef,
    activeLyricLineRef,
    lyricsSyncOffsetRef,
    overlayMetaRef,
    lyricsRef,
  } = lyricsState;
  const seekTo = useCallback(
    (time: number) => {
      if (castActiveRef.current) castSeek(time);
      else audio.currentTime = time;
      progressRef.current = time;
      paintProgressUi(time);
      const idx = getActiveLyricIndex(lyricsRef.current?.synced, time, lyricsSyncOffsetRef.current);
      activeLyricLineRef.current = idx;
      if (!document.hidden && (activeTabRef.current === 'player' || overlayPluginsOnRef.current)) {
        setActiveLyricLine(idx);
      }
      pluginManager.notifySeek(time);
      if (pluginManager.isEnabled('listening-room') && isRoomHost() && currentTrackIdRef.current) {
        lastRoomPushRef.current = Date.now();
        const m = overlayMetaRef.current;
        void broadcastRoom({
          trackId: currentTrackIdRef.current,
          title: m.title,
          artist: m.artist,
          coverUrl: m.coverUrl,
          position: time,
          isPlaying: isPlayingRef.current,
          hostId: getRoomCode(),
        });
      }
    },
    [
      castActiveRef,
      castSeek,
      audio,
      progressRef,
      paintProgressUi,
      lyricsRef,
      lyricsSyncOffsetRef,
      activeLyricLineRef,
      activeTabRef,
      overlayPluginsOnRef,
      currentTrackIdRef,
      lastRoomPushRef,
      overlayMetaRef,
      isPlayingRef,
    ]
  );

  const marks = useSongMarks(currentTrack?.id);
  const marksRef = useLatest(marks);
  const progressTipRef = useRef<HTMLDivElement | null>(null);
  // dymek ustawiany wprost w DOM, bo render całego App przy każdym ruchu myszy dławi pasek
  const showProgressTip = useCallback(
    (t: number | null) => {
      const el = progressTipRef.current;
      if (!el) return;
      if (t === null || !(durationRef.current > 0)) {
        el.hidden = true;
        return;
      }
      const synced = lyricsRef.current?.synced;
      const i = synced?.length ? getActiveLyricIndex(synced, t, lyricsSyncOffsetRef.current) : -1;
      const line = i >= 0 ? synced![i].text.trim() : '';
      const time = document.createElement('b');
      time.textContent = formatTime(t);
      const parts: Node[] = [time];
      for (const part of [chapterAt(marksRef.current?.chapters ?? [], t)?.title, line]) {
        if (!part) continue;
        const text = document.createElement('span');
        text.textContent = part;
        parts.push(text);
      }
      el.replaceChildren(...parts);
      el.style.left = `${Math.min(100, (t / durationRef.current) * 100)}%`;
      el.hidden = false;
    },
    [durationRef, lyricsRef, lyricsSyncOffsetRef, marksRef]
  );
  const previewScrub = useCallback(
    (t: number) => {
      progressScrubRef.current = true;
      paintProgressUi(t);
      progressTimeElRef.current?.replaceChildren(document.createTextNode(formatTime(t)));
    },
    [paintProgressUi, progressScrubRef, progressTimeElRef]
  );
  const {
    trackRef: progressTrackRef,
    scrubbing: progressScrubbing,
    onPointerDown: onProgressPointerDown,
    onPointerMove: onProgressPointerMove,
    onPointerUp: onProgressPointerUp,
    onPointerCancel: onProgressPointerCancel,
    onPointerLeave: onProgressPointerLeave,
  } = useScrubBar(duration, seekTo, previewScrub, showProgressTip);
  // stała referencja, inaczej memo w SyncedLyricsRail przepuszcza każdy render App
  const onLyricLineClick = useCallback(
    (t: number) => seekTo(Math.max(0, t - lyricsSyncOffsetRef.current / 1000)),
    [lyricsSyncOffsetRef, seekTo]
  );

  useEffect(() => {
    progressScrubRef.current = progressScrubbing;
  }, [progressScrubRef, progressScrubbing]);

  return {
    seekTo,
    marks,
    marksRef,
    progressTipRef,
    progressTrackRef,
    progressScrubbing,
    onProgressPointerDown,
    onProgressPointerMove,
    onProgressPointerUp,
    onProgressPointerCancel,
    onProgressPointerLeave,
    onLyricLineClick,
  };
}

export type SeekControls = ReturnType<typeof useSeek>;
