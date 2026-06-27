import { abLoopPlugin } from './abLoop';
import { crossfadePlugin } from './crossfade';
import { keyboardShortcutsPlugin } from './keyboardShortcuts';
import { mediaSessionPlugin } from './mediaSession';
import { playbackSpeedPlugin } from './playbackSpeed';
import { sleepTimerPlugin } from './sleepTimer';
import { NowPlayingInfo, PluginCategory, PLUGIN_CATEGORY_ORDER, ZenithPlugin } from './types';

const STORAGE_KEY = 'zenith_plugins_enabled';

export const PLUGIN_ORDER = [
  'preload-next',
  'queue-persist',
  'remember-volume',
  'crossfade',
  'offline-downloads',
  'sleep-timer',
  'playback-speed',
  'ab-loop',
  'auto-pause-blur',
  'equalizer',
  'loudness-normalization',
  'fade-on-pause',
  'smooth-volume',
  'duck-on-voice',
  'smart-lyrics',
  'lyrics-karaoke',
  'lyrics-overlay',
  'second-screen-lyrics',
  'media-session',
  'global-hotkeys',
  'keyboard-shortcuts',
  'remote-control',
  'dualsense-pad',
  'webhook',
  'lastfm-scrobbler',
  'discord-rpc',
  'listening-room',
  'zenith-stage',
  'share-card',
  'copy-track-link',
  'system-tray',
  'window-title',
  'ambient-glow',
  'mini-player',
  'stats-tracker',
  'listening-history',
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

export const ALL_PLUGINS: ZenithPlugin[] = [
  abLoopPlugin,
  ambientGlowPlugin,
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
