import { useEffect, useLayoutEffect } from 'react';
import { setActiveLyricLine } from '../lyrics/active';
import { getLyricsSyncOffset } from '../plugins/lyricsOverlay';
import type { LyricsState } from './useLyricsState';
import type { Navigation } from './useNavigation';
import type { PlayerState } from './usePlayerState';

interface LyricLineDeps {
  player: PlayerState;
  lyricsState: LyricsState;
  nav: Navigation;
}

export function useLyricLine({ player, lyricsState, nav }: LyricLineDeps) {
  const { currentTrack } = player;
  const { lyricsSyncOffsetRef, activeLyricLineRef } = lyricsState;
  const { activeTab } = nav;
  const songId = currentTrack?.id;
  useLayoutEffect(() => {
    lyricsSyncOffsetRef.current = getLyricsSyncOffset(songId);
  }, [lyricsSyncOffsetRef, songId]);

  useEffect(() => {
    if (activeTab !== 'player') return;
    setActiveLyricLine(activeLyricLineRef.current);
  }, [activeLyricLineRef, activeTab]);

  useEffect(() => {
    // ukryte okno nie przerysowuje tekstu, więc po powrocie dogania bieżącą linię
    const sync = () => {
      if (!document.hidden) setActiveLyricLine(activeLyricLineRef.current);
    };
    document.addEventListener('visibilitychange', sync);
    return () => document.removeEventListener('visibilitychange', sync);
  }, [activeLyricLineRef]);
}
