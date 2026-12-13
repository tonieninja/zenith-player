import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { collectionOf } from './api/library';
import { getTasteProfile, MIN_TASTE_PLAYS } from './api/localRecs';
import { clearCaches, getRememberLogin, type Track, type TrackLikeStatus } from './api/youtube';
import { PlaybackEffects } from './app/PlaybackEffects';
import { useAccount } from './app/useAccount';
import { useAccountSwitch } from './app/useAccountSwitch';
import { useAppUpdate } from './app/useAppUpdate';
import { useAudioEvents } from './app/useAudioEvents';
import { useAutoplayRadio } from './app/useAutoplayRadio';
import { useBrowse } from './app/useBrowse';
import { useCastControl } from './app/useCastControl';
import { useCastState } from './app/useCastState';
import { useControls } from './app/useControls';
import { useDbHealth } from './app/useDbHealth';
import { useDialogs } from './app/useDialogs';
import { useDuckOnVoice } from './app/useDuckOnVoice';
import { useExplicitFilter } from './app/useExplicitFilter';
import { useFavoritesSave } from './app/useFavoritesSave';
import { useFeedState } from './app/useFeedState';
import { useHistoryNav } from './app/useHistoryNav';
import { useHome } from './app/useHome';
import { useKaraoke } from './app/useKaraoke';
import { useLibrary } from './app/useLibrary';
import { useLibraryState } from './app/useLibraryState';
import { useLinkEvents } from './app/useLinkEvents';
import { useLyricLine } from './app/useLyricLine';
import { useLyricsLoader } from './app/useLyricsLoader';
import { useLyricsState } from './app/useLyricsState';
import { useMusicLinks } from './app/useMusicLinks';
import { useMusicVideo } from './app/useMusicVideo';
import { useNavigation } from './app/useNavigation';
import { useOpenedCollection } from './app/useOpenedCollection';
import { usePlayback } from './app/usePlayback';
import { usePlayerState } from './app/usePlayerState';
import { usePlayItems } from './app/usePlayItems';
import { usePlaylistTargets } from './app/usePlaylistTargets';
import { usePluginStates } from './app/usePluginStates';
import { usePrefetch } from './app/usePrefetch';
import { useProgressPaint } from './app/useProgressPaint';
import { useQueueActions } from './app/useQueueActions';
import { useQueueModes } from './app/useQueueModes';
import { useRadio } from './app/useRadio';
import { useRatings } from './app/useRatings';
import { useRelayCommands } from './app/useRelayCommands';
import { useSearch } from './app/useSearch';
import { useSeek } from './app/useSeek';
import { useShortcuts } from './app/useShortcuts';
import { useShownFeeds } from './app/useShownFeeds';
import { useSound } from './app/useSound';
import { useSplash } from './app/useSplash';
import { useStartup } from './app/useStartup';
import { useStreams } from './app/useStreams';
import { useSystemControls } from './app/useSystemControls';
import { useTrackActions } from './app/useTrackActions';
import { useTrackFilter } from './app/useTrackFilter';
import { useTrackDrag } from './app/useTrackDrag';
import { useTrackMenu } from './app/useTrackMenu';
import { useTrackPages } from './app/useTrackPages';
import { useTransport } from './app/useTransport';
import { useVolume } from './app/useVolume';
import { useWindowEvents } from './app/useWindowEvents';
import { isNativeAudio } from './audio/engine';
import { PlayerBar } from './components/player/PlayerBar';
import { PlayerView } from './components/player/PlayerView';
import { Visualizer } from './components/player/Visualizer';
import { QueueDrawer } from './components/queue/QueueDrawer';
import type { SearchBoxHandle } from './components/search/SearchBox';
import { AppDialogs } from './components/shell/AppDialogs';
import { Sidebar } from './components/shell/Sidebar';
import { TitleBar } from './components/shell/TitleBar';
import { pushToast, ToastHost } from './components/Toast';
import { useColorSource } from './hooks/useColorSource';
import { useAutoDownloads } from './hooks/useAutoDownloads';
import { useCinema } from './hooks/useCinema';
import { useLatest } from './hooks/useLatest';
import { currentLang, type Language, translations } from './i18n';
import { getAbLoop, subscribeAbLoop } from './plugins/abLoop';
import { automix, gaplessAlbums, PLAN_CHANGED_EVENT } from './plugins/crossfade';
import { skipIfHidden, subscribeFilters } from './plugins/hiddenTracks';
import { miniLyrics } from './plugins/miniPlayer';
import { setPrivate } from './plugins/privateSession';
import { trackCover } from './utils/covers';
import { applyCoverTheme, resetCoverTheme } from './utils/coverTheme';
import { paletteOf } from './utils/palettes';
import { useGuestLibrary } from './utils/guestLibrary';
import { Watch } from './utils/live';
import { type Pin, playlistShelf } from './utils/playlists';
import { useReleaseWatch } from './utils/releases';
import { sidebarClickPlan } from './utils/tracks';
import { FeedView } from './views/FeedView';
import { LibraryView } from './views/LibraryView';
import { SettingsView } from './views/SettingsView';
import './App.css';

const CommandPalette = lazy(() =>
  import('./components/CommandPalette').then((m) => ({ default: m.CommandPalette }))
);
const Onboarding = lazy(() =>
  import('./components/Onboarding').then((m) => ({ default: m.Onboarding }))
);
const RecapView = lazy(() =>
  import('./components/RecapView').then((m) => ({ default: m.RecapView }))
);

export default function App() {
  const feeds = useFeedState();
  const { searchQuery } = feeds;
  const player = usePlayerState();
  const {
    currentTrack,
    queue,
    queueIndex,
    playingFrom,
    audioRef,
    playingFromIdRef,
    streamCacheRef,
    playing,
    setVolume,
    isMuted,
    setIsMuted,
    volumeRef,
    audio,
  } = player;
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const searchBoxRef = useRef<SearchBoxHandle | null>(null);
  useEffect(() => searchBoxRef.current?.setText(searchQuery), [searchQuery]);
  const dialogs = useDialogs();
  const { queueOpen, showOnboarding, setShowOnboarding } = dialogs;
  const [abLoop, setAbLoop] = useState(getAbLoop);
  useEffect(() => subscribeAbLoop(setAbLoop), []);
  const nerdSrc = useCallback(() => audioRef.current?.src ?? '', [audioRef]);
  const syncDurationFromAudioRef = useRef<() => void>(() => {});
  const lastRoomPushRef = useRef(0);
  const castState = useCastState({ player });
  const { cast, castActiveRef, castSetVolume, shownVolume, shownMuted } = castState;
  const lyricsState = useLyricsState();
  const library = useLibraryState();
  const {
    libAuthed,
    authBootstrapping,
    loginBusy,
    savedTracks,
    accountLikes,
    setAccountLikes,
    likedIdSet,
  } = library;
  // półki z własnej historii działają bez konta, więc „Dla Ciebie” pokazujemy też po samym słuchaniu
  const [hasTaste, setHasTaste] = useState(false);
  useEffect(() => {
    void getTasteProfile()
      .then((p) => setHasTaste(p.plays >= MIN_TASTE_PLAYS))
      .catch(() => undefined);
  }, []);
  const [trackRating, setTrackRatingState] = useState<TrackLikeStatus>('INDIFFERENT');
  const plShelf = playlistShelf.useValue();

  const [lang, setLang] = useState<Language>(currentLang);
  const langRef = useLatest(lang);
  const t = translations[lang];

  const persistSessionIfWanted = useCallback(async () => {
    if (!getRememberLogin()) return;
    await invoke('persist_ytm_session').catch((e: unknown) => {
      // bez zapisu po restarcie trzeba się zalogować od nowa, więc mówimy o tym od razu
      if (!String(e).includes('no auth cookies')) {
        pushToast(translations[currentLang()].sessionSaveFailed, 'error', 8000);
      }
    });
  }, []);

  const saveAllRef = useRef<() => Promise<unknown>>(() => Promise.resolve());
  const update = useAppUpdate({ lang, t, saveAllRef });
  const plugins = usePluginStates();
  const { pluginStates, togglePlugin, pluginChoices, discordClientId } = plugins;
  const filter = useTrackFilter({ pluginStates });
  const { filters, keepTrack } = filter;

  useEffect(() => {
    // okno odbudowane z zasobnika dziedziczy sesję prywatną włączoną tam bez niego
    void invoke<boolean>('private_session')
      .then((v) => setPrivate(v, true))
      .catch(() => undefined);
    const off = listen<string>('zenith-private-session', (e) =>
      setPrivate(e.payload === '1', true)
    );
    return () => void off.then((fn) => fn()).catch(() => undefined);
  }, []);
  const { answerCloseAsk } = useWindowEvents({ dialogs });

  const crossfadeEnabled = Boolean(pluginStates['crossfade']);
  const miniLyricsOn = miniLyrics.useValue();
  const miniLyricsActive = Boolean(pluginStates['mini-player']) && miniLyricsOn;
  const automixOn = automix.useValue();
  const gaplessOn = gaplessAlbums.useValue();
  const crossfadeEnabledRef = useLatest(crossfadeEnabled);
  const streams = useStreams({ player });
  const { prefetchStream } = streams;

  const isSaved = currentTrack ? likedIdSet.has(currentTrack.id) || trackRating === 'LIKE' : false;
  const isSavedRef = useLatest(isSaved);
  const nav = useNavigation({ feeds, searchBoxRef, lyricsState, library });
  const { activeTab, activeTabRef, backDepth, navigateTo, openLibrary, openPlayer } = nav;
  const cinema = useCinema(activeTab === 'player' && !!currentTrack);
  const toggleCinema = () => {
    if (cinema.on) return cinema.setCinema(false);
    if (!currentTrack) return;
    if (activeTab !== 'player') openPlayer();
    cinema.setCinema(true);
  };
  useLyricLine({ player, lyricsState, nav });

  useReleaseWatch(lang, libAuthed);
  useGuestLibrary(lang, !authBootstrapping && !libAuthed, libAuthed);
  const openNewReleases = useCallback(() => navigateTo('new_releases'), [navigateTo]);
  useEffect(() => {
    document.documentElement.lang = lang;
  }, [lang]);
  const { handleSearch } = useSearch({ feeds, lang, nav });
  const home = useHome({ feeds, lang, setLang, t, prefetchStream, nav });
  const { changeLanguage, changeRegion } = home;

  const browse = useBrowse({ feeds, lang, t, nav });
  const { openBrowsePage, openCollectionPage } = browse;
  const pageHistory = useHistoryNav({
    feeds,
    searchBoxRef,
    library,
    nav,
    home,
    browse,
  });
  const libraryActions = useLibrary({ library, lang, nav });
  const { loadUserPlaylists, loadLibrary } = libraryActions;
  const account = useAccount({
    feeds,
    player,
    dialogs,
    library,
    lang,
    persistSessionIfWanted,
    home,
    libraryActions,
  });
  const { importBrowserSession, handleLogin, cancelLogin } = account;
  const accountSwitch = useAccountSwitch({
    feeds,
    player,
    dialogs,
    library,
    lang,
    home,
    libraryActions,
    handleLogin,
  });
  const lyricsLoader = useLyricsLoader({ player, castState, lyricsState, lang, pluginStates });
  const progressUi = useProgressPaint({ player });
  const { progressTimeElRef, progressScrubRef, paintProgressUi } = progressUi;
  const playback = usePlayback({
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
  });
  const { loadTrack } = playback;
  const radioQueue = useRadio({ player, langRef });
  const { radio, radioRef, resetRadio, loadRadioChips, tuneRadio } = radioQueue;
  const playItems = usePlayItems({
    feeds,
    player,
    lang,
    nav,
    browse,
    playback,
    resetRadio,
    loadRadioChips,
  });
  const { handleItemClick } = playItems;

  // Rust bez okna pomija według listy z planu, więc nowa blokada musi do niego dojść od razu
  useEffect(() => subscribeFilters(() => window.dispatchEvent(new Event(PLAN_CHANGED_EVENT))), []);
  const autoplay = useAutoplayRadio({ player, lang, playback, radioRef });
  const { radioLangRef } = autoplay;
  const transport = useTransport({ player, castState, progressUi, playback, autoplay });
  const { startCast } = useCastControl({
    player,
    castState,
    lyricsState,
    progressUi,
    playback,
    transport,
  });
  const modes = useQueueModes({ player, castState, autoplay });
  const ratings = useRatings({
    player,
    library,
    trackRating,
    setTrackRatingState,
    lang,
    t,
  });
  const { applyTrackRating, toggleSave, toggleDislike } = ratings;
  const targets = usePlaylistTargets({
    feeds,
    player,
    library,
    dialogs,
    nav,
    lang,
    t,
    loadUserPlaylists,
    loadLibrary,
  });
  const { addCurrentToPlaylist, listTargets } = targets;
  const seek = useSeek({
    player,
    castState,
    lyricsState,
    progressTimeElRef,
    lastRoomPushRef,
    activeTabRef,
    progressScrubRef,
    paintProgressUi,
  });
  const { seekTo } = seek;
  const volumeUi = useVolume({
    currentTrack,
    activeTab,
    setVolume,
    isMuted,
    setIsMuted,
    castActiveRef,
    castSetVolume,
    shownVolume,
    shownMuted,
    volumeRef,
    audio,
  });
  const controls = useControls({
    playItems,
    transport,
    modes,
    toggleSave,
    toggleDislike,
    seekTo,
  });
  useAudioEvents({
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
  });
  useFavoritesSave({ library, t });

  useEffect(() => {
    const streamCache = streamCacheRef.current;
    window.__zenithCacheCleanup = clearCaches;
    return () => {
      audio.pause();
      audio.src = '';
      audio.load();
      clearCaches();
      streamCache.clear();
      window.__zenithCacheCleanup = undefined;
    };
  }, [audio, streamCacheRef]);
  const { loadTrackRef } = useStartup({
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
  });
  usePrefetch({ plugins, feeds, player, streams, nav });
  const { showSplash, splashLeaving } = useSplash({ dialogs });
  const sound = useSound({ player, pluginStates });
  const { hotkeyActionRef } = useSystemControls({
    pageHistory,
    seek,
    player,
    castState,
    modes,
    controls,
    sound,
    setVolumeTo: volumeUi.setVolumeTo,
  });
  const { openSettingsRef, runAction } = useShortcuts({
    pageHistory,
    searchInputRef,
    dialogs,
    nav,
    cinema,
    toggleCinema,
    player,
    plugins,
    hotkeyActionRef,
  });
  const menu = useTrackMenu({ player, dialogs, library, trackRating, streams });
  useDuckOnVoice({ player, plugins });
  const pages = useTrackPages({
    player,
    activeTab,
    t,
    openBrowsePage,
    openCollectionPage,
    radioLangRef,
  });
  const trackActions = useTrackActions({
    feeds,
    player,
    lang,
    t,
    filter,
    resetRadio,
    loadRadioChips,
    playItems,
    autoplay,
    controls,
    menu,
  });
  const { startFromVideoRef } = trackActions;
  useTrackDrag((tracks) => {
    if (tracks.every((x) => savedTracks.some((s) => s.id === x.id))) pushToast(t.saved, 'info');
    const batch = { tail: Promise.resolve<unknown>(null) };
    for (const track of tracks) applyTrackRating('LIKE', track, batch);
  });
  const links = useMusicLinks({
    library,
    dialogs,
    searchBoxRef,
    langRef,
    navigateTo,
    openNewReleases,
    handleSearch,
    openBrowsePage,
    openCollectionPage,
    loadUserPlaylists,
    handleItemClick,
    startFromVideoRef,
  });
  useDbHealth();
  useLinkEvents({ links, player, castState, controls, hotkeyActionRef, openSettingsRef });
  const karaoke = useKaraoke({
    player,
    castState,
    langRef,
    t,
    loadTrackRef,
  });
  useRelayCommands({ langRef });

  const isContentTab = activeTab !== 'player';

  const ambientGlowOn = pluginStates['ambient-glow'];
  const video = useMusicVideo({ player, t, pluginStates, loadTrack });
  const coverForTheme = currentTrack && trackCover(currentTrack);
  const colorSource = useColorSource();
  useEffect(() => {
    const tint = colorSource === 'cover';
    // gotowy motyw ma własne kolory i własną poświatę, okładka by je nadpisała
    if ((ambientGlowOn && !paletteOf(colorSource)) || tint)
      void applyCoverTheme(coverForTheme, { glow: ambientGlowOn, tint });
    else resetCoverTheme();
  }, [coverForTheme, ambientGlowOn, colorSource]);
  useAutoDownloads({
    lang,
    saved: savedTracks,
    account: accountLikes,
    setAccount: setAccountLikes,
    signedIn: libAuthed,
    playing: currentTrack?.id ?? null,
    keep: keepTrack,
  });
  const openPin = useCallback(
    (item: Pin) => {
      const collection = collectionOf(item.id);
      if (collection !== null) openLibrary('collections', `lib:${collection}`);
      else if (sidebarClickPlan(item).kind === 'browse-page' && item.type !== 'artist')
        void openCollectionPage(item);
      else void handleItemClick(item);
    },
    [handleItemClick, openCollectionPage, openLibrary]
  );
  const shown = useShownFeeds({ feeds, library, plShelf, lang, t, filter, nav, playItems });

  const currentId = currentTrack?.id;
  useEffect(() => {
    if (currentId) skipIfHidden(currentId, playingFromIdRef.current);
  }, [currentId, filters, playingFromIdRef]);
  useExplicitFilter({ feeds, player, filter, home });
  const opened = useOpenedCollection({
    feeds,
    player,
    library,
    lang,
    t,
    filter,
    nav,
    playItems,
    applyTrackRating,
    addCurrentToPlaylist,
    trackActions,
    loadLibrary,
    askUploads: dialogs.setUploadsAsk,
  });
  const pickSuggestion = useCallback(
    (item: Track) => void handleItemClick(item),
    [handleItemClick]
  );
  const queueView = useQueueActions({
    player,
    dialogs,
    library,
    lang,
    t,
    libraryActions,
    progressUi,
    playback,
    listTargets,
    controls,
    loadTrackRef,
    trackActions,
  });
  const { sortProgress, queueActions } = queueView;

  const canGoBack = activeTab === 'player' || backDepth > 0;

  return (
    <div className={`zenith-app${cinema.on ? ' cinema' : ''}${cinema.idle ? ' idle' : ''}`}>
      <PlaybackEffects
        plugins={plugins}
        player={player}
        castState={castState}
        nav={nav}
        lyricsState={lyricsState}
        library={library}
        feeds={feeds}
        progressUi={progressUi}
        playback={playback}
        transport={transport}
        controls={controls}
        modes={modes}
        seek={seek}
        trackActions={trackActions}
        cinema={cinema}
        pluginStates={pluginStates}
        discordClientId={discordClientId}
        crossfadeEnabled={crossfadeEnabled}
        automixOn={automixOn}
        gaplessOn={gaplessOn}
        miniLyricsActive={miniLyricsActive}
        isSaved={isSaved}
        isSavedRef={isSavedRef}
        setVolumeTo={volumeUi.setVolumeTo}
        radioRef={radioRef}
        radioLangRef={radioLangRef}
        langRef={langRef}
        lastRoomPushRef={lastRoomPushRef}
        saveAllRef={saveAllRef}
      />
      <ToastHost lang={lang} />
      {showOnboarding && (
        <Suspense fallback={null}>
          <Onboarding
            lang={lang}
            open={showOnboarding}
            onClose={() => setShowOnboarding(false)}
            onSignIn={() => void handleLogin()}
            onImportSession={importBrowserSession}
            onLanguage={changeLanguage}
            onRegion={changeRegion}
            onMoveMusic={() => dialogs.setMoveLink('')}
            pluginStates={pluginChoices}
            togglePlugin={togglePlugin}
            libAuthed={libAuthed}
          />
        </Suspense>
      )}
      {loginBusy && (
        <div className="login-busy-overlay" aria-live="polite">
          <div className="login-busy-card">
            <span className="login-busy-spinner" aria-hidden />
            {t.loginInProgress}
            <button
              type="button"
              className="login-busy-cancel no-window-drag"
              onClick={() => void cancelLogin()}
            >
              {t.loginCancel}
            </button>
          </div>
        </div>
      )}
      {showSplash && (
        <div className={`startup-splash ${splashLeaving ? 'leaving' : ''}`}>
          <div className="startup-splash-title">Zenith</div>
          <div className="startup-splash-subtitle">tonieninja</div>
        </div>
      )}
      <div className="global-glass-bg">
        <div className={`glass-static-backdrop ${currentTrack ? 'has-track' : ''}`} />
        <div className="glass-overlay-dark" />
      </div>

      <TitleBar
        nav={nav}
        account={account}
        accountSwitch={accountSwitch}
        links={links}
        library={library}
        dialogs={dialogs}
        searchInputRef={searchInputRef}
        searchBoxRef={searchBoxRef}
        lang={lang}
        t={t}
        handleSearch={handleSearch}
        pickSuggestion={pickSuggestion}
      />

      <div className="app-main-layout">
        <Sidebar
          nav={nav}
          home={home}
          browse={browse}
          pageHistory={pageHistory}
          feeds={feeds}
          library={library}
          dialogs={dialogs}
          hasTaste={hasTaste}
          t={t}
          openPin={openPin}
          canGoBack={canGoBack}
        />

        <div className="main-column">
          <main className="content-area">
            {activeTab === 'player' && currentTrack && pluginStates['visualizer'] && (
              <Watch live={playing}>
                {(on) => <Visualizer audio={audioRef.current} playing={on && !cast.status} />}
              </Watch>
            )}
            {activeTab === 'player' && currentTrack && (
              <PlayerView
                currentTrack={currentTrack}
                player={player}
                castState={castState}
                lyricsState={lyricsState}
                lang={lang}
                t={t}
                plugins={plugins}
                isSaved={isSaved}
                nav={nav}
                cinema={cinema}
                toggleCinema={toggleCinema}
                lyricsLoader={lyricsLoader}
                radioQueue={radioQueue}
                playItems={playItems}
                ratings={ratings}
                targets={targets}
                seek={seek}
                volumeUi={volumeUi}
                pages={pages}
                karaoke={karaoke}
                video={video}
                queueView={queueView}
                transport={transport}
              />
            )}

            {isContentTab && (
              <div className="content-scrollable">
                {activeTab === 'recap' ? (
                  <Suspense fallback={null}>
                    <RecapView
                      lang={lang}
                      authed={libAuthed}
                      onSaved={() => void loadUserPlaylists()}
                      onPlay={(track, list) =>
                        void handleItemClick(track, t.recapTopTracks, list, true)
                      }
                    />
                  </Suspense>
                ) : activeTab === 'settings' ? (
                  <SettingsView
                    feeds={feeds}
                    player={player}
                    dialogs={dialogs}
                    library={library}
                    lang={lang}
                    t={t}
                    persistSessionIfWanted={persistSessionIfWanted}
                    update={update}
                    plugins={plugins}
                    nav={nav}
                    home={home}
                    account={account}
                    playItems={playItems}
                  />
                ) : activeTab === 'library' ? (
                  <LibraryView
                    player={player}
                    dialogs={dialogs}
                    library={library}
                    lang={lang}
                    t={t}
                    nav={nav}
                    libraryActions={libraryActions}
                    account={account}
                    playItems={playItems}
                    openPin={openPin}
                    shown={shown}
                    opened={opened}
                    queueView={queueView}
                  />
                ) : (
                  <FeedView
                    feeds={feeds}
                    player={player}
                    dialogs={dialogs}
                    library={library}
                    hasTaste={hasTaste}
                    lang={lang}
                    t={t}
                    filter={filter}
                    nav={nav}
                    openNewReleases={openNewReleases}
                    handleSearch={handleSearch}
                    home={home}
                    browse={browse}
                    libraryActions={libraryActions}
                    account={account}
                    playItems={playItems}
                    shown={shown}
                    opened={opened}
                    queueView={queueView}
                  />
                )}
              </div>
            )}
          </main>

          <PlayerBar
            player={player}
            dialogs={dialogs}
            abLoop={abLoop}
            castState={castState}
            t={t}
            plugins={plugins}
            isSaved={isSaved}
            nav={nav}
            pageHistory={pageHistory}
            progressUi={progressUi}
            playItems={playItems}
            transport={transport}
            startCast={startCast}
            modes={modes}
            ratings={ratings}
            seek={seek}
            volumeUi={volumeUi}
            pages={pages}
          />

          <QueueDrawer
            open={queueOpen}
            queue={queue}
            queueIndex={queueIndex}
            t={t}
            onClose={queueActions.close}
            onSelectTrack={queueActions.select}
            onRemoveTrack={queueActions.remove}
            onReorder={queueActions.reorder}
            onClearQueue={queueActions.clear}
            onRemovePlayed={queueActions.removePlayed}
            onSave={() => void queueActions.save()}
            source={playingFrom}
            onSort={(by) => void queueActions.sort(by)}
            sortProgress={sortProgress}
            tempoSort={isNativeAudio()}
            radio={radio}
            onTuneRadio={tuneRadio}
          />
        </div>
      </div>

      <AppDialogs
        player={player}
        dialogs={dialogs}
        nerdSrc={nerdSrc}
        library={library}
        lang={lang}
        t={t}
        update={update}
        plugins={plugins}
        answerCloseAsk={answerCloseAsk}
        libraryActions={libraryActions}
        account={account}
        accountSwitch={accountSwitch}
        playItems={playItems}
        ratings={ratings}
        targets={targets}
        menu={menu}
        pages={pages}
        trackActions={trackActions}
        opened={opened}
      />
      {dialogs.paletteOpen && (
        <Suspense fallback={null}>
          <CommandPalette
            lang={lang}
            t={t}
            nav={nav}
            home={home}
            browse={browse}
            feeds={feeds}
            library={library}
            hasTaste={hasTaste}
            runAction={runAction}
            openPin={openPin}
            onSearch={(query) => searchBoxRef.current?.submit(query)}
            onPick={pickSuggestion}
            onRadioMany={() => dialogs.setRadioSeeds([])}
            onMoveMusic={() => dialogs.setMoveLink('')}
            onClose={() => dialogs.setPaletteOpen(false)}
          />
        </Suspense>
      )}
    </div>
  );
}
