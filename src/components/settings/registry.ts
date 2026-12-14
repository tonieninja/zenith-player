import { LANGUAGES, loadLanguage, translations, type Language, type Strings } from '../../i18n';
import { pluginText } from '../../i18n/plugins';
import { ALL_PLUGINS, pluginSupported, type ZenithPlugin } from '../../plugins';
import { ageBypass } from '../../api/youtube';
import { isNativeAudio } from '../../audio/engine';
import type { StoredFlag } from '../../lyrics/flag';
import { monoAudio, nightMode, setBalance } from '../../audio/listening';
import { furiganaLyrics, romanizeLyrics, translateLyrics } from '../../lyrics/extras';
import { lightLyrics } from '../../lyrics/light';
import { lyricsUpgrade, setLyricsPrefs } from '../../lyrics/prefs';
import { automix, gaplessAlbums, saveCrossfadeSeconds } from '../../plugins/crossfade';
import { setDuckLevel, setDuckSensitivity } from '../../plugins/duckOnVoice';
import { EQ_PRESETS, setEqBands, setNormLevel, setPeq } from '../../plugins/equalizer';
import { setFadePauseMs } from '../../plugins/fadeOnPause';
import { DEFAULT_HOTKEYS, saveHotkeyBindings } from '../../plugins/globalHotkeys';
import { filtersSnapshot } from '../../plugins/hiddenTracks';
import { KEY_ACTIONS, resetKeyBindings } from '../../plugins/keyboardShortcuts';
import { resetOverlaySettings, setLyricsSyncOffset } from '../../plugins/lyricsOverlay';
import { miniCard, miniHidden, miniLyrics } from '../../plugins/miniPlayer';
import {
  downloadLyrics,
  downloadTags,
  setDownloadLimitGb,
  setExportFormat,
} from '../../plugins/offlineDownloads';
import { autoLiked, setMixSize } from '../../plugins/autoDownloads';
import { skipSilence, trimTails } from '../../plugins/playbackSpeed';
import { setPreloadDepth } from '../../plugins/preloadNext';
import { setQueueStart } from '../../plugins/queuePersist';
import { rememberFlags } from '../../plugins/rememberSession';
import { setFixedVolume } from '../../plugins/rememberVolume';
import { REMOTE_DEFAULT_PORT, setRemotePairMode, setRemotePort } from '../../plugins/remoteControl';
import { betaUpdates, setAutoInstall } from '../../utils/appUpdate';
import {
  onWindows,
  setAppIcon,
  setColor,
  setFont,
  setGlass,
  setSource,
  setSkin,
  setTheme,
} from '../../utils/appearance';
import { setZoom } from '../../utils/zoom';
import { setCustomCssOn } from '../../utils/customCss';
import type { HiddenShelf } from '../../utils/feed';
import { keepAwake, keepAwakeSupported } from '../../utils/keepAwake';
import { autoplaySimilar } from '../../utils/queue';
import { canNotify, releaseNotify } from '../../utils/releases';
import { queryWords, searchText, textMatches, type SearchText } from '../../utils/settingsSearch';
import { waveSeek } from '../../utils/waveform';
import { resetAudioOutput } from '../AudioOutputSettings';
import { resetQuality } from '../../audio/quality';
import { resetAutostart } from '../AutostartSetting';
import { disableLocalApi } from '../LocalApiSetting';
import { turnOffProxy } from '../ProxySetting';
import { setPanelGap } from '../PanelGapSetting';
import { resetRegion } from '../RegionSetting';
import { saveStartPage } from '../StartPageSetting';

export const SETTINGS_CATEGORIES = [
  'account',
  'playback',
  'sound',
  'filters',
  'lyrics',
  'look',
  'library',
  'shortcuts',
  'devices',
  'system',
  'advanced',
  'about',
  'plugins',
] as const;
export type SettingsCategory = (typeof SETTINGS_CATEGORIES)[number];
/** `focus` stawia kursor w wyszukiwarce ustawień (Ctrl+,). */
export type SettingsTarget = { cat: SettingsCategory; id?: string; focus?: boolean };

export type SettingEntry = {
  /** Dla wtyczki jej id: nazwa, opis, przełącznik i wartość domyślna pochodzą wtedy z niej. */
  id: string;
  cat: SettingsCategory;
  text?: [name: keyof Strings, desc?: keyof Strings];
  flag?: StoredFlag;
  /** Teksty opcji, po których też się szuka, choć widać je dopiero po rozwinięciu. */
  options?: (keyof Strings)[];
  /** Działa tylko z silnikiem dźwięku Zenitha. */
  engine?: true;
  /** Konta, foldery, listy ukrytych, adresy i klucze zostają przy „Przywróć domyślne”. */
  reset?: () => unknown;
};

export const SETTINGS: SettingEntry[] = [
  { id: 'google-account', cat: 'account', text: ['accounts'], options: ['login', 'logout'] },
  {
    id: 'music-taste',
    cat: 'account',
    text: ['tasteTitle', 'tasteDesc'],
    options: ['tasteChoose'],
  },
  { id: 'remember-login', cat: 'account', text: ['rememberLogin', 'rememberLoginDesc'] },
  { id: 'browser-session', cat: 'account', text: ['biTitle', 'biDesc'] },
  { id: 'ytm-history', cat: 'account' },
  {
    id: 'lastfm-scrobbler',
    cat: 'account',
    options: ['lfmApiKey', 'lfmSecret', 'scrobbleMain', 'lastfmLove', 'scrobbleOthers'],
  },
  {
    id: 'listenbrainz-scrobbler',
    cat: 'account',
    options: ['lbToken', 'lbServer', 'scrobbleMain', 'scrobbleOthers'],
  },
  {
    id: 'discord-rpc',
    cat: 'account',
    options: [
      'discordList',
      'discordOnPause',
      'discordButtons',
      'discordAppId',
      'discordAppIdDesc',
    ],
  },

  {
    id: 'remember-session',
    cat: 'playback',
    options: [
      'rememberQueue',
      'queueStart',
      'queueStartDesc',
      'rememberShuffle',
      'rememberLoop',
      'rememberVolume',
      'fixedVolumeLevel',
      'rememberMuted',
      'rememberRemaining',
    ],
    reset: () => {
      for (const f of Object.values(rememberFlags)) f.reset();
      setQueueStart('last');
      setFixedVolume(0.5);
    },
  },
  {
    id: 'autoplay',
    cat: 'playback',
    text: ['queueAutoplay', 'queueAutoplayDesc'],
    flag: autoplaySimilar,
  },
  {
    id: 'audio-quality',
    cat: 'playback',
    text: ['audioQuality', 'audioQualityDesc'],
    options: [
      'audioQualityMetered',
      'audioQualityMeteredDesc',
      'audioQualityFile',
      'audioQualityFileDesc',
    ],
    reset: resetQuality,
  },
  {
    id: 'crossfade',
    cat: 'playback',
    options: ['crossfadeDuration', 'automix', 'automixDesc'],
    reset: () => {
      saveCrossfadeSeconds(6);
      automix.reset();
    },
  },
  {
    id: 'gapless',
    cat: 'playback',
    text: ['gaplessAlbums', 'gaplessAlbumsDesc'],
    flag: gaplessAlbums,
  },
  {
    id: 'skip-silence',
    cat: 'playback',
    text: ['skipSilence', 'skipSilenceDesc'],
    flag: skipSilence,
    engine: true,
  },
  {
    id: 'trim-tails',
    cat: 'playback',
    text: ['trimTails', 'trimTailsDesc'],
    flag: trimTails,
    engine: true,
  },
  {
    id: 'fade-on-pause',
    cat: 'playback',
    options: ['fadePauseMs'],
    reset: () => setFadePauseMs(280),
  },
  { id: 'smooth-volume', cat: 'playback' },
  { id: 'auto-pause-blur', cat: 'playback' },
  { id: 'keep-awake', cat: 'playback', text: ['keepAwake', 'keepAwakeDesc'], flag: keepAwake },

  {
    id: 'audio-output',
    cat: 'sound',
    text: ['audioOutput', 'audioOutputDesc'],
    options: ['audioPauseOnLoss', 'audioPauseOnLossDesc', 'audioExclusive', 'audioExclusiveDesc'],
    engine: true,
    reset: resetAudioOutput,
  },
  {
    id: 'loudness-normalization',
    cat: 'sound',
    options: ['normLevel', 'normQuiet', 'normNormal', 'normLoud'],
    reset: () => setNormLevel('normal'),
  },
  {
    id: 'night-mode',
    cat: 'sound',
    text: ['nightMode', 'nightModeDesc'],
    flag: nightMode,
    engine: true,
  },
  {
    id: 'mono-audio',
    cat: 'sound',
    text: ['monoAudio', 'monoAudioDesc'],
    flag: monoAudio,
    engine: true,
  },
  {
    id: 'balance',
    cat: 'sound',
    text: ['balance', 'balanceDesc'],
    engine: true,
    reset: () => setBalance(0),
  },
  {
    id: 'equalizer',
    cat: 'sound',
    options: ['eqPreset', 'eqBass', 'eqBassDesc', 'peqTitle', 'peqDesc'],
    reset: () => {
      setPeq(null);
      setEqBands([...EQ_PRESETS.flat], 'flat', 0);
    },
  },

  { id: 'skip-disliked', cat: 'filters' },
  { id: 'hide-explicit', cat: 'filters' },
  { id: 'restricted-mode', cat: 'filters' },
  { id: 'block-artists', cat: 'filters' },
  { id: 'skip-ai-music', cat: 'filters', options: ['aiListNote'] },
  { id: 'sponsorblock', cat: 'filters' },
  { id: 'age-bypass', cat: 'filters', text: ['ageBypass', 'ageBypassDesc'], flag: ageBypass },
  { id: 'hidden-tracks', cat: 'filters', text: ['hiddenTracks'] },
  { id: 'hidden-shelves', cat: 'filters', text: ['hiddenShelves'] },

  {
    id: 'lyrics-sources',
    cat: 'lyrics',
    text: ['lyricsSources', 'lyricsSourcesDesc'],
    options: ['lyricsUpgrade', 'lyricsUpgradeDesc'],
    reset: () => {
      setLyricsPrefs(null);
      lyricsUpgrade.reset();
    },
  },
  { id: 'smart-lyrics', cat: 'lyrics' },
  {
    id: 'lyrics-translate',
    cat: 'lyrics',
    text: ['lyricsTranslate', 'lyricsTranslateDesc'],
    flag: translateLyrics,
  },
  {
    id: 'lyrics-romanize',
    cat: 'lyrics',
    text: ['lyricsRomanize', 'lyricsRomanizeDesc'],
    flag: romanizeLyrics,
  },
  {
    id: 'lyrics-furigana',
    cat: 'lyrics',
    text: ['lyricsFurigana', 'lyricsFuriganaDesc'],
    flag: furiganaLyrics,
  },
  {
    id: 'light-lyrics',
    cat: 'lyrics',
    text: ['lightLyrics', 'lightLyricsDesc'],
    flag: lightLyrics,
  },
  {
    id: 'lyrics-offset',
    cat: 'lyrics',
    text: ['lyricsSyncOffset', 'lyricsSyncOffsetDesc'],
    reset: () => setLyricsSyncOffset(0),
  },
  {
    id: 'lyrics-overlay',
    cat: 'lyrics',
    options: [
      'highContrastLyrics',
      'highContrastLyricsDesc',
      'overlayFontSize',
      'overlayPosition',
      'overlayOpacity',
      'overlayHideMeta',
    ],
    reset: resetOverlaySettings,
  },
  { id: 'second-screen-lyrics', cat: 'lyrics', options: ['secondScreenHideMeta'] },
  {
    id: 'karaoke',
    cat: 'lyrics',
    text: ['settingKaraoke', 'settingKaraokeDesc'],
    options: ['karaokeHow', 'karaokeModel', 'karaokeGpu', 'karaokeLimit', 'karaokeRemove'],
    engine: true,
  },

  { id: 'language', cat: 'look', text: ['language', 'languageDesc'] },
  { id: 'region', cat: 'look', text: ['region', 'regionDesc'], reset: resetRegion },
  {
    id: 'start-page',
    cat: 'look',
    text: ['startPage', 'startPageDesc'],
    reset: () => saveStartPage('auto'),
  },
  { id: 'theme', cat: 'look', text: ['theme', 'themeDesc'], reset: () => setTheme('dark') },
  {
    id: 'skin',
    cat: 'look',
    text: ['skin', 'skinDesc'],
    options: ['skinContrast'],
    reset: () => setSkin('zenith'),
  },
  {
    id: 'colors',
    cat: 'look',
    text: ['colors', 'colorsDesc'],
    options: [
      'colorSource',
      'colorSourceDesc',
      'colorSourceOwn',
      'colorSourceCover',
      'colorSourceSystem',
      'colorPrimary',
      'colorPrimaryDesc',
      'colorSecondary',
      'colorSecondaryDesc',
    ],
    reset: () => {
      setSource('own');
      setColor('primary', null);
      setColor('secondary', null);
    },
  },
  {
    id: 'window-glass',
    cat: 'look',
    text: ['glass', 'glassDesc'],
    reset: () => void setGlass('off'),
  },
  { id: 'font', cat: 'look', text: ['font', 'fontDesc'], reset: () => setFont('') },
  {
    id: 'zoom',
    cat: 'look',
    text: ['zoom', 'zoomDesc'],
    options: ['zoomIn', 'zoomOut'],
    reset: () => setZoom(1),
  },
  {
    id: 'app-icon',
    cat: 'look',
    text: ['appIcon', 'appIconDesc'],
    reset: () => setAppIcon(null),
  },
  { id: 'discover', cat: 'look' },
  { id: 'ambient-glow', cat: 'look' },
  { id: 'animated-cover', cat: 'look' },
  { id: 'music-video', cat: 'look' },
  { id: 'visualizer', cat: 'look' },
  { id: 'dislike-count', cat: 'look' },
  {
    id: 'wave-seek',
    cat: 'look',
    text: ['waveSeek', 'waveSeekDesc'],
    flag: waveSeek,
    engine: true,
  },
  {
    id: 'mini-player',
    cat: 'look',
    options: [
      'miniCard',
      'miniLyrics',
      'miniShowPlay',
      'miniShowSeek',
      'miniShowLike',
      'miniShowVolume',
    ],
    reset: () => {
      miniCard.reset();
      miniLyrics.reset();
      for (const f of Object.values(miniHidden)) f.reset();
    },
  },
  {
    id: 'panel-gap',
    cat: 'look',
    text: ['panelGap', 'panelGapDesc'],
    reset: () => setPanelGap(0),
  },
  {
    id: 'custom-css',
    cat: 'look',
    text: ['customCss', 'customCssDesc'],
    reset: () => setCustomCssOn(false),
  },

  { id: 'local-files', cat: 'library', text: ['localTitle', 'localDesc'], options: ['localAdd'] },
  {
    id: 'downloads',
    cat: 'library',
    text: ['settingDownloads', 'settingDownloadsDesc'],
    options: [
      'dlTags',
      'dlTagsDesc',
      'dlLyrics',
      'dlLiked',
      'dlMix',
      'dlMixDesc',
      'dlLimit',
      'dlExportFormat',
      'dlOpenFolder',
    ],
    reset: () => {
      downloadTags.reset();
      downloadLyrics.reset();
      autoLiked.reset();
      setMixSize(0);
      setDownloadLimitGb(0);
      setExportFormat('mp3');
    },
  },
  {
    id: 'play-history',
    cat: 'library',
    options: ['historyImport', 'historyImportDesc', 'historyClear'],
  },
  { id: 'playlist-manager', cat: 'library', text: ['pmOpen', 'settingPlaylistsDesc'] },
  { id: 'move-music', cat: 'library', text: ['moveTitle', 'moveSettingDesc'] },
  {
    id: 'backup',
    cat: 'library',
    text: ['backupTitle', 'backupDesc'],
    options: ['backupExport', 'backupImport'],
  },

  {
    id: 'keyboard-shortcuts',
    cat: 'shortcuts',
    options: Object.values(KEY_ACTIONS).map((a) => a.label),
    reset: resetKeyBindings,
  },
  {
    id: 'global-hotkeys',
    cat: 'shortcuts',
    options: ['hkHint'],
    reset: () => void saveHotkeyBindings(DEFAULT_HOTKEYS),
  },
  { id: 'media-session', cat: 'shortcuts' },
  { id: 'taskbar-buttons', cat: 'shortcuts' },

  {
    id: 'remote-control',
    cat: 'devices',
    options: ['remoteUrl', 'remotePairMode', 'remotePort', 'remotePin', 'relayRemote'],
    reset: () => {
      setRemotePort(REMOTE_DEFAULT_PORT);
      setRemotePairMode(true);
    },
  },
  {
    id: 'handoff',
    cat: 'devices',
    text: ['handoffTitle', 'handoffDesc'],
    options: ['handoffCopy', 'handoffJoin', 'relayServer', 'relayServerDesc'],
  },

  {
    id: 'autostart',
    cat: 'system',
    text: ['autostartTitle', 'autostartDesc'],
    options: ['autostartMinimized', 'autostartMinimizedDesc'],
    reset: resetAutostart,
  },
  { id: 'system-tray', cat: 'system' },
  { id: 'track-notify', cat: 'system' },
  {
    id: 'release-notify',
    cat: 'system',
    text: ['releaseNotify', 'releaseNotifyDesc'],
    flag: releaseNotify,
  },
  { id: 'window-title', cat: 'system' },
  { id: 'zenith-links', cat: 'system' },
  { id: 'updates', cat: 'system', text: ['checkUpdates'], options: ['appVersion'] },
  {
    id: 'auto-update',
    cat: 'system',
    text: ['autoUpdateTitle', 'autoUpdateDesc'],
    reset: () => setAutoInstall(true),
  },
  {
    id: 'beta-updates',
    cat: 'system',
    text: ['betaUpdates', 'betaUpdatesDesc'],
    flag: betaUpdates,
  },

  {
    id: 'local-api',
    cat: 'advanced',
    text: ['apiTitle', 'apiDesc'],
    options: ['apiHint', 'apiCopyMcp', 'apiCopyToken'],
    reset: disableLocalApi,
  },
  { id: 'webhook', cat: 'advanced', options: ['webhookUrl', 'webhookUrlDesc'] },
  {
    id: 'preload-next',
    cat: 'advanced',
    options: ['preloadDepth', 'preloadDepthDesc'],
    reset: () => setPreloadDepth(2),
  },
  {
    id: 'proxy',
    cat: 'advanced',
    text: ['proxyTitle', 'proxyDesc'],
    reset: turnOffProxy,
  },
  { id: 'logs', cat: 'advanced', text: ['logsTitle', 'logsDesc'], options: ['logsCopy'] },

  { id: 'releases', cat: 'about', text: ['downloadPage', 'aboutLegal'], options: ['openRelease'] },
  { id: 'report', cat: 'about', text: ['reportTitle', 'reportDesc'] },
  { id: 'replay-onboarding', cat: 'about', text: ['replayOnboarding', 'replayOnboardingDesc'] },
  {
    id: 'license',
    cat: 'about',
    text: ['licenseTitle', 'licenseDesc'],
    options: ['licenseView', 'licenseRead'],
  },
  { id: 'community', cat: 'about', text: ['communityTitle', 'communityDesc'] },
  { id: 'support', cat: 'about', text: ['supportApp', 'supportAppDesc'] },

  {
    id: 'duck-on-voice',
    cat: 'plugins',
    options: ['duckLevel', 'duckSensitivity'],
    reset: () => {
      setDuckLevel(0.2);
      setDuckSensitivity(0.04);
    },
  },
  { id: 'dualsense-pad', cat: 'plugins', options: ['dualSenseHint'] },
  { id: 'listening-room', cat: 'plugins', options: ['roomCreate', 'roomJoin'] },
  {
    id: 'user-plugins',
    cat: 'plugins',
    text: ['userPlugins', 'userPluginsDesc'],
    options: ['userPluginInstall'],
    engine: true,
  },
];

export const pluginOf = (id: string): ZenithPlugin | undefined =>
  ALL_PLUGINS.find((p) => p.id === id);

export function settingText(e: SettingEntry, lang: Language): { name: string; desc: string } {
  if (e.text) {
    const t = translations[lang];
    return { name: t[e.text[0]], desc: e.text[1] ? t[e.text[1]] : '' };
  }
  const p = pluginOf(e.id);
  return pluginText(lang, e.id, { name: p?.name ?? e.id, desc: p?.description ?? '' });
}

/** Wiersz, który teraz niczego by nie pokazał: lista do przywracania jest pusta albo brakuje konta. */
export const settingHidden = (
  e: SettingEntry,
  signedIn: boolean,
  hiddenShelves: Record<string, HiddenShelf>
): boolean =>
  (e.id === 'browser-session' && signedIn) ||
  ((e.id === 'playlist-manager' || e.id === 'music-taste') && !signedIn) ||
  (e.id === 'hidden-tracks' && !filtersSnapshot().hidden.length) ||
  (e.id === 'hidden-shelves' && !Object.keys(hiddenShelves).length);

const OS_NAMES = { windows: 'Windows', macos: 'macOS', linux: 'Linux' };

/** Powód, dla którego opcja tu nie działa; pusty tekst, gdy działa. */
export function settingUnavailable(e: SettingEntry, t: Strings): string {
  const p = e.text ? undefined : pluginOf(e.id);
  if (p && !pluginSupported(p)) {
    const systems = (p.platforms ?? []).map((os) => OS_NAMES[os]).join(', ');
    return t.settingOnlyOn.replace('{systems}', () => systems);
  }
  if (e.id === 'window-glass' && !onWindows())
    return t.settingOnlyOn.replace('{systems}', () => 'Windows 11');
  if (e.id === 'app-icon' && navigator.userAgent.includes('Mac OS'))
    return t.settingOnlyOn.replace('{systems}', () => 'Windows, Linux');
  if (e.id === 'release-notify' && !canNotify())
    return t.settingOnlyOn.replace('{systems}', () => 'Windows, Linux');
  if (e.engine && !isNativeAudio()) return t.settingNeedsEngine;
  if (e.id === 'keep-awake' && !keepAwakeSupported()) return t.settingNotHere;
  return '';
}

let index: Map<string, { title: SearchText; all: SearchText }> | null = null;

function buildIndex() {
  return new Map(
    SETTINGS.map((e) => {
      const title = LANGUAGES.flatMap(({ code }) => Object.values(settingText(e, code)));
      const options = LANGUAGES.flatMap(({ code }) =>
        (e.options ?? []).map((k) => translations[code][k])
      );
      return [e.id, { title: searchText(title), all: searchText([...title, ...options]) }];
    })
  );
}

let everyLanguage: Promise<void> | undefined;

/** Ustawienie da się znaleźć po nazwie w każdym języku, a te teksty są potrzebne dopiero przy szukaniu. */
export const loadSearchTexts = () =>
  (everyLanguage ??= Promise.all(LANGUAGES.map((l) => loadLanguage(l.code))).then(() => {
    index = null;
  }));

/** Trafienie w opcji rozwija wiersz, bo inaczej nie widać, czemu jest na liście. */
export function findSettings(query: string): Map<string, 'title' | 'options'> {
  const q = queryWords(query);
  const hits = new Map<string, 'title' | 'options'>();
  if (!q.length) return hits;
  index ??= buildIndex();
  for (const [id, text] of index) {
    if (textMatches(text.title, q)) hits.set(id, 'title');
    else if (textMatches(text.all, q)) hits.set(id, 'options');
  }
  return hits;
}
