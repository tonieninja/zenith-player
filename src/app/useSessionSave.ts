import { type RefObject, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { inLibrary } from '../api/youtube';
import { isNativeAudio } from '../audio/engine';
import { useLatest } from '../hooks/useLatest';
import { pluginManager } from '../plugins';
import { padNeedsWindow } from '../plugins/dualSense';
import { getRoomCode, isRoomHost } from '../plugins/listeningRoom';
import { getTransfer, subscribeTransfer } from '../api/transfer';
import { getBulk, subscribeBulk } from '../plugins/offlineDownloads';
import { savePersistedProgress, savePersistedQueue } from '../plugins/queuePersist';
import { remembers, saveLoopMode, saveMuted, saveShowRemaining } from '../plugins/rememberSession';
import { favoritesSaved } from '../utils/favorites';
import { knownDurationSec } from '../utils/playback';
import { playLogSwitch } from '../utils/playLog';
import { flushPrefs } from '../utils/prefsMirror';
import { saveUiSnapshot } from '../utils/uiSnapshot';
import type { FeedState } from './useFeedState';
import type { LibraryState } from './useLibraryState';
import type { LyricsState } from './useLyricsState';
import type { NativePlan } from './useNativePlan';
import type { Navigation } from './useNavigation';
import type { PlayerState } from './usePlayerState';
import type { PluginStatesBag } from './usePluginStates';
import type { ProgressUi } from './useProgressPaint';

// resztę wtyczek i pilota bez okna robi Rust, a polubienie czy tasowanie budzą ukryte okno na żądanie
function tellKeepUi() {
  const keep =
    (pluginManager.isEnabled('dualsense-pad') && padNeedsWindow()) ||
    // wyciszanie przy mówieniu robi Rust, więc samo okno trzyma tylko silnik z przeglądarki
    (pluginManager.isEnabled('duck-on-voice') && !isNativeAudio()) ||
    // gospodarz pokoju nadaje bez okna z Rusta, a gość słucha przez gniazdo, które żyje w oknie
    (pluginManager.isEnabled('listening-room') && !!getRoomCode() && !isRoomHost()) ||
    // kolejkę „Pobierz całość” i przenoszenie muzyki prowadzi okno
    !!getBulk() ||
    getTransfer().running;
  void invoke('ui_keep', { keep }).catch(() => undefined);
}

interface SessionSaveDeps {
  plugins: PluginStatesBag;
  nativePlan: NativePlan;
  feeds: FeedState;
  player: PlayerState;
  lyricsState: LyricsState;
  library: LibraryState;
  saveAllRef: RefObject<() => Promise<unknown>>;
  nav: Navigation;
  progressUi: ProgressUi;
}

export function useSessionSave({
  plugins,
  nativePlan,
  feeds,
  player,
  lyricsState,
  library,
  saveAllRef,
  nav,
  progressUi,
}: SessionSaveDeps) {
  const { pluginStates } = plugins;
  const { syncQueueRef, sendPlanRef } = nativePlan;
  const { prevTab, activeTabRef, lastCollectionRef } = nav;
  const {
    activeMood,
    browseTitle,
    artistPage,
    browseEmptyKind,
    sections,
    homeSections,
    exploreSections,
    quickPicks,
    searchQuery,
    searchChips,
  } = feeds;
  const { libCategory, libView } = library;
  const { panelTab } = lyricsState;
  const {
    queueRef,
    queueIndexRef,
    durationRef,
    playingFromRef,
    progressRef,
    isPlayingRef,
    playingFromIdRef,
    shuffleOnRef,
    originalQueueRef,
    queue,
    queueIndex,
    playingFrom,
    shuffleOn,
    loopMode,
    isMuted,
    currentTrack,
  } = player;
  const isPlaying = player.playing.useValue();
  const { showRemaining } = progressUi;

  const uiSnapRef = useLatest({
    prevTab,
    activeMood,
    browseTitle,
    artistPage,
    browseEmptyKind,
    sections,
    homeSections,
    exploreSections,
    quickPicks,
    searchQuery,
    searchChips,
    libCategory,
    libView,
    panelTab,
  });

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    const persistQueueNow = () => {
      if (remembers('queue') && queueRef.current.length) {
        const idx = queueIndexRef.current;
        let queue = queueRef.current;
        const cur = queue[idx];
        const d = knownDurationSec(cur, durationRef.current);
        if (d > 0 && cur && Math.abs((cur.durationSec || 0) - d) > 0.5) {
          queue = queue.slice();
          queue[idx] = { ...cur, durationSec: d };
          queueRef.current = queue;
        }
        savePersistedQueue(
          queue,
          idx,
          playingFromRef.current,
          progressRef.current,
          isPlayingRef.current,
          playingFromIdRef.current,
          shuffleOnRef.current ? (originalQueueRef.current ?? []).map((t) => t.id) : null
        );
      }
    };
    let unlistenQuit: (() => void) | undefined;
    void getCurrentWindow()
      .onCloseRequested((event) => {
        event.preventDefault();
        persistQueueNow();
      })
      .then((fn) => {
        unlisten = fn;
      });
    saveAllRef.current = () => {
      // przy chowaniu do zasobnika i zwalnianiu okna gra dalej Rust i to on zapisze ten utwór
      const played = playLogSwitch(null);
      persistQueueNow();
      return Promise.all([played, favoritesSaved(), flushPrefs()]);
    };
    // Rust wstrzymuje wyjście do app_saved, najwyżej 2 s
    void listen('zenith-app-quitting', () => {
      void saveAllRef.current().finally(() => invoke('app_saved'));
    }).then((fn) => {
      unlistenQuit = fn;
    });
    let unlistenHidden: (() => void) | undefined;
    void listen('zenith-hidden-to-tray', () => {
      persistQueueNow();
      localStorage.setItem('zenith_ui_tab', activeTabRef.current);
      const { artistPage: page } = uiSnapRef.current;
      const list = lastCollectionRef.current;
      const head = page?.header;
      saveUiSnapshot({
        ...uiSnapRef.current,
        tab: activeTabRef.current,
        // zapis i subskrypcja z tej sesji nie przeżyją odbudowy okna inaczej niż w migawce
        collection:
          list?.playlistId && list.saved !== undefined
            ? { ...list, saved: inLibrary(list.playlistId, list.saved) }
            : list,
        artistPage: head?.channelId
          ? {
              ...page!,
              header: { ...head, subscribed: inLibrary(head.channelId, head.subscribed) },
            }
          : page,
        scrollTop:
          document.querySelector<HTMLElement>('.content-area .content-scrollable')?.scrollTop ?? 0,
      });
      if (isNativeAudio()) void Promise.all([sendPlanRef.current(), syncQueueRef.current()]);
      tellKeepUi();
    }).then((fn) => {
      unlistenHidden = fn;
    });
    const unlistenBulk = subscribeBulk(() => {
      if (!getBulk()) tellKeepUi();
    });
    const unlistenTransfer = subscribeTransfer(() => {
      if (!getTransfer().running) tellKeepUi();
    });
    window.addEventListener('beforeunload', persistQueueNow);
    return () => {
      unlisten?.();
      unlistenQuit?.();
      unlistenHidden?.();
      unlistenBulk();
      unlistenTransfer();
      window.removeEventListener('beforeunload', persistQueueNow);
    };
  }, [
    activeTabRef,
    durationRef,
    isPlayingRef,
    lastCollectionRef,
    originalQueueRef,
    playingFromIdRef,
    playingFromRef,
    progressRef,
    queueIndexRef,
    queueRef,
    sendPlanRef,
    shuffleOnRef,
    syncQueueRef,
    uiSnapRef,
    saveAllRef,
  ]);

  useEffect(() => {
    if (!remembers('queue') || !queue.length) return;
    savePersistedQueue(
      queue,
      queueIndex,
      playingFrom,
      progressRef.current,
      isPlaying,
      playingFromIdRef.current,
      shuffleOn ? (originalQueueRef.current ?? []).map((t) => t.id) : null
    );
  }, [
    queue,
    queueIndex,
    playingFrom,
    isPlaying,
    shuffleOn,
    pluginStates,
    progressRef,
    playingFromIdRef,
    originalQueueRef,
  ]);

  useEffect(() => saveLoopMode(loopMode), [loopMode]);
  useEffect(() => saveMuted(isMuted), [isMuted]);
  useEffect(() => saveShowRemaining(showRemaining), [showRemaining]);

  // pauza zapisuje pozycję efektem wyżej, więc w pauzie zegar nie ma po co budzić procesora
  useEffect(() => {
    if (!remembers('queue') || !currentTrack || !isPlaying) return;
    const iv = window.setInterval(() => {
      const cur = queueRef.current[queueIndexRef.current];
      if (cur?.id) savePersistedProgress(cur.id, progressRef.current, true);
    }, 12000);
    return () => window.clearInterval(iv);
  }, [currentTrack, isPlaying, pluginStates, progressRef, queueIndexRef, queueRef]);
}
