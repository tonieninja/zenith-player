import {
  FAVORITES_MAX,
  mergeFavoriteTracks,
  readSavedTracks,
  favoritesSaved,
  persistFavorites,
} from './utils/favorites';
import { applyWheelVolume, isTypingEvent } from './utils/dom';
import {
  lazy,
  Suspense,
  type ComponentProps,
  type CSSProperties,
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react';
import { createPortal, flushSync } from 'react-dom';
import { invoke } from '@tauri-apps/api/core';
import { getVersion } from '@tauri-apps/api/app';
import { isLocalTrackId, isYouTubeVideoId } from './utils/covers';
import {
  forgetAccount,
  listAccounts,
  rememberAccount,
  switchAccount,
  type AccountInfo,
} from './api/accounts';
import { RecapView } from './components/RecapView';
import { getLocalRecs, getTasteProfile, MIN_TASTE_PLAYS } from './api/localRecs';
import { classifyPlaylist, removeTrack } from './api/playlistManager';
import { loadLocalLibrary, openDropped } from './api/localLibrary';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { openUrl } from '@tauri-apps/plugin-opener';
import {
  clearAuthCache,
  clearCaches,
  clearHomeBrowseCache,
  createPlaylist,
  renamePlaylist,
  deletePlaylist,
  addToPlaylist,
  searchSongsStrict,
  setTrackRating,
  inLibrary,
  setSaved,
  getTrackLikeStatus,
  nextLikeStatus,
  type TrackLikeStatus,
  isEditablePlaylist,
  toPlainPlaylistId,
  invalidateLibraryCache,
  getAccountProfile,
  getAudioStream,
  getExplore,
  moodBrowseIdFor,
  getForYou,
  getHomeFeed,
  getLibrary,
  peekLibraryCache,
  prefetchLibrary,
  extendLibrarySections,
  getLyrics,
  getMoodPage,
  moreBrowseId,
  getMoodPlaylist,
  loadPlaylistItems,
  prefetchPlaylist,
  AlreadyInPlaylistError,
  SessionExpiredError,
  getUserPlaylists,
  getWatchRelated,
  getRadioTracks,
  labels as ytmLabels,
  getRadioChips,
  isGeneratedMixId,
  getHomeNextPage,
  homeFeedKey,
  type HomeChip,
  getTrackRefs,
  getRelatedTracks,
  resolveLoginState,
  searchMusic,
  searchMusicPage,
  type SearchChip,
  isLoggedIn,
  waitForLogin,
  lastSessionCheckWasInconclusive,
  lastSessionCheckWasNetworkError,
  type LibraryCategory,
  type LyricsProvider,
  type LyricsResult,
  type PlaylistPrivacy,
  type RelatedResult,
  type OpenedCollection,
  type PlaylistInfo,
  type Section,
  type Track,
  type AccountProfile,
  getRememberLogin,
  setRememberLogin,
  getAgeBypass,
  findSongTwins,
  setAgeBypass,
  getArtistPage,
} from './api/youtube';
import {
  createAudio,
  isNativeAudio,
  isRestoredUi,
  takeAudioRestore,
  type PlayerAudio,
} from './audio/engine';
import { getDiscordClientId } from './plugins/discordPresence';
import { RowPlayIcon } from './components/ui/NowPlayingMark';
import { setNowPlaying } from './utils/nowPlaying';
import { lastFirst, lastPlaylist, rememberPlaylist } from './utils/lastPlaylist';
import { parseMusicLink, type MusicLink } from './utils/musicLink';
import { matchOnYoutube } from './api/spotify';
import {
  filtersChanged,
  filterSections,
  filtersSnapshot,
  hideTrack,
  isHidden,
  skipIfHidden,
  subscribeFilters,
  trackFilter,
} from './plugins/hiddenTracks';
import { HiddenTracksSetting } from './components/HiddenTracksSetting';
import { KEEP_AWAKE_KEY, keepAwakeSupported, syncKeepAwake } from './utils/keepAwake';
import { StartPageSetting, readStartPage } from './components/StartPageSetting';
import {
  ExploreView,
  FeedHero,
  FeedSkeleton,
  LibrarySkeleton,
  coverAttrs,
} from './components/FeedUI';
import { SearchBox, MAX_SEARCH_LENGTH, type SearchBoxHandle } from './components/search/SearchBox';
import { SearchResults } from './components/search/SearchResults';
import { MoodChips } from './components/feed/MoodChips';
import { RecapBanner } from './components/feed/RecapBanner';
import { LoadMoreSentinel } from './components/feed/LoadMoreSentinel';
import { MoodsGenresView } from './components/feed/MoodsGenresView';
import { QuickPicks, SectionRow } from './components/feed/FeedCarousel';
import { ArtistSkeleton, ArtistView, type ArtistPlayMode } from './components/feed/ArtistView';
import { CollectionView } from './components/feed/CollectionView';
import { UpNextItem } from './components/player/UpNextItem';
import { CoverVideo } from './components/player/CoverVideo';
import { WindowedList } from './components/ui/WindowedList';
import { QueueDrawer } from './components/queue/QueueDrawer';
import { RadioChips, type RadioState } from './components/queue/RadioChips';
import { ToastHost, pushToast } from './components/Toast';
import {
  browseIdFromMood,
  browseMoodId,
  isBrowseMood,
  isViewingPlaylist,
  itemClickPlan,
  sidebarClickPlan,
  ctxTrackAttr,
  hitsPlayIcon,
  trackTypeLabel,
  parseCtxTrackAttr,
  playingFromItem,
  withCollectionMeta,
  isVideoTrackId,
} from './utils/tracks';
import { SyncedLyricsRail } from './components/SyncedLyricsRail';
import { LyricsSearch } from './components/LyricsSearch';
import { LyricsSourceBar } from './components/LyricsSourceBar';
import { LyricsTools } from './components/LyricsTools';
import { LyricsSourcesSettings } from './components/LyricsSourcesSettings';
import { BackupSetting } from './components/BackupSetting';
import { HandoffSetting } from './components/RelaySettings';
import {
  karaokeInstall,
  karaokeSet,
  karaokeStatus,
  VOCALS_OFF_KEY,
  type KaraokeEvent,
} from './plugins/karaoke';
import type { RelayEvent } from './api/relay';
import { LocalFilesSetting, addLocalFolders } from './components/LocalFilesSetting';
import { LocalApiSetting } from './components/LocalApiSetting';
import { BrowserImport } from './components/BrowserImport';
import { RegionSetting } from './components/RegionSetting';
import { LicenseDialog } from './components/LicenseDialog';
import { ExplicitBadge } from './components/ui/ExplicitBadge';
import { VoteCounts } from './components/player/VoteCounts';
import { AutoUpdateSetting } from './components/AutoUpdateSetting';
import { LogsSetting, ReportSetting } from './components/LogsSetting';
import { addToCollection, listCollections, saveAsPlaylist, type Collection } from './api/library';
import { PanelGapSetting } from './components/PanelGapSetting';
import { CustomCssSetting } from './components/CustomCssSetting';
import { scrollBehavior } from './utils/motion';
import { AutostartSetting, Toggle } from './components/AutostartSetting';
import { WAVE_SEEK_KEY, waveMask } from './utils/waveform';
import {
  AudioOutputSettings,
  exclusiveNote,
  type ExclusiveNote,
} from './components/AudioOutputSettings';
import { PlainLyrics } from './components/PlainLyrics';
import { LIB_EMPTY_KEYS, LIBRARY_CATEGORIES, nextLibraryViewState } from './constants/library';
import {
  MINI_PLAYER_SYNC_MS,
  STREAM_CACHE_LIMIT,
  STREAM_CACHE_TTL,
  PREFETCH_PAUSE_AFTER_FAIL_MS,
  UI_PROGRESS_MS,
} from './constants/playback';
import { useScrubBar } from './hooks/useScrubBar';
import { contextMenuCoords, menuKeyIndex, PopoverMenu } from './components/ui/PopoverMenu';
import { ModalOverlay, escapeTopModal, modalOpen } from './components/ui/ModalOverlay';
import { clickOnKey, sliderKeyValue } from './components/ui/keyboard';
import { CastButton } from './components/player/CastButton';
import { SleepTimerButton } from './components/player/SleepTimerButton';
import { NerdStats } from './components/player/NerdStats';
import {
  castCmd,
  castErrorText,
  castLoad,
  castPosition,
  playbackPosition,
  useCast,
  type CastDevice,
} from './hooks/useCast';
import {
  currentLang,
  errorText,
  isDefiniteStreamFailure,
  LANGUAGES,
  streamStuckAsksSignIn,
  streamStuckMessage,
  translations,
  type Language,
} from './i18n';
import { AUX_WINDOW_PLUGINS, CORE_SETTINGS_IDS, pluginManager } from './plugins';
import { TRAY_CLOSE_ASKED, syncCloseToTray } from './plugins/systemTray';
import { isDisliked, markDisliked, skipIfDisliked } from './plugins/skipDisliked';
import {
  checkExplicit,
  dropExplicit,
  setHideExplicit,
  skipIfExplicit,
} from './plugins/hideExplicit';
import { isPrivate, setPrivate, subscribePrivate } from './plugins/privateSession';
import { linuxHotkeysOptOut, pushHotkeyBindings, syncGlobalHotkeys } from './plugins/globalHotkeys';
import {
  abLoopPhase,
  cycleAbLoop,
  getAbLoop,
  registerAbLoopSink,
  subscribeAbLoop,
} from './plugins/abLoop';
import { sponsorBlockJump } from './plugins/sponsorBlock';
import { downloadTrack, getBulk, subscribeBulk } from './plugins/offlineDownloads';
import { snapHoverEnd, snapHoverStart } from './utils/snapLayouts';
import { isMac } from './utils/auxWindow';
import { playLogRepeat, playLogSwitch, playLogTick } from './utils/playLog';
import { discoverSection, peekDiscoverSection } from './plugins/discover';
import { registerAutoPauseCallback } from './plugins/autoPauseBlur';
import { Select } from './components/ui/Select';
import {
  addFolder,
  groupPlaylists,
  loadFolders,
  moveToFolder,
  removeFolder,
  renameFolder,
  saveFolders,
  toggleFolder,
  type FolderState,
  committedPlaylistDescription,
  committedPlaylistTitle,
  isCommitKey,
} from './utils/playlists';
import {
  getAutomix,
  getCrossfadeSeconds,
  getGaplessAlbums,
  PLAN_CHANGED_EVENT,
  GAPLESS_LEAD_SECS,
  GAPLESS_PREROLL_SECS,
  isAlbumCollectionId,
  otherAlbum,
  planAutoTransition,
} from './plugins/crossfade';
import { padNeedsWindow, registerDualSenseHandler } from './plugins/dualSense';
import { lastfmPlugin } from './plugins/lastfm';
import { listenbrainzPlugin } from './plugins/listenbrainz';
import { ytmHistoryPlugin } from './plugins/ytmHistory';
import { applyListenDelta, flushListenStats } from './plugins/statsTracker';
import { flushPrefs } from './utils/prefsMirror';
import { getWebhookUrl, markWebhookSent } from './plugins/webhook';
import { isAiArtist } from './plugins/skipAiMusic';
import { isBlocked, readBlocked, saveBlocked, skipCurrent } from './plugins/blockArtists';
import { listeningHistoryPlugin } from './plugins/listeningHistory';
import { bindFx } from './plugins/equalizer';
import {
  pushRemoteLyrics,
  pushRemoteMessage,
  pushRemoteState,
  registerRemotePusher,
  startRemote,
  stopRemote,
  type RemoteCommand,
  type RemoteTrack,
} from './plugins/remoteControl';
import { startDuckMonitor, stopDuckMonitor } from './plugins/duckOnVoice';
import { getFadePauseMs } from './plugins/fadeOnPause';
import {
  broadcastRoom,
  getRoomCode,
  isRoomHost,
  registerRoomStatusHandler,
  createRoomFollower,
  registerRoomSyncHandler,
  unregisterRoomSyncHandler,
} from './plugins/listeningRoom';
import {
  getLyricsSyncOffset,
  OVERLAY_SETTINGS_EVENT,
  pushLyricsOverlay,
  setMiniLyricsTarget,
} from './plugins/lyricsOverlay';
import { registerMediaSessionHandlers, setMprisExtras, setMprisRate } from './plugins/mediaSession';
import { miniLyrics, pushMiniPlayerState } from './plugins/miniPlayer';
import { getPreloadDepth } from './plugins/preloadNext';
import {
  loadPersistedQueue,
  playOnStart,
  savePersistedProgress,
  savePersistedQueue,
  unshuffledOrder,
} from './plugins/queuePersist';
import {
  remembers,
  saveLoopMode,
  saveMuted,
  saveShowRemaining,
  startupLoopMode,
  startupMuted,
  startupShowRemaining,
} from './plugins/rememberSession';
import { saveRememberedVolume, startupVolume } from './plugins/rememberVolume';
import { registerKeyboardHandler, setupKeyboardShortcuts } from './plugins/keyboardShortcuts';
import { copyShareCardToClipboard } from './plugins/shareCard';
import { copyTrackLink } from './plugins/copyTrackLink';
import {
  getSleep,
  registerSleepTimerCallback,
  setSleep,
  sleepHolds,
  sleepInMinutes,
  sleepSecondsLeft,
  sleepStopsHere,
  subscribeSleep,
} from './plugins/sleepTimer';
import {
  getPlaybackPitch,
  getPlaybackReverb,
  getPlaybackSpeed,
  getSkipSilence,
  getTrimTails,
  PLAYBACK_SPEEDS,
  setPlaybackSpeed,
} from './plugins/playbackSpeed';
import { cancelRamps, rampVolume, rampVolumeAsync } from './plugins/smoothVolume';
import type { LoopMode, ViewTab } from './types/views';
import {
  getActiveLyricIndex,
  secondsUntilLyricChange,
  setActiveLyricLine,
  useActiveLyricLine,
} from './lyrics/active';
import { applyCoverTheme, resetCoverTheme } from './utils/coverTheme';
import {
  barDurationForTrack,
  formatTime,
  knownDurationSec,
  decidePrevious,
  pickPrevPosition,
  popPlayHistory,
  pushPlayHistory,
  replaceUpcoming,
} from './utils/playback';
import { clearLyricsCache, lyricsUnreachable, retryUnreachable } from './lyrics/fetch';
import {
  enabledSources,
  guestLyricsConfig,
  lyricsSourcesKey,
  lyricsUpgrade,
  useLyricsPrefs,
} from './lyrics/prefs';
import { setLightLyrics, useLightLyrics } from './lyrics/light';
import { romanizeLyrics, translateLyrics } from './lyrics/extras';
import { saveLyricsFix } from './lyrics/fixes';
import { useLyricsScale } from './lyrics/scale';
import {
  checkGithubUpdate,
  checkSignedUpdate,
  DONATE_URL,
  GITHUB_RELEASES,
  GITHUB_REPO,
  installPendingUpdate,
  stageUpdateSilently,
  isRpmUpdateBlocked,
} from './utils/appUpdate';
import { resetOnboarding, shouldShowOnboarding } from './utils/onboarding';
import {
  markUpdateShown,
  updateShown,
  UpdateDialog,
  type UpdateOffer,
} from './components/UpdateDialog';
import { smartShuffle } from './utils/smartShuffle';
import {
  hiddenShelfEntry,
  isShelfHidden,
  loadHiddenShelves,
  clearHomeSnapshot,
  loadHomeSnapshot,
  QUICK_PICKS_SHELF,
  saveHiddenShelves,
  saveHomeSnapshot,
  shelfKey,
  stableOrderSections,
  upsertSections,
} from './utils/feed';
import { queueSplice } from './utils/queueSync';
import {
  addedEnd,
  autoplaySimilar,
  insertAdded,
  moveInQueue,
  shuffleUpcoming,
  unshuffle,
  asSource,
} from './utils/queue';
import {
  QUEUE_SORT_MAX,
  sortUpcoming,
  trackFeel,
  type QueueSortBy,
  type TrackFeel,
} from './api/feel';
import { streamCacheSet } from './utils/streamCache';
import {
  installMaximizeStateHandler,
  installWindowOcclusionHandlers,
} from './utils/windowOcclusion';
import {
  Home,
  Compass,
  Sparkles,
  ChartColumn,
  Library,
  Play,
  Pause,
  SkipBack,
  SkipForward,
  Volume2,
  Volume1,
  VolumeX,
  Shuffle,
  Repeat,
  Repeat1,
  Plus,
  RefreshCw,
  Disc3,
  MicVocal,
  Cast,
  ListMusic,
  Settings2,
  Heart,
  ListPlus,
  Check,
  MoreHorizontal,
  Settings,
  Puzzle,
  PanelLeftClose,
  PanelLeftOpen,
  X,
  ChevronLeft,
  ChevronRight,
  UserCircle,
  VenetianMask,
  Share2,
  Minus,
  Square,
  Maximize2,
  LogOut,
  Loader2,
  Folder,
  FolderOpen,
  Archive,
  HardDrive,
  LifeBuoy,
} from 'lucide-react';
import { useLatest } from './hooks/useLatest';
import {
  restoreScroll,
  saveUiSnapshot,
  takeUiSnapshot,
  type ArtistPageState,
  type UiSnapshot,
} from './utils/uiSnapshot';
import './App.css';

const Onboarding = lazy(() =>
  import('./components/Onboarding').then((m) => ({ default: m.Onboarding }))
);
const PluginsPanel = lazy(() =>
  import('./components/PluginsPanel').then((m) => ({ default: m.PluginsPanel }))
);
const PlaylistManager = lazy(() =>
  import('./components/PlaylistManager').then((m) => ({ default: m.PlaylistManager }))
);
const LocalLibrary = lazy(() =>
  import('./components/LocalLibrary').then((m) => ({ default: m.LocalLibrary }))
);
const TagsDialog = lazy(() =>
  import('./components/LocalLibrary').then((m) => ({ default: m.TagsDialog }))
);
const CollectionDialog = lazy(() =>
  import('./components/LocalLibrary').then((m) => ({ default: m.CollectionDialog }))
);

const appWindow = getCurrentWindow();
const FAVORITES_ID = '__favorites';

// resztę wtyczek i pilota bez okna robi Rust, a polubienie czy tasowanie budzą ukryte okno na żądanie
function tellKeepUi() {
  const keep =
    (pluginManager.isEnabled('dualsense-pad') && padNeedsWindow()) ||
    // wyciszanie przy mówieniu robi Rust, więc samo okno trzyma tylko silnik z przeglądarki
    (pluginManager.isEnabled('duck-on-voice') && !isNativeAudio()) ||
    // gospodarz pokoju nadaje bez okna z Rusta, a gość słucha przez gniazdo, które żyje w oknie
    (pluginManager.isEnabled('listening-room') && !!getRoomCode() && !isRoomHost()) ||
    // kolejkę „Pobierz całość” prowadzi okno
    !!getBulk();
  void invoke('ui_keep', { keep }).catch(() => undefined);
}

const FOR_YOU_ID = '__foryou';
// typ 'artist' odróżnia listę utworów wykonawcy od albumu, choć obie mają id OLAK5uy
const artistSongsTrack = (p: ArtistPageState, id: string): Track => ({
  id,
  type: 'artist',
  title: p.header?.name || p.avatar.title,
  artist: p.header?.name || p.avatar.title,
  cover: p.avatar.cover,
  coverSmall: p.avatar.coverSmall,
  coverLarge: p.avatar.coverLarge,
});
const YTM_HISTORY_ASKED = 'zenith_ytm_history_asked';
const SIDEBAR_COLLAPSED_KEY = 'zenith_sidebar_collapsed';
const IS_MAC = isMac();
const MANUAL_FADE_SECS = 0.35;
const uiLang = currentLang;

const auxWindowExists = (label: string) =>
  WebviewWindow.getByLabel(label).then(Boolean, () => false);

type FeedLoadTab = 'home' | 'explore' | 'mood' | 'search';
type DbHealth = 'restored' | 'fresh' | 'unavailable';

/** Strona do przycisku Wstecz: dane zostają w pamięci, więc powrót nie pobiera niczego od nowa. */
type BackEntry = Pick<
  UiSnapshot,
  | 'tab'
  | 'activeMood'
  | 'browseTitle'
  | 'browseEmptyKind'
  | 'sections'
  | 'searchQuery'
  | 'searchChips'
  | 'libCategory'
  | 'collection'
  | 'artistPage'
  | 'scrollTop'
>;
const BACK_LIMIT = 30;
const backKey = (e: Omit<BackEntry, 'scrollTop'>) =>
  [e.tab, e.activeMood, e.searchQuery, e.browseTitle, e.artistPage?.id, e.libCategory].join('|');
const FEED_LOADING_INITIAL: Record<FeedLoadTab, boolean> = {
  home: false,
  explore: false,
  mood: false,
  search: false,
};

function PlayerLyricsRail(props: Omit<ComponentProps<typeof SyncedLyricsRail>, 'idx'>) {
  const idx = useActiveLyricLine();
  return <SyncedLyricsRail {...props} idx={idx} />;
}

export default function App() {
  const [sections, setSections] = useState<Section[]>([]);
  const [homeSections, setHomeSections] = useState<Section[]>([]);
  const [exploreSections, setExploreSections] = useState<Section[]>([]);
  const [currentTrack, setCurrentTrack] = useState<Track | null>(null);
  const hotkeyActionRef = useRef<((action: string) => void) | null>(null);
  const [queue, setQueue] = useState<Track[]>([]);
  const [queueIndex, setQueueIndex] = useState(0);
  const [playingFrom, setPlayingFrom] = useState<string | null>(null);
  const [related, setRelated] = useState<RelatedResult | null>(null);
  const [relatedLoading, setRelatedLoading] = useState(false);
  const [relatedFailed, setRelatedFailed] = useState(false);
  const [panelTab, setPanelTab] = useState<'upnext' | 'related'>('upnext');
  const [lyrics, setLyrics] = useState<LyricsResult | null>(null);
  const [lyricsLoading, setLyricsLoading] = useState(false);
  const [lyricsProvider, setLyricsProvider] = useState<LyricsProvider>('Auto');
  const lyricsProviderRef = useRef<LyricsProvider>('Auto');
  const lastHydrateKeyRef = useRef('');
  const trackSwitchingRef = useRef(false);
  const [feedLoading, setFeedLoading] =
    useState<Record<FeedLoadTab, boolean>>(FEED_LOADING_INITIAL);
  // zatwierdzone zapytanie; wpisywany tekst trzyma SearchBox, żeby znaki nie renderowały App
  const [searchQuery, setSearchQuery] = useState('');
  const [searchChips, setSearchChips] = useState<SearchChip[]>([]);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const searchBoxRef = useRef<SearchBoxHandle | null>(null);
  useEffect(() => searchBoxRef.current?.setText(searchQuery), [searchQuery]);
  const [isSettingsOpen, setIsSettingsOpen] = useState(false);
  const [lyricsSourcesOpen, setLyricsSourcesOpen] = useState(false);
  // id utworu, dla którego otwarto szukanie; po zmianie utworu pole samo znika
  const [lyricsSearchFor, setLyricsSearchFor] = useState<string | null>(null);
  const [isMaximized, setIsMaximized] = useState(false);
  const macDblClickAt = useRef<[number, number] | null>(null);
  const [isPluginsOpen, setIsPluginsOpen] = useState(false);
  const [queueOpen, setQueueOpen] = useState(false);
  const [sortProgress, setSortProgress] = useState<{ done: number; total: number } | null>(null);
  const sortBusyRef = useRef(false);
  const [nerdOpen, setNerdOpen] = useState(false);
  const [buffering, setBuffering] = useState(false);
  const [shareCardOk, setShareCardOk] = useState(false);
  const [abLoop, setAbLoop] = useState(getAbLoop);
  useEffect(() => subscribeAbLoop(setAbLoop), []);
  const [activeTab, setActiveTab] = useState<ViewTab>('home');
  const [prevTab, setPrevTab] = useState<ViewTab>('home');
  const [quickPicks, setQuickPicks] = useState<Track[]>([]);
  const [homeChips, setHomeChips] = useState<HomeChip[]>([]);
  const [homeHasMore, setHomeHasMore] = useState(false);
  const [homeMoreTick, setHomeMoreTick] = useState(0);
  // bez wskaźnika pod listą koniec Głównej offline wygląda jak koniec treści
  const [homeMore, setHomeMore] = useState<'idle' | 'loading' | 'error'>('idle');
  const [hiddenShelves, setHiddenShelves] = useState(loadHiddenShelves);
  const [activeMood, setActiveMood] = useState<string | null>(null);
  const [browseTitle, setBrowseTitle] = useState<string | null>(null);
  const [artistPage, setArtistPage] = useState<ArtistPageState | null>(null);
  const [browseEmptyKind, setBrowseEmptyKind] = useState<'episodes' | 'collection' | null>(null);
  const [searchFailed, setSearchFailed] = useState(false);
  const [showSplash, setShowSplash] = useState(() => !isRestoredUi());
  const [splashLeaving, setSplashLeaving] = useState(false);

  const audioRef = useRef<PlayerAudio | null>(null);
  const nerdSrc = useCallback(() => audioRef.current?.src ?? '', []);
  const loadGenRef = useRef(0);
  const streamFailStreakRef = useRef(0);
  const streamErrorRetryRef = useRef<string | null>(null);
  const streamAltTriedRef = useRef<string | null>(null);
  const playingFromIdRef = useRef<string | null>(null);
  const progressRef = useRef(0);
  const audioDurationTrackIdRef = useRef<string | null>(null);
  const syncDurationFromAudioRef = useRef<() => void>(() => {});
  const playingAlbumRef = useRef(false);
  const forceBlendRef = useRef(false);
  const prerollForRef = useRef<string | null>(null);
  const streamCacheRef = useRef<Map<string, { url: string; ts: number }>>(new Map());
  const lyricsReqIdRef = useRef(0);
  const lyricsRetryRef = useRef<(() => void) | null>(null);
  const relatedReqIdRef = useRef(0);
  const progressFillRef = useRef<HTMLDivElement>(null);
  const progressHandleRef = useRef<HTMLDivElement>(null);
  const progressTimeElRef = useRef<HTMLSpanElement>(null);
  const durationTimeElRef = useRef<HTMLSpanElement>(null);
  const lastRoomPushRef = useRef(0);
  const preloadDoneRef = useRef(new Set<string>());
  const [isPlaying, setIsPlaying] = useState(false);
  const [duration, setDuration] = useState(0);
  const [showRemaining, setShowRemaining] = useState(startupShowRemaining);
  const showRemainingRef = useLatest(showRemaining);
  const [waveSeek, setWaveSeek] = useState(() => localStorage.getItem(WAVE_SEEK_KEY) === '1');
  const [keepAwake, setKeepAwake] = useState(() => localStorage.getItem(KEEP_AWAKE_KEY) === '1');
  const [sidebarCollapsed, setSidebarCollapsed] = useState(
    () => localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === '1'
  );
  const [wave, setWave] = useState<string | null>(null);
  const [volume, setVolume] = useState(() => startupVolume() ?? 0.8);
  // okno odbudowane z zasobnika bierze wyciszenie z grającego silnika, nie z zapisu
  const [isMuted, setIsMuted] = useState(() => !isRestoredUi() && startupMuted());
  const castEndRef = useRef<(error: string) => void>(() => undefined);
  const cast = useCast((error) => castEndRef.current(error));
  const {
    activeRef: castActiveRef,
    connect: castConnect,
    seek: castSeek,
    setVolume: castSetVolume,
    setMuted: castSetMuted,
  } = cast;
  const castStatusRef = useLatest(cast.status);
  // w trakcie wczytywania na telewizorze stan poprzedniego utworu nie może trafić na pasek ani do wtyczek
  const castBusyRef = useRef(false);
  const playbackTime = useCallback(
    () =>
      playbackPosition(
        castActiveRef.current,
        castBusyRef.current ? null : castStatusRef.current,
        audioRef.current?.currentTime ?? 0,
        progressRef.current
      ),
    [castActiveRef, castStatusRef]
  );
  const playbackRunning = useCallback(() => {
    if (castActiveRef.current) return castStatusRef.current?.player === 'PLAYING';
    return !!audioRef.current && !audioRef.current.paused;
  }, [castActiveRef, castStatusRef]);
  // linia tekstu i nakładki: lokalnie prowadzi je timeupdate, przy castowaniu pętla stanu telewizora
  const lyricsAtRef = useRef<(t: number) => void>(() => undefined);
  const castPlayer = cast.status?.player ?? '';
  const shownVolume = cast.status ? cast.status.volume : volume;
  const shownMuted = cast.status ? cast.status.muted : isMuted;
  const [coverVolHint, setCoverVolHint] = useState<number | null>(null);
  const coverVolHintTimer = useRef(0);
  const coverWheelRef = useRef<HTMLDivElement | null>(null);
  const [loopMode, setLoopMode] = useState<LoopMode>(startupLoopMode);
  const [shuffleOn, setShuffleOn] = useState(false);
  const originalQueueRef = useRef<Track[] | null>(null);
  const shuffleOnRef = useLatest(shuffleOn);
  const playHistoryRef = useRef<string[]>([]);
  const autoFadeTrackRef = useRef<string | null>(null);
  const autoFadePendingRef = useRef(false);
  const lastAutoFadeAtRef = useRef(0);
  const overlayPluginsOnRef = useRef(false);
  const secondScreenLyricsRef = useRef(false);
  const activeLyricLineRef = useRef(-1);
  const lyricsSyncOffsetRef = useRef(getLyricsSyncOffset());
  const songId = currentTrack?.id;
  useLayoutEffect(() => {
    lyricsSyncOffsetRef.current = getLyricsSyncOffset(songId);
  }, [songId]);
  const overlayMetaRef = useRef({
    trackId: '',
    title: '',
    artist: '',
    coverUrl: '',
    miniCover: '',
    syncedLen: 0,
    textLen: 0,
    provider: '',
  });

  const [libAuthed, setLibAuthed] = useState(false);
  // półki z własnej historii działają bez konta, więc „Dla Ciebie” pokazujemy też po samym słuchaniu
  const [hasTaste, setHasTaste] = useState(false);
  useEffect(() => {
    void getTasteProfile()
      .then((p) => setHasTaste(p.plays >= MIN_TASTE_PLAYS))
      .catch(() => undefined);
  }, []);
  const [sessionExpired, setSessionExpired] = useState(false);
  const [isOffline, setIsOffline] = useState(() => !navigator.onLine);
  useEffect(() => {
    const on = () => setIsOffline(false);
    const off = () => setIsOffline(true);
    window.addEventListener('online', on);
    window.addEventListener('offline', off);
    return () => {
      window.removeEventListener('online', on);
      window.removeEventListener('offline', off);
    };
  }, []);
  const [authBootstrapping, setAuthBootstrapping] = useState(true);
  const [libError, setLibError] = useState<string | null>(null);
  const [libAccount, setLibAccount] = useState<AccountProfile | null>(null);
  const [accounts, setAccounts] = useState<AccountInfo[]>([]);
  useEffect(() => {
    void listAccounts().then(setAccounts);
  }, []);
  const [pmOpen, setPmOpen] = useState(false);
  // wklejony link do playlisty lub albumu Spotify otwiera menedżera od razu na imporcie
  const [pmLink, setPmLink] = useState<string | null>(null);
  const [ctxMenu, setCtxMenu] = useState<{
    x: number;
    y: number;
    track: Track;
    at?: number;
    added?: string[];
    last?: string | null;
  } | null>(null);
  const [localLibOpen, setLocalLibOpen] = useState(false);
  const [libCollections, setLibCollections] = useState<Collection[]>([]);
  const [tagTrack, setTagTrack] = useState<Track | null>(null);
  const [newCollectionFor, setNewCollectionFor] = useState<Track | null>(null);
  useEffect(() => {
    if (ctxMenu) void listCollections().then(setLibCollections);
  }, [ctxMenu]);
  const [trackRating, setTrackRatingState] = useState<TrackLikeStatus>('INDIFFERENT');
  const [loginBusy, setLoginBusy] = useState(false);
  const [showOnboarding, setShowOnboarding] = useState(false);
  const [userPlaylists, setUserPlaylists] = useState<Track[]>([]);
  const [libSections, setLibSections] = useState<Section[]>([]);
  const [libLoading, setLibLoading] = useState(false);
  const [libCategory, setLibCategory] = useState<LibraryCategory>('landing');
  const libReqIdRef = useRef(0);
  const loginFinishingRef = useRef(false);
  const loginClosingRef = useRef(false);
  const loginDoneRef = useRef(false);
  // „Dodaj konto” otwiera logowanie mimo ważnej sesji obecnego konta
  const addingAccountRef = useRef(false);

  const [npOpen, setNpOpen] = useState(false);
  const [plEdit, setPlEdit] = useState<{ mode: 'rename' | 'delete'; pl: Track } | null>(null);
  const [plEditTitle, setPlEditTitle] = useState('');
  const [plEditBusy, setPlEditBusy] = useState(false);
  const [plEditError, setPlEditError] = useState(false);
  const [plFolders, setPlFolders] = useState<FolderState>(() => loadFolders());
  const updateFolders = useCallback((next: FolderState) => {
    setPlFolders(next);
    saveFolders(next);
  }, []);
  const [fdEdit, setFdEdit] = useState<
    { mode: 'move'; plId: string; target: string } | { mode: 'rename'; folderId: string } | null
  >(null);
  const [fdName, setFdName] = useState('');
  const submitFolderEdit = () => {
    if (!fdEdit) return;
    if (fdEdit.mode === 'rename') {
      if (fdName.trim()) updateFolders(renameFolder(plFolders, fdEdit.folderId, fdName));
    } else if (fdEdit.target === '__new') {
      if (!fdName.trim()) return;
      const [withNew, id] = addFolder(plFolders, fdName);
      updateFolders(moveToFolder(withNew, fdEdit.plId, id));
    } else {
      updateFolders(moveToFolder(plFolders, fdEdit.plId, fdEdit.target || null));
    }
    setFdEdit(null);
  };
  const [npTitle, setNpTitle] = useState('');
  const npTitleRef = useRef<HTMLInputElement>(null);
  const [npDesc, setNpDesc] = useState('');
  const npDescRef = useRef<HTMLTextAreaElement>(null);
  const [npPrivacy, setNpPrivacy] = useState<PlaylistPrivacy>('PRIVATE');
  const [npBusy, setNpBusy] = useState(false);
  const [npError, setNpError] = useState(false);

  const [savedTracks, setSavedTracks] = useState<Track[]>(() =>
    readSavedTracks(localStorage.getItem('zenith_saved_tracks'))
  );
  const [accountLikes, setAccountLikes] = useState<Track[]>([]);
  const likedIdSet = useMemo(() => {
    const ids = new Set(savedTracks.map((x) => x.id));
    for (const x of accountLikes) ids.add(x.id);
    return ids;
  }, [savedTracks, accountLikes]);
  const likedIdSetRef = useLatest(likedIdSet);

  const [lang, setLang] = useState<Language>(currentLang);
  const langRef = useLatest(lang);
  const [rememberLogin, setRememberLoginState] = useState(() => getRememberLogin());
  const [ageBypass, setAgeBypassState] = useState(getAgeBypass);
  const lightLyrics = useLightLyrics();
  const lyricsScale = useLyricsScale();
  const romanize = romanizeLyrics.useValue();
  const translateLyricsOn = translateLyrics.useValue();
  const [appVersion, setAppVersion] = useState('1.0.0');
  const [licenseOpen, setLicenseOpen] = useState(false);
  const [updateBusy, setUpdateBusy] = useState(false);
  const [updateOffer, setUpdateOffer] = useState<UpdateOffer | null>(null);
  const [updateStatus, setUpdateStatus] = useState<{
    kind: 'newer' | 'current' | 'ahead' | 'unpublished' | 'failed';
    tag?: string;
    url?: string;
    installable?: boolean;
  } | null>(null);
  const [updateInstalling, setUpdateInstalling] = useState<number | null | false>(false);
  const t = translations[lang];

  const persistSessionIfWanted = useCallback(async () => {
    if (!getRememberLogin()) return;
    await invoke('persist_ytm_session').catch((e: unknown) => {
      // bez zapisu po restarcie trzeba się zalogować od nowa, więc mówimy o tym od razu
      if (!String(e).includes('no auth cookies')) {
        pushToast(translations[uiLang()].sessionSaveFailed, 'error', 8000);
      }
    });
  }, []);

  useEffect(() => {
    getVersion().then(setAppVersion);
  }, []);

  const saveAllRef = useRef<() => Promise<unknown>>(() => Promise.resolve());
  const installAppUpdate = useCallback(async () => {
    if (updateInstalling !== false) return;
    setUpdateInstalling(null);
    pushToast(t.updateDownloading, 'info', 3200, undefined, { key: 'updateDownloading' });
    try {
      await installPendingUpdate(
        (pct) => setUpdateInstalling(pct),
        () => saveAllRef.current()
      );
    } catch {
      setUpdateInstalling(false);
      pushToast(
        t.updateInstallFailed,
        'error',
        8000,
        {
          label: t.openRelease,
          labelKey: 'openRelease',
          onClick: () => void openUrl(`${GITHUB_RELEASES}/latest`),
        },
        { key: 'updateInstallFailed' }
      );
    }
  }, [t, updateInstalling]);
  const installAppUpdateRef = useLatest(installAppUpdate);

  const checkForAppUpdate = useCallback(async () => {
    if (updateBusy) return;
    setUpdateBusy(true);
    setUpdateStatus(null);
    try {
      let version = appVersion;
      const live = await getVersion().catch(() => '');
      if (live) {
        version = live;
        if (live !== appVersion) setAppVersion(live);
      }
      const tr = translations[lang];
      const signed = await checkSignedUpdate(version);
      if (signed) {
        setUpdateStatus({ kind: 'newer', tag: signed.version, installable: true });
        markUpdateShown(signed.version);
        setUpdateOffer({ tag: signed.version, notes: signed.notes, action: 'install' });
        return;
      }
      const result = await checkGithubUpdate(version);
      if (result.status === 'newer') {
        setUpdateStatus({ kind: 'newer', tag: result.tag, url: result.url });
        markUpdateShown(result.tag);
        setUpdateOffer({ tag: result.tag, action: 'link', url: result.url });
      } else if (result.status === 'ahead') {
        setUpdateStatus({ kind: 'ahead', tag: result.tag });
        pushToast(
          tr.updateAhead.replace('{current}', () => version).replace('{tag}', () => result.tag),
          'info',
          3200,
          undefined,
          { key: 'updateAhead', vars: { current: version, tag: result.tag } }
        );
      } else if (result.status === 'current') {
        setUpdateStatus({ kind: 'current', tag: result.tag });
        pushToast(tr.upToDate, 'success', 3200, undefined, { key: 'upToDate' });
      } else {
        setUpdateStatus({ kind: 'unpublished' });
        pushToast(tr.updateNotPublished, 'info', 3200, undefined, { key: 'updateNotPublished' });
      }
    } catch {
      setUpdateStatus({ kind: 'failed' });
      pushToast(translations[lang].updateCheckFailed, 'error', 3200, undefined, {
        key: 'updateCheckFailed',
      });
    } finally {
      setUpdateBusy(false);
    }
  }, [appVersion, lang, updateBusy]);

  // pierwsze wykrycie wersji otwiera okno z nowościami, kolejne sprawdzenia przypominają dymkiem
  const offerUpdateRef = useLatest((offer: UpdateOffer, remind: () => void) => {
    if (updateShown(offer.tag)) return remind();
    markUpdateShown(offer.tag);
    setUpdateOffer(offer);
  });

  useEffect(() => {
    if (import.meta.env.DEV || localStorage.getItem('zenith_auto_update_check') === '0') return;
    const run = () =>
      void (async () => {
        const tr = translations[currentLang()];
        const staged = await stageUpdateSilently();
        if (staged === 'none') return;
        if (staged) {
          setUpdateStatus({ kind: 'newer', tag: staged.version, installable: true });
          offerUpdateRef.current(
            { tag: staged.version, notes: staged.notes, action: 'restart' },
            () => {
              if (!staged.fresh) return;
              pushToast(
                tr.updateStaged.replace('{tag}', () => staged.version),
                'info',
                8000,
                {
                  label: tr.updateRestart,
                  labelKey: 'updateRestart',
                  onClick: () => void installAppUpdateRef.current(),
                },
                { key: 'updateStaged', vars: { tag: staged.version } }
              );
            }
          );
          return;
        }
        const version = await getVersion().catch(() => '');
        const u = await checkSignedUpdate(version || undefined);
        if (!u) {
          // rpm na Fedorze 45+ nie zainstaluje się sam, więc zostaje sam link do wydania
          if (!version || !(await isRpmUpdateBlocked())) return;
          const r = await checkGithubUpdate(version);
          if (r.status !== 'newer') return;
          setUpdateStatus({ kind: 'newer', tag: r.tag, url: r.url });
          offerUpdateRef.current({ tag: r.tag, action: 'link', url: r.url }, () =>
            pushToast(
              tr.updateAvailableTag.replace('{tag}', () => r.tag),
              'success',
              20000,
              undefined,
              {
                key: 'updateAvailableTag',
                vars: { tag: r.tag },
              }
            )
          );
          return;
        }
        setUpdateStatus({ kind: 'newer', tag: u.version, installable: true });
        offerUpdateRef.current({ tag: u.version, notes: u.notes, action: 'install' }, () =>
          pushToast(
            tr.updateAvailableTag.replace('{tag}', () => u.version),
            'success',
            20000,
            {
              label: tr.updateNow,
              labelKey: 'updateNow',
              onClick: () => void installAppUpdateRef.current(),
            },
            { key: 'updateAvailableTag', vars: { tag: u.version } }
          )
        );
      })();
    // zaraz po starcie, gdy okno skończy pierwsze wczytywanie; WebKit bez requestIdleCallback czeka 2 s
    const idle = 'requestIdleCallback' in window;
    const first = idle
      ? window.requestIdleCallback(run, { timeout: 4000 })
      : window.setTimeout(run, 2000);
    // aplikacja potrafi wisieć w zasobniku tygodniami, więc samo sprawdzenie przy starcie by nie wystarczyło
    const every = window.setInterval(run, 6 * 3600 * 1000);
    return () => {
      if (idle) window.cancelIdleCallback(first);
      else window.clearTimeout(first);
      window.clearInterval(every);
    };
  }, [installAppUpdateRef, offerUpdateRef]);

  const [pluginStates, setPluginStates] = useState<Record<string, boolean>>(() =>
    pluginManager.getStates()
  );
  const [roomSyncTick, setRoomSyncTick] = useState(0);
  const [pluginsOpenAt, setPluginsOpenAt] = useState<string | null>(null);
  // pobrane mieszkają w karcie wtyczki, więc bez sieci prowadzi do nich panel otwarty na tej karcie
  const openDownloads = useCallback(() => {
    setPluginsOpenAt('offline-downloads');
    setIsPluginsOpen(true);
  }, []);
  useEffect(() => {
    if (!isPluginsOpen) setPluginsOpenAt(null);
  }, [isPluginsOpen]);
  const togglePlugin = useCallback((id: string) => {
    pluginManager.toggle(id);
    setPluginStates(pluginManager.getStates());
  }, []);

  useEffect(() => pluginManager.subscribe((states) => setPluginStates(states)), []);
  // eslint-disable-next-line react-hooks/exhaustive-deps
  const pluginChoices = useMemo(() => pluginManager.getChoices(), [pluginStates]);
  const [safeMode, setSafeMode] = useState(false);
  useEffect(() => {
    void invoke<boolean>('safe_mode').then(
      (on) => {
        setSafeMode(on);
        if (on) pushToast(translations[uiLang()].safeModeHint, 'info', 20000);
      },
      () => undefined
    );
  }, []);

  useEffect(() => {
    const off = listen('zenith-close-ask', () => setCloseAsk(true));
    return () => void off.then((fn) => fn()).catch(() => undefined);
  }, []);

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

  const answerCloseAsk = useCallback(async (keep: boolean) => {
    setCloseAsk(false);
    localStorage.setItem(TRAY_CLOSE_ASKED, '1');
    if (!keep) {
      // zamknięcie poniżej musi już trafić na wyłączone chowanie, a setEnabled wysyła je bez czekania
      await syncCloseToTray(false);
      pluginManager.setEnabled('system-tray', false);
    }
    void appWindow.close();
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen<string>('zenith-aux-window-closed', (e) => {
      pluginManager.markWindowClosed(e.payload);
    }).then((fn) => {
      unlisten = fn;
    });
    const onVisible = () => {
      if (document.visibilityState === 'visible')
        void pluginManager.reconcileWindows(auxWindowExists);
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => {
      unlisten?.();
      document.removeEventListener('visibilitychange', onVisible);
    };
  }, []);

  const crossfadeEnabled = Boolean(pluginStates['crossfade']);
  const miniLyricsOn = miniLyrics.useValue();
  const miniLyricsActive = Boolean(pluginStates['mini-player']) && miniLyricsOn;
  const crossfadeSecs = getCrossfadeSeconds();
  const crossfadeEnabledRef = useLatest(crossfadeEnabled);
  const crossfadeSecsRef = useLatest(crossfadeSecs);
  const volumeRef = useLatest(volume);
  const isPlayingRef = useLatest(isPlaying);
  const durationRef = useLatest(duration);
  const libAuthedRef = useLatest(libAuthed);
  const activeTabRef = useLatest<ViewTab>(activeTab);
  const currentTrackIdRef = useLatest<string | null>(currentTrack?.id ?? null);
  useEffect(() => {
    setWave(null);
    // silnik natywny czyta falę ze spoolu decku; w trybie przeglądarki plik pobierałby się drugi raz
    const src = audioRef.current?.src;
    if (!waveSeek || !isNativeAudio() || !src || duration < 5) return;
    let live = true;
    void invoke<number[] | null>('zaudio_waveform', { url: src, d: duration })
      .catch(() => null)
      .then((w) => {
        if (live && w?.length && audioRef.current?.src === src) setWave(waveMask(w));
      });
    return () => {
      live = false;
    };
  }, [waveSeek, currentTrack?.id, duration]);
  const loopModeRef = useLatest<LoopMode>(loopMode);
  const lyricsRef = useLatest<LyricsResult | null>(lyrics);
  const [speedRate] = useState(() => getPlaybackSpeed(pluginManager.isEnabled('playback-speed')));

  const [discordClientId, setDiscordClientId] = useState(
    () => localStorage.getItem('zenith_discord_client_id') || ''
  );
  const saveDiscordClientId = useCallback((value: string) => {
    setDiscordClientId(value);
    if (value.trim()) localStorage.setItem('zenith_discord_client_id', value.trim());
    else localStorage.removeItem('zenith_discord_client_id');
  }, []);

  const lyricsPrefs = useLyricsPrefs();
  const lyricsUpgradeOn = lyricsUpgrade.useValue();
  const lyricProviders = useMemo<LyricsProvider[]>(
    () => ['Auto', ...enabledSources(lyricsPrefs)],
    [lyricsPrefs]
  );
  // wyłączone w ustawieniach źródło nie może dalej być wybrane ręcznie
  useEffect(() => {
    if (!lyricProviders.includes(lyricsProvider)) setLyricsProvider('Auto');
  }, [lyricProviders, lyricsProvider]);

  const prefetchInflightRef = useRef(0);
  const prefetchPausedUntilRef = useRef(0);
  const prefetchPendingRef = useRef<Track[]>([]);
  const foregroundResolvingRef = useRef(false);
  const prefetchStreamRef = useRef<((t: Track | undefined) => void) | null>(null);
  const prefetchStream = useCallback(
    (track: Track | undefined) => {
      if (!track) return;
      const now = Date.now();
      if (now < prefetchPausedUntilRef.current) return;
      const cached = streamCacheRef.current.get(track.id);
      if (cached && now - cached.ts < STREAM_CACHE_TTL) return;
      if (prefetchInflightRef.current >= 3 || foregroundResolvingRef.current) {
        const pending = prefetchPendingRef.current.filter((t) => t.id !== track.id);
        pending.unshift(track);
        prefetchPendingRef.current = pending.slice(0, 6);
        return;
      }
      prefetchInflightRef.current += 1;
      getAudioStream(track.id, lang)
        .then((url) => {
          if (!url) {
            prefetchPausedUntilRef.current = Date.now() + PREFETCH_PAUSE_AFTER_FAIL_MS;
            return;
          }
          streamCacheSet(streamCacheRef.current, track.id, url, STREAM_CACHE_LIMIT);
        })
        .finally(() => {
          prefetchInflightRef.current = Math.max(0, prefetchInflightRef.current - 1);
          const next = prefetchPendingRef.current.shift();
          if (next) prefetchStreamRef.current?.(next);
        });
    },
    [lang]
  );
  prefetchStreamRef.current = prefetchStream;

  if (!audioRef.current) {
    audioRef.current = createAudio();
    audioRef.current.volume = volume;
    if (isMuted) audioRef.current.muted = true;
  }
  const audio = audioRef.current;
  const queueRef = useLatest<Track[]>(queue);
  const queueIndexRef = useLatest(queueIndex);
  const playingFromRef = useLatest<string | null>(playingFrom);

  const isSaved = currentTrack ? likedIdSet.has(currentTrack.id) || trackRating === 'LIKE' : false;
  const isSavedRef = useLatest(isSaved);

  const lastCollectionRef = useRef<OpenedCollection | null>(null);
  const pageSnapRef = useLatest<Omit<BackEntry, 'scrollTop'> & { prevTab: ViewTab }>({
    tab: activeTab,
    prevTab,
    activeMood,
    browseTitle,
    browseEmptyKind,
    sections,
    searchQuery,
    searchChips,
    libCategory,
    collection: lastCollectionRef.current,
    artistPage,
  });
  const backStackRef = useRef<BackEntry[]>([]);
  const [backDepth, setBackDepth] = useState(0);
  // strony zdjęte przez „Wstecz”; nowe przejście je kasuje jak w przeglądarce
  const forwardStackRef = useRef<BackEntry[]>([]);
  const [forwardDepth, setForwardDepth] = useState(0);
  const skipBackPushRef = useRef(false);
  const currentPageEntry = useCallback((): BackEntry => {
    const cur = pageSnapRef.current;
    // stan jeszcze się nie przerysował, więc przewijany obszar to wciąż strona, z której wychodzimy
    const scrollTop =
      document.querySelector<HTMLElement>('.content-area .content-scrollable')?.scrollTop ?? 0;
    // widok odtwarzacza nie jest stroną: pod nim dalej leży prevTab z tymi samymi sekcjami
    return { ...cur, tab: cur.tab === 'player' ? cur.prevTab : cur.tab, scrollTop };
  }, [pageSnapRef]);
  const navigateTo = useCallback(
    (tab: ViewTab) => {
      const from = currentPageEntry();
      const sameMain = tab === from.tab && tab !== 'mood' && tab !== 'search';
      if (!skipBackPushRef.current && tab !== 'player' && !sameMain) {
        const stack = backStackRef.current;
        const top = stack[stack.length - 1];
        if (top && backKey(top) === backKey(from)) stack[stack.length - 1] = from;
        else stack.push(from);
        if (stack.length > BACK_LIMIT) stack.shift();
        setBackDepth(stack.length);
        forwardStackRef.current = [];
        setForwardDepth(0);
      }
      if (tab !== 'player') {
        setPrevTab(tab);
        // zakładki feedu dzielą jeden przewijany kontener, więc nowa otworzyłaby się na pozycji poprzedniej
        document
          .querySelector<HTMLElement>('.content-area .content-scrollable')
          ?.scrollTo({ top: 0, behavior: 'instant' });
        // niewysłany tekst nie należy do nowej strony; zatwierdzone zapytanie czyszczą już wołający
        if (tab !== 'search') searchBoxRef.current?.setText('');
      }
      setActiveTab(tab);
    },
    [currentPageEntry]
  );

  const feedSeqRef = useRef<Record<FeedLoadTab, number>>({
    home: 0,
    explore: 0,
    mood: 0,
    search: 0,
  });

  const setFeedTabLoading = useCallback((tab: FeedLoadTab, on: boolean) => {
    setFeedLoading((prev) => (prev[tab] === on ? prev : { ...prev, [tab]: on }));
  }, []);

  const showFeedSkeleton = useMemo(() => {
    if (activeTab === 'home') {
      return feedLoading.home && homeSections.length === 0 && quickPicks.length === 0;
    }
    if (activeTab === 'explore') {
      return feedLoading.explore && exploreSections.length === 0;
    }
    if (activeTab === 'mood') return feedLoading.mood && sections.length === 0;
    if (activeTab === 'search') return feedLoading.search && sections.length === 0;
    return false;
  }, [activeTab, feedLoading, homeSections, exploreSections, sections, quickPicks]);

  const tabHasFeedContent = useMemo(() => {
    if (activeTab === 'home') return homeSections.length > 0 || quickPicks.length > 0;
    if (activeTab === 'explore') return exploreSections.length > 0;
    if (activeTab === 'mood' || activeTab === 'search') return sections.length > 0;
    return true;
  }, [activeTab, homeSections, exploreSections, sections, quickPicks]);

  const openPlayer = useCallback(() => {
    setPrevTab((prev) => (prev === 'player' ? 'home' : prev));
    setActiveLyricLine(activeLyricLineRef.current);
    setActiveTab('player');
  }, []);

  useEffect(() => {
    if (activeTab !== 'player') return;
    setActiveLyricLine(activeLyricLineRef.current);
  }, [activeTab]);

  useEffect(() => {
    // ukryte okno nie przerysowuje tekstu, więc po powrocie dogania bieżącą linię
    const sync = () => {
      if (!document.hidden) setActiveLyricLine(activeLyricLineRef.current);
    };
    document.addEventListener('visibilitychange', sync);
    return () => document.removeEventListener('visibilitychange', sync);
  }, []);

  const openMoodsGenres = useCallback(() => navigateTo('moods_genres'), [navigateTo]);

  useEffect(() => {
    document.documentElement.lang = lang;
    const tt = translations[lang];
    // bez zasobnika (część pulpitów Linuksa) etykiet nie ma gdzie ustawić, a odrzucenie tylko śmieciło w logu
    void invoke('set_tray_labels', {
      play: tt.trayPlayPause,
      prev: tt.hkAction_prev,
      next: tt.trayNext,
      like: tt.trayLike,
      private: tt.privateSession,
      show: tt.trayShow,
      quit: tt.trayQuit,
      sleepMins: tt.sleepStopsIn,
      sleepTrack: tt.sleepStopsAfterTrack,
      sleepQueue: tt.sleepStopsAtQueueEnd,
    }).catch(() => undefined);
  }, [lang]);

  const handleSearch = useCallback(
    (rawQuery: string, language: Language = lang) => {
      const query = rawQuery.trim().slice(0, MAX_SEARCH_LENGTH).trim();
      if (!query) return;
      setSearchQuery(query);
      setSearchChips([]);
      const dataSeq = ++feedSeqRef.current.search;
      // wyszukiwanie i strony przeglądania piszą do tych samych `sections`, więc nowe unieważnia oba tory
      ++feedSeqRef.current.mood;
      setFeedTabLoading('mood', false);
      setFeedTabLoading('search', true);
      setSearchFailed(false);
      setSections([]);
      // timer starszego żądania nie może zdjąć spinnera nowszego
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.search) setFeedTabLoading('search', false);
      }, 15000);
      navigateTo('search');
      setActiveMood(null);
      setBrowseEmptyKind(null);
      searchMusicPage(query, language)
        .then((data) => {
          if (dataSeq !== feedSeqRef.current.search) return;
          setSections(stableOrderSections(data.sections));
          setSearchChips(data.chips);
        })
        .catch(() => {
          if (dataSeq !== feedSeqRef.current.search) return;
          setSections(stableOrderSections([]));
          setSearchFailed(true);
        })
        .finally(() => {
          window.clearTimeout(safety);
          if (dataSeq === feedSeqRef.current.search) setFeedTabLoading('search', false);
        });
    },
    [lang, navigateTo, setFeedTabLoading]
  );

  // klucz (język i stan logowania) Głównej z sieci; pusty, gdy widać migawkę albo nic
  const homeKeyRef = useRef('');
  const quickFromCacheRef = useRef(false);
  const homeEmptyRef = useLatest(homeSections.length === 0 && quickPicks.length === 0);

  const showCachedHome = useCallback(async (language: Language, seq: number) => {
    const snap = loadHomeSnapshot(await homeFeedKey(language).catch(() => ''));
    // sieć mogła odpowiedzieć szybciej niż odczyt ciasteczek
    if (!snap || seq !== feedSeqRef.current.home || homeKeyRef.current) return;
    quickFromCacheRef.current = snap.quickPicks.length > 0;
    setHomeSections(snap.sections);
    setQuickPicks(snap.quickPicks);
    setHomeChips(snap.chips);
  }, []);

  const homeMoreBusyRef = useRef(false);
  const homeMoreFailsRef = useRef(0);
  const loadHomeNext = useCallback(() => {
    if (homeMoreBusyRef.current) return;
    homeMoreBusyRef.current = true;
    setHomeMore('loading');
    getHomeNextPage(lang)
      .then((page) => {
        homeMoreFailsRef.current = 0;
        if (page.key !== homeKeyRef.current) return;
        if (page.quickPicks.length) {
          const stale = quickFromCacheRef.current;
          quickFromCacheRef.current = false;
          const box = document.querySelector<HTMLElement>('.content-area .sections-container');
          const scroller = box?.closest<HTMLElement>('.content-scrollable');
          const before = box?.getBoundingClientRect().top ?? 0;
          flushSync(() =>
            setQuickPicks((prev) => (prev.length && !stale ? prev : page.quickPicks))
          );
          // wiersz wstawiony nad widokiem; Chromium sam trzyma treść w miejscu, WebKit nie ma zakotwiczenia
          const shift = (box?.getBoundingClientRect().top ?? 0) - before;
          if (scroller && shift && before < scroller.getBoundingClientRect().top) {
            scroller.scrollBy(0, shift);
          }
        }
        if (page.sections.length) {
          setHomeSections((cur) => upsertSections(cur, stableOrderSections(page.sections)));
        }
        setHomeHasMore(page.more);
      })
      .then(
        () => {
          homeMoreBusyRef.current = false;
          setHomeMore('idle');
          setHomeMoreTick((n) => n + 1);
        },
        () => {
          homeMoreBusyRef.current = false;
          setHomeMore('error');
          const fails = ++homeMoreFailsRef.current;
          // obserwator ponowiłby od razu, a sieci po błędzie zwykle trzeba chwili
          window.setTimeout(
            () => setHomeMoreTick((n) => n + 1),
            Math.min(30_000, 1000 * 2 ** fails)
          );
        }
      );
  }, [lang]);

  const loadHome = useCallback(
    (language: Language = lang, navigate = true) => {
      const dataSeq = ++feedSeqRef.current.home;
      setFeedTabLoading('home', true);
      if (navigate) {
        navigateTo('home');
        setSearchQuery('');
        setActiveMood(null);
        setBrowseEmptyKind(null);
      }
      if (homeEmptyRef.current) void showCachedHome(language, dataSeq);
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.home) setFeedTabLoading('home', false);
      }, 8000);
      getHomeFeed(language)
        .then((feed) => {
          if (dataSeq !== feedSeqRef.current.home) return;
          // pusta odpowiedź to zwykle brak sieci: zostaje to, co już widać, choćby migawka
          if (!feed.sections.length && !feed.quickPicks.length) return;
          const fresh = feed.key !== homeKeyRef.current;
          homeKeyRef.current = feed.key;
          const base = stableOrderSections(feed.sections);
          const row = pluginManager.isEnabled('discover') ? peekDiscoverSection(language) : null;
          setHomeSections((cur) => {
            if (fresh) return row ? [...base.slice(0, 2), row, ...base.slice(2)] : base;
            const next = upsertSections(cur, base);
            return row && !next.some((s) => s.title === row.title) ? [...next, row] : next;
          });
          if (row === undefined) {
            void discoverSection(language, translations[language].discoverRow).then((r) => {
              if (!r || homeKeyRef.current !== feed.key) return;
              // na końcu, żeby wiersz policzony po kilku sekundach nie przesunął tego, na co ktoś patrzy
              setHomeSections((cur) => (cur.some((s) => s.title === r.title) ? cur : [...cur, r]));
            });
          }
          if (feed.quickPicks.length || !quickFromCacheRef.current) {
            quickFromCacheRef.current = false;
            setQuickPicks((prev) => (feed.quickPicks.length || fresh ? feed.quickPicks : prev));
          } else if (feed.more) {
            // Szybki wybór gościa przychodzi z kontynuacją, a wysoki wiersz z migawki odsuwa strażnika z widoku
            loadHomeNext();
          }
          setHomeChips(feed.chips);
          setHomeHasMore(feed.more);
          [...feed.quickPicks, ...base.flatMap((s) => s.items)]
            .filter((i) => i.type === 'track')
            .slice(0, 3)
            .forEach((t) => prefetchStream(t));
        })
        .catch(() => undefined)
        .finally(() => {
          window.clearTimeout(safety);
          if (dataSeq === feedSeqRef.current.home) setFeedTabLoading('home', false);
        });
    },
    [
      lang,
      navigateTo,
      setFeedTabLoading,
      prefetchStream,
      showCachedHome,
      homeEmptyRef,
      loadHomeNext,
    ]
  );

  const reloadFeeds = useCallback(
    (newLang: Language, navigate = false) => {
      homeKeyRef.current = '';
      setHomeSections([]);
      setQuickPicks([]);
      setHomeChips([]);
      setHomeHasMore(false);
      loadHome(newLang, navigate);
      const exploreSeq = ++feedSeqRef.current.explore;
      getExplore(newLang)
        .then((data) => {
          if (exploreSeq !== feedSeqRef.current.explore) return;
          setExploreSections(stableOrderSections(data));
        })
        .catch(() => undefined);
    },
    [loadHome]
  );
  const changeLanguage = useCallback(
    (newLang: Language) => {
      if (newLang === lang) return;
      localStorage.setItem('zenith_lang', newLang);
      setLang(newLang);
      clearHomeBrowseCache();
      reloadFeeds(newLang);
    },
    [lang, reloadFeeds]
  );
  const changeRegion = useCallback(() => {
    clearHomeBrowseCache();
    clearHomeSnapshot();
    reloadFeeds(lang);
  }, [lang, reloadFeeds]);

  useEffect(() => saveHiddenShelves(hiddenShelves), [hiddenShelves]);
  const showShelf = useCallback(
    (key: string) =>
      setHiddenShelves((prev) => {
        const next = { ...prev };
        delete next[key];
        return next;
      }),
    []
  );
  const hideShelf = useCallback(
    (s: Section) => {
      const key = shelfKey(s);
      setHiddenShelves((prev) => ({ ...prev, [key]: hiddenShelfEntry(s) }));
      // oko stoi tuż przy strzałce „dalej”, więc przypadkowe ukrycie musi dać się cofnąć od razu
      pushToast(
        t.shelfHidden.replace('{name}', () => s.title),
        'info',
        5000,
        { label: t.undo, labelKey: 'undo', onClick: () => showShelf(key) }
      );
    },
    [t, showShelf]
  );

  useEffect(() => {
    // tylko dane z sieci: zapis migawki pokazanej z migawki przedłużałby jej życie bez końca
    if (!homeKeyRef.current || !homeSections.length) return;
    saveHomeSnapshot({
      key: homeKeyRef.current,
      sections: homeSections,
      // stare picks z migawki pod świeżym kluczem żyłyby bez końca, gdy kontynuacja nie dojdzie
      quickPicks: quickFromCacheRef.current ? [] : quickPicks,
      chips: homeChips,
    });
  }, [homeSections, quickPicks, homeChips]);

  // wyniki i chipy mają nazwy w języku zapytania, więc zmiana języka na stronie wyników szuka od nowa
  const searchLangRef = useRef(lang);
  const searchQueryRef = useLatest(searchQuery);
  useEffect(() => {
    if (searchLangRef.current === lang) return;
    searchLangRef.current = lang;
    if (searchQueryRef.current && activeTabRef.current === 'search') {
      handleSearch(searchQueryRef.current, lang);
    }
  }, [lang, handleSearch, activeTabRef, searchQueryRef]);

  const loadExplore = useCallback(
    (language: Language = lang) => {
      const dataSeq = ++feedSeqRef.current.explore;
      setFeedTabLoading('explore', true);
      navigateTo('explore');
      setSearchQuery('');
      setActiveMood(null);
      setBrowseEmptyKind(null);
      clearHomeBrowseCache();
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.explore) setFeedTabLoading('explore', false);
      }, 8000);
      getExplore(language)
        .then((data) => {
          if (dataSeq !== feedSeqRef.current.explore) return;
          setExploreSections(stableOrderSections(data));
        })
        .catch(() => undefined)
        .finally(() => {
          window.clearTimeout(safety);
          if (dataSeq === feedSeqRef.current.explore) setFeedTabLoading('explore', false);
        });
    },
    [lang, navigateTo, setFeedTabLoading]
  );

  const loadMood = useCallback(
    (categoryId: string, browseId: string, title?: string, language: Language = lang) => {
      const dataSeq = ++feedSeqRef.current.mood;
      ++feedSeqRef.current.search;
      setFeedTabLoading('search', false);
      setFeedTabLoading('mood', true);
      navigateTo('mood');
      setSearchQuery('');
      setBrowseTitle(title ?? null);
      setBrowseEmptyKind(null);
      setActiveMood(categoryId);
      setSections([]);
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
      }, 8000);
      getMoodPage(browseId, title, language)
        .then((data) => {
          if (dataSeq !== feedSeqRef.current.mood) return;
          setSections(stableOrderSections(data));
        })
        .catch(() => {
          if (dataSeq !== feedSeqRef.current.mood) return;
          setSections(stableOrderSections([]));
        })
        .finally(() => {
          window.clearTimeout(safety);
          if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
        });
    },
    [lang, navigateTo, setFeedTabLoading]
  );

  const openBrowsePage = useCallback(
    (item: Track) => {
      const dataSeq = ++feedSeqRef.current.mood;
      ++feedSeqRef.current.search;
      setFeedTabLoading('search', false);
      setFeedTabLoading('mood', true);
      setSearchQuery('');
      setActiveMood(browseMoodId(item.id));
      setBrowseTitle(item.title);
      setBrowseEmptyKind(null);
      setSections([]);
      navigateTo('mood');
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
      }, 12000);
      // kanał z params („Występy na żywo”, „Playlisty”) to zwykła siatka browse, nie strona wykonawcy
      const isArtist = item.id.startsWith('UC') && !item.id.includes('::');
      // „Ponów” podaje pustą okładkę, więc zostawiamy awatar z pierwszego wejścia na ten sam kanał
      setArtistPage((prev) =>
        isArtist
          ? {
              id: item.id,
              avatar: prev?.id === item.id && !item.cover ? prev.avatar : item,
              header: null,
            }
          : null
      );
      const load = isArtist
        ? getArtistPage(item.id, lang).then((page) => {
            if (dataSeq === feedSeqRef.current.mood) {
              setArtistPage((prev) => prev && { ...prev, header: page.header });
            }
            return page.sections;
          })
        : getMoodPlaylist(item.id, lang);
      load
        .then((data) => {
          if (dataSeq !== feedSeqRef.current.mood) return;
          // siatka bez nagłówka (np. „Nowości” po „Więcej”) nosi tytuł strony zamiast ogólnego „Odkrywaj”
          const untitled =
            data.length === 1 && data[0].title === translations[lang].defaultSectionTitle;
          setSections(stableOrderSections(untitled ? [{ ...data[0], title: item.title }] : data));
        })
        .catch(() => {
          if (dataSeq !== feedSeqRef.current.mood) return;
          setSections(stableOrderSections([]));
          pushToast(translations[lang].playlistOpenFailed, 'error');
        })
        .finally(() => {
          window.clearTimeout(safety);
          if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
        });
    },
    [lang, navigateTo, setFeedTabLoading]
  );

  const openCollectionPage = useCallback(
    async (collection: Track) => {
      const dataSeq = ++feedSeqRef.current.mood;
      ++feedSeqRef.current.search;
      setFeedTabLoading('search', false);
      lastCollectionRef.current = { ...collection, partial: true };
      const plain = toPlainPlaylistId(collection.id);
      const emptyKind = plain === 'SE' ? 'episodes' : 'collection';
      setFeedTabLoading('mood', true);
      setSearchQuery('');
      setActiveMood(browseMoodId(collection.id));
      setBrowseTitle(collection.title);
      setBrowseEmptyKind(null);
      setSections([]);
      navigateTo('mood');
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
      }, 45000);
      try {
        const various = translations[lang].variousArtists;
        // kolekcja z wklejonego linku przychodzi bez nazwy, więc bierzemy ją z nagłówka strony
        let named: OpenedCollection = collection;
        const learn = (info: PlaylistInfo = {}, partial = true) => {
          const { playlistId, saved } = info;
          const title = collection.title || info.title || '';
          named = { ...collection, title, playlistId, saved, partial };
          lastCollectionRef.current = named;
          if (!collection.title && info.title) setBrowseTitle(info.title);
        };
        const res = await loadPlaylistItems(
          collection.id,
          lang,
          (items, info) => {
            if (dataSeq !== feedSeqRef.current.mood) return;
            learn(info);
            setSections([{ title: named.title, items: withCollectionMeta(named, items, various) }]);
            setFeedTabLoading('mood', false);
          },
          () => dataSeq !== feedSeqRef.current.mood
        );
        if (dataSeq !== feedSeqRef.current.mood) return;
        learn(res, !!res.cut);
        if (res.items.length) {
          setBrowseEmptyKind(null);
          setSections([
            { title: named.title, items: withCollectionMeta(named, res.items, various) },
          ]);
          return;
        }
        setSections([]);
        setBrowseEmptyKind(res.status === 'failed' ? null : emptyKind);
      } catch {
        if (dataSeq === feedSeqRef.current.mood) {
          setSections([]);
          setBrowseEmptyKind(emptyKind);
          pushToast(translations[lang].playlistOpenFailed, 'error');
        }
      } finally {
        window.clearTimeout(safety);
        if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
      }
    },
    [lang, navigateTo, setFeedTabLoading]
  );

  const likesAtRef = useRef(0);
  const openFavorites = useCallback(() => {
    const seq = ++feedSeqRef.current.mood;
    ++feedSeqRef.current.search;
    setFeedTabLoading('search', false);
    navigateTo('mood');
    setSearchQuery('');
    setBrowseTitle(t.favs);
    setBrowseEmptyKind(null);
    setActiveMood(FAVORITES_ID);
    if (savedTracks.length === 0) setFeedTabLoading('mood', true);
    else setFeedTabLoading('mood', false);
    // pełna lista polubionych to do 51 stron; przy każdym wejściu w zakładkę to proszenie się o limit zapytań
    if (accountLikes.length && Date.now() - likesAtRef.current < 3 * 60_000) {
      setFeedTabLoading('mood', false);
      return;
    }
    void (async () => {
      let remote: Track[] = [];
      try {
        if (await isLoggedIn()) {
          const playlist = await loadPlaylistItems('VLLM', lang);
          remote = playlist.items.filter((item) => item.type === 'track');
          if (!remote.length) {
            const songs = await getLibrary('songs', lang);
            remote = songs
              .flatMap((section) => section.items)
              .filter((item) => item.type === 'track');
          }
        }
      } catch {
        remote = [];
      }
      if (seq !== feedSeqRef.current.mood) return;
      likesAtRef.current = remote.length ? Date.now() : 0;
      setAccountLikes(remote);
      setFeedTabLoading('mood', false);
    })();
  }, [navigateTo, savedTracks.length, setFeedTabLoading, t.favs, lang, accountLikes.length]);

  const openForYou = useCallback(() => {
    const seq = ++feedSeqRef.current.mood;
    ++feedSeqRef.current.search;
    setFeedTabLoading('search', false);
    setFeedTabLoading('mood', true);
    navigateTo('mood');
    setSearchQuery('');
    setBrowseTitle(t.forYou);
    setBrowseEmptyKind(null);
    setActiveMood(FOR_YOU_ID);
    setSections([]);
    const stale = () => seq !== feedSeqRef.current.mood;
    let local: Section[] = [];
    let yt: Section[] = [];
    const show = () => {
      if (stale() || !(local.length + yt.length)) return;
      setSections([...local, ...yt]);
      setFeedTabLoading('mood', false);
    };
    const fromHistory = getLocalRecs(lang)
      .then((data) => {
        local = data;
        show();
      })
      .catch(() => undefined);
    const fromYtm = getForYou(
      lang,
      (data) => {
        yt = data;
        show();
      },
      stale
    )
      .then((data) => {
        yt = data;
        show();
      })
      .catch(() => undefined);
    void Promise.all([fromHistory, fromYtm]).finally(() => {
      if (!stale()) setFeedTabLoading('mood', false);
    });
  }, [lang, navigateTo, setFeedTabLoading, t.forYou]);

  const openMoodById = useCallback(
    (categoryId: string, title?: string) => {
      const browseId = moodBrowseIdFor(categoryId) ?? moodBrowseIdFor('focus');
      if (browseId) loadMood(categoryId, browseId, title);
    },
    [loadMood]
  );

  const leavePlayer = useCallback(() => {
    const dest = prevTab === 'player' ? 'home' : prevTab;
    if (dest === 'home' && homeSections.length === 0 && quickPicks.length === 0) {
      if (feedLoading.home) {
        navigateTo('home');
        return;
      }
      loadHome();
      return;
    }
    if (dest === 'explore' && exploreSections.length === 0) {
      if (feedLoading.explore) {
        navigateTo('explore');
        return;
      }
      loadExplore();
      return;
    }
    navigateTo(dest);
  }, [
    prevTab,
    homeSections.length,
    quickPicks.length,
    exploreSections.length,
    feedLoading.home,
    feedLoading.explore,
    loadHome,
    loadExplore,
    navigateTo,
  ]);

  const showPageEntry = useCallback(
    (e: BackEntry) => {
      // wczytania w toku piszą do tych samych `sections`, więc powrót je unieważnia
      ++feedSeqRef.current.mood;
      ++feedSeqRef.current.search;
      setFeedTabLoading('mood', false);
      setFeedTabLoading('search', false);
      setSections(e.sections);
      setSearchQuery(e.searchQuery);
      setSearchChips(e.searchChips ?? []);
      setActiveMood(e.activeMood);
      setBrowseTitle(e.browseTitle);
      setArtistPage(e.artistPage ?? null);
      setBrowseEmptyKind(e.browseEmptyKind);
      setLibCategory(e.libCategory);
      lastCollectionRef.current = e.collection;
      skipBackPushRef.current = true;
      try {
        // Główna z pamięci podręcznej dokleja też strony doczytane w międzyczasie przez „Dla ciebie”
        if (e.tab === 'home') loadHome();
        else if (e.tab === 'explore' && exploreSections.length === 0) loadExplore();
        else if (e.collection?.partial && e.activeMood === browseMoodId(e.collection.id))
          void openCollectionPage(e.collection);
        else navigateTo(e.tab);
      } finally {
        skipBackPushRef.current = false;
      }
      if (e.tab === 'search') searchBoxRef.current?.setText(e.searchQuery);
      restoreScroll(e.scrollTop);
    },
    [
      setFeedTabLoading,
      exploreSections.length,
      loadHome,
      loadExplore,
      navigateTo,
      openCollectionPage,
    ]
  );

  const goBack = useCallback(() => {
    if (activeTab === 'player') {
      leavePlayer();
      return;
    }
    const stack = backStackRef.current;
    const here = backKey(pageSnapRef.current);
    let e = stack.pop();
    while (e && backKey(e) === here) e = stack.pop();
    setBackDepth(stack.length);
    if (!e) return;
    const fwd = forwardStackRef.current;
    fwd.push(currentPageEntry());
    if (fwd.length > BACK_LIMIT) fwd.shift();
    setForwardDepth(fwd.length);
    showPageEntry(e);
  }, [activeTab, leavePlayer, pageSnapRef, currentPageEntry, showPageEntry]);

  const goForward = useCallback(() => {
    const e = forwardStackRef.current.pop();
    setForwardDepth(forwardStackRef.current.length);
    if (!e) return;
    const stack = backStackRef.current;
    stack.push(currentPageEntry());
    if (stack.length > BACK_LIMIT) stack.shift();
    setBackDepth(stack.length);
    showPageEntry(e);
  }, [currentPageEntry, showPageEntry]);

  // boczne przyciski myszy „wstecz” i „dalej” działają jak w przeglądarce
  const goBackRef = useLatest(goBack);
  const goForwardRef = useLatest(goForward);
  useEffect(() => {
    const onUp = (e: MouseEvent) => {
      if (e.button !== 3 && e.button !== 4) return;
      e.preventDefault();
      if (e.button === 3) goBackRef.current();
      else goForwardRef.current();
    };
    window.addEventListener('mouseup', onUp);
    return () => window.removeEventListener('mouseup', onUp);
  }, [goBackRef, goForwardRef]);

  const userPlaylistsSeqRef = useRef(0);
  const loadUserPlaylists = useCallback(async () => {
    // odpowiedź sprzed wylogowania albo starsza od nowszego zapytania nie może nadpisać list
    const seq = ++userPlaylistsSeqRef.current;
    if (!(await isLoggedIn())) {
      if (seq === userPlaylistsSeqRef.current) setUserPlaylists([]);
      return;
    }
    const playlists = await getUserPlaylists(lang);
    if (seq === userPlaylistsSeqRef.current) setUserPlaylists(playlists);
  }, [lang]);

  const refreshAccountProfile = useCallback(async () => {
    if (!(await isLoggedIn())) {
      setLibAccount(null);
      return;
    }
    const profile = await getAccountProfile(lang);
    if (!profile) return;
    setLibAccount(profile);
    // każde wczytanie profilu odświeża zapis konta, więc lista zna też sesję sprzed dodania nowego
    void rememberAccount(profile)
      .then(listAccounts)
      .then(setAccounts)
      .catch(() => undefined);
  }, [lang]);

  const loadLibrary = useCallback(
    async (category: LibraryCategory = libCategory) => {
      const reqId = ++libReqIdRef.current;
      setLibError(null);
      if (category === 'local') {
        // pliki z dysku nie potrzebują konta YouTube Music
        const show = (local: Section[], done: boolean) => {
          if (reqId !== libReqIdRef.current) return false;
          // lista już na ekranie czeka na komplet, bo skrócona do pierwszej strony zgubiłaby przewinięcie
          setLibSections((prev) => (!done && prev[0]?.id === 'local' ? prev : local));
          setLibLoading(false);
          return true;
        };
        await loadLocalLibrary(translations[lang].libLocalSection, show).catch(() =>
          show([], true)
        );
        return;
      }
      const cached = peekLibraryCache(category, lang);
      if (cached?.length) {
        setLibSections(cached);
        setLibLoading(false);
      } else {
        setLibLoading(true);
      }
      const safety = window.setTimeout(() => {
        if (reqId === libReqIdRef.current) setLibLoading(false);
      }, 8000);
      try {
        if (!(await isLoggedIn())) {
          clearAuthCache();
          if (!(await isLoggedIn())) {
            if (reqId !== libReqIdRef.current) return;
            setLibAuthed(false);
            setLibSections([]);
            return;
          }
        }
        if (reqId !== libReqIdRef.current) return;
        let sections = await getLibrary(category, lang);
        if (sections.length === 0) {
          await new Promise((r) => setTimeout(r, 400));
          clearAuthCache();
          sections = await getLibrary(category, lang, { bypassCache: true, strict: true });
        }
        void loadUserPlaylists();
        void refreshAccountProfile();
        if (reqId !== libReqIdRef.current) return;
        setLibSections(sections);
        setLibLoading(false);
        window.clearTimeout(safety);
        prefetchLibrary(lang, category);
        void extendLibrarySections(category, lang, sections).then((more) => {
          if (reqId !== libReqIdRef.current) return;
          if (more !== sections) setLibSections(more);
        });
      } catch (e) {
        if (reqId === libReqIdRef.current && e instanceof SessionExpiredError) {
          setLibAuthed(false);
          setLibSections([]);
          setSessionExpired(true);
        } else if (reqId === libReqIdRef.current && !cached?.length) {
          setLibSections([]);
          setLibError(translations[lang].libraryLoadError);
        }
      } finally {
        window.clearTimeout(safety);
        if (reqId === libReqIdRef.current) {
          setLibLoading(false);
        }
      }
    },
    [lang, libCategory, loadUserPlaylists, refreshAccountProfile]
  );

  const loadLibraryOnOpen = useEffectEvent((category: LibraryCategory) => {
    void loadLibrary(category);
  });
  useEffect(() => {
    if (activeTab === 'library' && (libAuthed || libCategory === 'local') && !authBootstrapping) {
      loadLibraryOnOpen(libCategory);
    }
  }, [activeTab, libAuthed, authBootstrapping, libCategory]);
  useEffect(() => {
    if (activeTab !== 'library' || libCategory !== 'local') return;
    const off = listen<{ done: boolean }>('local-scan', (e) => {
      if (e.payload.done) loadLibraryOnOpen('local');
    });
    return () => void off.then((f) => f());
  }, [activeTab, libCategory]);

  const authBootRanRef = useRef(false);
  useEffect(() => {
    if (authBootRanRef.current) return;
    authBootRanRef.current = true;
    (async () => {
      try {
        let restored = false;
        const lateLogin = () =>
          window.setTimeout(async () => {
            if (!(await waitForLogin(lang, 6, 1500))) return;
            setIsOffline(false);
            setSessionExpired(false);
            setLibAuthed(true);
            void loadUserPlaylists();
            void refreshAccountProfile();
          }, 1500);
        if (getRememberLogin()) {
          restored = await invoke<boolean>('restore_ytm_session').catch(() => false);
          clearAuthCache();
        } else {
          await invoke('clear_ytm_session_store').catch(() => undefined);
          clearAuthCache();
        }
        if (!(await isLoggedIn())) {
          setLibAuthed(false);
          if (restored) lateLogin();
        } else {
          const ok = await resolveLoginState(lang);
          if (!ok && lastSessionCheckWasNetworkError()) {
            setIsOffline(true);
            setLibAuthed(false);
            lateLogin();
          } else if (!ok && lastSessionCheckWasInconclusive()) {
            setLibAuthed(false);
            lateLogin();
          } else if (ok) {
            setIsOffline(false);
            setSessionExpired(false);
            setLibAuthed(true);
            void loadUserPlaylists();
            void refreshAccountProfile();
            void persistSessionIfWanted();
          } else {
            setLibAuthed(false);
            setUserPlaylists([]);
            setLibAccount(null);
            setSessionExpired(true);
            pushToast(translations[lang].sessionExpired, 'error');
          }
        }
      } finally {
        setAuthBootstrapping(false);
      }
    })();
  }, [lang, loadUserPlaylists, persistSessionIfWanted, refreshAccountProfile]);

  // bez tego start bez sieci zostawia wylogowaną bibliotekę i pusty Home aż do ręcznego kliknięcia
  useEffect(() => {
    const onOnline = () => {
      if (!homeKeyRef.current) loadHome(lang, false);
      if (libAuthedRef.current || !getRememberLogin()) return;
      void waitForLogin(lang, 4, 1500).then((ok) => {
        if (!ok || libAuthedRef.current) return;
        setSessionExpired(false);
        setLibAuthed(true);
        void loadUserPlaylists();
        void refreshAccountProfile();
      });
    };
    window.addEventListener('online', onOnline);
    return () => window.removeEventListener('online', onOnline);
  }, [lang, loadHome, loadUserPlaylists, refreshAccountProfile, libAuthedRef]);

  const completeLogin = useCallback(async () => {
    if (loginFinishingRef.current) return;
    loginFinishingRef.current = true;
    try {
      clearAuthCache();
      clearHomeBrowseCache();
      invalidateLibraryCache();
      let captured = await invoke<boolean>('capture_ytm_login_session').catch(() => false);
      if (!captured) {
        captured = await invoke<boolean>('sync_ytm_auth_to_main').catch(() => false);
      }
      if (!captured) {
        clearAuthCache();
        if (!(await isLoggedIn())) return;
      }
      clearAuthCache();
      let authed = await waitForLogin(lang, 8, 500);
      if (!authed && captured && lastSessionCheckWasNetworkError() && (await isLoggedIn())) {
        authed = true;
      }
      if (!authed) {
        return;
      }
      loginDoneRef.current = true;
      setLoginBusy(false);
      if (getRememberLogin()) await persistSessionIfWanted();
      else await invoke('forget_ytm_session_file').catch(() => undefined);
      loginClosingRef.current = true;
      await invoke('close_google_login').catch(() => undefined);
      window.setTimeout(() => {
        loginClosingRef.current = false;
      }, 800);

      setLibAuthed(true);
      setSessionExpired(false);
      pushToast(translations[lang].loginSuccess, 'success');
      // bez wysyłania historii rekomendacje YouTube Music nie uczą się z tego, co gra Zenith
      if (!pluginManager.isEnabled('ytm-history') && !localStorage.getItem(YTM_HISTORY_ASKED)) {
        localStorage.setItem(YTM_HISTORY_ASKED, '1');
        pushToast(translations[lang].ytmHistoryAsk, 'info', 15000, {
          label: translations[lang].ytmHistoryAskYes,
          labelKey: 'ytmHistoryAskYes',
          onClick: () => pluginManager.setEnabled('ytm-history', true),
        });
      }
      loadHome(lang);
      setLibCategory('landing');
      void loadLibrary('landing');
      void loadUserPlaylists();
      void refreshAccountProfile();
      void appWindow.setFocus();
    } finally {
      loginFinishingRef.current = false;
    }
  }, [
    lang,
    loadHome,
    loadLibrary,
    loadUserPlaylists,
    persistSessionIfWanted,
    refreshAccountProfile,
  ]);

  const importBrowserSession = useCallback(async () => {
    loginDoneRef.current = false;
    await completeLogin();
    return loginDoneRef.current;
  }, [completeLogin]);

  const finalizeLoginFromPopup = useCallback(async () => {
    if (loginFinishingRef.current || loginDoneRef.current) return;
    const captured = await invoke<boolean>('capture_ytm_login_session').catch(() => false);
    if (!captured) return;
    await completeLogin();
  }, [completeLogin]);

  const [logoutAsk, setLogoutAsk] = useState(false);
  const [closeAsk, setCloseAsk] = useState(false);
  const privateOn = useSyncExternalStore(subscribePrivate, isPrivate);
  const handleLogout = useCallback(() => {
    setLoginBusy(false);
    loginDoneRef.current = false;
    loginFinishingRef.current = false;

    feedSeqRef.current.home += 1;
    feedSeqRef.current.explore += 1;
    feedSeqRef.current.mood += 1;
    feedSeqRef.current.search += 1;
    libReqIdRef.current += 1;
    userPlaylistsSeqRef.current += 1;

    clearAuthCache();
    clearCaches();
    streamCacheRef.current.clear();
    // bez tego pusta Główna po wylogowaniu offline nie wczytałaby się po powrocie sieci
    homeKeyRef.current = '';
    setHomeChips([]);
    setHomeHasMore(false);
    setSections([]);
    setHomeSections([]);
    setExploreSections([]);
    setQuickPicks([]);
    setUserPlaylists([]);
    setAccountLikes([]);
    setLibSections([]);
    setLibAccount(null);
    setLibError(null);
    setLibAuthed(false);
    setSessionExpired(false);
    setLibCategory('landing');
    setFeedLoading(FEED_LOADING_INITIAL);
    setLibLoading(false);
    setIsSettingsOpen(false);
    pushToast(translations[lang].loggedOut, 'info');

    void (async () => {
      // wylogowanie dotyczy bieżącego konta; pozostałe zostają na liście do przełączenia
      const active = (await listAccounts()).find((a) => a.active);
      if (active) await forgetAccount(active.id).catch(() => undefined);
      setAccounts(await listAccounts());
      for (const cmd of [
        'clear_stream_cache',
        'clear_ytm_auth',
        'clear_ytm_session_store',
        'clear_login_webview_data',
      ]) {
        await invoke(cmd).catch(() => undefined);
      }
      clearAuthCache();
      clearCaches();
      loadHome(lang);
    })();
  }, [lang, loadHome]);

  const changeLibCategory = useCallback(
    (category: LibraryCategory) => {
      const plan = nextLibraryViewState(libCategory, category);
      if (!plan.clear) return;
      setLibSections([]);
      setLibLoading(true);
      setLibCategory(plan.category);
    },
    [libCategory]
  );

  const handleLogin = useCallback(async () => {
    clearAuthCache();
    const adding = addingAccountRef.current;
    addingAccountRef.current = false;
    const valid = !adding && (await resolveLoginState(lang));
    if (!adding && !valid && lastSessionCheckWasNetworkError()) {
      setIsOffline(true);
      return;
    }
    setIsOffline(false);
    if (!adding) setLibAuthed(valid);
    if (valid) {
      setSessionExpired(false);
      clearHomeBrowseCache();
      loadHome(lang);
      void loadLibrary();
      void refreshAccountProfile();
      return;
    }
    setLoginBusy(true);
    loginDoneRef.current = false;

    const attachLoginWindowHandlers = () => {
      window.setTimeout(() => {
        void invoke<boolean>('capture_ytm_login_session')
          .then((captured) => {
            if (captured) return finalizeLoginFromPopup();
          })
          .catch(() => undefined);
      }, 1200);

      WebviewWindow.getByLabel('google-login').then((loginWindow) => {
        loginWindow?.once('tauri://destroyed', () => {
          if (loginClosingRef.current || loginFinishingRef.current || loginDoneRef.current) {
            return;
          }
          setLoginBusy(false);
          clearAuthCache();
          pushToast(translations[lang].loginCancelled, 'info');
        });
      });
    };

    const existing = await WebviewWindow.getByLabel('google-login').catch(() => null);
    if (existing) {
      const shown = await existing
        .show()
        .then(() => existing.setFocus())
        .then(
          () => true,
          () => false
        );
      if (shown) {
        attachLoginWindowHandlers();
        return;
      }
    }
    try {
      await invoke('open_google_login', { title: t.loginWindowTitle });
    } catch (e) {
      console.error('[login] failed to open the sign-in window', e);
      setLoginBusy(false);
      pushToast(translations[lang].loginFailed, 'error');
      return;
    }

    try {
      const loginWindow = await WebviewWindow.getByLabel('google-login');
      if (!loginWindow) {
        setLoginBusy(false);
        pushToast(translations[lang].loginFailed, 'error');
        return;
      }
      await loginWindow.show();
      await loginWindow.setFocus();
    } catch (e) {
      console.error('[login] sign-in window missing after open', e);
      setLoginBusy(false);
      pushToast(translations[lang].loginFailed, 'error');
      return;
    }

    attachLoginWindowHandlers();
  }, [
    lang,
    t.loginWindowTitle,
    finalizeLoginFromPopup,
    loadHome,
    loadLibrary,
    refreshAccountProfile,
  ]);

  const addAccount = useCallback(async () => {
    if (libAccount) await rememberAccount(libAccount).catch(() => undefined);
    // czysty profil okna logowania, inaczej Google od razu wpuściłby na obecne konto
    await invoke('clear_login_webview_data').catch(() => undefined);
    addingAccountRef.current = true;
    await handleLogin();
  }, [handleLogin, libAccount]);

  const switchToAccount = useCallback(
    async (a: AccountInfo) => {
      try {
        await switchAccount(a.id);
      } catch {
        pushToast(translations[lang].accountSwitchFailed, 'error');
        return;
      }
      feedSeqRef.current.home += 1;
      feedSeqRef.current.mood += 1;
      libReqIdRef.current += 1;
      userPlaylistsSeqRef.current += 1;
      clearAuthCache();
      clearCaches();
      clearHomeBrowseCache();
      invalidateLibraryCache();
      streamCacheRef.current.clear();
      homeKeyRef.current = '';
      setUserPlaylists([]);
      setAccountLikes([]);
      setLibSections([]);
      setLibAccount(null);
      setAccounts(await listAccounts());
      if (!(await resolveLoginState(lang, true))) {
        setLibAuthed(false);
        setSessionExpired(true);
        pushToast(translations[lang].accountSwitchFailed, 'error');
        return;
      }
      setLibAuthed(true);
      setSessionExpired(false);
      pushToast(
        translations[lang].accountSwitched.replace('{name}', () => a.name),
        'success'
      );
      loadHome(lang);
      setLibCategory('landing');
      void loadLibrary('landing');
      void loadUserPlaylists();
      void refreshAccountProfile();
    },
    [lang, loadHome, loadLibrary, loadUserPlaylists, refreshAccountProfile]
  );

  const cancelLogin = useCallback(async () => {
    loginDoneRef.current = true;
    setLoginBusy(false);
    await invoke('close_google_login').catch(() => undefined);
  }, []);

  const refreshAuth = useCallback(() => {
    void (async () => {
      clearAuthCache();
      clearHomeBrowseCache();
      invalidateLibraryCache();
      const ok = await resolveLoginState(lang, true);
      if (ok) {
        setIsOffline(false);
        setSessionExpired(false);
        setLibAuthed(true);
        void loadLibrary();
        void loadUserPlaylists();
        void refreshAccountProfile();
        loadHome(lang);
        return;
      }
      if (lastSessionCheckWasNetworkError()) {
        setIsOffline(true);
        return;
      }
      if (lastSessionCheckWasInconclusive()) {
        return;
      }
      setLibAuthed(false);
      setUserPlaylists([]);
      setLibAccount(null);
      setLibSections([]);
      setSessionExpired(true);
      pushToast(translations[lang].sessionExpired, 'error');
    })();
  }, [lang, loadLibrary, loadHome, loadUserPlaylists, refreshAccountProfile]);

  useEffect(() => {
    if (!loginBusy || loginDoneRef.current) return;
    let disposed = false;
    const tick = async () => {
      if (disposed || loginFinishingRef.current || loginDoneRef.current) return;
      const captured = await invoke<boolean>('capture_ytm_login_session').catch(() => false);
      if (captured) {
        await finalizeLoginFromPopup().catch(() => undefined);
      }
    };
    void tick();
    const id = window.setInterval(() => {
      void tick();
    }, 3000);
    return () => {
      disposed = true;
      clearInterval(id);
    };
  }, [loginBusy, finalizeLoginFromPopup]);

  useEffect(() => {
    let disposed = false;
    const unsubs: Array<() => void> = [];
    const onCookiesSynced = () => {
      finalizeLoginFromPopup().catch(() => undefined);
    };
    listen('ytm-login-cookies-synced', () => {
      onCookiesSynced();
    }).then((fn) => {
      if (disposed) fn();
      else unsubs.push(fn);
    });
    return () => {
      disposed = true;
      unsubs.forEach((fn) => fn());
    };
  }, [finalizeLoginFromPopup]);

  const submitNewPlaylist = useCallback(async () => {
    const title = committedPlaylistTitle(npTitle, npTitleRef.current?.value);
    const desc = committedPlaylistDescription(npDesc, npDescRef.current?.value);
    if (!title || npBusy) return;
    if (title !== npTitle) setNpTitle(title);
    setNpBusy(true);
    setNpError(false);
    try {
      const id = await createPlaylist(title, desc, npPrivacy, lang);
      if (!id) throw new Error('no playlist id');
      setNpOpen(false);
      setNpTitle('');
      setNpDesc('');
      setNpPrivacy('PRIVATE');
      setLibCategory('playlists');
      loadLibrary('playlists');
    } catch (e) {
      if (e instanceof SessionExpiredError) {
        setLibAuthed(false);
        setUserPlaylists([]);
        setLibAccount(null);
        setLibSections([]);
        setSessionExpired(true);
        setNpOpen(false);
        pushToast(translations[lang].sessionExpired, 'error');
      }
      setNpError(true);
    } finally {
      setNpBusy(false);
    }
  }, [npTitle, npDesc, npPrivacy, npBusy, lang, loadLibrary]);

  const hydratePanels = useCallback(
    (track: Track) => {
      const provider = lyricsProviderRef.current;
      const smart = pluginManager.isEnabled('smart-lyrics');
      lastHydrateKeyRef.current = `${track.id}|${provider}|${lang}|${smart}|${lyricsSourcesKey()}`;
      const reqId = ++lyricsReqIdRef.current;
      lyricsRetryRef.current?.();
      lyricsRetryRef.current = null;
      setLyricsLoading(true);
      setLyrics(null);
      lyricsRef.current = null;
      activeLyricLineRef.current = -1;
      setActiveLyricLine(-1);
      const lyricsTrack =
        !track.durationSec && durationRef.current > 0
          ? { ...track, durationSec: durationRef.current }
          : track;
      // bez sieci tekst wraca sam, gdy źródła znów odpowiedzą, a nie dopiero przy następnym utworze
      const keepAsking = () => {
        lyricsRetryRef.current = retryUnreachable(
          () => getLyrics(lyricsTrack, lang, provider),
          (res) => {
            if (reqId === lyricsReqIdRef.current) setLyrics(res);
          }
        );
      };
      getLyrics(lyricsTrack, lang, provider, (plain) => {
        if (reqId !== lyricsReqIdRef.current) return;
        setLyrics(plain);
        setLyricsLoading(false);
      })
        .then((data) => {
          if (reqId !== lyricsReqIdRef.current) return;
          setLyrics(data);
          setLyricsLoading(false);
          if (lyricsUnreachable(data)) keepAsking();
        })
        .catch(() => {
          if (reqId !== lyricsReqIdRef.current) return;
          setLyrics(null);
          setLyricsLoading(false);
          keepAsking();
        });
    },
    [lang, durationRef, lyricsRef]
  );

  const searchLyrics = useCallback(
    async (title: string, artist: string) => {
      const track = currentTrack;
      if (!track) return;
      saveLyricsFix(track.id, {
        title: title === track.title ? undefined : title,
        artist: artist === track.artist ? undefined : artist,
      });
      setLyricsSearchFor(null);
      setLyricsLoading(true);
      // pamięć podręczna liczy się po id utworu, więc oddałaby wynik dla starego tytułu
      await clearLyricsCache();
      if (currentTrackIdRef.current === track.id) hydratePanels(track);
    },
    [currentTrack, currentTrackIdRef, hydratePanels]
  );

  const fetchRelatedForTrack = useCallback(
    (track: Track) => {
      const relReqId = ++relatedReqIdRef.current;
      setRelatedLoading(true);
      setRelatedFailed(false);
      setRelated(null);
      getWatchRelated(track.id, lang)
        .then((data) => {
          if (relReqId !== relatedReqIdRef.current) return;
          setRelated(data);
          setRelatedLoading(false);
        })
        .catch(() => {
          if (relReqId !== relatedReqIdRef.current) return;
          setRelated(null);
          setRelatedFailed(true);
          setRelatedLoading(false);
        });
    },
    [lang]
  );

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

  const resolveStreamUrl = useCallback(
    async (trackId: string, forceFresh = false) => {
      const url = await getAudioStream(trackId, lang, forceFresh);
      if (url) streamCacheSet(streamCacheRef.current, trackId, url, STREAM_CACHE_LIMIT);
      return url;
    },
    [lang]
  );
  const resolveStreamUrlRef = useLatest(async (id: string) => {
    const c = streamCacheRef.current.get(id);
    if (c && Date.now() - c.ts < STREAM_CACHE_TTL) return c.url;
    return resolveStreamUrl(id);
  });

  const progressScrubRef = useRef(false);

  const paintProgressUi = useCallback(
    (t: number, d = durationRef.current) => {
      const pct = d > 0 ? (t / d) * 100 : 0;
      progressFillRef.current?.style.setProperty('width', `${pct}%`);
      // wartość suwaka idzie tą samą drogą co pasek, bez renderu Reacta przy każdym timeupdate
      const seekTrack = progressFillRef.current?.parentElement;
      // wywołanie co 500 ms, a napisy zmieniają się raz na sekundę albo wcale, więc piszemy tylko różnice
      const setText = (el: Element | null | undefined, text: string) => {
        if (el && el.textContent !== text) el.textContent = text;
      };
      const setAttr = (el: Element | null | undefined, name: string, value: string) => {
        if (el && el.getAttribute(name) !== value) el.setAttribute(name, value);
      };
      seekTrack?.style.setProperty('--progress', `${pct}%`);
      setAttr(seekTrack, 'aria-valuenow', String(Math.round(t)));
      setAttr(seekTrack, 'aria-valuetext', `${formatTime(t)} / ${formatTime(d)}`);
      progressHandleRef.current?.style.setProperty('left', `${pct}%`);
      if (!progressScrubRef.current) setText(progressTimeElRef.current, formatTime(t));
      setText(
        durationTimeElRef.current,
        showRemainingRef.current && d > 0
          ? `-${formatTime(Math.max(0, d - t))}`
          : d > 0
            ? formatTime(d)
            : '0:00'
      );
    },
    [durationRef, showRemainingRef]
  );
  const paintProgressUiRef = useLatest<(t: number, d?: number) => void>(paintProgressUi);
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
        const tr = translations[uiLang()];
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
    [castActiveRef, castStatusRef]
  );

  const loadTrack = useCallback(
    async (track: Track, autoPlay = true, fadeSeconds?: number, startAt = 0, adopt = false) => {
      const gen = ++loadGenRef.current;
      // ręczny wybór wygrywa z przejściem, które Rust właśnie zaczyna
      if (!adopt && isNativeAudio()) void invoke('zaudio_manual').catch(() => undefined);
      cancelRamps();
      const switchingTrack = currentTrackIdRef.current !== track.id;
      currentTrackIdRef.current = track.id;
      playLogSwitch(track, durationRef.current);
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
            // plik z lokalnej biblioteki wygrywa ze streamem; Rust podaje wtedy adres do dysku
            const local = await invoke<boolean>('local_bind', {
              id: track.id,
              artist: track.artist,
              title: track.title,
              duration: track.durationSec ?? null,
            }).catch(() => false);
            if (local) streamCacheRef.current.delete(track.id);
            streamUrl = await resolveStreamUrl(track.id);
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
                ageBypass: getAgeBypass(),
                candidates: await findSongTwins(track, uiLang()),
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
              streamUrl = await resolveStreamUrl(track.id, true);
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
                const fresh = await resolveStreamUrl(track.id, true);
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
      audio,
      castActiveRef,
      castTrack,
      crossfadeEnabled,
      resolveStreamUrl,
      hydratePanels,
      showStreamStuck,
      currentTrackIdRef,
      durationRef,
      isPlayingRef,
      paintProgressUiRef,
      queueIndexRef,
      queueRef,
      volumeRef,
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
    [loadTrack, crossfadeEnabled, currentTrackIdRef, queueIndexRef, queueRef]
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
    [loadTrack, currentTrackIdRef, loopModeRef, queueIndexRef, queueRef]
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

  const collectionReqRef = useRef(0);
  // przełączniki należą do swojej kolejki; licznik odrzuca odpowiedź, która przyszła po jej zmianie
  const [radio, setRadio] = useState<RadioState | null>(null);
  const radioRef = useLatest(radio);
  const radioGenRef = useRef(0);
  const resetRadio = useCallback(() => {
    ++radioGenRef.current;
    setRadio(null);
  }, []);
  const loadRadioChips = useCallback(
    (videoId: string, playlistId: string) => {
      const gen = radioGenRef.current;
      void getRadioChips(videoId, playlistId, langRef.current).then(
        (chips) => {
          if (!chips.length || gen !== radioGenRef.current) return;
          const active = Math.max(
            0,
            chips.findIndex((c) => c.selected)
          );
          setRadio({ chips, active, busy: null, tuned: false });
        },
        () => undefined
      );
    },
    [langRef]
  );
  const tuneRadio = useCallback(
    (i: number) => {
      const r = radioRef.current;
      const chip = r?.chips[i];
      const cur = queueRef.current[queueIndexRef.current];
      if (!r || !chip || !cur || r.busy !== null || i === r.active) return;
      const gen = radioGenRef.current;
      setRadio({ ...r, busy: i });
      void getRadioTracks(cur.id, langRef.current, false, chip)
        .catch(() => [])
        .then((list) => {
          if (gen !== radioGenRef.current) return;
          if (!list.length) {
            setRadio((s) => s && { ...s, busy: null });
            pushToast(translations[langRef.current].radioTuneFailed, 'error');
            return;
          }
          // reszta miksu, która jeszcze się wczytuje, nie może dokleić się za dostrojonym radiem
          ++collectionReqRef.current;
          const next = replaceUpcoming(queueRef.current, queueIndexRef.current, list);
          queueRef.current = next;
          setQueue(next);
          setRadio((s) => s && { ...s, active: i, busy: null, tuned: true });
        });
    },
    [radioRef, queueRef, queueIndexRef, langRef]
  );

  const handleCollectionClick = useCallback(
    async (collection: Track, opts?: { shuffle?: boolean; sourceId?: string }) => {
      if (toPlainPlaylistId(collection.id) === 'SE') {
        await openCollectionPage(collection);
        return;
      }

      const req = ++collectionReqRef.current;
      const L = translations[lang];
      const slowHint = window.setTimeout(() => {
        if (req === collectionReqRef.current) {
          pushToast(
            L.openingPlaylist.replace('{name}', () => collection.title),
            'info',
            2000
          );
        }
      }, 700);
      const sourceId = opts?.sourceId ?? toPlainPlaylistId(collection.id);
      const start = (itemsWithCover: Track[]) => {
        window.clearTimeout(slowHint);
        const list = opts?.shuffle ? smartShuffle(itemsWithCover) : itemsWithCover;
        queueRef.current = list;
        setQueue(list);
        setQueueIndex(0);
        setShuffleOn(!!opts?.shuffle);
        originalQueueRef.current = opts?.shuffle ? itemsWithCover : null;
        setPlayingFrom(collection.title);
        playingFromIdRef.current = sourceId;
        resetRadio();
        if (isGeneratedMixId(collection.id) && list[0]) {
          loadRadioChips(list[0].id, toPlainPlaylistId(collection.id));
        }
        // lista utworów wykonawcy ma id OLAK5uy jak album, ale to składanka, więc bez gapless i z crossfade
        playingAlbumRef.current =
          !opts?.sourceId && (collection.type === 'album' || isAlbumCollectionId(collection.id));
        openPlayer();
        return loadTrack(list[0]);
      };
      // bez losowania gramy już z pierwszej strony; długa lista doczytuje się kilkanaście sekund
      let started: Track[] | null = null;
      const onPage = opts?.shuffle
        ? undefined
        : (items: Track[]) => {
            if (started || !items.length || req !== collectionReqRef.current) return;
            const page = dropExplicit(withCollectionMeta(collection, items, L.variousArtists));
            if (!page.length) return;
            started = page;
            void start(started);
          };
      try {
        openPlayer();
        const res = await loadPlaylistItems(
          collection.id,
          lang,
          onPage,
          () => req !== collectionReqRef.current
        );
        if (req !== collectionReqRef.current) return;
        const first = started as Track[] | null;
        if (first) {
          const all = dropExplicit(withCollectionMeta(collection, res.items, L.variousArtists));
          if (all.length <= first.length || playingFromIdRef.current !== sourceId) return;
          const tail = all.slice(first.length);
          const q = queueRef.current;
          const have = new Set(q.map((t) => t.id));
          const next =
            q === first ? [...q, ...tail] : [...q, ...tail.filter((t) => !have.has(t.id))];
          queueRef.current = next;
          setQueue(next);
          return;
        }
        const all = dropExplicit(withCollectionMeta(collection, res.items, L.variousArtists));
        if (!all.length) {
          await openCollectionPage(collection);
          return;
        }
        await start(all);
      } catch {
        if (req === collectionReqRef.current) pushToast(L.playlistOpenFailed, 'error');
      } finally {
        window.clearTimeout(slowHint);
      }
    },
    [lang, openPlayer, loadTrack, openCollectionPage, queueRef, resetRadio, loadRadioChips]
  );

  const handleItemClick = useCallback(
    async (
      track: Track,
      sectionTitle?: string,
      sectionItems?: Track[],
      play = false,
      startAt = 0
    ) => {
      const plan = itemClickPlan(track, play);
      if (plan.kind === 'browse-page') {
        // parser karuzel nie zna strony albumu ani playlisty i zrobiłby z niej sekcję z jednym utworem
        if (track.type === 'artist' || track.type === 'profile') openBrowsePage(track);
        else void openCollectionPage(track);
        return;
      }
      if (plan.kind === 'play-collection') {
        await handleCollectionClick(track);
        return;
      }
      // wybór użytkownika unieważnia playlistę, która jeszcze się wczytuje
      ++collectionReqRef.current;
      resetRadio();
      openPlayer();
      const items = asSource(sectionItems || []).filter(
        (i) =>
          (i.type === 'track' || /^[\w-]{11}$/.test(i.id)) &&
          (i.id === track.id || dropExplicit([i]).length > 0)
      );
      setShuffleOn(false);
      originalQueueRef.current = null;
      if (items.length > 0) {
        const idx = Math.max(
          0,
          items.findIndex((i) => i.id === track.id)
        );
        setQueue(items);
        setQueueIndex(idx);
        setPlayingFrom(sectionTitle || null);
      } else {
        setQueue(asSource([track]));
        setQueueIndex(0);
        setPlayingFrom(null);
      }
      // utwór ze strony albumu gra dalej bez przerw, tak jak album puszczony w całości
      const col = lastCollectionRef.current;
      const fromPage =
        !!col && !!sectionTitle && col.title === sectionTitle && col.type !== 'artist';
      const fromAlbum = fromPage && (col.type === 'album' || isAlbumCollectionId(col.id));
      playingFromIdRef.current = fromPage ? toPlainPlaylistId(col.id) : null;
      playingAlbumRef.current = fromAlbum;
      await loadTrack(track, true, undefined, startAt);
    },
    [openPlayer, loadTrack, handleCollectionClick, openBrowsePage, openCollectionPage, resetRadio]
  );

  const playArtistFrom = useCallback(
    (page: ArtistPageState, pageSections: Section[], mode: ArtistPlayMode) => {
      const h = page.header;
      if (!h) return;
      const sourceId = page.id;
      if (mode === 'radio' && h.radioId) {
        void handleCollectionClick(artistSongsTrack(page, h.radioId), { sourceId });
        return;
      }
      if (h.songsId) {
        void handleCollectionClick(artistSongsTrack(page, h.songsId), {
          sourceId,
          shuffle: mode === 'shuffle',
        });
        return;
      }
      // wykonawca z kilkoma utworami nie ma listy „Pokaż wszystkie”, zostają najpopularniejsze
      const top = pageSections.find((s) => s.title === h.songsTitle)?.items ?? [];
      const list = mode === 'shuffle' ? smartShuffle(top) : top;
      if (!list.length) return;
      // ostatnio otwarty album o tej samej nazwie włączyłby tryb albumu dla przypadkowych utworów
      lastCollectionRef.current = null;
      void handleItemClick(list[0], h.name, list);
      if (mode === 'shuffle') {
        setShuffleOn(true);
        originalQueueRef.current = top;
      }
    },
    [handleCollectionClick, handleItemClick]
  );
  const openPlayingFrom = useCallback(() => {
    const id = playingFromIdRef.current;
    if (!id || !playingFrom) return;
    const item = playingFromItem(id, playingFrom);
    if (item.type === 'artist') openBrowsePage(item);
    else void openCollectionPage(item);
  }, [playingFrom, openBrowsePage, openCollectionPage]);
  const playArtist = useCallback(
    (mode: ArtistPlayMode) => {
      if (artistPage) playArtistFrom(artistPage, sections, mode);
    },
    [artistPage, sections, playArtistFrom]
  );
  // najlepszy wynik wyszukiwania gra wykonawcę bez wchodzenia na jego stronę, jak w YouTube Music
  const playArtistItem = useCallback(
    (avatar: Track, mode: ArtistPlayMode) => {
      void getArtistPage(avatar.id, lang).then(
        (page) =>
          playArtistFrom({ id: avatar.id, avatar, header: page.header }, page.sections, mode),
        () => pushToast(translations[lang].loadFailed, 'error')
      );
    },
    [lang, playArtistFrom]
  );

  const showArtistSongs = useCallback(() => {
    if (artistPage?.header?.songsId) {
      void openCollectionPage(artistSongsTrack(artistPage, artistPage.header.songsId));
    }
  }, [artistPage, openCollectionPage]);

  const togglePlay = useCallback(async () => {
    if (!currentTrack) return;
    if (castActiveRef.current) {
      const player = castStatusRef.current?.player;
      setIsPlaying(!isPlaying);
      if (isPlaying) castCmd('pause');
      else if (player === 'PAUSED') castCmd('play');
      // po końcu utworu albo błędzie telewizor nie ma już czego wznowić
      else void loadTrack(currentTrack, true, undefined, progressRef.current);
      return;
    }
    const fadeMs = pluginManager.isEnabled('fade-on-pause') ? getFadePauseMs() : 0;
    if (isPlaying) {
      if (fadeMs > 0) {
        const gen = loadGenRef.current;
        await rampVolumeAsync(audio, 0, fadeMs);
        // utwór zmieniony w trakcie wyciszania gra dalej; pauza trafiłaby już w nowy
        if (gen !== loadGenRef.current) {
          audio.volume = volume;
          return;
        }
        audio.pause();
        audio.volume = volume;
      } else {
        audio.pause();
      }
      setIsPlaying(false);
    } else {
      const deadAudio =
        !audio.hasSource ||
        !audio.isReady ||
        !Number.isFinite(audio.duration) ||
        audio.duration <= 0;
      if (deadAudio) {
        await loadTrack(currentTrack, true, undefined, progressRef.current);
        return;
      }
      try {
        if (fadeMs > 0) {
          audio.volume = 0;
          await audio.play();
          await rampVolumeAsync(audio, volume, fadeMs);
        } else {
          audio.volume = volume;
          await audio.play();
        }
        setIsPlaying(true);
      } catch {
        audio.volume = volume;
        await loadTrack(currentTrack, true, undefined, progressRef.current);
      }
    }
  }, [audio, currentTrack, isPlaying, volume, loadTrack, castActiveRef, castStatusRef]);

  useEffect(() => {
    setNowPlaying(currentTrack?.id ?? null, isPlaying, () => void togglePlay());
  }, [currentTrack?.id, isPlaying, togglePlay]);

  useEffect(() => {
    syncKeepAwake(keepAwake, isPlaying);
    // blokada znika przy ukrytym oknie, więc po powrocie trzeba o nią poprosić jeszcze raz
    const back = () => syncKeepAwake(keepAwake, isPlaying);
    document.addEventListener('visibilitychange', back);
    return () => document.removeEventListener('visibilitychange', back);
  }, [keepAwake, isPlaying]);

  useEffect(() => {
    // natywne wyjście trzyma blokadę uśpienia samo; WebKitGTK na Linuksie jej nie zakłada
    if (!isNativeAudio())
      void invoke('sleep_inhibit_web', { on: isPlaying }).catch(() => undefined);
  }, [isPlaying]);

  useEffect(() => {
    document.documentElement.classList.toggle('sidebar-collapsed', sidebarCollapsed);
  }, [sidebarCollapsed]);

  // Rust bez okna pomija według listy z planu, więc nowa blokada musi do niego dojść od razu
  useEffect(() => subscribeFilters(() => window.dispatchEvent(new Event(PLAN_CHANGED_EVENT))), []);
  const autoplayOn = autoplaySimilar.useValue();
  useEffect(() => {
    window.dispatchEvent(new Event(PLAN_CHANGED_EVENT));
  }, [autoplayOn]);

  const radioForRef = useRef<string | null>(null);
  const tailRef = useRef<{ id: string; end: number | null } | null>(null);
  const radioLangRef = useLatest(lang);
  const radioBusyRef = useRef<Promise<number> | null>(null);
  const extendQueueWithRadio = useCallback((): Promise<number> => {
    // Rust odsiewa remiksy tej samej piosenki, świeżo grane i pomijane; bez niego zostaje surowe radio
    const smartPick = async (seed: Track, list: Track[], q: Track[]) => {
      const pick = (t: Track) => ({ id: t.id, title: t.title, artist: t.artist });
      const ids = await invoke<string[]>('smart_queue', {
        seed: pick(seed),
        candidates: list.map(pick),
        exclude: q.slice(-200).map((t) => t.id),
        blockedArtists: pluginManager.isEnabled('block-artists') ? readBlocked() : [],
        limit: 25,
      }).catch(() => null);
      if (!ids) return list;
      const byId = new Map(list.map((t) => [t.id, t]));
      return ids.flatMap((id) => byId.get(id) ?? []);
    };
    if (!autoplaySimilar.get()) return Promise.resolve(0);
    if (radioBusyRef.current) return radioBusyRef.current;
    const job = (async () => {
      const q = queueRef.current;
      const cur = q[queueIndexRef.current] ?? q[q.length - 1];
      if (!cur) return 0;
      const have = new Set(q.map((t) => t.id));
      const fresh = (list: Track[]) => list.filter((t) => t.type === 'track' && !have.has(t.id));
      const r = radioRef.current;
      const tune = r?.tuned ? r.chips[r.active] : undefined;
      let more = fresh(
        await getRadioTracks(cur.id, radioLangRef.current, false, tune).catch(() => [])
      );
      if (more.length === 0) {
        const who = (cur.artist || '').split(' • ')[0];
        more = fresh(
          await getRelatedTracks(`${cur.title} ${who}`.trim(), radioLangRef.current, cur.id).catch(
            () => []
          )
        );
      }
      more = await smartPick(cur, more, q);
      await checkExplicit(more);
      more = dropExplicit(more);
      const latest = queueRef.current;
      // w trakcie pobierania włączono inną kolejkę; radio starego utworu nie może się do niej dokleić
      if (more.length === 0 || !latest.some((t) => t.id === cur.id)) return 0;
      const next = [
        ...latest,
        ...more
          .slice(0, 25)
          .filter((t) => !latest.some((x) => x.id === t.id))
          .map((t) => ({ ...t, similar: true })),
      ];
      queueRef.current = next;
      setQueue(next);
      return next.length - latest.length;
    })();
    radioBusyRef.current = job;
    void job.finally(() => {
      radioBusyRef.current = null;
    });
    return job;
  }, [queueIndexRef, queueRef, radioLangRef, radioRef]);
  extendRadioRef.current = extendQueueWithRadio;

  const playNext = useCallback(
    (auto?: boolean) => {
      if (auto !== true) ++collectionReqRef.current;
      const idx = queueIndexRef.current;
      const q = queueRef.current;
      if (idx < q.length - 1) playByIndex(idx + 1);
      else if (loopMode === 'all' && q.length > 0) playByIndex(0);
      else if (q.length > 0) {
        const at = q.length;
        void extendQueueWithRadio().then((added) => {
          if (added > 0 && queueIndexRef.current === idx) void playByIndexRef.current(at);
        });
      }
    },
    [playByIndex, loopMode, extendQueueWithRadio, queueIndexRef, queueRef]
  );

  const playPrev = useCallback(() => {
    if (!currentTrack) return;
    ++collectionReqRef.current;
    const positionSec = pickPrevPosition(progressRef.current, audioRef.current?.currentTime);
    const q = queueRef.current;
    const decision = decidePrevious({
      positionSec,
      queueIndex: queueIndexRef.current,
      queueLength: q.length,
      loopMode,
      shuffleOn,
      historyIds: playHistoryRef.current,
      queueIds: q.map((t) => t.id),
    });
    if (decision.kind === 'restart') {
      if (castActiveRef.current) castSeek(0);
      else audio.currentTime = 0;
      progressRef.current = 0;
      paintProgressUiRef.current(0);
      return;
    }
    if (decision.kind === 'goto') {
      const popped = popPlayHistory(playHistoryRef.current, currentTrack.id);
      playHistoryRef.current = popped.history;
      playByIndex(decision.index, undefined, false);
    }
  }, [
    audio,
    castSeek,
    castActiveRef,
    currentTrack,
    playByIndex,
    loopMode,
    shuffleOn,
    paintProgressUiRef,
    queueIndexRef,
    queueRef,
  ]);

  castEndRef.current = (error: string) => {
    const last = castStatusRef.current;
    if (error && last) {
      const tr = translations[uiLang()];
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
          translations[uiLang()].castConnectFailed.replace('{device}', () => device.name),
          'error'
        );
        return;
      }
      if (!currentTrack) return;
      const wasPlaying = isPlayingRef.current;
      audio.pause();
      void loadTrack(currentTrack, wasPlaying, undefined, progressRef.current);
    },
    [audio, castConnect, currentTrack, isPlayingRef, loadTrack]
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
          translations[uiLang()].castLoadFailed.replace('{device}', () => s.device),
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
  }, [cast.status, castAdvanceRef, durationRef, paintProgressUiRef, currentTrackIdRef]);

  const toggleMute = useCallback(() => {
    if (castActiveRef.current) {
      castSetMuted(!castStatusRef.current?.muted);
      return;
    }
    setIsMuted((m) => {
      audio.muted = !m;
      return !m;
    });
  }, [audio, castSetMuted, castActiveRef, castStatusRef]);

  const cycleLoop = useCallback(() => {
    setLoopMode((m) => (m === 'off' ? 'all' : m === 'all' ? 'one' : 'off'));
  }, []);

  const toggleShuffle = useCallback(() => {
    if (queue.length === 0) return;
    if (!shuffleOn) {
      originalQueueRef.current = queue;
      setQueue(shuffleUpcoming(queue, queueIndex, smartShuffle));
      setQueueIndex(0);
      setShuffleOn(true);
    } else {
      const original = originalQueueRef.current;
      if (original && original.length > 0) {
        const back = unshuffle(queue, queueIndex, original);
        setQueue(back.queue);
        setQueueIndex(back.index);
      }
      originalQueueRef.current = null;
      playHistoryRef.current = [];
      setShuffleOn(false);
    }
  }, [queue, queueIndex, shuffleOn]);
  const toggleShuffleRef = useLatest(toggleShuffle);

  const ratingReqRef = useRef(0);
  const fetchTrackRating = useEffectEvent((id: string, req: number) => {
    getTrackLikeStatus(id, lang)
      .then((st) => {
        if (!st || req !== ratingReqRef.current) return;
        setTrackRatingState(st);
        // kciuk w dół dany na koncie poza Zenithem baza zna dopiero z tej odpowiedzi
        if (st === 'DISLIKE') {
          markDisliked(id, true);
          if (pluginManager.isEnabled('skip-disliked')) skipIfDisliked(id);
        }
      })
      .catch(() => undefined);
  });
  useEffect(() => {
    const id = currentTrack?.id;
    const req = ++ratingReqRef.current;
    setTrackRatingState(id && likedIdSetRef.current.has(id) ? 'LIKE' : 'INDIFFERENT');
    if (!id || !libAuthed || !isYouTubeVideoId(id)) return;
    fetchTrackRating(id, req);
  }, [currentTrack?.id, libAuthed, likedIdSetRef]);

  useEffect(() => {
    const id = currentTrack?.id;
    if (id && likedIdSet.has(id)) setTrackRatingState((r) => (r === 'DISLIKE' ? r : 'LIKE'));
  }, [likedIdSet, currentTrack?.id]);

  const ratingWantRef = useRef(new Map<string, TrackLikeStatus>());
  const ratingChainRef = useRef(new Map<string, Promise<unknown>>());
  const applyTrackRating = useCallback(
    (next: TrackLikeStatus, picked?: Track) => {
      const src = picked ?? currentTrack;
      if (!src) return;
      const track: Track = {
        id: src.id,
        type: 'track',
        title: src.title,
        artist: src.artist,
        cover: src.cover,
        coverSmall: src.coverSmall,
        coverLarge: src.coverLarge,
        artistId: src.artistId,
        albumId: src.albumId,
        album: src.album,
        explicit: src.explicit,
      };
      const wasSaved = savedTracks.some((x) => x.id === track.id);
      // stan serduszka w odtwarzaczu dotyczy tylko bieżącego utworu, nie tego z menu kontekstowego
      if (track.id === currentTrack?.id) {
        ratingReqRef.current += 1;
        setTrackRatingState(next);
      }
      void invoke('db_rate', {
        videoId: track.id,
        rating: next === 'LIKE' ? 1 : next === 'DISLIKE' ? -1 : 0,
        title: track.title,
        artist: track.artist,
      }).catch(() => undefined);
      markDisliked(track.id, next === 'DISLIKE');
      // bez okna Rust pomija utwory z listy w planie, więc nowa ocena musi do niego dojść
      window.dispatchEvent(new Event(PLAN_CHANGED_EVENT));
      if (
        next === 'DISLIKE' &&
        track.id === currentTrack?.id &&
        pluginManager.isEnabled('skip-disliked')
      )
        skipIfDisliked(track.id);
      if (next !== 'LIKE') {
        setAccountLikes((prev) =>
          prev.some((x) => x.id === track.id) ? prev.filter((x) => x.id !== track.id) : prev
        );
      }
      if (next === 'LIKE' && !wasSaved) {
        pushToast(
          savedTracks.length >= FAVORITES_MAX ? t.favsFull : t.addedToFavs,
          'success',
          1800
        );
        setSavedTracks((prev) => [track, ...prev]);
      } else if (next !== 'LIKE' && wasSaved) {
        pushToast(t.removedFromFavs, 'success', 1800);
        setSavedTracks((prev) => prev.filter((x) => x.id !== track.id));
      }
      likesAtRef.current = 0;
      if (libAuthed && isYouTubeVideoId(track.id)) {
        // szybkie podwójne kliknięcie wysłałoby like i removelike naraz; serwer mógłby skończyć na złym
        const want = ratingWantRef.current;
        want.set(track.id, next);
        const prev = ratingChainRef.current.get(track.id) ?? Promise.resolve();
        const job = prev
          .then(() => (want.get(track.id) === next ? setTrackRating(track.id, next, lang) : null))
          .catch((e) => {
            if (e instanceof SessionExpiredError) {
              setSessionExpired(true);
              pushToast(translations[lang].sessionExpired, 'error');
              return;
            }
            pushToast(
              translations[lang][next === 'DISLIKE' ? 'dislikeSyncFailed' : 'likeSyncFailed'],
              'error'
            );
          });
        ratingChainRef.current.set(track.id, job);
        void job.then(() => {
          if (ratingChainRef.current.get(track.id) !== job) return;
          ratingChainRef.current.delete(track.id);
          want.delete(track.id);
        });
      }
    },
    [currentTrack, savedTracks, t, libAuthed, lang]
  );

  const toggleSave = useCallback(() => {
    const liked = trackRating === 'LIKE' || savedTracks.some((x) => x.id === currentTrack?.id);
    applyTrackRating(liked ? 'INDIFFERENT' : 'LIKE');
  }, [applyTrackRating, savedTracks, currentTrack, trackRating]);

  const addCurrentToPlaylistRef = useRef<
    (pl: Track, allowDuplicate?: boolean, picked?: Track) => Promise<boolean>
  >(() => Promise.resolve(false));
  // true, gdy utwór jest już w playliście, także jako duplikat, który odrzucił YouTube
  const addCurrentToPlaylist = useCallback(
    async (pl: Track, allowDuplicate = false, picked?: Track) => {
      const track = picked ?? currentTrack;
      if (!track) return false;
      const L = translations[lang];
      try {
        await addToPlaylist(pl.id, track.id, lang, { allowDuplicate });
        pushToast(
          L.addedToPlaylist.replace('{name}', () => pl.title),
          'success'
        );
        return true;
      } catch (e) {
        if (e instanceof AlreadyInPlaylistError) {
          pushToast(
            L.alreadyInPlaylist.replace('{name}', () => pl.title),
            'info',
            6000,
            {
              label: L.addAnyway,
              onClick: () => void addCurrentToPlaylistRef.current(pl, true, track),
            }
          );
          return true;
        }
        pushToast(L.addToPlaylistFailed, 'error');
        return false;
      }
    },
    [currentTrack, lang]
  );
  addCurrentToPlaylistRef.current = addCurrentToPlaylist;

  const addTrackToCollection = useCallback(
    (c: Collection, track: Track) =>
      addToCollection(c.id, track).then(
        () => {
          pushToast(
            t.ctxAddedToCollection.replace('{name}', () => c.name),
            'success'
          );
          return true;
        },
        (e) => {
          pushToast(errorText(t, e), 'error');
          return false;
        }
      ),
    [t]
  );
  // menu zostaje otwarte, więc jednym otwarciem można dodać utwór do kilku playlist
  const [plAdded, setPlAdded] = useState<string[]>([]);
  const [plLast, setPlLast] = useState(lastPlaylist);
  const pickPlaylist = (key: string, add: () => Promise<boolean>) => {
    if (plAdded.includes(key)) return;
    void add().then((ok) => {
      if (!ok) return;
      rememberPlaylist(key);
      setPlAdded((a) => [...a, key]);
    });
  };
  const ctxPick = (key: string, track: Track, add: () => Promise<boolean>) => {
    if (ctxMenu?.added?.includes(key)) return;
    void add().then((ok) => {
      if (!ok) return;
      rememberPlaylist(key);
      setCtxMenu((m) =>
        m && m.track.id === track.id ? { ...m, added: [...(m.added ?? []), key] } : m
      );
    });
  };

  const submitPlaylistEdit = useCallback(async () => {
    if (!plEdit || plEditBusy) return;
    if (plEdit.mode === 'rename' && !plEditTitle.trim()) return;
    setPlEditBusy(true);
    setPlEditError(false);
    try {
      if (plEdit.mode === 'rename') {
        const title = plEditTitle.trim();
        await renamePlaylist(plEdit.pl.id, title, lang);
        setUserPlaylists((prev) => prev.map((p) => (p.id === plEdit.pl.id ? { ...p, title } : p)));
        setLibSections((prev) =>
          prev.map((sec) => ({
            ...sec,
            items: sec.items.map((p) => (p.id === plEdit.pl.id ? { ...p, title } : p)),
          }))
        );
        if (playingFromIdRef.current === toPlainPlaylistId(plEdit.pl.id)) setPlayingFrom(title);
        pushToast(translations[lang].playlistRenamed, 'success');
      } else {
        await deletePlaylist(plEdit.pl.id, lang);
        setUserPlaylists((prev) => prev.filter((p) => p.id !== plEdit.pl.id));
        setLibSections((prev) =>
          prev.map((sec) => ({
            ...sec,
            items: sec.items.filter(
              (p) => toPlainPlaylistId(p.id) !== toPlainPlaylistId(plEdit.pl.id)
            ),
          }))
        );
        if (playingFromIdRef.current === toPlainPlaylistId(plEdit.pl.id)) {
          playingFromIdRef.current = null;
          setPlayingFrom(null);
        }
        if (isViewingPlaylist(activeTab, activeMood, plEdit.pl.id)) {
          ++feedSeqRef.current.mood;
          setSections([]);
          setBrowseTitle(null);
          setBrowseEmptyKind(null);
          setActiveMood(null);
          navigateTo('library');
        }
        pushToast(translations[lang].playlistDeleted, 'success');
      }
      setPlEdit(null);
      void loadUserPlaylists();
      if (activeTab === 'library') void loadLibrary(libCategory);
    } catch {
      setPlEditError(true);
    } finally {
      setPlEditBusy(false);
    }
  }, [
    plEdit,
    plEditBusy,
    plEditTitle,
    lang,
    loadUserPlaylists,
    loadLibrary,
    activeTab,
    activeMood,
    libCategory,
    navigateTo,
  ]);

  const fetchRelatedForCurrent = useEffectEvent(() => {
    if (currentTrack) fetchRelatedForTrack(currentTrack);
  });
  useEffect(() => {
    if (panelTab === 'related') fetchRelatedForCurrent();
  }, [panelTab, currentTrack?.id, fetchRelatedForTrack]);

  const getLyricProgress = useCallback(
    () => playbackTime() + lyricsSyncOffsetRef.current / 1000,
    [playbackTime]
  );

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
      audio,
      castSeek,
      castActiveRef,
      paintProgressUi,
      activeTabRef,
      currentTrackIdRef,
      isPlayingRef,
      lyricsRef,
    ]
  );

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
      if (line) {
        const text = document.createElement('span');
        text.textContent = line;
        parts.push(text);
      }
      el.replaceChildren(...parts);
      el.style.left = `${Math.min(100, (t / durationRef.current) * 100)}%`;
      el.hidden = false;
    },
    [durationRef, lyricsRef]
  );
  const previewScrub = useCallback(
    (t: number) => {
      progressScrubRef.current = true;
      paintProgressUi(t);
      progressTimeElRef.current?.replaceChildren(document.createTextNode(formatTime(t)));
    },
    [paintProgressUi]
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
    [seekTo]
  );

  useEffect(() => {
    progressScrubRef.current = progressScrubbing;
  }, [progressScrubbing]);

  const setVolumeTo = useCallback(
    (ratio: number) => {
      if (castActiveRef.current) {
        castSetVolume(ratio);
        return;
      }
      setVolume(ratio);
      rampVolume(audio, ratio, pluginManager.isEnabled('smooth-volume'));
      saveRememberedVolume(ratio);
      if (isMuted && ratio > 0) {
        audio.muted = false;
        setIsMuted(false);
      }
    },
    [audio, castSetVolume, castActiveRef, isMuted]
  );

  const handleVolumeClick = useCallback(
    (e: React.MouseEvent<HTMLDivElement>) => {
      const rect = e.currentTarget.getBoundingClientRect();
      setVolumeTo(Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width)));
    },
    [setVolumeTo]
  );

  const volumeBlockRef = useRef<HTMLDivElement | null>(null);
  const volumeNowRef = useLatest(shownMuted ? 0 : shownVolume);
  const setVolumeToRef = useLatest(setVolumeTo);
  useEffect(() => {
    const el = volumeBlockRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      const next = applyWheelVolume(volumeNowRef.current, e);
      if (next !== volumeNowRef.current) setVolumeToRef.current(next);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [setVolumeToRef, volumeNowRef]);

  const coverWheelHandler = useLatest((e: WheelEvent) => {
    if (castActiveRef.current) {
      const next = applyWheelVolume(volumeNowRef.current, e);
      if (next === volumeNowRef.current) return;
      setVolumeToRef.current(next);
      setCoverVolHint(Math.round(next * 100));
      window.clearTimeout(coverVolHintTimer.current);
      coverVolHintTimer.current = window.setTimeout(() => setCoverVolHint(null), 900);
      return;
    }
    // wspólny przelicznik: poziomy gest touchpada nie może podgłaśniać, a drobny krok to nie pełny skok
    const next = applyWheelVolume(volumeRef.current, e);
    if (next === volumeRef.current) return;
    setVolume(next);
    volumeRef.current = next;
    if (!audio.isCrossfading) {
      rampVolume(audio, next, pluginManager.isEnabled('smooth-volume'));
    } else {
      audio.volume = next;
    }
    saveRememberedVolume(next);
    setCoverVolHint(Math.round(next * 100));
    window.clearTimeout(coverVolHintTimer.current);
    coverVolHintTimer.current = window.setTimeout(() => setCoverVolHint(null), 900);
  });
  const hasTrack = Boolean(currentTrack);
  useEffect(() => {
    const el = coverWheelRef.current;
    if (!el) return;
    // React podpina onWheel jako pasywny, więc tylko natywny listener powstrzyma przewijanie widoku
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      coverWheelHandler.current(e);
    };
    el.addEventListener('wheel', onWheel, { passive: false });
    return () => el.removeEventListener('wheel', onWheel);
  }, [activeTab, hasTrack, coverWheelHandler]);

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
      playLogTick(currentTrackIdRef.current ?? '', t, !audio.paused);
      syncLyricsAt(t);

      const nearId = currentTrackIdRef.current;
      if (nearId && d > 0 && isPlayingRef.current && loopModeRef.current !== 'one') {
        const left = d - t;
        const cfsNow = crossfadeSecsRef.current;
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
        (crossfadeEnabledRef.current || playingAlbumRef.current || getGaplessAlbums()) &&
        !audio.isCrossfading &&
        loopModeRef.current !== 'one' &&
        // pętla A-B przy końcu utworu nie może zostać przerwana przez przejście do następnego
        !getAbLoop().active &&
        !sleepHolds(queueIndexRef.current >= queueRef.current.length - 1) &&
        d > 0 &&
        isPlayingRef.current
      ) {
        const cfs = crossfadeSecsRef.current;
        const q = queueRef.current;
        const qi = queueIndexRef.current;
        const trackId = currentTrackIdRef.current;
        // bez crossfade zszywa każde przejście; z nim tylko album, a dopięte po nim radio dostaje crossfade
        const gapless =
          getGaplessAlbums() &&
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
            void resolveStreamUrlRef.current(next.id).then((u) => {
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
      if (d > 0 && Math.abs(d - duration) > 0.25) {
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
        else if (loopMode === 'all' && queue.length > 0) playByIndex(0);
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
            ageBypass: getAgeBypass(),
            candidates: await findSongTwins(tr, uiLang()),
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
      void resolveStreamUrl(id, true).then((url) => {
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
    crossfadeSecsRef,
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
  ]);

  const favSyncedRef = useRef(false);
  useEffect(() => {
    // pusta lista przy starcie to zwykle nieudany odczyt, a jej zapis skasowałby ulubione na dysku
    if (!favSyncedRef.current) {
      favSyncedRef.current = true;
      if (!savedTracks.length) return;
    }
    const body = JSON.stringify(savedTracks.slice(0, FAVORITES_MAX));
    localStorage.removeItem('zenith_saved');
    persistFavorites(body).catch(() => pushToast(translations[uiLang()].pmSaveFailed, 'error'));
    try {
      localStorage.setItem('zenith_saved_tracks', body);
    } catch {
      localStorage.removeItem('zenith_saved_tracks');
    }
  }, [savedTracks]);

  useEffect(() => {
    if (activeTab !== 'mood' || activeMood !== FAVORITES_ID) return;
    const items = mergeFavoriteTracks(savedTracks, accountLikes);
    setSections(items.length ? [{ title: t.favs, items }] : []);
  }, [activeTab, activeMood, savedTracks, accountLikes, t.favs]);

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
  }, [audio]);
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
    setLibCategory(ui.libCategory);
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
      applyListenDelta(r.ext.stats, r.ext.handoff?.id ?? null);
      markWebhookSent(r.ext.handoff?.id ?? null);
      if (pluginManager.isEnabled('sleep-timer')) setSleep(r.ext.sleep ?? null);
    }
    // głośność zmieniona skrótem w zasobniku; świeży silnik ma domyślne 0.8, które nadpisałoby zapamiętaną
    if (
      isRestoredUi() &&
      typeof r.volume === 'number' &&
      Math.abs(r.volume - volumeRef.current) > 0.001
    ) {
      setVolume(r.volume);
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
      setPlayingFrom(plan.playingFrom ?? null);
      playingFromRef.current = plan.playingFrom ?? null;
      playingFromIdRef.current = plan.playingFromId ?? null;
      playingAlbumRef.current = isAlbumCollectionId(playingFromIdRef.current);
      // scrobble, statystyki i webhook zrobił już Rust, więc historia jest jedyną wtyczką do nadrobienia
      for (const p of pluginManager.isEnabled('listening-history') ? r.played.slice(0, -1) : []) {
        const t = plan.queue[p.index];
        if (!t) continue;
        listeningHistoryPlugin.onTrackChange?.(
          {
            id: t.id,
            title: t.title,
            artist: t.artist,
            duration: 0,
            position: 0,
            isPlaying: true,
            coverUrl: t.coverLarge || t.cover,
          },
          null
        );
      }
      currentTrackIdRef.current = track.id;
      playLogSwitch(track);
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

  // Rust trzyma całą kolejkę i dostaje ją edycjami; wersja odrzuconej edycji wymusza wysłanie całości
  const sentQueueRef = useRef<{ tracks: Track[]; index: number; rev: number } | null>(null);
  const queueChainRef = useRef<Promise<void>>(Promise.resolve());
  const syncQueueRef = useLatest(() => {
    queueChainRef.current = queueChainRef.current.then(async () => {
      const tracks = queueRef.current;
      const index = Math.max(0, Math.min(queueIndexRef.current, tracks.length - 1));
      const sent = sentQueueRef.current;
      const diff = sent ? queueSplice(sent.tracks, tracks) : null;
      if (sent && !diff && sent.index === index) return;
      const full = (base: number) =>
        invoke<number>('zaudio_queue', { edit: { base, full: true, insert: tracks, index } });
      let rev: number;
      try {
        rev = sent
          ? await invoke<number>('zaudio_queue', {
              edit: {
                base: sent.rev,
                ...(diff ?? { start: 0, delete: 0, insert: [] }),
                index: index === sent.index ? null : index,
              },
            })
          : await full(0);
      } catch (cur) {
        if (typeof cur !== 'number') return;
        rev = await full(cur).catch(() => -1);
        if (rev < 0) return;
      }
      sentQueueRef.current = { tracks, index, rev };
    });
    return queueChainRef.current;
  });

  useEffect(() => {
    if (isNativeAudio()) void syncQueueRef.current();
  }, [queue, queueIndex, syncQueueRef]);

  const sendPlanRef = useLatest(() => {
    const sent = queue;
    const blockArtists = pluginManager.isEnabled('block-artists') ? readBlocked() : null;
    const skipAi = pluginManager.isEnabled('skip-ai-music');
    const skipBad = pluginManager.isEnabled('skip-disliked');
    return invoke('zaudio_plan', {
      plan: {
        drive: true,
        gapless:
          getGaplessAlbums() &&
          (playingAlbumRef.current || !(crossfadeEnabled && pluginManager.isEnabled('crossfade'))),
        loopMode,
        shuffle: shuffleOn,
        crossfade: crossfadeEnabled && pluginManager.isEnabled('crossfade') ? crossfadeSecs : 0,
        automix: getAutomix(),
        playingFrom,
        playingFromId: playingFromIdRef.current,
        discordClientId: pluginManager.isEnabled('discord-rpc') ? getDiscordClientId() : null,
        discordPaused: translations[uiLang()].discordPaused,
        mediaSession: pluginManager.isEnabled('media-session'),
        // bez okna radio na końcu kolejki dociąga Rust, tym samym strojeniem i z tymi samymi blokadami
        radio: autoplaySimilar.get() && {
          lang: radioLangRef.current,
          labels: ytmLabels(radioLangRef.current),
          tune: radioRef.current?.tuned
            ? (radioRef.current.chips[radioRef.current.active] ?? null)
            : null,
          blocked: blockArtists ?? [],
          hideExplicit:
            pluginManager.isEnabled('hide-explicit') || pluginManager.isEnabled('restricted-mode'),
        },
        // bez okna tekst dla telefonu z pilotem pobiera Rust, z tymi samymi źródłami co okno
        lyrics: pluginManager.isEnabled('remote-control')
          ? guestLyricsConfig(langRef.current)
          : null,
        plugins: {
          lastfm: pluginManager.isEnabled('lastfm-scrobbler'),
          listenbrainz: pluginManager.isEnabled('listenbrainz-scrobbler'),
          ytmHistory: pluginManager.isEnabled('ytm-history'),
          webhook: pluginManager.isEnabled('webhook') ? getWebhookUrl() || null : null,
          stats: pluginManager.isEnabled('stats-tracker'),
          sponsorblock: pluginManager.isEnabled('sponsorblock'),
          sleep: getSleep(),
          skip: sent
            .filter(
              (t) =>
                (blockArtists && isBlocked(t.artist, blockArtists)) ||
                (skipAi && isAiArtist(t.artistId)) ||
                (skipBad && isDisliked(t.id)) ||
                isHidden(t.id, playingFromIdRef.current)
            )
            .map((t) => t.id),
          handoff: (
            [lastfmPlugin, listenbrainzPlugin, ytmHistoryPlugin].find((p) =>
              pluginManager.isEnabled(p.id)
            ) ?? listenbrainzPlugin
          ).handoff(),
        },
        // okno usunięte w trakcie zmiany utworu: Rust musi wiedzieć, że ma grać dalej
        playing: isPlayingRef.current || trackSwitchingRef.current,
      },
    }).catch(() => undefined);
  });

  useEffect(() => {
    if (!isNativeAudio()) return;
    const handle = window.setTimeout(() => void sendPlanRef.current(), 150);
    return () => window.clearTimeout(handle);
  }, [
    queue,
    loopMode,
    shuffleOn,
    crossfadeEnabled,
    crossfadeSecs,
    playingFrom,
    pluginStates,
    isPlaying,
    discordClientId,
    sendPlanRef,
  ]);

  useEffect(() => {
    if (!isNativeAudio()) return;
    const resend = () => void sendPlanRef.current();
    window.addEventListener(PLAN_CHANGED_EVENT, resend);
    return () => window.removeEventListener(PLAN_CHANGED_EVENT, resend);
  }, [sendPlanRef]);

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
  ]);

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
    getCurrentWindow()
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
      flushListenStats();
      persistQueueNow();
      return Promise.all([played, favoritesSaved(), flushPrefs()]);
    };
    // Rust wstrzymuje wyjście do app_saved, najwyżej 2 s
    listen('zenith-app-quitting', () => {
      void saveAllRef.current().finally(() => invoke('app_saved'));
    }).then((fn) => {
      unlistenQuit = fn;
    });
    let unlistenHidden: (() => void) | undefined;
    listen('zenith-hidden-to-tray', () => {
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
    window.addEventListener('beforeunload', persistQueueNow);
    return () => {
      unlisten?.();
      unlistenQuit?.();
      unlistenHidden?.();
      unlistenBulk();
      window.removeEventListener('beforeunload', persistQueueNow);
    };
  }, [
    activeTabRef,
    durationRef,
    isPlayingRef,
    playingFromRef,
    queueIndexRef,
    queueRef,
    sendPlanRef,
    shuffleOnRef,
    syncQueueRef,
    uiSnapRef,
  ]);

  useEffect(() => {
    if (activeTab !== 'search' || !sections.length) return;
    const timer = window.setTimeout(() => {
      const picks: Track[] = [];
      for (const section of sections) {
        for (const item of section.items) {
          if (item.type === 'track' && picks.length < 2) picks.push(item);
        }
        if (picks.length >= 2) break;
      }
      picks.reverse().forEach((t) => prefetchStream(t));
    }, 250);
    return () => window.clearTimeout(timer);
  }, [activeTab, sections, prefetchStream]);

  const preloadNextOn = pluginStates['preload-next'];
  useEffect(() => {
    if (!pluginManager.isEnabled('preload-next')) return;
    const depth = getPreloadDepth();
    const upcoming = queue.slice(queueIndex + 1, queueIndex + 1 + depth);
    const upcomingIds = new Set(upcoming.map((t) => t.id));
    for (const id of preloadDoneRef.current) {
      if (!upcomingIds.has(id)) preloadDoneRef.current.delete(id);
    }
    for (const item of upcoming) {
      if (preloadDoneRef.current.has(item.id)) continue;
      preloadDoneRef.current.add(item.id);
      prefetchStream(item);
    }
  }, [prefetchStream, queue, queueIndex, preloadNextOn]);

  // pozostałe ścieżki same piszą głośność do silnika; zapis tutaj przerwałby rampę wtyczki płynnej głośności
  useEffect(() => {
    audio.volume = volumeRef.current;
  }, [audio, volumeRef]);

  // splash zasłania tylko pierwsze rysowanie, bez czekania na sieć; 270 ms plus ~20 ms do efektu daje ≤300 ms
  useEffect(() => {
    const leave = window.setTimeout(() => setSplashLeaving(true), 120);
    const hide = window.setTimeout(() => setShowSplash(false), 270);
    return () => {
      window.clearTimeout(leave);
      window.clearTimeout(hide);
    };
  }, []);

  const rehydrateCurrent = useEffectEvent(() => {
    if (!currentTrack) return;
    const smart = pluginManager.isEnabled('smart-lyrics');
    const key = `${currentTrack.id}|${lyricsProvider}|${lang}|${smart}|${lyricsSourcesKey()}`;
    if (lastHydrateKeyRef.current === key) return;
    hydratePanels(currentTrack);
  });
  // wyłączenie Smart Lyrics ma od razu poprawić złe dopasowanie bieżącej piosenki
  const smartLyricsOn = pluginStates['smart-lyrics'];
  useEffect(() => {
    lyricsProviderRef.current = lyricsProvider;
    rehydrateCurrent();
  }, [lyricsProvider, lang, smartLyricsOn]);
  // seria kliknięć ▲▼ w ustawieniach pobiera tekst bieżącej piosenki raz, nie przy każdym kliknięciu
  useEffect(() => {
    const id = window.setTimeout(rehydrateCurrent, 600);
    return () => window.clearTimeout(id);
  }, [lyricsPrefs, lyricsUpgradeOn]);

  const presenceSyncRef = useRef({ sentAt: 0, sentPos: 0 });
  const broadcastPlayback = useCallback(() => {
    if (!currentTrack) {
      pluginManager.notifyNowPlaying(null);
      pluginManager.notifyTrackChange(null);
      return;
    }
    const position = playbackTime();
    presenceSyncRef.current = { sentAt: Date.now(), sentPos: position };
    const info = {
      id: currentTrack.id,
      title: currentTrack.title,
      // wiersz wyszukiwania niesie w artyście też album; scrobble, MediaSession i Discord dostają samego wykonawcę
      artist: currentTrack.artist.split(' • ')[0],
      duration:
        !castActiveRef.current && isFinite(audio.duration) && audio.duration > 0
          ? audio.duration
          : duration,
      position,
      isPlaying,
      coverUrl: currentTrack.coverLarge || currentTrack.cover,
      context: playingFrom || undefined,
      artistId: currentTrack.artistId,
      album: currentTrack.album,
    };
    pluginManager.notifyNowPlaying(info);
    pluginManager.notifyTrackChange(info);
  }, [audio, currentTrack, duration, isPlaying, playingFrom, playbackTime, castActiveRef]);

  const broadcastOnChange = useEffectEvent(() => broadcastPlayback());
  const discordOn = Boolean(pluginStates['discord-rpc']);
  // włączenie statusu albo nowe ID w trakcie utworu ma zadziałać od razu, nie dopiero przy następnym
  useEffect(() => {
    broadcastOnChange();
  }, [currentTrack?.id, isPlaying, discordOn, discordClientId]);

  useEffect(() => {
    pluginManager.notifyPlayState(isPlaying);
  }, [isPlaying]);

  // tempo z MPRIS trafia na najbliższy stopień wtyczki, a przy wyłączonej wtyczce przepada
  const applyRateRef = useLatest((v: number) => {
    if (!Number.isFinite(v) || v <= 0 || !pluginManager.isEnabled('playback-speed')) return;
    const r = PLAYBACK_SPEEDS.reduce((a, b) => (Math.abs(b - v) < Math.abs(a - v) ? b : a));
    setPlaybackSpeed(r);
    audio.playbackRate = r;
    setMprisRate(r, playbackTime());
  });

  useEffect(() => {
    audio.playbackRate = getPlaybackSpeed(pluginManager.isEnabled('playback-speed'));
    const speedOn = pluginManager.isEnabled('playback-speed');
    audio.setPitch(getPlaybackPitch(speedOn));
    audio.setReverb(getPlaybackReverb(speedOn));
    audio.setSkipSilence(getSkipSilence(speedOn));
    audio.setTrimTails(getTrimTails(speedOn));
  }, [audio, pluginStates, speedRate]);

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
  }, [queue, queueIndex, playingFrom, isPlaying, shuffleOn, pluginStates]);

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
  }, [currentTrack, isPlaying, pluginStates, queueIndexRef, queueRef]);
  const togglePlayRef = useLatest(togglePlay);
  const playNextRef = useLatest(playNext);
  const playPrevRef = useLatest(playPrev);
  const seekToRef = useLatest(seekTo);
  const toggleMuteRef = useLatest(toggleMute);
  const toggleSaveRef = useLatest(toggleSave);

  useEffect(() => {
    registerMediaSessionHandlers({
      play: () => {
        if (!isPlayingRef.current) void togglePlayRef.current();
      },
      pause: () => {
        if (isPlayingRef.current) void togglePlayRef.current();
      },
      next: () => playNextRef.current(),
      prev: () => playPrevRef.current(),
      seek: (t) => seekToRef.current(t),
    });
  }, [isPlayingRef, playNextRef, playPrevRef, seekToRef, togglePlayRef]);

  useEffect(() => {
    registerSleepTimerCallback(() => {
      if (castActiveRef.current) castCmd('pause');
      audio.pause();
      setIsPlaying(false);
    });
    registerAbLoopSink((a, b) => audio.setLoop(a, b));
    registerAutoPauseCallback(() => {
      if (isPlayingRef.current) {
        if (castActiveRef.current) castCmd('pause');
        audio.pause();
        setIsPlaying(false);
      }
    });
    const onHotkey = (action: string) => {
      if (action === 'toggle-play') togglePlayRef.current();
      else if (action === 'next') playNextRef.current();
      else if (action === 'prev') playPrevRef.current();
      else if (action === 'seek-forward')
        seekToRef.current(Math.min(durationRef.current, progressRef.current + 10));
      else if (action === 'seek-back') seekToRef.current(Math.max(0, progressRef.current - 10));
      else if (action === 'volume-up') applyVolume(volumeBase() + 0.05);
      else if (action === 'volume-down') applyVolume(volumeBase() - 0.05);
      else if (action === 'mute') toggleMuteRef.current();
      else if (action === 'nav-back') goBackRef.current();
      else if (action === 'nav-forward') goForwardRef.current();
      else if (action === 'like') toggleSaveRef.current();
      else if (action === 'toggle-shuffle') toggleShuffleRef.current();
      else if (action === 'loop:off' || action === 'loop:all' || action === 'loop:one')
        setLoopMode(action.slice(5) as LoopMode);
      else if (action.startsWith('seek:')) {
        // wartości z MPRIS (panel multimediów systemu) przychodzą jako tekst
        const t = Number(action.slice(5));
        if (Number.isFinite(t) && t >= 0) seekToRef.current(Math.min(t, durationRef.current || t));
      } else if (action.startsWith('volume:')) {
        const v = Number(action.slice(7));
        if (Number.isFinite(v)) applyVolume(v);
      } else if (action.startsWith('rate:')) applyRateRef.current(Number(action.slice(5)));
    };
    const volumeBase = () =>
      (castActiveRef.current ? castStatusRef.current?.volume : undefined) ?? volumeRef.current;
    const applyVolume = (raw: number) => {
      const v = Math.min(1, Math.max(0, raw));
      if (castActiveRef.current) return castSetVolume(v);
      setVolume(v);
      rampVolume(audio, v, pluginManager.isEnabled('smooth-volume'));
      saveRememberedVolume(v);
    };
    hotkeyActionRef.current = onHotkey;
    registerKeyboardHandler(onHotkey);
  }, [
    applyRateRef,
    audio,
    castActiveRef,
    castSetVolume,
    castStatusRef,
    durationRef,
    goBackRef,
    goForwardRef,
    isPlayingRef,
    playNextRef,
    playPrevRef,
    seekToRef,
    toggleMuteRef,
    togglePlayRef,
    toggleSaveRef,
    toggleShuffleRef,
    volumeRef,
  ]);

  useEffect(() => {
    return setupKeyboardShortcuts(pluginManager.isEnabled('keyboard-shortcuts'));
  }, [pluginStates]);

  // pozycja idzie świeża, bo plugin pamięta ją tylko z ostatniej zmiany utworu albo pauzy
  // przeciąganie głośności to ~60 zmian na sekundę, a każda to IPC do SMTC albo nowy wątek D-Bus
  useEffect(() => {
    const id = window.setTimeout(
      () =>
        setMprisExtras(
          {
            volume,
            rate: getPlaybackSpeed(pluginManager.isEnabled('playback-speed')),
            speedControl: pluginManager.isEnabled('playback-speed'),
            loopMode,
            shuffle: shuffleOn,
          },
          playbackTime()
        ),
      150
    );
    return () => window.clearTimeout(id);
  }, [audio, volume, loopMode, shuffleOn, pluginStates, playbackTime]);
  const overlayStackRef = useLatest({
    np: npOpen,
    plEdit: plEdit !== null,
    fdEdit: fdEdit !== null,
    plugins: isPluginsOpen,
    settings: isSettingsOpen,
    lyricsSources: lyricsSourcesOpen,
    queue: queueOpen,
    ctx: ctxMenu !== null,
  });
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = isTypingEvent(e);
      if (e.key === 'Escape') {
        if (document.querySelector('.zen-select.open')) return;
        // menu leży nad wszystkimi oknami, więc Escape zamyka najpierw je, a nie okno pod spodem
        if (overlayStackRef.current.ctx) {
          e.preventDefault();
          e.stopPropagation();
          setCtxMenu(null);
          return;
        }
        // pola w tych oknach nie obsługują Escape same, a nazwa kolekcji jest wypełniona od razu
        if (escapeTopModal()) {
          e.preventDefault();
          e.stopPropagation();
          return;
        }
        if (typing && (e.target as HTMLInputElement | null)?.value) return;
        const open = overlayStackRef.current;
        if (open.np) setNpOpen(false);
        else if (open.plEdit) setPlEdit(null);
        else if (open.fdEdit) setFdEdit(null);
        else if (open.plugins) setIsPluginsOpen(false);
        else if (open.settings) setIsSettingsOpen(false);
        else if (open.lyricsSources) setLyricsSourcesOpen(false);
        else if (open.queue) setQueueOpen(false);
        else return;
        e.preventDefault();
        e.stopPropagation();
        return;
      }
      // Shift+I jak statystyki w mpv; sama litera przełączałaby nakładkę przy przypadkowym wciśnięciu
      const plain = !e.ctrlKey && !e.metaKey && !e.altKey && !typing;
      if (plain && e.shiftKey && e.code === 'KeyI' && !e.repeat) {
        e.preventDefault();
        setNerdOpen((v) => !v);
        return;
      }
      const findCombo = (e.ctrlKey || e.metaKey) && !e.altKey && e.code === 'KeyF';
      const slash = e.key === '/' && !e.ctrlKey && !e.metaKey && !e.altKey && !typing;
      if (findCombo || slash) {
        const open = overlayStackRef.current;
        if (open.np || open.plugins || open.settings || modalOpen()) return;
        e.preventDefault();
        // otwarta lista ma własne szukanie i to ono odpowiada na Ctrl+F; „/” zawsze szuka w YouTube Music
        const here = findCombo && document.querySelector<HTMLInputElement>('input[data-find]');
        const input = here || searchInputRef.current;
        if (input) {
          input.focus();
          input.select();
        }
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [overlayStackRef]);

  const currentTrackLatest = useLatest(currentTrack);
  useEffect(() => {
    const onContext = (e: MouseEvent) => {
      const target = e.target as HTMLElement | null;
      if (target?.closest('input, textarea, [contenteditable="true"]')) return;
      e.preventDefault();
      const row = target?.closest<HTMLElement>('[data-ctx-track]');
      const linkOn = pluginManager.isEnabled('copy-track-link');
      // okładka to menu odtwarzacza: zawsze ma co najmniej statystyki dla nerdów
      const onCover = target?.closest('.player-view-cover-wrap, .player-mini-cover');
      const track = onCover ? currentTrackLatest.current : parseCtxTrackAttr(row?.dataset.ctxTrack);
      if (track) {
        e.stopPropagation();
        setCtxMenu({
          x: e.clientX,
          y: e.clientY,
          track,
          at: onCover && linkOn ? progressRef.current : undefined,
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
    window.addEventListener('contextmenu', onContext, true);
    window.addEventListener('auxclick', onAuxClick, true);
    return () => {
      window.removeEventListener('contextmenu', onContext, true);
      window.removeEventListener('auxclick', onAuxClick, true);
    };
  }, [currentTrackLatest]);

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

  useEffect(() => {
    if (!pluginManager.isEnabled('duck-on-voice')) {
      stopDuckMonitor();
      return;
    }
    startDuckMonitor(
      () => volumeRef.current,
      (v) => {
        audio.volume = v;
      }
    );
    return () => stopDuckMonitor();
  }, [audio, pluginStates, volumeRef]);

  const [lookedUpRefs, setLookedUpRefs] = useState<{
    id: string;
    refs: Pick<Track, 'artistId' | 'albumId' | 'album'>;
  } | null>(null);
  const currentRefs = useMemo((): Pick<Track, 'artistId' | 'albumId' | 'album'> | undefined => {
    if (!currentTrack) return undefined;
    const looked = lookedUpRefs?.id === currentTrack.id ? lookedUpRefs.refs : {};
    return {
      artistId: currentTrack.artistId ?? looked.artistId,
      albumId: currentTrack.albumId ?? looked.albumId,
      album: currentTrack.album ?? looked.album,
    };
  }, [currentTrack, lookedUpRefs]);
  const refsTrackId =
    currentTrack && !currentTrack.albumId && isYouTubeVideoId(currentTrack.id)
      ? currentTrack.id
      : null;
  // starsze utwory i wiersze z półki wykonawcy nie mają albumu; dociągamy go tylko, gdy widać odtwarzacz
  useEffect(() => {
    if (activeTab !== 'player' || !refsTrackId) return;
    let live = true;
    void getTrackRefs(refsTrackId, radioLangRef.current)
      .then((refs) => live && setLookedUpRefs({ id: refsTrackId, refs }))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [activeTab, refsTrackId, radioLangRef]);

  const openTrackArtist = useCallback(
    async (picked?: Track) => {
      const track = picked ?? currentTrack;
      if (!track) return;
      const known = picked ?? currentRefs;
      const lookupId = picked ? picked.id : refsTrackId;
      const refs: Pick<Track, 'artistId'> = known?.artistId
        ? known
        : lookupId
          ? await getTrackRefs(lookupId, radioLangRef.current).catch(() => ({}))
          : {};
      if (!refs.artistId) return;
      const name = track.artist.split(' • ')[0].split(/,| & /)[0].trim();
      openBrowsePage({ id: refs.artistId, type: 'artist', title: name, artist: '', cover: '' });
    },
    [currentTrack, currentRefs, refsTrackId, openBrowsePage, radioLangRef]
  );

  const openTrackAlbum = useCallback(
    async (picked?: Track) => {
      const track = picked ?? currentTrack;
      if (!track) return;
      const known = picked ?? currentRefs;
      // wiersze z playlist i półek często nie niosą albumu; podaje go dopiero odpowiedź next dla utworu
      const refs: Pick<Track, 'albumId' | 'album'> = known?.albumId
        ? known
        : isVideoTrackId(track.id)
          ? await getTrackRefs(track.id, radioLangRef.current).catch(() => ({}))
          : {};
      if (!refs.albumId) {
        pushToast(t.ctxAlbumNotFound);
        return;
      }
      void openCollectionPage({
        id: refs.albumId,
        type: 'album',
        title: refs.album || '',
        // wiersz wyszukiwania ma w artyście też album, a nagłówek dopisuje go jeszcze raz
        artist: track.artist.split(' • ')[0],
        cover: track.cover,
        coverSmall: track.coverSmall,
        coverLarge: track.coverLarge,
      });
    },
    [currentTrack, currentRefs, openCollectionPage, radioLangRef, t]
  );

  // samo id z linku: radio zaczyna od tego utworu (dla teledysku od jego wersji audio), a dalej daje kolejkę
  const startFromVideoRef = useLatest(async (id: string, polite: boolean) => {
    const list = await getRadioTracks(id, radioLangRef.current, true).catch(() => []);
    const seed = list.find((x) => x.id === id) ?? list[0];
    if (!seed) return false;
    const start = () => {
      // handleItemClick czyści przełączniki od razu, więc te ładowane po nim należą już do tego radia
      const started = handleItemClick(seed, undefined, list);
      loadRadioChips(seed.id, `RDAMVM${seed.id}`);
      return started;
    };
    if (polite && isPlayingRef.current && insertTrack(seed, true)) {
      pushToast(
        t.ctxQueuedNext.replace('{title}', () => seed.title),
        'info',
        3200,
        {
          label: t.play,
          labelKey: 'play',
          onClick: () => void start(),
        }
      );
      return true;
    }
    await start();
    return true;
  });
  const startRadio = async (track: Track) => {
    const failed = () => pushToast(t.radioFailed, 'error');
    if (track.id !== currentTrackIdRef.current) {
      if (!(await startFromVideoRef.current(track.id, false))) failed();
      return;
    }
    const req = ++collectionReqRef.current;
    const list = await getRadioTracks(track.id, lang).catch(() => []);
    if (!list.length) return failed();
    if (req !== collectionReqRef.current || track.id !== currentTrackIdRef.current) return;
    // to, co gra, leci dalej; radio zastępuje tylko resztę kolejki
    const next = replaceUpcoming(queueRef.current, queueIndexRef.current, list.filter(keepTrack));
    queueRef.current = next;
    setQueue(next);
    setShuffleOn(false);
    originalQueueRef.current = null;
    playingFromIdRef.current = null;
    playingAlbumRef.current = false;
    setPlayingFrom(null);
    resetRadio();
    loadRadioChips(track.id, `RDAMVM${track.id}`);
    pushToast(
      t.radioStarted.replace('{title}', () => track.title),
      'success'
    );
  };

  const blockTrackArtist = async (track: Track) => {
    let name = track.artist.split(' • ')[0].trim();
    // „Simon & Garfunkel” to jeden wykonawca, „A, B” dwóch; rozstrzyga nazwa ze strony pierwszego z nich
    if (/,| & /.test(name)) {
      const refs = track.artistId
        ? track
        : await getTrackRefs(track.id, lang).catch(() => ({}) as Partial<Track>);
      const page = refs.artistId
        ? await getArtistPage(refs.artistId, lang).catch(() => null)
        : null;
      name = page?.header?.name.trim() || name;
    }
    if (!name) return;
    const before = { list: readBlocked(), on: pluginManager.isEnabled('block-artists') };
    const apply = (list: string[], on: boolean) => {
      saveBlocked(list);
      pluginManager.setEnabled('block-artists', on);
      filtersChanged();
    };
    apply(isBlocked(name, before.list) ? before.list : [...before.list, name], true);
    if (isBlocked(currentTrackLatest.current?.artist ?? '', [name])) skipCurrent();
    pushToast(
      t.artistBlocked.replace('{artist}', () => name),
      'success',
      6000,
      { label: t.undo, labelKey: 'undo', onClick: () => apply(before.list, before.on) }
    );
  };

  const removeFromOpenPlaylist = async (track: Track, list: Track) => {
    const page = feedSeqRef.current.mood;
    const edit = (change: (items: Track[]) => Track[]) => {
      if (page === feedSeqRef.current.mood)
        setSections((prev) => prev.map((s) => ({ ...s, items: change(s.items) })));
    };
    try {
      if (!(await removeTrack(list.id, track.id, lang))) throw new Error('not on the list');
    } catch {
      pushToast(t.pmActionFailed, 'error');
      return;
    }
    edit((items) => {
      const at = items.findIndex((i) => i.id === track.id);
      return items.filter((_, i) => i !== at);
    });
    pushToast(
      t.removedFromPlaylist.replace('{name}', () => list.title),
      'success',
      6000,
      {
        label: t.undo,
        labelKey: 'undo',
        onClick: () =>
          void addCurrentToPlaylist(list, true, track).then(
            (ok) => ok && edit((items) => [...items, track])
          ),
      }
    );
  };

  const playLinkRef = useLatest(async (id: string) => {
    // link zenith:// może otworzyć dowolna strona, więc nie przerywa tego, co gra: czeka jako następny
    if (pluginManager.isEnabled('zenith-links')) await startFromVideoRef.current(id, true);
  });

  // pliki grają od razu, foldery lądują w „Z komputera”, tak jak dodane w ustawieniach
  const openPathsRef = useLatest((paths: string[]) => {
    void openDropped(paths).then(
      ({ tracks, folders }) => {
        const tt = translations[currentLang()];
        if (tracks.length) void handleItemClick(tracks[0], tt.libLocal, tracks);
        if (folders.length) {
          if (addLocalFolders(folders)) pushToast(tt.dropFoldersAdded);
          if (!tracks.length) {
            setLibCategory('local');
            navigateTo('library');
          }
        }
        if (!tracks.length && !folders.length) pushToast(tt.dropNothing, 'error');
      },
      () => undefined
    );
  });

  const openMusicLinkRef = useLatest(async (link: MusicLink) => {
    const L = translations[langRef.current];
    const failed = () => pushToast(L.linkFailed, 'error');
    const bare = (id: string, type: Track['type']): Track => ({
      id,
      type,
      title: '',
      artist: '',
      cover: '',
    });
    try {
      switch (link.kind) {
        case 'track':
          if (!(await startFromVideoRef.current(link.id, false))) failed();
          return;
        case 'playlist':
        case 'album':
          return void handleItemClick(bare(link.id, link.kind));
        case 'artist':
          return openBrowsePage(bare(link.id, 'artist'));
        case 'handle': {
          const id = await invoke<string | null>('ytm_resolve_url', {
            lang: langRef.current,
            path: link.path,
          });
          if (id?.startsWith('UC')) openBrowsePage(bare(id, 'artist'));
          else failed();
          return;
        }
        case 'spotify': {
          const meta = await invoke<{
            kind: string;
            title: string;
            artist: string;
            durationSec: number | null;
          }>('spotify_link_meta', { url: link.url });
          if (meta.kind === 'track') {
            const { videoIds } = await matchOnYoutube([meta], (q) =>
              searchSongsStrict(q, langRef.current)
            );
            if (!videoIds[0] || !(await startFromVideoRef.current(videoIds[0], false))) failed();
          } else if (meta.kind === 'artist') {
            handleSearch(meta.title);
          } else if (libAuthed) {
            setPmLink(link.url);
            setPmOpen(true);
          } else {
            pushToast(L.linkNeedsAccount, 'info');
          }
          return;
        }
      }
    } catch {
      failed();
    }
  });
  const openMusicLink = useCallback(
    (link: MusicLink) => void openMusicLinkRef.current(link),
    [openMusicLinkRef]
  );

  // Ctrl+V z linkiem poza polem tekstowym wkleja go do wyszukiwarki z podpowiedzią „Odtwórz / Otwórz”
  useEffect(() => {
    const onPaste = (e: ClipboardEvent) => {
      if ((e.target as HTMLElement | null)?.closest?.('input, textarea, [contenteditable]')) return;
      const text = e.clipboardData?.getData('text').trim() ?? '';
      if (!parseMusicLink(text)) return;
      e.preventDefault();
      searchBoxRef.current?.showLink(text);
    };
    document.addEventListener('paste', onPaste);
    return () => document.removeEventListener('paste', onPaste);
  }, []);

  useEffect(() => {
    // jedna subskrypcja na życie okna: ponowne listen przy zmianie głośności zdublowałoby akcje
    let disposed = false;
    const offs: (() => void)[] = [];
    const keep = (p: Promise<() => void>) =>
      void p.then((fn) => (disposed ? fn() : offs.push(fn))).catch(() => undefined);
    const tray = listen<string>('zenith-tray-action', (e) => {
      const a = e.payload;
      if (a === 'toggle-play') togglePlayRef.current();
      else if (a === 'next') playNextRef.current();
      else if (a === 'prev') playPrevRef.current();
      else if (a === 'open-settings') {
        setIsPluginsOpen(false);
        setIsSettingsOpen(true);
      } else hotkeyActionRef.current?.(a);
    });
    const mini = listen<string>('zenith-mini-action', (e) => {
      const a = e.payload;
      if (a === 'toggle-play') togglePlayRef.current();
      else if (a === 'next') playNextRef.current();
      else if (a === 'prev') playPrevRef.current();
      else if (a === 'like') toggleSaveRef.current();
      else if (a.startsWith('seek:')) {
        const t = Number(a.slice(5));
        if (Number.isFinite(t) && t >= 0) seekToRef.current(t);
      }
    });
    const link = listen<string>('zenith-deeplink', (e) => void playLinkRef.current(e.payload));
    // pliki z Eksploratora, Findera i wiersza poleceń idą tą samą drogą co upuszczone na okno
    const files = listen<string>('zenith-open-files', (e) =>
      openPathsRef.current(JSON.parse(e.payload) as string[])
    );
    // komputer zasypia: po wybudzeniu muzyka nie rusza sama, a telewizor gra dalej, bo uśpienie go nie dotyczy
    keep(
      listen('zenith-suspend', () => {
        if (!castActiveRef.current) audio.pause();
      })
    );
    keep(tray);
    keep(mini);
    keep(link);
    keep(files);
    // Rust trzyma akcje z czasu odbudowy okna, dopóki nie wie, że nasłuchy już stoją
    void Promise.all([tray, mini, link, files])
      .then(() => invoke('ui_ready'))
      .catch(() => undefined);
    return () => {
      disposed = true;
      offs.forEach((fn) => fn());
    };
  }, [
    audio,
    castActiveRef,
    togglePlayRef,
    playNextRef,
    playPrevRef,
    toggleSaveRef,
    seekToRef,
    playLinkRef,
    openPathsRef,
  ]);

  useEffect(() => {
    registerRoomStatusHandler(() => setRoomSyncTick((n) => n + 1));
  }, []);

  useEffect(() => {
    // uszkodzona albo zablokowana baza wyłączała historię i bibliotekę bez słowa
    const tell = (h: DbHealth | null) => {
      const tr = translations[uiLang()];
      if (h === 'restored') pushToast(tr.dbRestored, 'info', 12000);
      else if (h === 'fresh') pushToast(tr.dbFresh, 'error', 15000);
      else if (h === 'unavailable')
        pushToast(tr.dbUnavailable, 'error', 20000, {
          label: tr.retry,
          labelKey: 'retry',
          onClick: () =>
            void invoke<DbHealth | null>('db_retry')
              .then((r) => (r ? tell(r) : pushToast(translations[uiLang()].dbBack, 'success')))
              .catch(() => undefined),
        });
    };
    void invoke<DbHealth | null>('db_notice')
      .then(tell)
      .catch(() => undefined);
  }, []);

  const listeningRoomOn = pluginStates['listening-room'];
  const pushRoomTrack = useEffectEvent(() => {
    if (!pluginManager.isEnabled('listening-room') || !isRoomHost() || !currentTrack) return;
    lastRoomPushRef.current = Date.now();
    void broadcastRoom({
      trackId: currentTrack.id,
      title: currentTrack.title,
      artist: currentTrack.artist,
      coverUrl: currentTrack.coverLarge || currentTrack.cover,
      position: playbackTime(),
      isPlaying,
      hostId: getRoomCode(),
    });
  });
  useEffect(() => {
    pushRoomTrack();
  }, [listeningRoomOn, currentTrack?.id, isPlaying, roomSyncTick, audio]);

  useEffect(() => {
    bindFx(
      audio,
      Boolean(pluginStates['equalizer']),
      Boolean(pluginStates['loudness-normalization'])
    );
  }, [audio, pluginStates]);

  const remoteEnabled = Boolean(pluginStates['remote-control']);
  const sleepTimerOn = Boolean(pluginStates['sleep-timer']);
  const cycleLoopRef = useLatest(cycleLoop);
  const handleItemClickRef = useLatest(handleItemClick);

  useEffect(() => {
    const off = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === 'drop') openPathsRef.current(e.payload.paths);
    });
    return () => void off.then((fn) => fn()).catch(() => undefined);
  }, [openPathsRef]);
  // pusta kolejka nie ma „po bieżącym”, więc utwór po prostu zaczyna grać; true znaczy, że trafił do kolejki
  const insertTrack = useCallback(
    (t: Track | Track[], next: boolean) => {
      const add = [t].flat();
      const q = queueRef.current;
      if (!add.length) return false;
      if (!q.length || !currentTrackIdRef.current) {
        void handleItemClickRef.current(add[0], undefined, add.length > 1 ? add : undefined);
        return false;
      }
      const nq = insertAdded(q, queueIndexRef.current, add, next);
      queueRef.current = nq;
      setQueue(nq);
      return true;
    },
    [queueRef, queueIndexRef, currentTrackIdRef, handleItemClickRef]
  );
  const remoteSnapRef = useLatest<() => void>(() => {
    const q = queueRef.current;
    const idx = queueIndexRef.current;
    const start = q.length > 300 ? Math.max(0, Math.min(idx - 50, q.length - 300)) : 0;
    const toRemote = (x: Track): RemoteTrack => ({
      id: x.id,
      title: x.title,
      artist: x.artist,
      cover: x.coverSmall || x.cover || '',
    });
    pushRemoteState({
      track: currentTrack
        ? { ...toRemote(currentTrack), cover: currentTrack.coverLarge || currentTrack.cover || '' }
        : null,
      isPlaying,
      position: playbackTime(),
      duration: castActiveRef.current
        ? durationRef.current
        : Number.isFinite(audio.duration)
          ? audio.duration
          : 0,
      volume,
      muted: isMuted,
      liked: currentTrack ? savedTracks.some((x) => x.id === currentTrack.id) : false,
      shuffle: shuffleOn,
      queue: q.slice(start, start + 300).map(toRemote),
      queueOffset: start,
      queueIndex: idx,
      sleepLeft: sleepSecondsLeft(),
    });
  });
  useEffect(() => {
    if (!remoteEnabled) return;
    const synced = lyrics?.synced?.map((l) => ({ time: l.time, text: l.text }));
    pushRemoteLyrics(currentTrack?.id ?? null, synced, lyrics?.text);
  }, [remoteEnabled, lyrics, currentTrack?.id]);
  useEffect(
    () =>
      subscribeSleep(() => {
        window.dispatchEvent(new Event(PLAN_CHANGED_EVENT));
        remoteSnapRef.current();
      }),
    [remoteSnapRef]
  );

  useEffect(() => {
    if (!remoteEnabled) return;
    // przeciąganie głośności zmienia stan co klatkę, a migawka niesie do 300 utworów kolejki
    const id = window.setTimeout(() => remoteSnapRef.current(), 120);
    return () => window.clearTimeout(id);
  }, [
    remoteEnabled,
    currentTrack,
    isPlaying,
    volume,
    isMuted,
    savedTracks,
    shuffleOn,
    queue,
    queueIndex,
    remoteSnapRef,
    // wyłącznik włączony w aplikacji ma od razu pokazać odliczanie na telefonie
    sleepTimerOn,
  ]);
  // pilot w telefonie i lokalne API sterują odtwarzaczem tym samym kodem
  const setVol = (v: number) => {
    if (castActiveRef.current) return castSetVolume(v);
    setVolume(v);
    rampVolume(audio, v, pluginManager.isEnabled('smooth-volume'));
    saveRememberedVolume(v);
    if (audio.muted && v > 0) {
      audio.muted = false;
      setIsMuted(false);
    }
  };
  const asTrack = (r: RemoteTrack): Track => ({
    id: r.id,
    type: 'track',
    title: r.title || translations[langRef.current].unknownTrack,
    artist: r.artist || '',
    cover: r.cover,
    coverSmall: r.cover,
    coverLarge: r.cover,
  });
  const remoteCommand = (c: RemoteCommand) => {
    switch (c.cmd) {
      case 'toggle':
        void togglePlayRef.current();
        break;
      case 'play':
        if (!isPlayingRef.current) void togglePlayRef.current();
        break;
      case 'pause':
        if (isPlayingRef.current) void togglePlayRef.current();
        break;
      case 'next':
        playNextRef.current();
        break;
      case 'prev':
        playPrevRef.current();
        break;
      case 'seek':
        seekToRef.current(Math.min(c.value, durationRef.current || c.value));
        break;
      case 'volume':
        setVol(c.value);
        break;
      case 'mute':
        toggleMuteRef.current();
        break;
      case 'like':
        toggleSaveRef.current();
        break;
      case 'shuffle':
        toggleShuffleRef.current();
        break;
      case 'loop':
        cycleLoopRef.current();
        break;
      case 'jump': {
        const q = queueRef.current;
        const i = c.id && q[c.index]?.id !== c.id ? q.findIndex((t) => t.id === c.id) : c.index;
        if (i >= 0) void playByIndexRef.current?.(i);
        break;
      }
      case 'sleep':
        // bez przycisku w pasku okno nie pokazałoby odliczania ustawionego z telefonu
        if (c.minutes > 0 && !pluginManager.isEnabled('sleep-timer'))
          pluginManager.setEnabled('sleep-timer', true);
        sleepInMinutes(c.minutes);
        break;
      case 'playTrack':
        void handleItemClickRef.current(asTrack(c.track));
        break;
      case 'handoff': {
        const list = [c.track, ...c.next].map((h) => ({
          ...asTrack({ id: h.id, title: h.title, artist: h.artist, cover: h.cover ?? '' }),
          album: h.album,
          coverLarge: h.coverLarge ?? h.cover,
          durationSec: h.durationSec,
        }));
        void handleItemClickRef.current(list[0], undefined, list, true, c.position);
        pushToast(
          translations[langRef.current].handoffFrom.replace('{device}', () => c.from),
          'info'
        );
        break;
      }
      case 'addTrack':
        insertTrack(asTrack(c.track), false);
        break;
      case 'playNextTrack':
        insertTrack(asTrack(c.track), true);
        break;
      case 'search':
        searchMusic(c.query, langRef.current)
          .then((sections) => {
            const seen = new Set<string>();
            const items: RemoteTrack[] = [];
            for (const sec of sections)
              for (const x of sec.items) {
                if (items.length >= 30) break;
                const playable = x.type === 'track' || /^[\w-]{11}$/.test(x.id);
                if (!playable || seen.has(x.id)) continue;
                seen.add(x.id);
                items.push({
                  id: x.id,
                  title: x.title,
                  artist: x.artist,
                  cover: x.coverSmall || x.cover || '',
                });
              }
            pushRemoteMessage({ type: 'search', req: c.req, items });
          })
          .catch(() => pushRemoteMessage({ type: 'search', req: c.req, items: [] }));
        break;
    }
  };
  const remoteCommandRef = useLatest(remoteCommand);
  useEffect(() => {
    // komenda pilota odłożona na czas budzenia okna przychodzi jako tekst JSON
    const un = listen<RemoteCommand | string>('zenith-api-cmd', (e) =>
      remoteCommandRef.current(typeof e.payload === 'string' ? JSON.parse(e.payload) : e.payload)
    );
    return () => void un.then((f) => f());
  }, [remoteCommandRef]);
  const [vocalsOff, setVocalsOff] = useState(() => localStorage.getItem(VOCALS_OFF_KEY) === '1');
  const [karaokeJob, setKaraokeJob] = useState<{ id: string; pct: number } | null>(null);
  const karaokeOn = !!pluginStates['karaoke'] && vocalsOff && isNativeAudio();
  const karaokeOnRef = useLatest(karaokeOn);
  // stan z poprzedniej sesji to nie przełączenie: silnik i tak otwiera utwory już z właściwym źródłem
  const karaokeWasOnRef = useRef(karaokeOn);
  const casting = cast.status !== null;
  // bieżący i dwa następne: każdy liczy się około minuty, więc kolejny jest gotowy, zanim zagra
  const karaokeIds = (
    currentTrack && queue[queueIndex]?.id !== currentTrack.id
      ? [currentTrack.id, ...queue.slice(queueIndex + 1, queueIndex + 3).map((x) => x.id)]
      : queue.slice(queueIndex, queueIndex + 3).map((x) => x.id)
  ).join(',');
  const reloadForKaraoke = useLatest(() => {
    if (!currentTrack || castActiveRef.current) return;
    void loadTrackRef.current(currentTrack, isPlayingRef.current, undefined, progressRef.current);
  });
  useEffect(() => {
    if (casting || (!karaokeOn && !karaokeWasOnRef.current)) return;
    const ids = karaokeIds ? karaokeIds.split(',') : [];
    const toggled = karaokeWasOnRef.current !== karaokeOn;
    karaokeWasOnRef.current = karaokeOn;
    void karaokeSet(karaokeOn, ids)
      .then((ready) => {
        // silnik bierze wersję bez wokalu przy otwarciu źródła, więc grający utwór trzeba otworzyć od nowa
        if (toggled && ids[0] && ready.includes(ids[0])) reloadForKaraoke.current();
      })
      .catch(() => undefined);
  }, [casting, karaokeOn, karaokeIds, reloadForKaraoke]);
  useEffect(() => {
    const un = listen<KaraokeEvent>('zenith-karaoke', ({ payload: p }) => {
      if (p.kind === 'install') {
        const end = p.total === 0 || p.done >= p.total;
        setKaraokeJob(end ? null : { id: '', pct: Math.floor((p.done / p.total) * 100) });
        return;
      }
      if (p.id !== currentTrackIdRef.current) return;
      if (p.kind === 'progress') {
        // przerwane zadanie nie wysyła już zdarzenia, więc spóźniony postęp po wyłączeniu nie może wrócić
        if (karaokeOnRef.current) setKaraokeJob({ id: p.id, pct: Math.floor(p.value * 100) });
        return;
      }
      setKaraokeJob(null);
      if (!karaokeOnRef.current) return;
      if (p.kind === 'ready') reloadForKaraoke.current();
      else {
        const tr = translations[langRef.current];
        const vc = p.vc;
        if (vc)
          pushToast(
            tr.karaokeNeedsVc.replace('{arch}', () => vc.arch),
            'error',
            8000,
            {
              label: tr.karaokeVcDownload,
              labelKey: 'karaokeVcDownload',
              onClick: () => void openUrl(vc.url),
            }
          );
        else pushToast(tr.karaokeFailed, 'error');
      }
    });
    return () => void un.then((f) => f());
  }, [currentTrackIdRef, karaokeOnRef, langRef, reloadForKaraoke]);
  const toggleVocals = async () => {
    const next = !vocalsOff;
    if (next) {
      const st = await karaokeStatus().catch(() => null);
      if (!st?.supported) {
        pushToast(t.karaokeUnsupported, 'error');
        return;
      }
      if (!st.installed) {
        try {
          setKaraokeJob({ id: '', pct: 0 });
          await karaokeInstall();
        } catch (e) {
          pushToast(errorText(t, e), 'error');
          return;
        } finally {
          setKaraokeJob(null);
        }
      }
    }
    if (!next) setKaraokeJob(null);
    localStorage.setItem(VOCALS_OFF_KEY, next ? '1' : '0');
    setVocalsOff(next);
  };
  useEffect(() => {
    const un = listen<RelayEvent>('zenith-relay', ({ payload: p }) => {
      const tr = translations[langRef.current];
      if (p.kind === 'sent')
        pushToast(
          tr.handoffSent.replace('{device}', () => p.device),
          'success'
        );
      else if (p.kind === 'noanswer')
        pushToast(
          tr.handoffNoAnswer.replace('{device}', () => p.device),
          'error'
        );
      else if (p.kind === 'clock')
        pushToast(
          tr.relayClockOff.replace('{min}', () => String(Math.abs(p.minutes ?? 0))),
          'error'
        );
    });
    return () => void un.then((f) => f());
  }, [langRef]);
  useEffect(() => {
    if (!remoteEnabled) return;
    registerRemotePusher(() => remoteSnapRef.current());
    let cancelled = false;
    startRemote((c) => remoteCommandRef.current(c))
      .then(() => {
        if (!cancelled) remoteSnapRef.current();
      })
      .catch((e) => {
        const tr = translations[langRef.current];
        pushToast(`${tr.remoteError}: ${errorText(tr, e)}`, 'error');
      });
    return () => {
      cancelled = true;
      registerRemotePusher(null);
      void stopRemote();
    };
  }, [remoteEnabled, remoteCommandRef, remoteSnapRef, langRef]);

  useEffect(() => {
    if (!pluginManager.isEnabled('listening-room')) {
      unregisterRoomSyncHandler();
      return;
    }
    const follow = createRoomFollower({
      trackId: () => currentTrackIdRef.current,
      open: (state, at) => {
        let q = queueRef.current;
        let idx = q.findIndex((t) => t.id === state.trackId);
        if (idx < 0) {
          const guestTrack: Track = {
            id: state.trackId,
            type: 'track',
            title: state.title || translations[langRef.current].unknownTrack,
            artist: state.artist || translations[langRef.current].unknownArtist,
            cover: state.coverUrl || '',
            coverSmall: state.coverUrl,
            coverLarge: state.coverUrl,
          };
          q = [...q, guestTrack];
          queueRef.current = q;
          setQueue(q);
          idx = q.length - 1;
        }
        return playByIndex(idx, undefined, true, at, state.isPlaying);
      },
      time: () => audio.currentTime,
      seek: seekTo,
      paused: () => audio.paused,
      setPlaying: (on) => {
        if (on) void audio.play().catch(() => undefined);
        else audio.pause();
      },
    });
    registerRoomSyncHandler((state) => {
      if (!isRoomHost()) follow(state);
    });
    return () => unregisterRoomSyncHandler();
  }, [pluginStates, audio, playByIndex, seekTo, currentTrackIdRef, queueRef, langRef]);

  useEffect(() => {
    registerDualSenseHandler((action) => {
      if (!pluginManager.isEnabled('dualsense-pad')) return;
      if (action === 'toggle-play') togglePlayRef.current();
      else if (action === 'next') playNextRef.current();
      else if (action === 'prev') playPrevRef.current();
    });
  }, [playNextRef, playPrevRef, togglePlayRef]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    appWindow
      .onFocusChanged(({ payload: focused }) => {
        pluginManager.notifyAppFocus(focused);
      })
      .then((fn) => {
        unlisten = fn;
      });
    return () => unlisten?.();
  }, []);

  useEffect(() => {
    const unOcclude = installWindowOcclusionHandlers();
    const unMax = installMaximizeStateHandler(setIsMaximized);
    return () => {
      unOcclude();
      unMax();
    };
  }, []);

  useEffect(() => {
    if (!currentTrack || !isPlaying) return;
    const iv = window.setInterval(() => {
      const { sentAt, sentPos } = presenceSyncRef.current;
      const expected = sentPos + (Date.now() - sentAt) / 1000;
      if (Math.abs(progressRef.current - expected) > 4) broadcastPlayback();
    }, 3000);
    return () => window.clearInterval(iv);
  }, [currentTrack, isPlaying, broadcastPlayback]);

  useEffect(() => {
    return () => {
      pluginManager.notifyNowPlaying(null);
      pluginManager.notifyTrackChange(null);
    };
  }, []);

  useEffect(() => {
    progressTimeElRef.current?.replaceChildren(
      document.createTextNode(formatTime(progressRef.current))
    );
    const d = duration;
    const label =
      showRemaining && d > 0
        ? `-${formatTime(Math.max(0, d - progressRef.current))}`
        : formatTime(d);
    durationTimeElRef.current?.replaceChildren(document.createTextNode(label));
  }, [duration, showRemaining]);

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
  }, [lyrics, activeTabRef]);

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
  }, [audio, currentTrackIdRef, isPlayingRef, lyricsRef]);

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
  }, [isPlaying, lyrics, audio, activeTabRef, lyricsRef, activeTab, playbackTime]);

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
  }, [isPlaying, pluginStates, currentTrack?.id, lyricsRef, miniLyricsActive]);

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
    meta.coverUrl = currentTrack.coverLarge || currentTrack.cover;
    // okładka mini ma 56 px; inny adres w kolejnych wysyłkach to drugi obraz do pobrania i dekodowania na utwór
    meta.miniCover = currentTrack.coverSmall || currentTrack.cover;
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
        coverUrl: currentTrack.coverSmall || currentTrack.cover,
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
  }, [currentTrackIdRef, durationRef, isPlayingRef, isSavedRef, lyricsRef]);

  const handleShareCard = useCallback(async () => {
    if (!currentTrack) return;
    const ok = await copyShareCardToClipboard({
      id: currentTrack.id,
      title: currentTrack.title,
      artist: currentTrack.artist,
      duration,
      position: progressRef.current,
      isPlaying,
      coverUrl: currentTrack.coverLarge || currentTrack.cover,
    });
    setShareCardOk(ok);
    pushToast(ok ? t.shareCardCopied : t.shareCardFailed, ok ? 'success' : 'error');
    if (ok) window.setTimeout(() => setShareCardOk(false), 2000);
  }, [currentTrack, duration, isPlaying, t]);

  // jak w szufladzie kolejki: pozycja zamiast id, bez gubienia losowania, trybu albumu i historii
  const playUpNext = useCallback(
    (i: number) => {
      ++collectionReqRef.current;
      void playByIndexRef.current(queueIndexRef.current + 1 + i);
    },
    [queueIndexRef]
  );
  const upNextTracks = useMemo(
    () => queue.slice(queueIndex + 1, queueIndex + 51),
    [queue, queueIndex]
  );
  const isContentTab = activeTab !== 'player';
  const typeLabel = (type: Track['type']) => trackTypeLabel(type, t);
  const homeHeroTrack = useMemo(
    () => (activeTab === 'home' ? (quickPicks[0] ?? homeSections[0]?.items[0] ?? null) : null),
    [activeTab, quickPicks, homeSections]
  );
  const forYouHero = useMemo(
    () =>
      activeTab === 'mood' && activeMood === FOR_YOU_ID ? (sections[0]?.items[0] ?? null) : null,
    [activeTab, activeMood, sections]
  );
  const playForYouHero = useCallback(() => {
    if (forYouHero) void handleItemClick(forYouHero, sections[0].title, undefined, true);
  }, [forYouHero, handleItemClick, sections]);
  // FeedHero jest w memo; lambda w JSX psułaby je przy każdym znaku wpisanym w wyszukiwarkę
  const playHomeHero = useCallback(() => {
    if (homeHeroTrack) {
      void handleItemClick(
        homeHeroTrack,
        t.quickPicks,
        quickPicks.length ? quickPicks : undefined,
        true
      );
    }
  }, [homeHeroTrack, handleItemClick, t.quickPicks, quickPicks]);

  useEffect(() => {
    if (showSplash) return;
    if (shouldShowOnboarding()) setShowOnboarding(true);
  }, [showSplash]);

  const ambientGlowOn = pluginStates['ambient-glow'];
  const musicVideoOn = pluginStates['music-video'];
  const [coverVideoShown, setCoverVideoShown] = useState(false);
  useEffect(() => {
    if (ambientGlowOn) {
      applyCoverTheme(currentTrack?.coverLarge || currentTrack?.cover);
    } else {
      resetCoverTheme();
    }
  }, [currentTrack?.id, currentTrack?.cover, currentTrack?.coverLarge, ambientGlowOn]);

  const artistHeader =
    activeTab === 'mood' && artistPage && browseIdFromMood(activeMood) === artistPage.id
      ? artistPage.header
      : null;

  // playlista, album albo ulubione: jedna sekcja samych utworów, którą lepiej czytać jako listę niż karuzelę
  const collectionPage = useMemo(() => {
    if (activeTab !== 'mood' || artistHeader || sections.length !== 1) return null;
    if (!isBrowseMood(activeMood) && activeMood !== FAVORITES_ID) return null;
    const section = sections[0];
    if (!section.items.length || !section.items.every((i) => i.type === 'track')) return null;
    const last = lastCollectionRef.current;
    const collection: Track =
      last && browseMoodId(last.id) === activeMood
        ? last
        : {
            id: activeMood ?? '',
            type: 'playlist',
            title: browseTitle || section.title,
            artist: '',
            cover: '',
          };
    return { collection, items: section.items };
  }, [activeTab, artistHeader, sections, activeMood, browseTitle]);

  // ukryte utwory i zablokowani wykonawcy znikają z półek, wyników i stron kolekcji
  const filters = useSyncExternalStore(subscribeFilters, filtersSnapshot);
  const blockOn = !!pluginStates['block-artists'];
  const restricted = !!pluginStates['restricted-mode'];
  const explicitOff = !!pluginStates['hide-explicit'] || restricted;
  const filterOn = useMemo(
    () => ({ block: blockOn, explicit: explicitOff }),
    [blockOn, explicitOff]
  );
  const keepTrack = useMemo(() => trackFilter(filters, filterOn), [filters, filterOn]);
  const shownSections = useMemo(() => filterSections(sections, keepTrack), [sections, keepTrack]);
  const shownHome = useMemo(
    () => filterSections(homeSections, keepTrack),
    [homeSections, keepTrack]
  );
  const shownExplore = useMemo(
    () => filterSections(exploreSections, keepTrack),
    [exploreSections, keepTrack]
  );
  const shownQuickPicks = useMemo(() => quickPicks.filter(keepTrack), [quickPicks, keepTrack]);
  const collectionPlainId = collectionPage ? toPlainPlaylistId(collectionPage.collection.id) : null;
  // „zapisane” playlisty innych osób też są na liście użytkownika, a usuwać można tylko z własnej
  const ownPlaylist = userPlaylists.some(
    (p) =>
      toPlainPlaylistId(p.id) === collectionPlainId &&
      isEditablePlaylist(p.id) &&
      classifyPlaylist(p, libAccount?.name ?? null) === 'own'
  );
  const keepInCollection = useMemo(
    () => trackFilter(filters, filterOn, collectionPlainId),
    [filters, filterOn, collectionPlainId]
  );
  const shownCollectionItems = useMemo(
    () => collectionPage?.items.filter(keepInCollection) ?? [],
    [collectionPage, keepInCollection]
  );

  const currentId = currentTrack?.id;
  useEffect(() => {
    if (currentId) skipIfHidden(currentId, playingFromIdRef.current);
  }, [currentId, filters]);
  const reloadFeedsRef = useLatest(reloadFeeds);
  useEffect(() => {
    void invoke<boolean>('set_restricted', { on: restricted }).then(
      (changed) => {
        if (!changed) return;
        clearCaches();
        clearHomeSnapshot();
        streamCacheRef.current.clear();
        // otwarta strona pochodzi sprzed zmiany, więc wraca Główna
        setSections([]);
        reloadFeedsRef.current(currentLang(), true);
      },
      () => undefined
    );
  }, [restricted, reloadFeedsRef]);
  const [explicitFound, setExplicitFound] = useState(0);
  useEffect(() => {
    setHideExplicit(explicitOff);
    if (!explicitOff) return;
    const q = queueRef.current;
    const at = queueIndexRef.current;
    const before = dropExplicit(q.slice(0, at));
    const after = dropExplicit(q.slice(at + 1));
    if (before.length + after.length + 1 < q.length) {
      const next = [...before, ...q.slice(at, at + 1), ...after];
      queueRef.current = next;
      queueIndexRef.current = before.length;
      setQueue(next);
      setQueueIndex(before.length);
    }
    if (currentTrack) skipIfExplicit(currentTrack);
    // 25 naprzód: tyle dokleja radio, a dalsze utwory sprawdzą się, gdy kolejka do nich dojdzie
    void checkExplicit(q.slice(at, at + 25)).then((more) => more && setExplicitFound((n) => n + 1));
  }, [queue, queueIndex, currentTrack, explicitOff, explicitFound, queueRef, queueIndexRef]);

  const playCollectionPage = useCallback(
    (mode: 'all' | 'shuffle', items: Track[]) => {
      if (!collectionPage || !items.length) return;
      const list = mode === 'shuffle' ? smartShuffle(items) : items;
      void handleItemClick(list[0], collectionPage.collection.title, list);
      if (mode === 'shuffle') {
        setShuffleOn(true);
        originalQueueRef.current = items;
      }
    },
    [collectionPage, handleItemClick]
  );

  const queueCollection = useCallback(
    (tracks: Track[], title: string) => {
      if (!insertTrack(tracks, false)) return;
      pushToast(
        translations[lang].ctxQueued.replace('{title}', () => title),
        'success'
      );
    },
    [insertTrack, lang]
  );

  const playCollectionRadio = useCallback(
    (c: OpenedCollection) =>
      void handleCollectionClick(
        {
          id: `RDAMPL${c.playlistId}`,
          type: 'playlist',
          title: c.title,
          artist: '',
          cover: c.cover,
        },
        { sourceId: toPlainPlaylistId(c.id) }
      ),
    [handleCollectionClick]
  );

  const saveToLibrary = useCallback(
    async (id: string, on: boolean) => {
      const L = translations[lang];
      if (!(await isLoggedIn())) {
        pushToast(L.signInToSave, 'info', 6000, {
          label: L.signIn,
          labelKey: 'signIn',
          onClick: () => void handleLogin(),
        });
        return;
      }
      try {
        await setSaved(id, on, lang);
      } catch (e) {
        const expired = e instanceof SessionExpiredError;
        if (expired) setSessionExpired(true);
        pushToast(expired ? L.sessionExpired : L.pmActionFailed, 'error');
        return;
      }
      // albumy i wykonawcy nie mają miejsca na pasku bocznym, playlista tak
      if (id.startsWith('PL') || id.startsWith('RD')) void loadUserPlaylists();
    },
    [lang, handleLogin, loadUserPlaylists]
  );

  // tylko strony z cache (album, playlista, wykonawca); strumień utworu po samym najechaniu zjadałby limit
  const prefetchItem = useCallback(
    (item: Track) => {
      if (item.type === 'artist' && item.id.startsWith('UC')) {
        void getArtistPage(item.id, lang).catch(() => undefined);
      } else if (itemClickPlan(item, true).kind === 'play-collection') {
        prefetchPlaylist(item.id, lang);
      }
    },
    [lang]
  );
  const pickSuggestion = useCallback(
    (item: Track) => void handleItemClick(item),
    [handleItemClick]
  );

  // szuflada kolejki jest w memo; akcje czytają stan z refów, więc pisanie w wyszukiwarce jej nie renderuje
  const queueActions = useMemo(
    () => ({
      close: () => setQueueOpen(false),
      select: (idx: number) => {
        ++collectionReqRef.current;
        if (idx !== queueIndexRef.current) void playByIndexRef.current(idx);
        else if (!isPlayingRef.current) void togglePlayRef.current();
      },
      remove: (idx: number) => {
        const prev = queueRef.current;
        if (idx < 0 || idx >= prev.length) return;
        const wasCurrent = idx === queueIndexRef.current;
        const next = prev.filter((_, i) => i !== idx);
        let newIndex = queueIndexRef.current;
        if (idx < newIndex) newIndex -= 1;
        else if (idx === newIndex) {
          newIndex = Math.min(newIndex, Math.max(0, next.length - 1));
        }
        queueRef.current = next;
        queueIndexRef.current = newIndex;
        setQueue(next);
        setQueueIndex(newIndex);
        if (next.length === 0) {
          ++loadGenRef.current;
          playLogSwitch(null);
          audio.pause();
          audio.src = '';
          setCurrentTrack(null);
          setIsPlaying(false);
          setBuffering(false);
        } else if (wasCurrent && next[newIndex]) {
          // usunięty był ostatni: poprzedni zostaje wybrany, ale nie gra od nowa
          void loadTrackRef.current(next[newIndex], idx < next.length && isPlayingRef.current);
        }
      },
      reorder: (from: number, to: number) => {
        const prev = queueRef.current;
        if (from === to || from < 0 || to < 0 || from >= prev.length || to >= prev.length) return;
        const moved = moveInQueue(prev, queueIndexRef.current, from, to);
        queueRef.current = moved.queue;
        queueIndexRef.current = moved.index;
        setQueue(moved.queue);
        setQueueIndex(moved.index);
      },
      sort: async (by: QueueSortBy) => {
        // dołożone zostają na początku; układamy je dopiero, gdy za nimi nic nie ma
        const before = () => {
          const end = addedEnd(queueRef.current, queueIndexRef.current);
          return end < queueRef.current.length ? end - 1 : queueIndexRef.current;
        };
        const idx = before();
        const part = queueRef.current.slice(idx + 1, idx + 1 + QUEUE_SORT_MAX);
        if (sortBusyRef.current || part.length < 2) return;
        sortBusyRef.current = true;
        const feel = new Map<string, TrackFeel>();
        let next = 0;
        setSortProgress({ done: 0, total: part.length });
        // trzy naraz: każdy utwór to pobranie minuty dźwięku albo dwa zapytania do Deezera
        await Promise.all(
          Array.from({ length: 3 }, async () => {
            while (next < part.length) {
              const track = part[next++];
              const f = await trackFeel(track, by).catch(() => null);
              if (f) feel.set(track.id, f);
              setSortProgress({ done: feel.size, total: part.length });
            }
          })
        );
        sortBusyRef.current = false;
        setSortProgress(null);
        const known = [...feel.values()].some((f) => (by === 'tempo' ? f.bpm : f.genre) != null);
        if (!known) {
          pushToast(t.queueSortNone, 'error');
          return;
        }
        // kolejka mogła się zmienić w trakcie analizy, więc układamy tę aktualną
        const sorted = sortUpcoming(queueRef.current, before(), feel, by);
        queueRef.current = sorted;
        setQueue(sorted);
        pushToast(t.queueSorted.replace('{n}', String(part.length)), 'success');
      },
      removePlayed: () => {
        const at = queueIndexRef.current;
        const played = queueRef.current.slice(0, at);
        const current = queueRef.current[at];
        const set = (next: Track[], index: number) => {
          queueRef.current = next;
          queueIndexRef.current = index;
          setQueue(next);
          setQueueIndex(index);
        };
        set(queueRef.current.slice(at), 0);
        pushToast(t.queuePlayedRemoved, 'success', 6000, {
          label: t.undo,
          labelKey: 'undo',
          onClick: () => {
            // w międzyczasie mogła ruszyć inna kolejka i te utwory już do niej nie należą
            if (queueRef.current.includes(current))
              set([...played, ...queueRef.current], queueIndexRef.current + played.length);
          },
        });
      },
      save: async () => {
        const date = new Intl.DateTimeFormat(lang, { dateStyle: 'long' }).format(new Date());
        const name = t.queueSaveName.replace('{date}', () => date);
        try {
          await saveAsPlaylist(name, queueRef.current, libAuthedRef.current, lang);
          pushToast(
            t.recapSaved.replace('{name}', () => name),
            'success'
          );
          void loadUserPlaylists();
        } catch {
          pushToast(t.recapSaveFailed, 'error');
        }
      },
      clear: () => {
        const before = queueRef.current;
        const beforeIndex = queueIndexRef.current;
        const current = queueRef.current[queueIndexRef.current];
        if (current) {
          setQueue([current]);
          queueRef.current = [current];
          setQueueIndex(0);
          queueIndexRef.current = 0;
        } else {
          setQueue([]);
          queueRef.current = [];
          setQueueIndex(0);
        }
        pushToast(t.queueCleared, 'success', 6000, {
          label: t.undo,
          labelKey: 'undo',
          onClick: () => {
            // cofamy tylko, gdy od wyczyszczenia nikt nie ruszył kolejki
            const now = queueRef.current;
            if (now.length > 1 || now[0] !== current) return;
            queueRef.current = before;
            queueIndexRef.current = beforeIndex;
            setQueue(before);
            setQueueIndex(beforeIndex);
          },
        });
      },
    }),
    [
      audio,
      t,
      lang,
      queueRef,
      queueIndexRef,
      loadTrackRef,
      isPlayingRef,
      togglePlayRef,
      libAuthedRef,
      loadUserPlaylists,
    ]
  );

  const openShelfMore = useCallback(
    (section: Section) => {
      if (!section.more) return;
      // „Więcej” przy polecanych playlistach prowadzi do siatki nastrojów, którą Zenith ma jako osobny widok
      if (section.more.browseId === 'FEmusic_moods_and_genres') {
        openMoodsGenres();
        return;
      }
      const { browseId } = section.more;
      // playlista z „Więcej” (np. „Teledyski”) ładuje się bez params, które dotyczą widoku kanału
      const isList = browseId.startsWith('VL');
      const id = isList ? browseId : moreBrowseId(section.more);
      const target: Track = { id, type: 'playlist', title: section.title, artist: '', cover: '' };
      if (isList) void openCollectionPage(target);
      else openBrowsePage(target);
    },
    [openMoodsGenres, openCollectionPage, openBrowsePage]
  );

  const sectionRows = useMemo(() => {
    const home = activeTab === 'home';
    const shown = home ? shownHome.filter((s) => !isShelfHidden(hiddenShelves, s)) : shownSections;
    return stableOrderSections(shown).map((section, idx) => (
      <SectionRow
        key={`${section.title}-${idx}`}
        section={section}
        sectionIndex={idx}
        onItemClick={handleItemClick}
        onItemHover={prefetchItem}
        onMore={openShelfMore}
        onHide={home ? hideShelf : undefined}
      />
    ));
  }, [
    activeTab,
    shownHome,
    shownSections,
    handleItemClick,
    prefetchItem,
    hiddenShelves,
    openShelfMore,
    hideShelf,
  ]);

  const canGoBack = activeTab === 'player' || backDepth > 0;

  return (
    <div className="zenith-app">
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
            onPlaylists={() => void loadUserPlaylists()}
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

      <header
        className="titlebar"
        onMouseDown={(e) => {
          // jak drag.js w Tauri: detail z pointerdown jest zawsze 0, więc liczba kliknięć tylko z mousedown
          if (e.button !== 0 || (e.detail !== 1 && e.detail !== 2)) return;
          if ((e.target as HTMLElement).closest('.no-window-drag')) return;
          if (IS_MAC && e.detail === 2) {
            macDblClickAt.current = [e.clientX, e.clientY];
            return;
          }
          e.preventDefault();
          void (e.detail === 2 ? appWindow.toggleMaximize() : appWindow.startDragging());
        }}
        onMouseUp={(e) => {
          const at = macDblClickAt.current;
          macDblClickAt.current = null;
          // macOS: drugie kliknięcie bez ruchu, inaczej to było przeciąganie
          if (at && e.button === 0 && e.detail === 2 && at[0] === e.clientX && at[1] === e.clientY)
            void appWindow.toggleMaximize();
        }}
      >
        <div className="titlebar-drag-spacer" aria-hidden="true" />
        <div className="titlebar-center">
          <SearchBox
            lang={lang}
            t={t}
            inputRef={searchInputRef}
            handleRef={searchBoxRef}
            onSearch={handleSearch}
            onPick={pickSuggestion}
            onLink={openMusicLink}
          />
        </div>
        <div className="titlebar-actions">
          {safeMode && (
            <button
              type="button"
              className="titlebar-pill-btn no-window-drag active"
              title={t.safeModeHint}
              onClick={() => void invoke('safe_mode_leave')}
            >
              <LifeBuoy size={17} />
              <span>{t.safeModeLeave}</span>
            </button>
          )}
          <button
            type="button"
            className={`titlebar-pill-btn private-session-btn no-window-drag${privateOn ? ' active' : ''}`}
            aria-pressed={privateOn}
            aria-label={t.privateSession}
            title={privateOn ? t.privateSessionOn : t.privateSessionOff}
            data-testid="private-session"
            onClick={() => setPrivate(!privateOn)}
          >
            <VenetianMask size={17} />
            {privateOn && <span className="hide-on-mobile">{t.privateSession}</span>}
          </button>
          {/* zalogowany ma menu konta także bez sieci, bo tylko tam jest wylogowanie */}
          {libAuthed || (accounts.length > 0 && !isOffline) ? (
            <div className="account-menu-anchor" data-tour="login">
              <PopoverMenu
                ariaLabel={t.accounts}
                align="right"
                triggerClassName={`titlebar-pill-btn no-window-drag${libAuthed ? ' logged-in' : ''}${isOffline ? ' offline' : ''}`}
                trigger={
                  <>
                    <UserCircle size={17} />
                    <span className="hide-on-mobile titlebar-user-name">
                      {isOffline
                        ? t.offlineBadge
                        : libAuthed
                          ? (libAccount?.name ?? t.loggedIn)
                          : t.login}
                    </span>
                  </>
                }
                header={
                  libAuthed && libAccount ? (
                    <span className="account-menu-current">
                      {libAccount.name}
                      {libAccount.email ? ` · ${libAccount.email}` : ''}
                    </span>
                  ) : undefined
                }
                items={[
                  ...(isOffline
                    ? [{ key: 'downloads', label: t.openDownloads, onSelect: openDownloads }]
                    : []),
                  ...accounts
                    .filter((a) => !(libAuthed && a.active))
                    .map((a) => ({
                      key: `use-${a.id}`,
                      label: t.accountSwitchTo.replace('{name}', () => a.email || a.name),
                      onSelect: () => void switchToAccount(a),
                    })),
                  libAuthed
                    ? { key: 'add', label: t.accountAdd, onSelect: () => void addAccount() }
                    : { key: 'login', label: t.login, onSelect: () => void handleLogin() },
                  ...accounts
                    .filter((a) => !(libAuthed && a.active))
                    .map((a) => ({
                      key: `forget-${a.id}`,
                      label: t.accountForget.replace('{name}', () => a.email || a.name),
                      danger: true,
                      onSelect: () =>
                        void forgetAccount(a.id)
                          .then(listAccounts)
                          .then(setAccounts)
                          .catch(() => undefined),
                    })),
                  ...(libAuthed
                    ? [
                        {
                          key: 'logout',
                          label: t.logout,
                          danger: true,
                          onSelect: () => setLogoutAsk(true),
                        },
                      ]
                    : []),
                ]}
              />
            </div>
          ) : (
            <button
              type="button"
              className={`titlebar-pill-btn no-window-drag${libAuthed ? ' logged-in' : ''}${isOffline ? ' offline' : ''}`}
              onClick={isOffline ? openDownloads : handleLogin}
              title={
                isOffline ? t.openDownloads : libAuthed ? (libAccount?.name ?? t.loggedIn) : t.login
              }
              data-tour="login"
            >
              <UserCircle size={17} />
              <span className="hide-on-mobile titlebar-user-name">
                {isOffline
                  ? t.offlineBadge
                  : libAuthed
                    ? (libAccount?.name ?? t.loggedIn)
                    : t.login}
              </span>
            </button>
          )}
          {!IS_MAC && (
            <div className="titlebar-window-controls">
              <button
                type="button"
                className="win-ctrl-btn no-window-drag"
                aria-label={t.winMinimize}
                title={t.winMinimize}
                onClick={() => void appWindow.minimize()}
              >
                <Minus size={14} strokeWidth={2.25} />
              </button>
              <button
                type="button"
                className="win-ctrl-btn no-window-drag"
                aria-label={isMaximized ? t.winRestore : t.winMaximize}
                title={isMaximized ? t.winRestore : t.winMaximize}
                onMouseEnter={() => snapHoverStart()}
                onMouseLeave={snapHoverEnd}
                onMouseDown={snapHoverEnd}
                onClick={() => void appWindow.toggleMaximize()}
              >
                {isMaximized ? (
                  <Maximize2 size={13} strokeWidth={2.25} />
                ) : (
                  <Square size={12} strokeWidth={2.25} />
                )}
              </button>
              <button
                type="button"
                className="win-ctrl-btn win-ctrl-close no-window-drag"
                aria-label={t.winClose}
                title={t.winClose}
                onClick={() => void appWindow.close()}
              >
                <X size={15} strokeWidth={2.25} />
              </button>
            </div>
          )}
        </div>
      </header>

      <div className="app-main-layout">
        <aside className="sidebar">
          <div className="brand">
            <span>ZENITH</span>
          </div>
          <nav className="nav-menu">
            <div className="nav-history">
              <div
                className={`nav-item back-btn${canGoBack ? '' : ' is-placeholder'}`}
                aria-hidden={!canGoBack}
                role="button"
                tabIndex={canGoBack ? 0 : -1}
                aria-label={t.back}
                title={`${t.back} (Alt+←)`}
                onKeyDown={clickOnKey}
                onClick={goBack}
              >
                <ChevronLeft size={22} />
                <span>{t.back}</span>
              </div>
              {forwardDepth > 0 && (
                <div
                  className="nav-item forward-btn"
                  role="button"
                  tabIndex={0}
                  aria-label={t.navForward}
                  title={`${t.navForward} (Alt+→)`}
                  data-testid="nav-forward"
                  onKeyDown={clickOnKey}
                  onClick={goForward}
                >
                  <ChevronRight size={22} />
                </div>
              )}
            </div>
            <div
              className={`nav-item ${activeTab === 'home' ? 'active' : ''}`}
              role="button"
              tabIndex={0}
              aria-label={t.home}
              title={t.home}
              onKeyDown={clickOnKey}
              onClick={() => {
                // drugi klik na Głównej tylko wraca na górę, bez pobierania i przebudowy półek
                if (activeTab === 'home' && homeKeyRef.current) {
                  document
                    .querySelector<HTMLElement>('.content-area .content-scrollable')
                    ?.scrollTo({ top: 0, behavior: scrollBehavior() });
                } else loadHome();
              }}
              data-tour="home"
            >
              <Home size={22} />
              <span>{t.home}</span>
            </div>
            <div
              className={`nav-item ${activeTab === 'explore' ? 'active' : ''}`}
              role="button"
              tabIndex={0}
              aria-label={t.explore}
              title={t.explore}
              onKeyDown={clickOnKey}
              onClick={() => loadExplore()}
            >
              <Compass size={22} />
              <span>{t.explore}</span>
            </div>
            {(libAuthed || hasTaste) && (
              <div
                className={`nav-item ${activeTab === 'mood' && activeMood === FOR_YOU_ID ? 'active' : ''}`}
                role="button"
                tabIndex={0}
                aria-label={t.forYou}
                title={t.forYou}
                onKeyDown={clickOnKey}
                onClick={openForYou}
              >
                <Sparkles size={22} />
                <span>{t.forYou}</span>
              </div>
            )}
            {hasTaste && (
              <div
                className={`nav-item ${activeTab === 'recap' ? 'active' : ''}`}
                role="button"
                tabIndex={0}
                aria-label={t.recapTitle}
                title={t.recapTitle}
                onKeyDown={clickOnKey}
                onClick={() => navigateTo('recap')}
              >
                <ChartColumn size={22} />
                <span>{t.recapTitle}</span>
              </div>
            )}
            <div
              className={`nav-item ${activeTab === 'library' ? 'active' : ''}`}
              role="button"
              tabIndex={0}
              aria-label={t.library}
              title={t.library}
              onKeyDown={clickOnKey}
              onClick={() => navigateTo('library')}
              data-tour="library"
            >
              <Library size={22} />
              <span>{t.library}</span>
            </div>
          </nav>
          <div className="playlists-section">
            <div className="section-title-row">
              <span className="section-title">{t.playlistsTitle}</span>
              {libAuthed && (
                <button
                  type="button"
                  className="section-title-action pm-open-link"
                  aria-label={t.pmOpen}
                  title={t.pmOpen}
                  onClick={() => setPmOpen(true)}
                >
                  <Settings2 size={15} />
                </button>
              )}
            </div>
            <div
              className={`nav-item playlist-link ${activeTab === 'mood' && activeMood === FAVORITES_ID ? 'active' : ''}`}
              role="button"
              tabIndex={0}
              aria-label={t.favs}
              title={t.favs}
              onKeyDown={clickOnKey}
              onClick={openFavorites}
            >
              <Heart size={18} />
              <span>{t.favs}</span>
            </div>
            <div
              className="nav-item playlist-link"
              role="button"
              tabIndex={0}
              aria-label={t.libMine}
              title={t.libMine}
              onKeyDown={clickOnKey}
              onClick={() => setLocalLibOpen(true)}
              data-testid="local-library-link"
            >
              <Archive size={18} />
              <span>{t.libMine}</span>
            </div>
            {(() => {
              const renderPl = (pl: Track) => (
                <div
                  key={pl.id}
                  className={`nav-item playlist-link user-playlist-link${
                    activeTab === 'mood' && activeMood === browseMoodId(pl.id) ? ' active' : ''
                  }`}
                  role="button"
                  tabIndex={0}
                  onKeyDown={clickOnKey}
                  onClick={() => {
                    if (sidebarClickPlan(pl).kind === 'browse-page') {
                      void openCollectionPage(pl);
                      return;
                    }
                    void handleCollectionClick(pl);
                  }}
                  title={pl.title}
                >
                  {pl.cover ? (
                    <img
                      className="sidebar-pl-cover"
                      alt=""
                      loading="lazy"
                      decoding="async"
                      {...coverAttrs(pl, 'thumb')}
                    />
                  ) : (
                    <ListMusic size={18} />
                  )}
                  <span>{pl.title}</span>
                  {
                    <PopoverMenu
                      ariaLabel={t.playlistActions}
                      trigger={<MoreHorizontal size={16} />}
                      items={[
                        {
                          key: 'folder',
                          label: t.moveToFolder,
                          onSelect: () => {
                            setFdName('');
                            setFdEdit({
                              mode: 'move',
                              plId: pl.id,
                              target: plFolders.assign[pl.id] ?? '',
                            });
                          },
                        },
                        ...(!isEditablePlaylist(pl.id)
                          ? []
                          : [
                              {
                                key: 'rename',
                                label: t.renamePlaylist,
                                onSelect: () => {
                                  setPlEditTitle(pl.title);
                                  setPlEditError(false);
                                  setPlEdit({ mode: 'rename', pl });
                                },
                              },
                              {
                                key: 'delete',
                                label: t.deletePlaylist,
                                danger: true,
                                onSelect: () => {
                                  setPlEditError(false);
                                  setPlEdit({ mode: 'delete', pl });
                                },
                              },
                            ]),
                      ]}
                    />
                  }
                </div>
              );
              // „Liked music” z konta to te same utwory co Ulubione wyżej
              const g = groupPlaylists(
                plFolders,
                userPlaylists.filter((p) => p.id !== 'VLLM' && p.id !== 'LM')
              );
              return (
                <>
                  {plFolders.folders.map((f) => (
                    <div key={f.id} className="playlist-folder">
                      <div
                        className="nav-item playlist-link user-playlist-link playlist-folder-head"
                        role="button"
                        tabIndex={0}
                        aria-expanded={!f.collapsed}
                        onKeyDown={clickOnKey}
                        onClick={() => updateFolders(toggleFolder(plFolders, f.id))}
                        title={f.name}
                      >
                        {f.collapsed ? <Folder size={18} /> : <FolderOpen size={18} />}
                        <span>{f.name}</span>
                        <PopoverMenu
                          ariaLabel={t.playlistActions}
                          trigger={<MoreHorizontal size={16} />}
                          items={[
                            {
                              key: 'rename',
                              label: t.renameFolder,
                              onSelect: () => {
                                setFdName(f.name);
                                setFdEdit({ mode: 'rename', folderId: f.id });
                              },
                            },
                            {
                              key: 'delete',
                              label: t.deleteFolder,
                              danger: true,
                              onSelect: () => updateFolders(removeFolder(plFolders, f.id)),
                            },
                          ]}
                        />
                      </div>
                      {!f.collapsed && (
                        <div className="playlist-folder-items">
                          {(g.byFolder.get(f.id) ?? []).map(renderPl)}
                        </div>
                      )}
                    </div>
                  ))}
                  {g.root.map(renderPl)}
                </>
              );
            })()}
          </div>
          <div className="sidebar-bottom-actions">
            <button
              type="button"
              className="nav-item settings-link hide-on-mobile"
              data-testid="sidebar-collapse"
              aria-label={sidebarCollapsed ? t.sidebarExpand : t.sidebarCollapse}
              title={sidebarCollapsed ? t.sidebarExpand : t.sidebarCollapse}
              aria-expanded={!sidebarCollapsed}
              onClick={() => {
                localStorage.setItem(SIDEBAR_COLLAPSED_KEY, sidebarCollapsed ? '0' : '1');
                setSidebarCollapsed(!sidebarCollapsed);
              }}
            >
              {sidebarCollapsed ? <PanelLeftOpen size={22} /> : <PanelLeftClose size={22} />}
              <span>{sidebarCollapsed ? t.sidebarExpand : t.sidebarCollapse}</span>
            </button>
            <button
              type="button"
              className="nav-item settings-link"
              data-tour="plugins"
              data-testid="open-plugins"
              aria-label={t.plugins}
              title={t.plugins}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                setIsSettingsOpen(false);
                setIsPluginsOpen(true);
              }}
              onClick={() => {
                setIsSettingsOpen(false);
                setIsPluginsOpen(true);
              }}
            >
              <Puzzle size={22} />
              <span>{t.plugins}</span>
            </button>
            <button
              type="button"
              className="nav-item settings-link"
              data-testid="open-settings"
              aria-label={t.settings}
              title={t.settings}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                setIsPluginsOpen(false);
                setIsSettingsOpen(true);
              }}
              onClick={() => {
                setIsPluginsOpen(false);
                setIsSettingsOpen(true);
              }}
            >
              <Settings size={22} />
              <span>{t.settings}</span>
            </button>
          </div>
        </aside>

        <div className="main-column">
          <main className="content-area">
            {activeTab === 'player' && currentTrack && (
              <div className="content-scrollable player-view">
                <div className="player-view-inner">
                  <div className="player-col-cover">
                    <div
                      className={`player-view-art${isPlaying ? '' : ' is-paused'}${coverVideoShown && musicVideoOn ? ' has-video' : ''}`}
                    >
                      {/* światło pod okładką to rozmyta ona sama, więc ma jej kolory bez liczenia palety */}
                      <img
                        aria-hidden="true"
                        alt=""
                        className="player-view-cover-glow"
                        decoding="async"
                        {...coverAttrs(currentTrack, 'large')}
                      />
                      <div
                        className={`player-view-cover-wrap${coverVideoShown && musicVideoOn ? ' has-video' : ''}`}
                        ref={coverWheelRef}
                        title={`${Math.round(volume * 100)}%`}
                      >
                        <img
                          loading="eager"
                          decoding="async"
                          alt=""
                          className="player-view-cover"
                          fetchPriority="high"
                          {...coverAttrs(currentTrack, 'large')}
                        />
                        {musicVideoOn && isYouTubeVideoId(currentTrack.id) && (
                          <CoverVideo
                            key={currentTrack.id}
                            audio={audioRef.current}
                            trackId={currentTrack.id}
                            buffering={buffering}
                            onShown={setCoverVideoShown}
                          />
                        )}
                        <div className={`cover-vol-badge ${coverVolHint !== null ? 'show' : ''}`}>
                          {coverVolHint !== null
                            ? `${coverVolHint}%`
                            : `${Math.round(volume * 100)}%`}
                        </div>
                      </div>
                    </div>
                    <div className="player-view-meta">
                      <div key={currentTrack.id} className="player-view-heading">
                        <h1 className="player-view-title" title={currentTrack.title}>
                          {currentTrack.title}
                        </h1>
                        {refsTrackId || currentRefs?.artistId ? (
                          <button
                            type="button"
                            className="player-view-artist link-btn"
                            title={currentTrack.artist}
                            onClick={() => void openTrackArtist()}
                          >
                            <span>
                              <ExplicitBadge on={currentTrack.explicit} />
                              {currentTrack.artist}
                            </span>
                          </button>
                        ) : (
                          <div className="player-view-artist" title={currentTrack.artist}>
                            <span>
                              <ExplicitBadge on={currentTrack.explicit} />
                              {currentTrack.artist}
                            </span>
                          </div>
                        )}
                        {currentRefs?.albumId && currentRefs.album && (
                          <button
                            type="button"
                            className="player-view-album link-btn"
                            onClick={() => void openTrackAlbum()}
                          >
                            {currentRefs.album}
                          </button>
                        )}
                      </div>
                      {playingFrom && (
                        <div className="player-view-from">
                          <ListMusic size={14} aria-hidden="true" />
                          {t.playingFrom}{' '}
                          {playingFromIdRef.current ? (
                            <button type="button" className="link-btn" onClick={openPlayingFrom}>
                              <strong>{playingFrom}</strong>
                            </button>
                          ) : (
                            <strong>{playingFrom}</strong>
                          )}
                        </div>
                      )}
                      {pluginStates['dislike-count'] && (
                        <VoteCounts id={currentTrack.id} lang={lang} />
                      )}
                      <div className="player-view-actions">
                        <button
                          className={`primary-action-btn${isSaved ? ' is-saved' : ''}`}
                          aria-pressed={isSaved}
                          onClick={toggleSave}
                        >
                          <Heart
                            size={15}
                            fill={isSaved ? 'currentColor' : 'none'}
                            aria-hidden="true"
                          />
                          <span>{isSaved ? t.saved : t.save}</span>
                        </button>
                        {isVideoTrackId(currentTrack.id) && (
                          <PopoverMenu
                            align="left"
                            ariaLabel={t.addToPlaylist}
                            triggerClassName="primary-action-btn"
                            onOpen={() => {
                              setPlAdded([]);
                              setPlLast(lastPlaylist());
                              void listCollections().then(setLibCollections);
                            }}
                            trigger={
                              <>
                                <ListPlus size={15} aria-hidden="true" />
                                <span>{t.addToPlaylist}</span>
                              </>
                            }
                            items={lastFirst(
                              [
                                // bez konta zostają kolekcje z Mojej biblioteki, więc przycisk jest zawsze
                                ...(libAuthed && isYouTubeVideoId(currentTrack.id)
                                  ? userPlaylists
                                      .filter((pl) => isEditablePlaylist(pl.id))
                                      .map((pl) => ({
                                        key: pl.id,
                                        section: 'YouTube Music',
                                        label: pl.title,
                                        keepOpen: true,
                                        mark: plAdded.includes(pl.id) ? t.addedMark : undefined,
                                        onSelect: () =>
                                          pickPlaylist(pl.id, () => addCurrentToPlaylist(pl)),
                                      }))
                                  : []),
                                ...libCollections.map((c) => ({
                                  key: `collection:${c.id}`,
                                  section: t.libMine,
                                  label: c.folder ? `${c.folder} / ${c.name}` : c.name,
                                  keepOpen: true,
                                  mark: plAdded.includes(`collection:${c.id}`)
                                    ? t.addedMark
                                    : undefined,
                                  onSelect: () =>
                                    pickPlaylist(`collection:${c.id}`, () =>
                                      addTrackToCollection(c, currentTrack)
                                    ),
                                })),
                                {
                                  key: 'collection:new',
                                  section: t.libMine,
                                  label: t.libNewCollection,
                                  onSelect: () => setNewCollectionFor(currentTrack),
                                },
                              ],
                              plLast,
                              (i) => i.key,
                              (i) => i.section
                            )}
                          />
                        )}
                      </div>
                    </div>
                  </div>

                  <div className="player-col-upnext">
                    <div className="player-view-section h-full">
                      <div className="panel-tabs">
                        <button
                          className={`panel-tab ${panelTab === 'upnext' ? 'active' : ''}`}
                          onClick={() => setPanelTab('upnext')}
                        >
                          {t.upNext}
                        </button>
                        <button
                          className={`panel-tab ${panelTab === 'related' ? 'active' : ''}`}
                          onClick={() => setPanelTab('related')}
                        >
                          {t.relatedTab}
                        </button>
                      </div>
                      {panelTab === 'upnext' ? (
                        <>
                          <RadioChips radio={radio} label={t.radioTune} onTune={tuneRadio} />
                          <div className="up-next-list-full">
                            {upNextTracks.length === 0 ? (
                              <div className="up-next-empty">{t.upNextEmpty}</div>
                            ) : (
                              upNextTracks.map((track, i) => (
                                <UpNextItem
                                  key={`${track.id}-${i}`}
                                  track={track}
                                  index={i}
                                  onPlay={playUpNext}
                                />
                              ))
                            )}
                          </div>
                        </>
                      ) : (
                        <div className="related-panel">
                          {relatedLoading ? (
                            <div className="up-next-empty">{t.loadingRelated}</div>
                          ) : relatedFailed ? (
                            <div className="up-next-empty">
                              <p>{t.loadFailed}</p>
                              <button
                                type="button"
                                className="primary-action-btn"
                                onClick={() => currentTrack && fetchRelatedForTrack(currentTrack)}
                              >
                                {t.retry}
                              </button>
                            </div>
                          ) : !related || (related.sections.length === 0 && !related.about) ? (
                            <div className="up-next-empty">{t.relatedEmpty}</div>
                          ) : (
                            <>
                              {related.sections.map((section, sIdx) => (
                                <div key={`${section.title}-${sIdx}`} className="related-section">
                                  <h5 className="related-section-title">{section.title}</h5>
                                  <div className="related-section-items">
                                    {section.items.slice(0, 8).map((item) => (
                                      <button
                                        key={item.id}
                                        data-ctx-track={ctxTrackAttr(item)}
                                        className={`up-next-item related-item-${item.type}`}
                                        onClick={() =>
                                          handleItemClick(item, section.title, section.items)
                                        }
                                      >
                                        <img
                                          loading="lazy"
                                          decoding="async"
                                          alt=""
                                          className="up-next-cover"
                                          {...coverAttrs(item, 'thumb')}
                                        />
                                        <div className="up-next-meta">
                                          <span className="up-next-title">{item.title}</span>
                                          <span className="up-next-artist">
                                            <ExplicitBadge on={item.explicit} />
                                            {item.artist}
                                          </span>
                                        </div>
                                      </button>
                                    ))}
                                  </div>
                                </div>
                              ))}
                              {related.about && (
                                <div className="related-section">
                                  <h5 className="related-section-title">{t.aboutArtist}</h5>
                                  <p className="related-about-text">{related.about}</p>
                                </div>
                              )}
                            </>
                          )}
                        </div>
                      )}
                    </div>
                  </div>

                  <div className="player-col-lyrics">
                    <div className="player-view-section h-full">
                      <div
                        className="lyrics-panel-full"
                        style={{ '--lyrics-scale': lyricsScale / 100 } as CSSProperties}
                      >
                        <LyricsSourceBar
                          providers={lyricProviders}
                          selected={lyricsProvider}
                          lyrics={lyrics}
                          loading={lyricsLoading}
                          top={lyricsPrefs.order[0]}
                          lang={lang}
                          onSelect={setLyricsProvider}
                          onSearch={() => setLyricsSearchFor(currentTrack?.id ?? null)}
                          onManage={() => setLyricsSourcesOpen(true)}
                        />
                        {currentTrack && (
                          <LyricsTools
                            key={currentTrack.id}
                            trackId={currentTrack.id}
                            overlay={pluginStates['lyrics-overlay']}
                            secondScreen={pluginStates['second-screen-lyrics']}
                            lang={lang}
                            onToggle={togglePlugin}
                          />
                        )}
                        <div className="lyrics-text-content">
                          {lyricsLoading ? (
                            t.loadingLyrics
                          ) : currentTrack &&
                            (lyricsSearchFor === currentTrack.id ||
                              !(lyrics?.synced?.length || lyrics?.text)) ? (
                            <LyricsSearch
                              key={currentTrack.id}
                              track={currentTrack}
                              lyrics={lyrics}
                              lang={lang}
                              onSearch={searchLyrics}
                              onCancel={
                                lyrics?.synced?.length || lyrics?.text
                                  ? () => setLyricsSearchFor(null)
                                  : undefined
                              }
                            />
                          ) : lyrics?.synced && lyrics.synced.length > 0 ? (
                            <PlayerLyricsRail
                              synced={lyrics.synced}
                              resetKey={currentTrack?.id}
                              onLineClick={onLyricLineClick}
                              getProgress={getLyricProgress}
                              playing={isPlaying}
                              translateTo={lang}
                            />
                          ) : lyrics?.text ? (
                            <PlainLyrics
                              text={lyrics.text}
                              translateTo={lang}
                              className="lyrics-plain"
                            />
                          ) : null}
                        </div>
                      </div>
                    </div>
                  </div>
                </div>
              </div>
            )}

            {isContentTab && (
              <div className="content-scrollable">
                {activeTab === 'recap' ? (
                  <RecapView
                    lang={lang}
                    authed={libAuthed}
                    onSaved={() => void loadUserPlaylists()}
                    onPlay={(track, list) =>
                      void handleItemClick(track, t.recapTopTracks, list, true)
                    }
                  />
                ) : activeTab === 'library' ? (
                  libAuthed === false && libCategory !== 'local' ? (
                    <div className="library-empty-view">
                      <div className="library-empty-icon">
                        <Library size={56} strokeWidth={1.2} />
                      </div>
                      <h2 className="library-empty-title">{t.libraryEmptyTitle}</h2>
                      <p className="library-empty-desc">
                        {sessionExpired ? t.sessionExpired : t.libraryEmptyDesc}
                      </p>
                      <button className="library-signin-btn" onClick={handleLogin}>
                        {t.signIn}
                      </button>
                      <button className="library-refresh-btn" onClick={refreshAuth}>
                        <RefreshCw size={14} />
                        {t.checkAgain}
                      </button>
                      <BrowserImport
                        lang={lang}
                        className="library-refresh-btn"
                        onImported={importBrowserSession}
                      />
                      <button
                        className="library-refresh-btn"
                        onClick={() => changeLibCategory('local')}
                      >
                        <HardDrive size={14} />
                        {t.libLocal}
                      </button>
                    </div>
                  ) : (
                    <div className="library-view">
                      {libAccount && (
                        <div className="library-account-banner">
                          {libAccount.avatarUrl ? (
                            <img
                              src={libAccount.avatarUrl}
                              alt=""
                              className="library-account-avatar"
                            />
                          ) : (
                            <div className="library-account-avatar placeholder">
                              <UserCircle size={28} />
                            </div>
                          )}
                          <div>
                            <div className="library-account-name">{libAccount.name}</div>
                            <div className="library-account-sub">{t.librarySignedInAs}</div>
                          </div>
                        </div>
                      )}
                      {libError && (
                        <div className="library-error-banner">
                          <span>{libError}</span>
                          <button
                            type="button"
                            className="library-refresh-btn"
                            onClick={refreshAuth}
                          >
                            <RefreshCw size={14} />
                            {t.libraryRetry}
                          </button>
                        </div>
                      )}
                      <div className="library-chips-row">
                        {LIBRARY_CATEGORIES.map((cat) => (
                          <button
                            key={cat.id}
                            className={`library-chip ${libCategory === cat.id ? 'active' : ''}`}
                            onClick={() => changeLibCategory(cat.id)}
                          >
                            {t[cat.labelKey]}
                          </button>
                        ))}
                        <button
                          className="library-newpl-btn"
                          onClick={() => {
                            setNpError(false);
                            setNpOpen(true);
                          }}
                        >
                          <Plus size={15} />
                          {t.newPlaylist}
                        </button>
                      </div>
                      {libCategory === 'local' && <LocalFilesSetting lang={lang} />}
                      {authBootstrapping || libLoading ? (
                        <LibrarySkeleton />
                      ) : libSections.length === 0 ? (
                        <div className="empty-state-message">
                          <h2>{t.noResults}</h2>
                          <p>{t[LIB_EMPTY_KEYS[libCategory]]}</p>
                          {libCategory !== 'local' && (
                            <div className="library-empty-actions">
                              <button className="library-refresh-btn" onClick={refreshAuth}>
                                <RefreshCw size={14} />
                                {t.checkAgain}
                              </button>
                            </div>
                          )}
                        </div>
                      ) : (
                        libSections.map((section, sIdx) => {
                          const mixed = section.items.some((x) => x.type !== section.items[0].type);
                          return (
                            <section key={`${section.title}-${sIdx}`} className="library-section">
                              {libSections.length > 1 && (
                                <h3 className="library-section-title">{section.title}</h3>
                              )}
                              <WindowedList
                                className="library-list"
                                count={section.items.length}
                                renderRow={(i) => {
                                  const item = section.items[i];
                                  return (
                                    <button
                                      key={item.id}
                                      data-ctx-track={ctxTrackAttr(item)}
                                      className={`search-result-row search-result-type-${item.type}`}
                                      onClick={(e) =>
                                        handleItemClick(
                                          item,
                                          section.title,
                                          section.items,
                                          hitsPlayIcon(e)
                                        )
                                      }
                                    >
                                      <div className="search-result-cover-wrap">
                                        <img
                                          alt=""
                                          className="search-result-cover"
                                          loading="lazy"
                                          decoding="async"
                                          {...coverAttrs(item, 'thumb')}
                                        />
                                        <RowPlayIcon id={item.id} />
                                      </div>
                                      <div className="search-result-meta">
                                        <span className="search-result-title">{item.title}</span>
                                        <span className="search-result-artist">
                                          <ExplicitBadge on={item.explicit} />
                                          {item.artist}
                                        </span>
                                      </div>
                                      {/* w sekcji samych playlist plakietka „Playlista” przy każdym wierszu nic nie mówi */}
                                      {mixed && (
                                        <span className="search-result-badge">
                                          {typeLabel(item.type)}
                                        </span>
                                      )}
                                    </button>
                                  );
                                }}
                              />
                            </section>
                          );
                        })
                      )}
                    </div>
                  )
                ) : showFeedSkeleton ? (
                  activeTab === 'mood' && browseIdFromMood(activeMood)?.startsWith('UC') ? (
                    <ArtistSkeleton />
                  ) : (
                    <FeedSkeleton
                      variant={
                        activeTab === 'home' || activeTab === 'explore' || activeTab === 'search'
                          ? activeTab
                          : 'mood'
                      }
                    />
                  )
                ) : !tabHasFeedContent && activeTab !== 'moods_genres' ? (
                  activeTab === 'mood' && activeMood === FOR_YOU_ID ? (
                    <div className="empty-state-message">
                      <h2>{t.forYouEmptyTitle}</h2>
                      <p>{t.forYouEmptyDesc}</p>
                      <button
                        type="button"
                        className="primary-action-btn empty-state-retry"
                        onClick={openForYou}
                      >
                        {t.retry}
                      </button>
                    </div>
                  ) : activeTab === 'mood' && activeMood === FAVORITES_ID ? (
                    <div className="empty-state-message">
                      <h2>{t.favsEmptyTitle}</h2>
                      <p>{t.favsEmptyDesc}</p>
                    </div>
                  ) : activeTab === 'mood' && browseEmptyKind === 'episodes' ? (
                    <div className="empty-state-message">
                      {browseTitle && <span className="empty-state-eyebrow">{browseTitle}</span>}
                      <h2>{t.episodesEmptyTitle}</h2>
                      <p>{t.episodesEmptyDesc}</p>
                    </div>
                  ) : activeTab === 'mood' && browseEmptyKind === 'collection' ? (
                    <div className="empty-state-message">
                      {browseTitle && <span className="empty-state-eyebrow">{browseTitle}</span>}
                      <h2>{t.collectionEmptyTitle}</h2>
                      <p>{t.collectionEmptyDesc}</p>
                    </div>
                  ) : activeTab === 'search' && !searchFailed ? (
                    <div className="empty-state-message">
                      <h2>{t.noResults}</h2>
                      <p>{t.noResultsDesc}</p>
                    </div>
                  ) : (
                    <div className="empty-state-message">
                      <h2>{t.feedLoadFailedTitle}</h2>
                      <p>{activeTab === 'search' ? t.searchFailed : t.feedLoadFailedDesc}</p>
                      <button
                        type="button"
                        className="primary-action-btn empty-state-retry"
                        onClick={() => {
                          const lastCollection = lastCollectionRef.current;
                          if (activeTab === 'search') handleSearch(searchQuery);
                          else if (activeTab === 'explore') loadExplore(lang);
                          else if (
                            activeTab === 'mood' &&
                            lastCollection &&
                            activeMood === browseMoodId(lastCollection.id)
                          ) {
                            void openCollectionPage(lastCollection);
                          } else if (activeTab === 'mood' && isBrowseMood(activeMood)) {
                            const id = browseIdFromMood(activeMood);
                            if (id) {
                              openBrowsePage({
                                id,
                                type: 'artist',
                                title: browseTitle || '',
                                artist: '',
                                cover: '',
                              });
                            }
                          } else if (activeTab === 'mood' && activeMood) {
                            openMoodById(activeMood, browseTitle ?? undefined);
                          } else loadHome(lang);
                        }}
                      >
                        {t.retry}
                      </button>
                      <button type="button" className="empty-state-link" onClick={openDownloads}>
                        {t.openDownloads}
                      </button>
                    </div>
                  )
                ) : (
                  <>
                    {(activeTab === 'home' ||
                      (activeTab === 'mood' &&
                        !isBrowseMood(activeMood) &&
                        activeMood !== FAVORITES_ID &&
                        activeMood !== FOR_YOU_ID)) && (
                      <MoodChips
                        chips={homeChips}
                        activeCategory={activeMood}
                        activeTitle={browseTitle}
                        onCategoryClick={loadMood}
                        onMore={openMoodsGenres}
                        lang={lang}
                        t={t}
                      />
                    )}
                    {activeTab === 'mood' &&
                      browseTitle &&
                      !isBrowseMood(activeMood) &&
                      activeMood !== FAVORITES_ID && (
                        <h2 className="moods-genres-heading">{browseTitle}</h2>
                      )}
                    {activeTab === 'mood' &&
                      browseTitle &&
                      !artistHeader &&
                      !collectionPage &&
                      (isBrowseMood(activeMood) || activeMood === FAVORITES_ID) &&
                      sections[0]?.title !== browseTitle && (
                        <h2 className="library-section-title">{browseTitle}</h2>
                      )}

                    {forYouHero && (
                      <FeedHero
                        track={forYouHero}
                        eyebrow={sections[0].title}
                        playLabel={t.play}
                        onPlay={playForYouHero}
                      />
                    )}

                    {activeTab === 'home' && hasTaste && (
                      <RecapBanner lang={lang} onOpen={() => navigateTo('recap')} />
                    )}

                    {activeTab === 'home' && homeHeroTrack && (
                      <FeedHero
                        track={homeHeroTrack}
                        eyebrow={t.featured}
                        playLabel={t.play}
                        onPlay={playHomeHero}
                      />
                    )}

                    {activeTab === 'home' && (
                      <QuickPicks
                        tracks={hiddenShelves[QUICK_PICKS_SHELF] ? [] : shownQuickPicks}
                        onItemClick={handleItemClick}
                        onHide={hideShelf}
                        t={t}
                      />
                    )}

                    {activeTab === 'search' && (
                      <SearchResults
                        key={searchQuery}
                        query={searchQuery}
                        lang={lang}
                        t={t}
                        sections={shownSections}
                        chips={searchChips}
                        keep={keepTrack}
                        onItemClick={handleItemClick}
                        onPlayArtist={playArtistItem}
                        onHover={prefetchItem}
                      />
                    )}

                    {activeTab === 'explore' && (
                      <ExploreView
                        sections={shownExplore}
                        onItemClick={handleItemClick}
                        onNavigateMoods={openMoodsGenres}
                        t={t}
                        lang={lang}
                        renderSection={(section, idx) => (
                          <SectionRow
                            key={`${section.title}-${idx}`}
                            section={section}
                            sectionIndex={idx}
                            onItemClick={handleItemClick}
                            onItemHover={prefetchItem}
                            onMore={openShelfMore}
                          />
                        )}
                      />
                    )}

                    {activeTab === 'moods_genres' && (
                      <MoodsGenresView onCategoryClick={loadMood} t={t} lang={lang} />
                    )}

                    {artistHeader && artistPage ? (
                      <div className="sections-container">
                        <ArtistView
                          avatar={artistPage.avatar}
                          header={artistHeader}
                          sections={shownSections}
                          onItemClick={handleItemClick}
                          onPlay={playArtist}
                          onShowAll={showArtistSongs}
                          onMore={openShelfMore}
                          onSave={saveToLibrary}
                          t={t}
                        />
                      </div>
                    ) : collectionPage ? (
                      <div className="sections-container">
                        <CollectionView
                          key={collectionPage.collection.id}
                          collection={collectionPage.collection}
                          kind={typeLabel(collectionPage.collection.type)}
                          allItems={collectionPage.items}
                          items={shownCollectionItems}
                          keep={keepInCollection}
                          album={
                            collectionPage.collection.type === 'album' ||
                            isAlbumCollectionId(collectionPage.collection.id)
                          }
                          currentId={currentTrack?.id}
                          onItemClick={handleItemClick}
                          onPlay={playCollectionPage}
                          onSave={saveToLibrary}
                          onQueue={queueCollection}
                          onRadio={playCollectionRadio}
                          t={t}
                        />
                      </div>
                    ) : (
                      activeTab !== 'explore' &&
                      activeTab !== 'moods_genres' &&
                      activeTab !== 'search' && (
                        <div className="sections-container">
                          {sectionRows}
                          {activeTab === 'home' && homeHasMore && (
                            <>
                              <LoadMoreSentinel onVisible={loadHomeNext} tick={homeMoreTick} />
                              <div className="feed-load-more" role="status">
                                {homeMore === 'loading' ? (
                                  <Loader2
                                    size={24}
                                    className="spin-icon"
                                    aria-label={t.loadingMore}
                                  />
                                ) : (
                                  homeMore === 'error' && (
                                    <button
                                      type="button"
                                      className="primary-action-btn"
                                      onClick={loadHomeNext}
                                    >
                                      {t.retry}
                                    </button>
                                  )
                                )}
                              </div>
                            </>
                          )}
                        </div>
                      )
                    )}
                  </>
                )}
              </div>
            )}
          </main>

          <footer className="player-bar">
            <div
              className={`player-now-playing-block ${currentTrack ? 'clickable' : ''}`}
              onClick={() => currentTrack && openPlayer()}
            >
              {currentTrack && (
                <>
                  <img
                    loading="lazy"
                    decoding="async"
                    alt=""
                    className="player-mini-cover"
                    {...coverAttrs(currentTrack, 'thumb')}
                  />
                  <div className="player-mini-info">
                    <span className="player-title" title={currentTrack.title}>
                      {currentTrack.title}
                    </span>
                    {refsTrackId || currentRefs?.artistId ? (
                      <button
                        type="button"
                        className="player-artist link-btn"
                        title={currentTrack.artist}
                        onClick={(e) => {
                          e.stopPropagation();
                          void openTrackArtist();
                        }}
                      >
                        <ExplicitBadge on={currentTrack.explicit} />
                        {currentTrack.artist}
                      </button>
                    ) : (
                      <span className="player-artist" title={currentTrack.artist}>
                        <ExplicitBadge on={currentTrack.explicit} />
                        {currentTrack.artist}
                      </span>
                    )}
                    {playingFrom &&
                      !cast.status &&
                      (playingFromIdRef.current ? (
                        <button
                          type="button"
                          className="player-from-line link-btn"
                          title={`${t.playingFrom} ${playingFrom}`}
                          onClick={(e) => {
                            e.stopPropagation();
                            openPlayingFrom();
                          }}
                        >
                          <ListMusic size={12} aria-hidden />
                          <span>{playingFrom}</span>
                        </button>
                      ) : (
                        <span
                          className="player-from-line"
                          title={`${t.playingFrom} ${playingFrom}`}
                        >
                          <ListMusic size={12} aria-hidden />
                          <span>{playingFrom}</span>
                        </span>
                      ))}
                    {cast.status && (
                      <span className="player-cast-line">
                        <Cast size={12} aria-hidden />
                        <span>
                          {t.castingTo.replace('{device}', () => cast.status?.device ?? '')}
                        </span>
                      </span>
                    )}
                  </div>
                </>
              )}
            </div>

            <div className="player-core-controls">
              <div className="playback-buttons-group">
                <button
                  type="button"
                  className={`control-icon-btn pb-mode-btn ${shuffleOn ? 'active' : ''}`}
                  aria-label={t.shuffle}
                  aria-pressed={shuffleOn}
                  title={t.shuffle}
                  onClick={toggleShuffle}
                >
                  <Shuffle size={18} />
                </button>
                <button
                  type="button"
                  className="control-icon-btn"
                  aria-label={t.previousTrack}
                  title={t.previousTrack}
                  onClick={playPrev}
                >
                  <SkipBack size={22} />
                </button>
                <button
                  type="button"
                  className="main-play-pause-circle"
                  onClick={togglePlay}
                  aria-label={isPlaying ? t.pause : t.play}
                  title={isPlaying ? t.pause : t.play}
                >
                  {buffering ? (
                    <Loader2 size={24} className="spin-icon" />
                  ) : isPlaying ? (
                    <Pause size={24} fill="currentColor" strokeWidth={0} />
                  ) : (
                    <Play size={24} fill="currentColor" />
                  )}
                </button>
                <button
                  type="button"
                  className="control-icon-btn"
                  aria-label={t.nextTrack}
                  title={t.nextTrack}
                  onClick={() => playNext()}
                >
                  <SkipForward size={22} />
                </button>
                <button
                  type="button"
                  className={`control-icon-btn pb-mode-btn ${loopMode === 'off' ? '' : 'active'}`}
                  aria-label={
                    loopMode === 'one' ? t.loopOne : loopMode === 'all' ? t.loopAll : t.loop
                  }
                  aria-pressed={loopMode !== 'off'}
                  title={loopMode === 'one' ? t.loopOne : loopMode === 'all' ? t.loopAll : t.loop}
                  onClick={cycleLoop}
                >
                  {loopMode === 'one' ? <Repeat1 size={18} /> : <Repeat size={18} />}
                </button>
              </div>
              <div className={`progress-bar-wrapper${progressScrubbing ? ' scrubbing' : ''}`}>
                <span ref={progressTimeElRef} className="progress-time-text" />
                <div
                  ref={progressTrackRef}
                  className={`progress-bar-track${wave ? ' has-wave' : ''}`}
                  role="slider"
                  tabIndex={duration > 0 ? 0 : -1}
                  aria-label={t.seekLabel}
                  aria-valuemin={0}
                  aria-valuemax={Math.round(duration)}
                  aria-valuenow={0}
                  onKeyDown={(e) => {
                    const max = Math.max(0, duration - 0.5);
                    const next = sliderKeyValue(e.key, progressRef.current, 5, max);
                    if (next === null || !duration) return;
                    e.preventDefault();
                    seekTo(next);
                  }}
                  onPointerDown={onProgressPointerDown}
                  onPointerMove={onProgressPointerMove}
                  onPointerUp={onProgressPointerUp}
                  onPointerCancel={onProgressPointerCancel}
                  onPointerLeave={onProgressPointerLeave}
                >
                  <div ref={progressTipRef} className="progress-tip" hidden aria-hidden />
                  <div ref={progressFillRef} className="progress-bar-fill" />
                  {wave && (
                    <div
                      className="progress-wave"
                      style={{ maskImage: wave, WebkitMaskImage: wave }}
                    />
                  )}
                  {pluginStates['ab-loop'] && abLoop.a !== null && duration > 0 && (
                    <div
                      className="ab-marker ab-a"
                      style={{ left: `${(abLoop.a / duration) * 100}%` }}
                      title="A"
                    />
                  )}
                  {pluginStates['ab-loop'] && abLoop.b !== null && duration > 0 && (
                    <div
                      className="ab-marker ab-b"
                      style={{ left: `${(abLoop.b / duration) * 100}%` }}
                      title="B"
                    />
                  )}
                  {pluginStates['ab-loop'] &&
                    abLoop.active &&
                    abLoop.a !== null &&
                    abLoop.b !== null &&
                    duration > 0 && (
                      <div
                        className="ab-loop-region"
                        style={{
                          left: `${(abLoop.a! / duration) * 100}%`,
                          width: `${((abLoop.b! - abLoop.a!) / duration) * 100}%`,
                        }}
                      />
                    )}
                  <div
                    ref={progressHandleRef}
                    className={`progress-bar-handle${progressScrubbing ? ' dragging' : ''}`}
                  />
                </div>
                <button
                  type="button"
                  className="progress-time-text remaining-toggle"
                  title={showRemaining ? t.remainingLabel : t.durationLabel}
                  onClick={() => setShowRemaining((v) => !v)}
                >
                  <span ref={durationTimeElRef} />
                </button>
              </div>
            </div>

            <div className="player-extra-controls-group">
              {currentTrack && isYouTubeVideoId(currentTrack.id) && (
                <button
                  type="button"
                  className={`ytm-rating-btn${isSaved ? ' active' : ''}`}
                  aria-pressed={isSaved}
                  aria-label={isSaved ? t.saved : t.save}
                  title={isSaved ? t.saved : t.save}
                  data-testid="bar-fav"
                  onClick={toggleSave}
                >
                  <Heart size={18} fill={isSaved ? 'currentColor' : 'none'} />
                </button>
              )}
              {pluginStates['ab-loop'] &&
                (() => {
                  const phase = abLoopPhase(abLoop);
                  const hint =
                    phase === 'off' ? t.abLoopSetA : phase === 'a' ? t.abLoopSetB : t.abLoopClear;
                  return (
                    <button
                      type="button"
                      className={`extra-icon-btn ab-loop-btn${phase === 'off' ? '' : ` ${phase === 'a' ? 'armed' : 'active'}`}`}
                      data-phase={phase}
                      aria-label={`${t.abLoop}: ${hint}`}
                      aria-pressed={phase === 'ab'}
                      title={hint}
                      data-testid="ab-loop-btn"
                      disabled={!currentTrack}
                      onClick={() => cycleAbLoop(audio.currentTime || progressRef.current)}
                    >
                      <span className="ab-loop-letter">A</span>
                      <span className="ab-loop-dash" aria-hidden />
                      <span className="ab-loop-letter">B</span>
                    </button>
                  );
                })()}
              {pluginStates['share-card'] && (
                <button
                  type="button"
                  className={`extra-icon-btn share-card-btn ${shareCardOk ? 'active' : ''}`}
                  aria-label={t.shareCard}
                  title={shareCardOk ? t.shareCardCopied : t.shareCard}
                  disabled={!currentTrack}
                  onClick={() => void handleShareCard()}
                >
                  <Share2 size={20} strokeWidth={2.25} />
                </button>
              )}
              {pluginStates['karaoke'] &&
                isNativeAudio() &&
                (() => {
                  const job =
                    karaokeJob && (karaokeJob.id === '' || karaokeJob.id === currentTrack?.id)
                      ? karaokeJob
                      : null;
                  const label =
                    job && job.id === ''
                      ? t.karaokeDownloading.replace('{pct}', String(job.pct))
                      : !vocalsOff
                        ? t.karaokeVocals
                        : job
                          ? t.karaokePreparing.replace('{pct}', String(job.pct))
                          : t.karaokeVocalsBack;
                  return (
                    <button
                      type="button"
                      className={`extra-icon-btn karaoke-btn${vocalsOff ? ' active' : ''}${job ? ' busy' : ''}`}
                      aria-label={label}
                      aria-pressed={vocalsOff}
                      title={label}
                      data-testid="karaoke-btn"
                      disabled={!currentTrack || casting || job?.id === ''}
                      onClick={() => void toggleVocals()}
                    >
                      <MicVocal size={20} />
                    </button>
                  );
                })()}
              <button
                type="button"
                className={`extra-icon-btn lyrics-toggle-btn ${activeTab === 'player' ? 'active' : ''}`}
                aria-label={t.nowPlaying}
                title={t.nowPlaying}
                aria-pressed={activeTab === 'player'}
                disabled={!currentTrack}
                data-testid="lyrics-toggle"
                onClick={() => {
                  if (activeTab === 'player') leavePlayer();
                  else if (currentTrack) openPlayer();
                }}
              >
                <Disc3 size={20} />
              </button>
              {pluginStates['sleep-timer'] && <SleepTimerButton t={t} />}
              <CastButton
                status={cast.status}
                devices={cast.devices}
                scanning={cast.scanning}
                onScan={() => void cast.scan()}
                onPick={(d) => void startCast(d)}
                onStop={cast.disconnect}
                t={t}
              />
              <div className="volume-control-block" ref={volumeBlockRef} data-testid="volume-block">
                <button
                  type="button"
                  className={`extra-icon-btn${shownMuted || shownVolume === 0 ? ' volume-muted-icon' : ''}`}
                  aria-label={shownMuted || shownVolume === 0 ? t.unmute : t.mute}
                  title={shownMuted || shownVolume === 0 ? t.unmute : t.mute}
                  onClick={toggleMute}
                >
                  {shownMuted || shownVolume === 0 ? (
                    <VolumeX size={20} />
                  ) : shownVolume < 0.5 ? (
                    <Volume1 size={20} />
                  ) : (
                    <Volume2 size={20} />
                  )}
                </button>
                <div
                  className="volume-bar-track"
                  role="slider"
                  tabIndex={0}
                  aria-label={t.volume}
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={shownMuted ? 0 : Math.round(shownVolume * 100)}
                  aria-valuetext={`${shownMuted ? 0 : Math.round(shownVolume * 100)}%`}
                  onPointerDown={(e) => {
                    if (e.button !== 0) return;
                    e.currentTarget.setPointerCapture(e.pointerId);
                    handleVolumeClick(e);
                  }}
                  onPointerMove={(e) => {
                    if (e.currentTarget.hasPointerCapture(e.pointerId)) handleVolumeClick(e);
                  }}
                  onKeyDown={(e) => {
                    const next = sliderKeyValue(e.key, shownMuted ? 0 : shownVolume, 0.05, 1);
                    if (next === null) return;
                    e.preventDefault();
                    setVolumeTo(Math.round(next * 100) / 100);
                  }}
                >
                  <div
                    className={`volume-bar-fill ${shownMuted ? 'muted' : ''}`}
                    style={{ width: `${shownMuted ? 0 : shownVolume * 100}%` }}
                  ></div>
                </div>
                <span className="volume-pct">
                  {shownMuted ? '0%' : `${Math.round(shownVolume * 100)}%`}
                </span>
              </div>
              <button
                type="button"
                className={`extra-icon-btn queue-toggle-btn ${queueOpen ? 'active' : ''}`}
                aria-label={t.openQueue}
                aria-expanded={queueOpen}
                onClick={() => setQueueOpen((o) => !o)}
              >
                <ListMusic size={20} />
              </button>
            </div>
          </footer>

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

      {lyricsSourcesOpen && (
        <ModalOverlay onClick={() => setLyricsSourcesOpen(false)} testId="lyrics-sources-overlay">
          <div
            className="glass-modal-container lyrics-sources-modal"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-header">
              <h2>{t.lyricsSourcesManage}</h2>
              <button
                type="button"
                className="modal-close-icon"
                aria-label={t.winClose}
                title={t.winClose}
                onClick={() => setLyricsSourcesOpen(false)}
              >
                <X size={26} />
              </button>
            </div>
            <div className="modal-body">
              <div className="settings-row-item settings-toggle-row">
                <div className="settings-account-info">
                  <span className="setting-label" id="set-light-lyrics-label">
                    {t.lightLyrics}
                  </span>
                  <span className="plugin-desc">{t.lightLyricsDesc}</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  className={`plugin-toggle${lightLyrics ? ' on' : ''}`}
                  aria-checked={lightLyrics}
                  aria-labelledby="set-light-lyrics-label"
                  onClick={() => setLightLyrics(!lightLyrics)}
                >
                  <span className="plugin-toggle-knob" />
                </button>
              </div>
              <div className="settings-row-item settings-toggle-row">
                <div className="settings-account-info">
                  <span className="setting-label" id="set-romanize-label">
                    {t.lyricsRomanize}
                  </span>
                  <span className="plugin-desc">{t.lyricsRomanizeDesc}</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  className={`plugin-toggle${romanize ? ' on' : ''}`}
                  aria-checked={romanize}
                  aria-labelledby="set-romanize-label"
                  onClick={() => romanizeLyrics.set(!romanize)}
                >
                  <span className="plugin-toggle-knob" />
                </button>
              </div>
              <div className="settings-row-item settings-toggle-row">
                <div className="settings-account-info">
                  <span className="setting-label" id="set-translate-label">
                    {t.lyricsTranslate}
                  </span>
                  <span className="plugin-desc">{t.lyricsTranslateDesc}</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  className={`plugin-toggle${translateLyricsOn ? ' on' : ''}`}
                  aria-checked={translateLyricsOn}
                  aria-labelledby="set-translate-label"
                  onClick={() => translateLyrics.set(!translateLyricsOn)}
                >
                  <span className="plugin-toggle-knob" />
                </button>
              </div>
              <PluginsPanel
                lang={lang}
                pluginStates={pluginChoices}
                togglePlugin={togglePlugin}
                onClose={() => undefined}
                discordClientId={discordClientId}
                saveDiscordClientId={saveDiscordClientId}
                audio={audio}
                getPosition={playbackTime}
                currentTrack={currentTrack}
                only={['smart-lyrics']}
              />
              <LyricsSourcesSettings lang={lang} />
            </div>
          </div>
        </ModalOverlay>
      )}
      {closeAsk && (
        <ModalOverlay
          onClick={() => setCloseAsk(false)}
          onEscape={() => setCloseAsk(false)}
          testId="tray-close-ask"
        >
          <div className="glass-modal-container" onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <h2>{t.trayCloseTitle}</h2>
            </div>
            <div className="modal-body np-modal-body">
              <p className="plugin-desc">{t.trayCloseDesc}</p>
              <div className="np-actions">
                <button
                  type="button"
                  className="np-cancel-btn"
                  onClick={() => void answerCloseAsk(false)}
                >
                  {t.trayCloseQuit}
                </button>
                <button
                  type="button"
                  className="np-create-btn"
                  onClick={() => void answerCloseAsk(true)}
                >
                  {t.trayCloseKeep}
                </button>
              </div>
            </div>
          </div>
        </ModalOverlay>
      )}
      {logoutAsk && (
        <ModalOverlay
          onClick={() => setLogoutAsk(false)}
          onEscape={() => setLogoutAsk(false)}
          testId="logout-confirm"
        >
          <div className="glass-modal-container" onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <h2>{t.logoutConfirm}</h2>
            </div>
            <div className="modal-body np-modal-body">
              <p className="plugin-desc">{t.logoutDesc}</p>
              <div className="np-actions">
                <button type="button" className="np-cancel-btn" onClick={() => setLogoutAsk(false)}>
                  {t.pmCancel}
                </button>
                <button
                  type="button"
                  className="settings-logout-btn"
                  onClick={() => {
                    setLogoutAsk(false);
                    void handleLogout();
                  }}
                >
                  <LogOut size={16} />
                  {t.logout}
                </button>
              </div>
            </div>
          </div>
        </ModalOverlay>
      )}
      {isSettingsOpen && (
        <ModalOverlay onClick={() => setIsSettingsOpen(false)} testId="settings-overlay">
          <div className="glass-modal-container" onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <h2>{t.generalSettings}</h2>
              <button
                type="button"
                className="modal-close-icon"
                aria-label={t.winClose}
                title={t.winClose}
                onClick={() => setIsSettingsOpen(false)}
              >
                <X size={26} />
              </button>
            </div>
            <div className="modal-body">
              <div className="settings-row-item settings-toggle-row">
                <div className="settings-account-info">
                  <span className="setting-label" id="set-remember-label">
                    {t.rememberLogin}
                  </span>
                  <span className="plugin-desc">{t.rememberLoginDesc}</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  className={`plugin-toggle${rememberLogin ? ' on' : ''}`}
                  aria-checked={rememberLogin}
                  aria-labelledby="set-remember-label"
                  onClick={async () => {
                    const next = !rememberLogin;
                    setRememberLoginState(next);
                    setRememberLogin(next);
                    if (next) {
                      await persistSessionIfWanted();
                    } else {
                      await invoke('forget_ytm_session_file').catch(() => undefined);
                    }
                  }}
                >
                  <span className="plugin-toggle-knob" />
                </button>
              </div>
              <div className="settings-row-item settings-toggle-row">
                <div className="settings-account-info">
                  <span className="setting-label" id="set-age-bypass-label">
                    {t.ageBypass}
                  </span>
                  <span className="plugin-desc">{t.ageBypassDesc}</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  className={`plugin-toggle${ageBypass ? ' on' : ''}`}
                  aria-checked={ageBypass}
                  aria-labelledby="set-age-bypass-label"
                  data-testid="age-bypass-toggle"
                  onClick={() => {
                    setAgeBypassState(!ageBypass);
                    setAgeBypass(!ageBypass);
                  }}
                >
                  <span className="plugin-toggle-knob" />
                </button>
              </div>
              {isNativeAudio() && <AudioOutputSettings lang={lang} />}
              {isNativeAudio() && (
                <Toggle
                  label={t.waveSeek}
                  desc={t.waveSeekDesc}
                  on={waveSeek}
                  onChange={() => {
                    localStorage.setItem(WAVE_SEEK_KEY, waveSeek ? '0' : '1');
                    setWaveSeek(!waveSeek);
                  }}
                />
              )}
              {keepAwakeSupported() && (
                <Toggle
                  label={t.keepAwake}
                  desc={t.keepAwakeDesc}
                  on={keepAwake}
                  onChange={() => {
                    localStorage.setItem(KEEP_AWAKE_KEY, keepAwake ? '0' : '1');
                    setKeepAwake(!keepAwake);
                  }}
                />
              )}
              <StartPageSetting lang={lang} />
              <PanelGapSetting lang={lang} />
              <CustomCssSetting lang={lang} />
              <AutostartSetting lang={lang} />
              <LocalFilesSetting lang={lang} />
              <BackupSetting lang={lang} />
              <HandoffSetting lang={lang} />
              <HiddenTracksSetting lang={lang} />
              {Object.keys(hiddenShelves).length > 0 && (
                <div className="settings-row-item local-files-row">
                  <span className="setting-label">{t.hiddenShelves}</span>
                  {Object.entries(hiddenShelves).map(([key, { title }]) => {
                    const name = key === QUICK_PICKS_SHELF ? t.quickPicks : title;
                    return (
                      <div key={key} className="local-files-folder">
                        <span title={name}>{name}</span>
                        <button
                          type="button"
                          className="np-cancel-btn"
                          aria-label={`${t.hiddenShelvesRestore}: ${name}`}
                          onClick={() => showShelf(key)}
                        >
                          {t.hiddenShelvesRestore}
                        </button>
                      </div>
                    );
                  })}
                </div>
              )}
              <h3 className="settings-group-title">{t.pluginCat_playback}</h3>
              <PluginsPanel
                lang={lang}
                pluginStates={pluginChoices}
                togglePlugin={togglePlugin}
                onClose={() => undefined}
                discordClientId={discordClientId}
                saveDiscordClientId={saveDiscordClientId}
                audio={audio}
                getPosition={playbackTime}
                currentTrack={currentTrack}
                only={CORE_SETTINGS_IDS}
              />
              <div className="settings-row-item settings-toggle-row">
                <div className="settings-account-info">
                  <span className="setting-label">{t.replayOnboarding}</span>
                  <span className="plugin-desc">{t.replayOnboardingDesc}</span>
                </div>
                <button
                  type="button"
                  className="lang-option-btn settings-action-btn"
                  onClick={() => {
                    resetOnboarding();
                    setIsSettingsOpen(false);
                    setShowOnboarding(true);
                  }}
                >
                  {t.onbTourCta}
                </button>
              </div>
              <div className="settings-row-item settings-toggle-row">
                <div className="settings-account-info">
                  <span className="setting-label" id="settings-language-label">
                    {t.language}
                  </span>
                  <span className="plugin-desc">{t.languageDesc}</span>
                </div>
                <Select
                  value={lang}
                  ariaLabel={t.language}
                  options={LANGUAGES.map((l) => ({ value: l.code, label: l.name }))}
                  onChange={changeLanguage}
                />
              </div>
              <RegionSetting lang={lang} onChanged={changeRegion} />
              {libAuthed === false && (
                <div className="settings-row-item settings-toggle-row">
                  <div className="settings-account-info">
                    <span className="setting-label">{t.biTitle}</span>
                    <span className="plugin-desc">{t.biDesc}</span>
                  </div>
                  <BrowserImport
                    lang={lang}
                    className="lang-option-btn settings-action-btn"
                    onImported={importBrowserSession}
                  />
                </div>
              )}
              <div className="settings-row-item settings-toggle-row">
                <div className="settings-account-info">
                  <span className="setting-label">{t.checkUpdates}</span>
                  <span className="plugin-desc">
                    {t.appVersion} {appVersion}
                  </span>
                  {updateStatus && (
                    <span
                      className={`settings-update-status tone-${
                        updateStatus.kind === 'failed'
                          ? 'error'
                          : updateStatus.kind === 'unpublished' || updateStatus.kind === 'ahead'
                            ? 'info'
                            : 'success'
                      }`}
                      role="status"
                    >
                      {updateStatus.kind === 'newer'
                        ? t.updateAvailableTag.replace('{tag}', () => updateStatus.tag || '')
                        : updateStatus.kind === 'ahead'
                          ? t.updateAhead
                              .replace('{current}', () => appVersion)
                              .replace('{tag}', () => updateStatus.tag || '')
                          : updateStatus.kind === 'current'
                            ? `${t.upToDate} (${updateStatus.tag})`
                            : updateStatus.kind === 'unpublished'
                              ? t.updateNotPublished
                              : t.updateCheckFailed}
                    </span>
                  )}
                </div>
                {updateStatus?.installable ? (
                  <button
                    type="button"
                    className="lang-option-btn settings-action-btn"
                    disabled={updateInstalling !== false}
                    onClick={() => void installAppUpdate()}
                  >
                    {updateInstalling === false
                      ? t.updateNow
                      : `${t.updateDownloading}${updateInstalling != null ? ` ${updateInstalling}%` : ''}`}
                  </button>
                ) : (
                  <button
                    type="button"
                    className="lang-option-btn settings-action-btn"
                    disabled={updateBusy}
                    onClick={() => void checkForAppUpdate()}
                  >
                    {updateBusy ? t.checkingUpdates : t.checkUpdatesShort}
                  </button>
                )}
              </div>
              <AutoUpdateSetting lang={lang} />
              <LocalApiSetting lang={lang} />
              <LogsSetting lang={lang} />
              <ReportSetting lang={lang} />
              <div className="settings-row-item settings-toggle-row">
                <div className="settings-account-info">
                  <span className="setting-label">{t.downloadPage}</span>
                  <span className="plugin-desc">{t.aboutLegal}</span>
                </div>
                <button
                  type="button"
                  className="lang-option-btn settings-action-btn"
                  onClick={() => void openUrl(updateStatus?.url || GITHUB_RELEASES)}
                >
                  {t.openRelease}
                </button>
              </div>
              <div className="settings-row-item settings-toggle-row">
                <div className="settings-account-info">
                  <span className="setting-label">{t.licenseTitle}</span>
                  <span className="plugin-desc">{t.licenseDesc}</span>
                </div>
                {/* AGPL: źródło tej wersji, która działa, a nie bieżące main */}
                <button
                  type="button"
                  className="lang-option-btn settings-action-btn"
                  onClick={() =>
                    void openUrl(`https://github.com/${GITHUB_REPO}/tree/v${appVersion}`)
                  }
                >
                  {t.licenseView}
                </button>
                <button
                  type="button"
                  className="lang-option-btn settings-action-btn"
                  onClick={() => setLicenseOpen(true)}
                >
                  {t.licenseRead}
                </button>
                {licenseOpen && <LicenseDialog t={t} onClose={() => setLicenseOpen(false)} />}
              </div>
              <div className="settings-row-item settings-toggle-row">
                <div className="settings-account-info">
                  <span className="setting-label">{t.supportApp}</span>
                  <span className="plugin-desc">{t.supportAppDesc}</span>
                </div>
                <button
                  type="button"
                  className="lang-option-btn settings-action-btn"
                  onClick={() => void openUrl(DONATE_URL)}
                >
                  {t.supportAppBtn}
                </button>
              </div>
            </div>
          </div>
        </ModalOverlay>
      )}

      <Suspense fallback={null}>
        {localLibOpen && (
          <LocalLibrary
            lang={lang}
            onClose={() => setLocalLibOpen(false)}
            onPlay={(tracks, index, title) => {
              setLocalLibOpen(false);
              if (tracks[index]) void handleItemClick(tracks[index], title, tracks);
            }}
          />
        )}
        {tagTrack && <TagsDialog lang={lang} track={tagTrack} onClose={() => setTagTrack(null)} />}
        {newCollectionFor && (
          <CollectionDialog
            lang={lang}
            onClose={() => setNewCollectionFor(null)}
            onDone={(id, name) => {
              const track = newCollectionFor;
              setNewCollectionFor(null);
              void addToCollection(id, track).then(
                () =>
                  pushToast(
                    t.ctxAddedToCollection.replace('{name}', () => name),
                    'success'
                  ),
                (e) => pushToast(errorText(t, e), 'error')
              );
            }}
          />
        )}
      </Suspense>
      {pmOpen && (
        <Suspense fallback={null}>
          <PlaylistManager
            lang={lang}
            ownerName={libAccount?.name ?? null}
            importLink={pmLink ?? undefined}
            onClose={() => {
              setPmOpen(false);
              setPmLink(null);
            }}
            onSessionExpired={() => {
              setLibAuthed(false);
              setUserPlaylists([]);
              setLibAccount(null);
              setLibSections([]);
              setSessionExpired(true);
              setPmOpen(false);
              setPmLink(null);
            }}
            onPlay={(tracks, index, title) => {
              if (tracks[index]) handleItemClick(tracks[index], title, tracks);
            }}
            onChanged={(change) => {
              void loadUserPlaylists();
              if (change?.deletedId && isViewingPlaylist(activeTab, activeMood, change.deletedId)) {
                ++feedSeqRef.current.mood;
                setSections([]);
                setBrowseTitle(null);
                setBrowseEmptyKind(null);
                setActiveMood(null);
                navigateTo('library');
              }
            }}
          />
        </Suspense>
      )}
      {nerdOpen && <NerdStats lang={lang} getSrc={nerdSrc} onClose={() => setNerdOpen(false)} />}
      {updateOffer && (
        <UpdateDialog
          offer={updateOffer}
          lang={lang}
          onClose={() => setUpdateOffer(null)}
          onAction={() => {
            const offer = updateOffer;
            setUpdateOffer(null);
            if (offer.action === 'link') void openUrl(offer.url || `${GITHUB_RELEASES}/latest`);
            else void installAppUpdateRef.current();
          }}
        />
      )}
      {ctxMenu &&
        createPortal(
          <>
            <div
              className="ctx-menu-catcher"
              onClick={() => setCtxMenu(null)}
              onContextMenu={() => setCtxMenu(null)}
            />
            <div
              ref={ctxMenuRef}
              className="ctx-menu"
              role="menu"
              aria-label={ctxMenu.track.title || undefined}
              data-testid="track-ctx-menu"
              onKeyDown={(e) => {
                if (e.key === 'Tab') {
                  e.preventDefault();
                  setCtxMenu(null);
                  return;
                }
                const items = Array.from(
                  e.currentTarget.querySelectorAll<HTMLElement>('[role="menuitem"]')
                );
                const next = menuKeyIndex(
                  e.key,
                  items.indexOf(document.activeElement as HTMLElement),
                  items.length
                );
                if (next === null) return;
                e.preventDefault();
                items[next]?.focus();
              }}
            >
              <button
                role="menuitem"
                onClick={() => {
                  const track = ctxMenu.track;
                  setCtxMenu(null);
                  if (insertTrack(track, true))
                    pushToast(
                      t.ctxQueuedNext.replace('{title}', () => track.title),
                      'success',
                      2200
                    );
                }}
              >
                {t.ctxPlayNext}
              </button>
              <button
                role="menuitem"
                onClick={() => {
                  const track = ctxMenu.track;
                  setCtxMenu(null);
                  if (insertTrack(track, false))
                    pushToast(
                      t.ctxQueued.replace('{title}', () => track.title),
                      'success',
                      2200
                    );
                }}
              >
                {t.ctxAddToQueue}
              </button>
              {isYouTubeVideoId(ctxMenu.track.id) && (
                <button
                  role="menuitem"
                  onClick={() => {
                    const track = ctxMenu.track;
                    setCtxMenu(null);
                    void startRadio(track);
                  }}
                >
                  {t.ctxRadio}
                </button>
              )}
              <button
                role="menuitem"
                onClick={() => {
                  const track = ctxMenu.track;
                  setCtxMenu(null);
                  applyTrackRating(ctxLiked ? 'INDIFFERENT' : 'LIKE', track);
                }}
              >
                {ctxLiked ? t.ctxRemoveFav : t.save}
              </button>
              {isYouTubeVideoId(ctxMenu.track.id) && (
                <button
                  role="menuitem"
                  onClick={() => {
                    const track = ctxMenu.track;
                    setCtxMenu(null);
                    applyTrackRating(nextLikeStatus(ctxRating, 'dislike'), track);
                  }}
                >
                  {ctxRating === 'DISLIKE' ? t.removeDislike : t.dislikeTrack}
                </button>
              )}
              {ownPlaylist && collectionPage?.items.some((i) => i.id === ctxMenu.track.id) && (
                <button
                  role="menuitem"
                  onClick={() => {
                    const track = ctxMenu.track;
                    setCtxMenu(null);
                    void removeFromOpenPlaylist(track, collectionPage.collection);
                  }}
                >
                  {t.pmRemove}
                </button>
              )}
              {collectionPage && collectionPage.items.some((i) => i.id === ctxMenu.track.id) && (
                <button
                  role="menuitem"
                  onClick={() => {
                    const track = ctxMenu.track;
                    setCtxMenu(null);
                    hideTrack(track, {
                      ...collectionPage.collection,
                      id: toPlainPlaylistId(collectionPage.collection.id),
                    });
                  }}
                >
                  {t.ctxHideHere}
                </button>
              )}
              <button
                role="menuitem"
                onClick={() => {
                  const track = ctxMenu.track;
                  setCtxMenu(null);
                  hideTrack(track);
                }}
              >
                {t.ctxHideEverywhere}
              </button>
              {ctxMenu.track.artist && (
                <button
                  role="menuitem"
                  onClick={() => {
                    const track = ctxMenu.track;
                    setCtxMenu(null);
                    void blockTrackArtist(track);
                  }}
                >
                  {t.ctxBlockArtist}
                </button>
              )}
              <button
                role="menuitem"
                onClick={() => {
                  const track = ctxMenu.track;
                  setCtxMenu(null);
                  void openTrackArtist(track);
                }}
              >
                {t.ctxGoToArtist}
              </button>
              {(ctxMenu.track.albumId || isYouTubeVideoId(ctxMenu.track.id)) && (
                <button
                  role="menuitem"
                  onClick={() => {
                    const track = ctxMenu.track;
                    setCtxMenu(null);
                    void openTrackAlbum(track);
                  }}
                >
                  {t.ctxGoToAlbum}
                </button>
              )}
              <div className="ctx-menu-sep" role="separator" />
              {ctxMenu.track.id === currentTrack?.id && (
                <button
                  role="menuitem"
                  onClick={() => {
                    setCtxMenu(null);
                    setNerdOpen((v) => !v);
                  }}
                >
                  {t.nerdStats}
                </button>
              )}
              {isYouTubeVideoId(ctxMenu.track.id) &&
                (ctxMenu.at === undefined ? [undefined] : [undefined, ctxMenu.at]).map((sec) => (
                  <button
                    key={sec === undefined ? 'link' : 'link-at'}
                    role="menuitem"
                    onClick={() => {
                      const id = ctxMenu.track.id;
                      setCtxMenu(null);
                      void copyTrackLink(id, sec).then((ok) =>
                        pushToast(ok ? t.linkCopied : t.linkCopyFailed, ok ? 'success' : 'error')
                      );
                    }}
                  >
                    {sec === undefined
                      ? t.ctxCopyLink
                      : t.ctxCopyLinkAt.replace('{time}', formatTime(sec))}
                  </button>
                ))}
              {isYouTubeVideoId(ctxMenu.track.id) && (
                <button
                  role="menuitem"
                  data-testid="ctx-download"
                  onClick={() => {
                    const track = ctxMenu.track;
                    setCtxMenu(null);
                    // pobranie to wybór użytkownika; wyłączona wtyczka ukrywałaby tylko listę pobranych
                    pluginManager.setEnabled('offline-downloads', true);
                    pushToast(
                      t.dlStarted.replace('{title}', () => track.title),
                      'info'
                    );
                    void downloadTrack(track, track.durationSec ?? 0).then(
                      () => pushToast(t.dlSaved, 'success'),
                      (e) =>
                        pushToast(
                          t.dlFailed.replace('{err}', () => errorText(t, e)),
                          'error'
                        )
                    );
                  }}
                >
                  {t.ctxDownload}
                </button>
              )}
              {isVideoTrackId(ctxMenu.track.id) && (
                <>
                  <button
                    role="menuitem"
                    onClick={() => {
                      setTagTrack(ctxMenu.track);
                      setCtxMenu(null);
                    }}
                  >
                    {t.ctxTags}
                  </button>
                  <div className="ctx-menu-label">{t.ctxCollections}</div>
                  {lastFirst(libCollections, ctxMenu.last, (c) => `collection:${c.id}`).map((c) => (
                    <button
                      key={c.id}
                      role="menuitem"
                      onClick={() =>
                        ctxPick(`collection:${c.id}`, ctxMenu.track, () =>
                          addTrackToCollection(c, ctxMenu.track)
                        )
                      }
                    >
                      {c.folder ? `${c.folder} / ${c.name}` : c.name}
                      {ctxMenu.added?.includes(`collection:${c.id}`) && (
                        <Check
                          size={13}
                          className="ctx-added-mark"
                          role="img"
                          aria-label={t.addedMark}
                        />
                      )}
                    </button>
                  ))}
                  <button
                    role="menuitem"
                    onClick={() => {
                      setNewCollectionFor(ctxMenu.track);
                      setCtxMenu(null);
                    }}
                  >
                    {t.libNewCollection}
                  </button>
                </>
              )}
              <div className="ctx-menu-label">{t.ctxAddToPlaylist}</div>
              {isLocalTrackId(ctxMenu.track.id) ||
              userPlaylists.filter((p) => isEditablePlaylist(p.id)).length === 0 ? (
                <div className="ctx-menu-empty">{t.ctxNoPlaylists}</div>
              ) : (
                lastFirst(
                  userPlaylists.filter((p) => isEditablePlaylist(p.id)),
                  ctxMenu.last,
                  (p) => p.id
                ).map((p) => (
                  <button
                    key={p.id}
                    role="menuitem"
                    onClick={() =>
                      ctxPick(p.id, ctxMenu.track, () =>
                        addCurrentToPlaylist(p, false, ctxMenu.track)
                      )
                    }
                  >
                    {p.title}
                    {ctxMenu.added?.includes(p.id) && (
                      <Check
                        size={13}
                        className="ctx-added-mark"
                        role="img"
                        aria-label={t.addedMark}
                      />
                    )}
                  </button>
                ))
              )}
              {libAuthed && (
                <button
                  role="menuitem"
                  onClick={() => {
                    setCtxMenu(null);
                    setPmOpen(true);
                  }}
                >
                  {t.pmOpen}
                </button>
              )}
            </div>
          </>,
          document.body
        )}
      {isPluginsOpen && (
        <Suspense
          fallback={
            <ModalOverlay onClick={() => setIsPluginsOpen(false)} testId="plugins-overlay">
              <div className="glass-modal-container" onClick={(e) => e.stopPropagation()} />
            </ModalOverlay>
          }
        >
          <PluginsPanel
            lang={lang}
            pluginStates={pluginChoices}
            togglePlugin={togglePlugin}
            openId={pluginsOpenAt ?? undefined}
            onClose={() => setIsPluginsOpen(false)}
            discordClientId={discordClientId}
            saveDiscordClientId={saveDiscordClientId}
            audio={audio}
            getPosition={playbackTime}
            currentTrack={currentTrack}
            onPlayTrack={(track, list) => {
              setIsPluginsOpen(false);
              void handleItemClick(track, t.historyTitle, list);
            }}
          />
        </Suspense>
      )}

      {plEdit && (
        <ModalOverlay onClick={() => !plEditBusy && setPlEdit(null)}>
          <div className="glass-modal-container" onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <h2>{plEdit.mode === 'rename' ? t.renamePlaylist : t.deletePlaylist}</h2>
              <button
                type="button"
                className="modal-close-icon"
                aria-label={t.winClose}
                title={t.winClose}
                onClick={() => setPlEdit(null)}
              >
                <X size={26} />
              </button>
            </div>
            <div className="modal-body np-modal-body">
              {plEdit.mode === 'rename' ? (
                <label className="np-field">
                  <span className="np-field-label">{t.npTitle}</span>
                  <input
                    className="settings-text-input np-input"
                    type="text"
                    value={plEditTitle}
                    maxLength={150}
                    autoFocus
                    onChange={(e) => setPlEditTitle(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') void submitPlaylistEdit();
                    }}
                    spellCheck={false}
                  />
                </label>
              ) : (
                <p className="plugin-desc">
                  {t.deletePlaylistConfirm.replace('{name}', () => plEdit.pl.title)}
                </p>
              )}
              {plEditError && <div className="np-error">{t.playlistEditFailed}</div>}
              <div className="np-actions">
                <button className="np-cancel-btn" onClick={() => setPlEdit(null)}>
                  {t.npCancel}
                </button>
                <button
                  className={`np-create-btn${plEdit.mode === 'delete' ? ' danger' : ''}`}
                  disabled={plEditBusy || (plEdit.mode === 'rename' && !plEditTitle.trim())}
                  onClick={() => void submitPlaylistEdit()}
                >
                  {plEditBusy
                    ? t.working
                    : plEdit.mode === 'rename'
                      ? t.saveChanges
                      : t.deletePlaylist}
                </button>
              </div>
            </div>
          </div>
        </ModalOverlay>
      )}

      {fdEdit && (
        <ModalOverlay onClick={() => setFdEdit(null)}>
          <div className="glass-modal-container" onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <h2>{fdEdit.mode === 'rename' ? t.renameFolder : t.moveToFolder}</h2>
              <button
                type="button"
                className="modal-close-icon"
                aria-label={t.winClose}
                title={t.winClose}
                onClick={() => setFdEdit(null)}
              >
                <X size={26} />
              </button>
            </div>
            <div className="modal-body np-modal-body">
              {fdEdit.mode === 'move' && (
                <label className="np-field">
                  <span className="np-field-label">{t.folder}</span>
                  <Select
                    value={fdEdit.target}
                    ariaLabel={t.folder}
                    options={[
                      { value: '', label: t.noFolder },
                      ...plFolders.folders.map((f) => ({ value: f.id, label: f.name })),
                      { value: '__new', label: t.newFolder },
                    ]}
                    onChange={(v) => setFdEdit({ ...fdEdit, target: String(v) })}
                  />
                </label>
              )}
              {(fdEdit.mode === 'rename' || fdEdit.target === '__new') && (
                <label className="np-field">
                  <span className="np-field-label">{t.folderName}</span>
                  <input
                    className="settings-text-input np-input"
                    type="text"
                    value={fdName}
                    maxLength={80}
                    autoFocus
                    onChange={(e) => setFdName(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') submitFolderEdit();
                    }}
                    spellCheck={false}
                  />
                </label>
              )}
              <p className="plugin-desc">{t.folderLocalHint}</p>
              <div className="np-actions">
                <button className="np-cancel-btn" onClick={() => setFdEdit(null)}>
                  {t.npCancel}
                </button>
                <button
                  className="np-create-btn"
                  disabled={
                    (fdEdit.mode === 'rename' || fdEdit.target === '__new') && !fdName.trim()
                  }
                  onClick={submitFolderEdit}
                >
                  {t.saveChanges}
                </button>
              </div>
            </div>
          </div>
        </ModalOverlay>
      )}

      {npOpen && (
        <ModalOverlay onClick={() => setNpOpen(false)}>
          <div className="glass-modal-container" onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <h2>{t.newPlaylist}</h2>
              <button
                type="button"
                className="modal-close-icon"
                aria-label={t.winClose}
                title={t.winClose}
                onClick={() => setNpOpen(false)}
              >
                <X size={26} />
              </button>
            </div>
            <div className="modal-body np-modal-body">
              <label className="np-field">
                <span className="np-field-label">{t.npTitle}</span>
                <input
                  className="settings-text-input np-input"
                  type="text"
                  ref={npTitleRef}
                  value={npTitle}
                  maxLength={150}
                  autoFocus
                  onChange={(e) => setNpTitle(e.target.value)}
                  onKeyDown={(e) => {
                    if (!isCommitKey(e.nativeEvent)) return;
                    e.preventDefault();
                    setNpTitle(e.currentTarget.value);
                    submitNewPlaylist();
                  }}
                  spellCheck={false}
                />
              </label>
              <label className="np-field">
                <span className="np-field-label">{t.npDesc}</span>
                <textarea
                  className="settings-text-input np-input np-textarea"
                  ref={npDescRef}
                  value={npDesc}
                  maxLength={5000}
                  rows={3}
                  onChange={(e) => setNpDesc(e.target.value)}
                  spellCheck={false}
                />
              </label>
              <div className="np-field">
                <span className="np-field-label">{t.npPrivacy}</span>
                <div className="np-privacy-group">
                  {(
                    [
                      ['PRIVATE', t.npPrivate],
                      ['UNLISTED', t.npUnlisted],
                      ['PUBLIC', t.npPublic],
                    ] as [PlaylistPrivacy, string][]
                  ).map(([value, label]) => (
                    <button
                      key={value}
                      className={`np-privacy-pill ${npPrivacy === value ? 'active' : ''}`}
                      onClick={() => setNpPrivacy(value)}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>
              {npError && <div className="np-error">{t.npError}</div>}
              <div className="np-actions">
                <button className="np-cancel-btn" onClick={() => setNpOpen(false)}>
                  {t.npCancel}
                </button>
                <button
                  className="np-create-btn"
                  disabled={!npTitle.trim() || npBusy}
                  onClick={submitNewPlaylist}
                >
                  {npBusy ? t.npCreating : t.npCreate}
                </button>
              </div>
            </div>
          </div>
        </ModalOverlay>
      )}
    </div>
  );
}
