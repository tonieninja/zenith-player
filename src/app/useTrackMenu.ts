import { useEffect, useLayoutEffect, useRef } from 'react';
import type { TrackLikeStatus } from '../api/youtube';
import { contextMenuCoords } from '../components/ui/PopoverMenu';
import { useLatest } from '../hooks/useLatest';
import { lastPlaylist } from '../utils/lastPlaylist';
import { parseCtxTrackAttr } from '../utils/tracks';
import type { Dialogs } from './useDialogs';
import type { LibraryState } from './useLibraryState';
import type { PlayerState } from './usePlayerState';
import type { Streams } from './useStreams';

interface TrackMenuDeps {
  player: PlayerState;
  dialogs: Dialogs;
  library: LibraryState;
  trackRating: TrackLikeStatus;
  streams: Streams;
}

export function useTrackMenu({ player, dialogs, library, trackRating, streams }: TrackMenuDeps) {
  const { currentTrack, progressRef } = player;
  const { setCtxMenu, ctxMenu, libCollections } = dialogs;
  const { prefetchStreamRef } = streams;
  const { userPlaylists, likedIdSet } = library;

  const currentTrackLatest = useLatest(currentTrack);
  useEffect(() => {
    const onContext = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest('input, textarea, [contenteditable="true"]')) return;
      e.preventDefault();
      const row = target?.closest<HTMLElement>('[data-ctx-track]');
      // okładka to menu odtwarzacza: zawsze ma co najmniej statystyki dla nerdów
      const onCover = target?.closest('.player-view-cover-wrap, .player-mini-cover');
      const track = onCover ? currentTrackLatest.current : parseCtxTrackAttr(row?.dataset.ctxTrack);
      if (track) {
        e.stopPropagation();
        setCtxMenu({
          x: e.clientX,
          y: e.clientY,
          track,
          row: row?.dataset.row ? row : undefined,
          at: onCover ? progressRef.current : undefined,
          last: lastPlaylist(),
        });
      } else {
        setCtxMenu(null);
      }
    };
    const onAuxClick = (e: MouseEvent) => {
      if (e.button !== 2) return;
      if ((e.target as HTMLElement | null)?.closest('[data-ctx-track]')) {
        e.preventDefault();
        e.stopPropagation();
      }
    };
    // kliknięcie przychodzi dopiero po puszczeniu przycisku, ok. 80 ms później; tyle wcześniej rusza szukanie adresu
    const onPress = (e: PointerEvent) => {
      if (e.button !== 0 || e.pointerType !== 'mouse') return;
      const row = (e.target as HTMLElement | null)?.closest<HTMLElement>('[data-ctx-track]');
      // takie kliknięcie zaznacza wiersz, a nie gra
      if (e.ctrlKey || e.metaKey || e.shiftKey || row?.hasAttribute('aria-pressed')) return;
      prefetchStreamRef.current?.(parseCtxTrackAttr(row?.dataset.ctxTrack) ?? undefined);
    };
    window.addEventListener('pointerdown', onPress, true);
    window.addEventListener('contextmenu', onContext, true);
    window.addEventListener('auxclick', onAuxClick, true);
    return () => {
      window.removeEventListener('pointerdown', onPress, true);
      window.removeEventListener('contextmenu', onContext, true);
      window.removeEventListener('auxclick', onAuxClick, true);
    };
  }, [currentTrackLatest, progressRef, setCtxMenu, prefetchStreamRef]);

  const ctxMenuRef = useRef<HTMLDivElement>(null);
  // wysokość zależy od liczby kolekcji i playlist, więc pozycję liczymy po pomiarze, jeszcze przed malowaniem
  useLayoutEffect(() => {
    const el = ctxMenuRef.current;
    if (!el || !ctxMenu) return;
    el.style.left = '0px';
    el.style.top = '0px';
    const bar = document.querySelector('.player-bar')?.getBoundingClientRect();
    const { left, top } = contextMenuCoords(
      ctxMenu.x,
      ctxMenu.y,
      { width: el.offsetWidth, height: el.offsetHeight },
      { width: window.innerWidth, bottom: bar?.height ? bar.top : window.innerHeight }
    );
    el.style.left = `${left}px`;
    el.style.top = `${top}px`;
  }, [ctxMenu, libCollections, userPlaylists]);
  const ctxOpen = ctxMenu !== null;
  // ocenę znamy tylko dla tego, co leci; dla reszty ponowne „Nie lubię” niczego nie psuje
  const ctxRating = ctxMenu?.track.id === currentTrack?.id ? trackRating : 'INDIFFERENT';
  const ctxLiked =
    !!ctxMenu &&
    (likedIdSet.has(ctxMenu.track.id) ||
      (ctxMenu.track.id === currentTrack?.id && trackRating === 'LIKE'));
  useEffect(() => {
    if (!ctxOpen) return;
    const opener = document.activeElement as HTMLElement | null;
    ctxMenuRef.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus();
    return () => {
      if (opener?.isConnected) opener.focus();
    };
  }, [ctxOpen]);

  return { currentTrackLatest, ctxMenuRef, ctxRating, ctxLiked };
}

export type TrackMenuState = ReturnType<typeof useTrackMenu>;
