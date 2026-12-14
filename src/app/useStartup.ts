import { useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { isRestoredUi, takeAudioRestore } from '../audio/engine';
import { readStartPage } from '../components/StartPageSetting';
import { useLatest } from '../hooks/useLatest';
import { currentLang } from '../i18n';
import { AUX_WINDOW_PLUGINS, pluginManager } from '../plugins';
import { isAlbumCollectionId } from '../plugins/crossfade';
import {
  linuxHotkeysOptOut,
  pushHotkeyBindings,
  syncGlobalHotkeys,
} from '../plugins/globalHotkeys';
import { lastfmPlugin } from '../plugins/lastfm';
import { listenbrainzPlugin } from '../plugins/listenbrainz';
import {
  loadPersistedQueue,
  playOnStart,
  savePersistedQueue,
  unshuffledOrder,
} from '../plugins/queuePersist';
import { remembers } from '../plugins/rememberSession';
import { saveRememberedVolume } from '../plugins/rememberVolume';
import { setSleep } from '../plugins/sleepTimer';
import { syncCloseToTray } from '../plugins/systemTray';
import { markWebhookSent } from '../plugins/webhook';
import { ytmHistoryPlugin } from '../plugins/ytmHistory';
import { auxWindowExists } from '../utils/auxWindow';
import { knownDurationSec } from '../utils/playback';
import { playLogSwitch } from '../utils/playLog';
import { hasMix } from '../utils/queue';
import { restoreScroll, takeUiSnapshot } from '../utils/uiSnapshot';
import type { Browse } from './useBrowse';
import type { Controls } from './useControls';
import type { FeedState } from './useFeedState';
import type { HomeFeed } from './useHome';
import type { LibraryState } from './useLibraryState';
import type { LyricsLoader } from './useLyricsLoader';
import type { LyricsState } from './useLyricsState';
import type { Navigation } from './useNavigation';
import type { Playback } from './usePlayback';
import type { PlayerState } from './usePlayerState';
import type { ProgressUi } from './useProgressPaint';
import type { Streams } from './useStreams';

interface StartupDeps {
  feeds: FeedState;
  player: PlayerState;
  lyricsState: LyricsState;
  library: LibraryState;
  streams: Streams;
  nav: Navigation;
  home: HomeFeed;
  browse: Browse;
  lyricsLoader: LyricsLoader;
  progressUi: ProgressUi;
  playback: Playback;
  controls: Controls;
}

export function useStartup({
  feeds,
  player,
  lyricsState,
  library,
  streams,
  nav,
  home,
  browse,
  lyricsLoader,
  progressUi,
  playback,
  controls,
}: StartupDeps) {
  const { loadTrack } = playback;
  const { hydratePanels } = lyricsLoader;
  const { loadHome } = home;
  const { openPlayer, navigateTo, lastCollectionRef, setPrevTab, setActiveTab } = nav;
  const { loadExplore } = browse;
  const {
    setSections,
    setHomeSections,
    setExploreSections,
    setQuickPicks,
    setActiveMood,
    setBrowseTitle,
    setArtistPage,
    setBrowseEmptyKind,
    setSearchQuery,
    setSearchChips,
  } = feeds;
  const { showLibrary } = library;
  const { setPanelTab } = lyricsState;
  const {
    volumeRef,
    setVolume,
    audio,
    setQueue,
    queueRef,
    setQueueIndex,
    queueIndexRef,
    setLoopMode,
    setShuffleOn,
    setMixOn,
    setPlayingFrom,
    playingFromRef,
    playingFromIdRef,
    playingAlbumRef,
    currentTrackIdRef,
    setCurrentTrack,
    setIsMuted,
    progressRef,
    durationRef,
    setDuration,
    setIsPlaying,
    isPlayingRef,
    setBuffering,
    originalQueueRef,
  } = player;
  const { paintProgressUiRef } = progressUi;
  const { prefetchStream, prefetchStreamRef } = streams;
  const { playNextRef } = controls;
  const loadTrackRef = useLatest(loadTrack);
  const hydratePanelsRef = useLatest(hydratePanels);
  const loadHomeRef = useLatest(loadHome);
  const openPlayerRef = useLatest(openPlayer);
  // queued: wróciła kolejka z poprzedniej sesji, więc tryb automatyczny otwiera odtwarzacz
  const openStartPageRef = useLatest((queued: boolean) => {
    const page = readStartPage();
    if (page === 'home' || (page === 'auto' && !queued)) return loadHome();
    loadHome(currentLang(), false);
    if (page === 'auto') openPlayer();
    else if (page === 'explore') loadExplore();
    else navigateTo('library');
  });
  // migawka widoku po odbudowie okna; nie zależy od tego, czy coś grało
  const restoreUiRef = useLatest((): boolean => {
    const ui = isRestoredUi() ? takeUiSnapshot() : null;
    if (!ui) return false;
    const bootLang = currentLang();
    setSections(ui.sections);
    setHomeSections(ui.homeSections);
    setExploreSections(ui.exploreSections);
    setQuickPicks(ui.quickPicks);
    setActiveMood(ui.activeMood);
    setBrowseTitle(ui.browseTitle);
    setArtistPage(ui.artistPage ?? null);
    setBrowseEmptyKind(ui.browseEmptyKind);
    setSearchQuery(ui.searchQuery);
    setSearchChips(ui.searchChips ?? []);
    showLibrary(ui.libCategory, ui.libView);
    setPanelTab(ui.panelTab);
    lastCollectionRef.current = ui.collection;
    setPrevTab(ui.prevTab);
    setActiveTab(ui.tab);
    restoreScroll(ui.scrollTop);
    // feed z migawki jest tym samym, co było na ekranie; pobieramy go tylko, gdy był pusty
    if (!ui.homeSections.length && !ui.quickPicks.length) loadHomeRef.current(bootLang, false);
    return true;
  });

  const adoptEngineRef = useLatest<() => boolean>(() => {
    const r = takeAudioRestore();
    if (!r) return false;
    const plan = r.plan;
    const snap = r.snap;
    if (r.ext) {
      const failed = (svc: string) =>
        r.ext!.failed.filter((f) => f.service === svc).map((f) => f.s);
      lastfmPlugin.enqueue(failed('lastfm'));
      listenbrainzPlugin.enqueue(failed('listenbrainz'));
      lastfmPlugin.adopt(r.ext.handoff);
      listenbrainzPlugin.adopt(r.ext.handoff);
      ytmHistoryPlugin.adopt(r.ext.handoff);
      markWebhookSent(r.ext.handoff?.id ?? null);
      setSleep(r.ext.sleep ?? null);
    }
    // głośność zmieniona skrótem w zasobniku; świeży silnik ma domyślne 0.8, które nadpisałoby zapamiętaną
    if (
      isRestoredUi() &&
      typeof r.volume === 'number' &&
      Math.abs(r.volume - volumeRef.current) > 0.001
    ) {
      setVolume(r.volume);
      // efekty tego samego renderu czytają ref i oddałyby silnikowi poprzednią głośność
      volumeRef.current = r.volume;
      audio.volume = r.volume;
      saveRememberedVolume(r.volume);
    }
    if (snap?.hasSource && plan?.queue?.length) {
      const idx = Math.min(Math.max(0, plan.index | 0), plan.queue.length - 1);
      const track = plan.queue[idx];
      if (!track?.id) return false;
      if (!track.type) track.type = 'track';
      setQueue(plan.queue);
      queueRef.current = plan.queue;
      setQueueIndex(idx);
      queueIndexRef.current = idx;
      // okno odbudowane z zasobnika nie może zgubić powtarzania ani shuffle
      setLoopMode(plan.loopMode === 'all' || plan.loopMode === 'one' ? plan.loopMode : 'off');
      setShuffleOn(!!plan.shuffle);
      setMixOn(!!plan.shuffle && hasMix(plan.queue));
      setPlayingFrom(plan.playingFrom ?? null);
      playingFromRef.current = plan.playingFrom ?? null;
      playingFromIdRef.current = plan.playingFromId ?? null;
      playingAlbumRef.current = isAlbumCollectionId(playingFromIdRef.current);
      currentTrackIdRef.current = track.id;
      void playLogSwitch(track);
      setCurrentTrack(track);
      hydratePanelsRef.current(track);
      if (snap.muted) setIsMuted(true);
      const d = (snap.d && snap.d > 0 ? snap.d : track.durationSec) || 0;
      progressRef.current = snap.t;
      durationRef.current = d;
      setDuration(d);
      setIsPlaying(!snap.paused);
      isPlayingRef.current = !snap.paused;
      setBuffering(false);
      paintProgressUiRef.current(snap.t, d);
      const tab = localStorage.getItem('zenith_ui_tab');
      const bootLang = currentLang();
      if (!restoreUiRef.current()) {
        if (!isRestoredUi()) openStartPageRef.current(true);
        else if (tab === 'player') {
          openPlayerRef.current();
          loadHomeRef.current(bootLang, false);
        } else loadHomeRef.current();
      }
      plan.queue.slice(idx + 1, idx + 3).forEach((t) => prefetchStream(t));
      // Rust przerwał start następnego, bo okno wróciło; dokończyć musi JS
      if (snap.ended && r.pending) window.setTimeout(() => playNextRef.current(true), 0);
      return true;
    }
    const disk = r.disk;
    if (disk?.plan?.queue?.length && remembers('queue')) {
      const saved = loadPersistedQueue();
      if (!saved || disk.savedAt > saved.savedAt) {
        savePersistedQueue(
          disk.plan.queue,
          disk.plan.index,
          disk.plan.playingFrom ?? null,
          disk.progress,
          disk.wasPlaying,
          disk.plan.playingFromId ?? null,
          disk.plan.shuffle ? (saved?.shuffle ?? []) : null
        );
      }
    }
    return false;
  });

  const pluginsBootstrappedRef = useRef(false);

  useEffect(() => {
    if (pluginsBootstrappedRef.current) return;
    pluginsBootstrappedRef.current = true;

    void syncCloseToTray(pluginManager.isEnabled('system-tray'));
    if (linuxHotkeysOptOut()) pluginManager.setEnabled('global-hotkeys', false);
    void syncGlobalHotkeys(pluginManager.isEnabled('global-hotkeys'));
    void pushHotkeyBindings();

    const pluginTimer = window.setTimeout(() => {
      const started: Promise<void>[] = [];
      for (const p of pluginManager.plugins) {
        if (AUX_WINDOW_PLUGINS[p.id]) continue;
        if (p.id === 'system-tray' || p.id === 'global-hotkeys') continue;
        if (pluginManager.isEnabled(p.id)) started.push((async () => p.onEnable?.())());
      }
      void Promise.allSettled(started);
      void invoke<string[]>('aux_closed_take')
        .catch(() => [] as string[])
        .then((closed) => pluginManager.restoreWindows(isRestoredUi(), closed, auxWindowExists));
    }, 900);

    const bootstrap = async () => {
      void invoke('refresh_playback_deps').catch(() => null);

      if (adoptEngineRef.current()) return;
      if (remembers('queue')) {
        const saved = loadPersistedQueue();
        if (saved?.queue.length) {
          const idx = Math.min(Math.max(0, saved.index), saved.queue.length - 1);
          const track = saved.queue[idx];
          if (track?.id) {
            if (!track.type) track.type = 'track';
            setQueue(saved.queue);
            queueRef.current = saved.queue;
            setQueueIndex(idx);
            queueIndexRef.current = idx;
            setPlayingFrom(saved.playingFrom);
            playingFromRef.current = saved.playingFrom;
            playingFromIdRef.current = saved.playingFromId ?? null;
            playingAlbumRef.current = isAlbumCollectionId(playingFromIdRef.current);
            if (saved.shuffle && remembers('shuffle')) {
              setShuffleOn(true);
              setMixOn(hasMix(saved.queue));
              originalQueueRef.current = unshuffledOrder(saved.queue, saved.shuffle);
            }
            const restoredDur = knownDurationSec(track);
            if (restoredDur > 0) {
              durationRef.current = restoredDur;
              setDuration(restoredDur);
            }
            progressRef.current = saved.progress || 0;
            if (!restoreUiRef.current()) openStartPageRef.current(true);
            hydratePanelsRef.current(track);
            saved.queue.slice(idx, idx + 3).forEach((t) => prefetchStreamRef.current?.(t));
            await loadTrackRef.current(
              track,
              playOnStart(saved.wasPlaying),
              undefined,
              saved.progress
            );
            return;
          }
        }
      }
      if (!restoreUiRef.current()) openStartPageRef.current(false);
    };
    void bootstrap();

    return () => window.clearTimeout(pluginTimer);
  }, [
    adoptEngineRef,
    restoreUiRef,
    openStartPageRef,
    durationRef,
    hydratePanelsRef,
    loadHomeRef,
    loadTrackRef,
    openPlayerRef,
    playingFromRef,
    queueIndexRef,
    queueRef,
    setQueue,
    setQueueIndex,
    setPlayingFrom,
    playingFromIdRef,
    playingAlbumRef,
    progressRef,
    setShuffleOn,
    setMixOn,
    originalQueueRef,
    setDuration,
    prefetchStreamRef,
  ]);

  return { loadTrackRef };
}
