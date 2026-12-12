import { abLoopPlugin } from './abLoop';
import { karaokePlugin } from './karaoke';
import { ambientGlowPlugin } from './ambientGlow';
import { musicVideoPlugin } from './musicVideo';
import { autoPauseBlurPlugin } from './autoPauseBlur';
import { copyTrackLinkPlugin } from './copyTrackLink';
import { crossfadePlugin } from './crossfade';
import { discordPresencePlugin } from './discordPresence';
import { dualSensePlugin } from './dualSense';
import { duckOnVoicePlugin } from './duckOnVoice';
import { equalizerPlugin, loudnessPlugin } from './equalizer';
import { lastfmPlugin } from './lastfm';
import { listenbrainzPlugin } from './listenbrainz';
import { ytmHistoryPlugin } from './ytmHistory';
import { fadeOnPausePlugin } from './fadeOnPause';
import { globalHotkeysPlugin } from './globalHotkeys';
import { keyboardShortcutsPlugin } from './keyboardShortcuts';
import { listeningHistoryPlugin } from './listeningHistory';
import { listeningRoomPlugin } from './listeningRoom';
import { lyricsOverlayPlugin } from './lyricsOverlay';
import { mediaSessionPlugin } from './mediaSession';
import { offlineDownloadsPlugin } from './offlineDownloads';
import { miniPlayerPlugin } from './miniPlayer';
import { playbackSpeedPlugin } from './playbackSpeed';
import { preloadNextPlugin } from './preloadNext';
import { remoteControlPlugin } from './remoteControl';
import { rememberSessionPlugin } from './rememberSession';
import { secondScreenLyricsPlugin } from './secondScreenLyrics';
import { shareCardPlugin } from './shareCard';
import { sleepTimerPlugin } from './sleepTimer';
import { smoothVolumePlugin } from './smoothVolume';
import { STAGE_BUNDLE, zenithStagePlugin } from './stage';
import { smartLyricsPlugin } from './smartLyrics';
import { sponsorBlockPlugin } from './sponsorBlock';
import { dislikeCountPlugin } from './dislikeCount';
import { statsTrackerPlugin } from './statsTracker';
import { systemTrayPlugin } from './systemTray';
import { webhookPlugin } from './webhook';
import { windowTitlePlugin } from './windowTitle';
import { discoverPlugin } from './discover';
import { taskbarButtonsPlugin } from './taskbarButtons';
import { zenithLinksPlugin } from './zenithLinks';
import { blockArtistsPlugin } from './blockArtists';
import { skipAiMusicPlugin } from './skipAiMusic';
import { skipDislikedPlugin } from './skipDisliked';
import { hideExplicitPlugin, restrictedModePlugin } from './hideExplicit';
import { NowPlayingInfo, PluginCategory, PLUGIN_CATEGORY_ORDER, ZenithPlugin } from './types';
import { PRIVATE_SILENCED, isPrivate, subscribePrivate } from './privateSession';

const STORAGE_KEY = 'zenith_plugins_enabled';

export const PLUGIN_ORDER = [
  'preload-next',
  'remember-session',
  'crossfade',
  'offline-downloads',
  'sleep-timer',
  'playback-speed',
  'ab-loop',
  'karaoke',
  'sponsorblock',
  'skip-disliked',
  'hide-explicit',
  'restricted-mode',
  'block-artists',
  'skip-ai-music',
  'auto-pause-blur',
  'equalizer',
  'loudness-normalization',
  'fade-on-pause',
  'smooth-volume',
  'duck-on-voice',
  'smart-lyrics',
  'lyrics-overlay',
  'second-screen-lyrics',
  'media-session',
  'taskbar-buttons',
  'zenith-links',
  'global-hotkeys',
  'keyboard-shortcuts',
  'remote-control',
  'dualsense-pad',
  'webhook',
  'lastfm-scrobbler',
  'listenbrainz-scrobbler',
  'ytm-history',
  'discover',
  'dislike-count',
  'discord-rpc',
  'listening-room',
  'zenith-stage',
  'share-card',
  'copy-track-link',
  'system-tray',
  'window-title',
  'ambient-glow',
  'music-video',
  'mini-player',
  'stats-tracker',
  'listening-history',
];

/** Wbudowane funkcje w kolejności, w jakiej stoją w ustawieniach ogólnych. */
export const CORE_SETTINGS_IDS = [
  'remember-session',
  'preload-next',
  'crossfade',
  'skip-disliked',
  'hide-explicit',
  'restricted-mode',
  'media-session',
  'keyboard-shortcuts',
  'system-tray',
  'ytm-history',
];

function pluginRank(id: string): number {
  const i = PLUGIN_ORDER.indexOf(id);
  return i < 0 ? PLUGIN_ORDER.length : i;
}

export const AUX_WINDOW_PLUGINS: Record<string, string> = {
  'lyrics-overlay': 'lyrics-overlay',
  'second-screen-lyrics': 'lyrics-second',
  'mini-player': 'mini-player',
};

type PluginListener = (states: Record<string, boolean>) => void;

export function pluginSupported(p: ZenithPlugin, ua = navigator.userAgent || ''): boolean {
  if (!p.platforms) return true;
  const os = /Windows/.test(ua) ? 'windows' : /Macintosh|Mac OS X/.test(ua) ? 'macos' : 'linux';
  return p.platforms.includes(os);
}

export const ALL_PLUGINS: ZenithPlugin[] = [
  abLoopPlugin,
  karaokePlugin,
  skipDislikedPlugin,
  hideExplicitPlugin,
  restrictedModePlugin,
  blockArtistsPlugin,
  skipAiMusicPlugin,
  ambientGlowPlugin,
  musicVideoPlugin,
  autoPauseBlurPlugin,
  copyTrackLinkPlugin,
  crossfadePlugin,
  discordPresencePlugin,
  dualSensePlugin,
  duckOnVoicePlugin,
  equalizerPlugin,
  fadeOnPausePlugin,
  globalHotkeysPlugin,
  keyboardShortcutsPlugin,
  listeningHistoryPlugin,
  listeningRoomPlugin,
  loudnessPlugin,
  lastfmPlugin,
  listenbrainzPlugin,
  lyricsOverlayPlugin,
  mediaSessionPlugin,
  offlineDownloadsPlugin,
  miniPlayerPlugin,
  playbackSpeedPlugin,
  preloadNextPlugin,
  rememberSessionPlugin,
  remoteControlPlugin,
  secondScreenLyricsPlugin,
  shareCardPlugin,
  sleepTimerPlugin,
  smartLyricsPlugin,
  smoothVolumePlugin,
  sponsorBlockPlugin,
  statsTrackerPlugin,
  systemTrayPlugin,
  taskbarButtonsPlugin,
  webhookPlugin,
  windowTitlePlugin,
  discoverPlugin,
  dislikeCountPlugin,
  ytmHistoryPlugin,
  zenithLinksPlugin,
  zenithStagePlugin,
];

function catchAsync(hook: () => unknown) {
  void Promise.allSettled([(async () => hook())()]);
}

class PluginManager {
  readonly plugins: ZenithPlugin[];
  private enabled: Record<string, boolean>;
  private lastTrackId: string | null = null;
  private listeners = new Set<PluginListener>();
  private safe = false;

  constructor(plugins: ZenithPlugin[]) {
    this.plugins = plugins;
    this.enabled = {};
    this.readStored();
    // jak chwilowe wyłączenie: Discord czyści status, scrobbler porzuca bieżący odsłuch, licznik staje
    subscribePrivate(() => {
      for (const p of this.plugins) {
        if (!this.enabled[p.id] || !PRIVATE_SILENCED.has(p.id)) continue;
        catchAsync(() => (isPrivate() ? p.onDisable?.() : p.onEnable?.()));
      }
      this.emitChange();
    });
  }

  private readStored() {
    let stored: Record<string, boolean>;
    try {
      stored = JSON.parse(localStorage.getItem(STORAGE_KEY) || '{}');
    } catch {
      stored = {};
    }
    // zapisane „null” albo liczba dałyby biały ekran przy starcie
    if (!stored || typeof stored !== 'object') stored = {};
    for (const plugin of this.plugins) {
      this.enabled[plugin.id] =
        plugin.core === 'always' || (stored[plugin.id] ?? plugin.defaultEnabled);
    }
  }

  /** Tryb awaryjny: nic nie działa, ale wybór zostaje, żeby dało się wyłączyć to, co psuje start. */
  startSafe() {
    this.safe = true;
  }

  private masked(id: string): boolean {
    if (this.safe) return this.plugins.find((p) => p.id === id)?.core !== 'always';
    return isPrivate() && PRIVATE_SILENCED.has(id);
  }

  reloadFromStorage() {
    this.readStored();
    this.persist();
  }

  private persist() {
    // pełny albo zablokowany localStorage nie może przerwać włączania wtyczki w trakcie
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(this.enabled));
    } catch {
      /* wybór działa do zamknięcia aplikacji */
    }
  }

  subscribe(fn: PluginListener): () => void {
    this.listeners.add(fn);
    return () => {
      this.listeners.delete(fn);
    };
  }

  private emitChange() {
    const snapshot = this.getStates();
    for (const fn of this.listeners) fn(snapshot);
  }

  markWindowClosed(label: string) {
    const id = Object.keys(AUX_WINDOW_PLUGINS).find((k) => AUX_WINDOW_PLUGINS[k] === label);
    if (!id || !this.enabled[id]) return;
    this.enabled[id] = false;
    this.persist();
    this.emitChange();
  }

  private windowsSettled = false;
  private enabledAt: Record<string, number> = {};

  /** Okna włączonych wtyczek wracają po starcie; zamknięte bez okna głównego wyłączają wtyczkę. */
  async restoreWindows(
    restoredUi: boolean,
    closedLabels: string[],
    exists: (label: string) => Promise<boolean>
  ) {
    for (const [id, label] of Object.entries(AUX_WINDOW_PLUGINS)) {
      if (!this.enabled[id]) continue;
      if (closedLabels.includes(label)) {
        this.markWindowClosed(label);
        continue;
      }
      if (this.safe || (await exists(label))) continue;
      // po odbudowie okna głównego brak okna znaczy, że ktoś je zamknął w zasobniku
      if (restoredUi) this.markWindowClosed(label);
      else {
        this.enabledAt[id] = Date.now();
        catchAsync(() => this.plugins.find((p) => p.id === id)?.onEnable?.());
      }
    }
    this.windowsSettled = true;
  }

  /** Wtyczka z oknem jest włączona tylko wtedy, gdy jej okno istnieje, nawet gdy zgubi się zdarzenie zamknięcia. */
  async reconcileWindows(exists: (label: string) => Promise<boolean>) {
    if (!this.windowsSettled || this.safe) return;
    for (const [id, label] of Object.entries(AUX_WINDOW_PLUGINS)) {
      // świeżo włączone okno może się jeszcze budować
      if (!this.enabled[id] || Date.now() - (this.enabledAt[id] ?? 0) < 4000) continue;
      if (!(await exists(label))) this.markWindowClosed(label);
    }
  }

  isEnabled(id: string): boolean {
    // wybór użytkownika zostaje zapisany; prywatna sesja i tryb awaryjny tylko na chwilę go przesłaniają
    return Boolean(this.enabled[id]) && !this.masked(id);
  }

  getStates(): Record<string, boolean> {
    if (!this.safe) return this.getChoices();
    return Object.fromEntries(this.plugins.map((p) => [p.id, this.isEnabled(p.id)]));
  }

  /** Przełączniki w ustawieniach: to, co wybrał użytkownik, także gdy wtyczka chwilowo milczy. */
  getChoices(): Record<string, boolean> {
    return { ...this.enabled };
  }

  toggle(id: string) {
    this.setEnabled(id, !this.enabled[id]);
  }

  byCategory(): Record<PluginCategory, ZenithPlugin[]> {
    const groups = Object.fromEntries(
      PLUGIN_CATEGORY_ORDER.map((c) => [c, [] as ZenithPlugin[]])
    ) as Record<PluginCategory, ZenithPlugin[]>;
    for (const p of this.plugins) groups[p.category].push(p);
    for (const c of PLUGIN_CATEGORY_ORDER)
      groups[c].sort((a, b) => pluginRank(a.id) - pluginRank(b.id));
    return groups;
  }

  setEnabled(id: string, on: boolean) {
    if (this.enabled[id] === on) return;
    if (!on && this.plugins.find((p) => p.id === id)?.core === 'always') return;
    this.enabled[id] = on;
    if (on) this.enabledAt[id] = Date.now();
    this.persist();
    const plugin = this.plugins.find((p) => p.id === id);
    if (!plugin) return;
    if (this.masked(id)) return this.emitChange();
    if (on && AUX_WINDOW_PLUGINS[id]) {
      // wyłączenie w trakcie budowania okna nie ma czego zamknąć, więc zamykamy po otwarciu
      void Promise.allSettled([(async () => plugin.onEnable?.())()]).then(() => {
        if (!this.enabled[id]) catchAsync(() => plugin.onDisable?.());
      });
    } else catchAsync(() => (on ? plugin.onEnable?.() : plugin.onDisable?.()));

    if (id === 'zenith-stage') {
      for (const bundled of STAGE_BUNDLE) {
        if (Boolean(this.enabled[bundled]) !== on) this.setEnabled(bundled, on);
      }
    }
    this.emitChange();
  }

  private forEachEnabled(fn: (p: ZenithPlugin) => unknown) {
    for (const plugin of this.plugins) {
      if (!this.isEnabled(plugin.id)) continue;
      catchAsync(() => fn(plugin));
    }
  }

  notifyNowPlaying(info: NowPlayingInfo | null) {
    this.forEachEnabled((p) => p.onNowPlaying?.(info));
  }

  notifyTrackChange(info: NowPlayingInfo | null) {
    const prev = this.lastTrackId;
    const next = info?.id ?? null;
    if (next !== prev) {
      this.forEachEnabled((p) => p.onTrackChange?.(info, prev));
      this.lastTrackId = next;
    }
  }

  notifyPlayState(isPlaying: boolean) {
    this.forEachEnabled((p) => p.onPlayStateChange?.(isPlaying));
  }

  notifySeek(position: number) {
    this.forEachEnabled((p) => p.onSeek?.(position));
  }

  notifyProgress(position: number, duration: number) {
    this.forEachEnabled((p) => p.onProgress?.(position, duration));
  }

  notifyAppFocus(focused: boolean) {
    this.forEachEnabled((p) => p.onAppFocus?.(focused));
  }
}

// liczba wtyczek na stronie i w README to wszystkie wbudowane, a lista w aplikacji tylko te dla tego systemu
export const pluginManager = new PluginManager(ALL_PLUGINS.filter((p) => pluginSupported(p)));
export type { NowPlayingInfo, ZenithPlugin, PluginCategory };
export { PLUGIN_CATEGORY_ORDER } from './types';
