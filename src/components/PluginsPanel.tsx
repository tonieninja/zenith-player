import { HeadphoneProfile } from './plugins/HeadphoneProfile';
import {
  lastfmErrorText,
  lastfmStatus,
  lastfmSetKeys,
  lastfmBeginAuth,
  lastfmFinishAuth,
  lastfmLogout,
  lastfmSetService,
  type LastfmStatus,
} from '../plugins/lastfm';
import {
  listenbrainzErrorText,
  listenbrainzLogout,
  listenbrainzSetToken,
  listenbrainzStatus,
  type ListenbrainzStatus,
} from '../plugins/listenbrainz';
import { useDeferredValue, useEffect, useRef, useState } from 'react';
import {
  X,
  ChevronDown,
  Play,
  SlidersHorizontal,
  Quote,
  Gamepad2,
  Share2,
  LayoutDashboard,
  Search,
} from 'lucide-react';
import { pluginManager, PLUGIN_CATEGORY_ORDER } from '../plugins';
import type { PluginCategory, ZenithPlugin } from '../plugins/types';
import { Select } from './ui/Select';
import { ModalOverlay } from './ui/ModalOverlay';
import { DownloadsSettings } from './plugins/DownloadsSettings';
import { HotkeySettings } from './plugins/HotkeySettings';
import { LinuxNote } from './plugins/LinuxNotes';
import { MiniPlayerSettings } from './plugins/MiniPlayerSettings';
import { RememberSettings } from './plugins/RememberSettings';
import { BlockArtistsSettings } from './plugins/BlockArtistsSettings';
import { aiListSize } from '../plugins/skipAiMusic';
import { DuckMeter } from './plugins/DuckMeter';
import { DiscordStatus } from './plugins/DiscordStatus';
import { DEFAULT_CLIENT_ID } from '../plugins/discordPresence';
import type { Track } from '../api/youtube';
import { getListenStats, resetListenStats } from '../plugins/statsTracker';
import { clearListeningHistory, getListeningHistory } from '../plugins/listeningHistory';
import { UserPlugins } from './UserPlugins';
import {
  getCrossfadeSeconds,
  saveCrossfadeSeconds,
  CROSSFADE_MIN_SECS,
  CROSSFADE_MAX_SECS,
  getGaplessAlbums,
  saveGaplessAlbums,
  getAutomix,
  saveAutomix,
  PLAN_CHANGED_EVENT,
} from '../plugins/crossfade';
import {
  getPlaybackPitch,
  getPlaybackReverb,
  getPlaybackSpeed,
  getSkipSilence,
  getTrimTails,
  saveSkipSilence,
  saveTrimTails,
  setPlaybackPitch,
  setPlaybackReverb,
  setPlaybackSpeed,
  PLAYBACK_PITCHES,
  PLAYBACK_REVERBS,
  PLAYBACK_SPEEDS,
  EFFECT_PRESETS,
  presetOf,
  type EffectPreset,
} from '../plugins/playbackSpeed';
import { isNativeAudio } from '../audio/engine';
import { RelayRemoteSetting } from './RelaySettings';
import { KaraokeSettings } from './plugins/KaraokeSettings';
import { setMprisRate } from '../plugins/mediaSession';
import {
  getOverlayFontSize,
  setOverlayFontSize,
  getOverlayAlign,
  setOverlayAlign,
  getOverlayOpacity,
  setOverlayOpacity,
  getOverlayHideMeta,
  setOverlayHideMeta,
  getSecondScreenHideMeta,
  setSecondScreenHideMeta,
  getLyricsSyncOffset,
  setLyricsSyncOffset,
  LYRICS_SYNC_OFFSET_MIN,
  LYRICS_SYNC_OFFSET_MAX,
  LYRICS_SYNC_OFFSET_STEP,
  type OverlayFontSize,
} from '../plugins/lyricsOverlay';
import { getPreloadDepth, setPreloadDepth } from '../plugins/preloadNext';
import { getFadePauseMs, setFadePauseMs } from '../plugins/fadeOnPause';
import { getWebhookUrl, setWebhookUrl } from '../plugins/webhook';
import { openUrl } from '@tauri-apps/plugin-opener';
import {
  EQ_LABELS,
  EQ_MAX_DB,
  EQ_MIN_DB,
  EQ_PRESETS,
  getEqBands,
  getEqBass,
  EQ_BASS_MAX_DB,
  EQ_PRESET_BASS,
  getEqPreset,
  setEqBands,
} from '../plugins/equalizer';
import {
  allowThroughFirewall,
  getFirewallStatus,
  type FirewallStatus,
} from '../plugins/remoteControl';
import {
  forgetRemoteDevices,
  getRemoteInfo,
  getRemotePairMode,
  getRemotePin,
  getRemotePort,
  restartRemote,
  setRemotePairMode,
  setRemotePin,
  setRemotePort,
  type RemoteInfo,
} from '../plugins/remoteControl';
import {
  getDuckLevel,
  setDuckLevel,
  getDuckSensitivity,
  setDuckSensitivity,
} from '../plugins/duckOnVoice';
import { isHighContrastLyrics, setHighContrastLyrics } from '../plugins/lyricsOverlay';
import {
  createRoom,
  joinRoom,
  leaveRoom,
  getRoomCode,
  refreshRoomPeerCount,
  roomPeerCount,
} from '../plugins/listeningRoom';
import { errorText, translations, Language, LANGUAGES, localeOf } from '../i18n';
import { pluginText } from '../i18n/plugins';
import { pluginQueryMatches } from '../utils/pluginSearch';
import type { PlayerAudio } from '../audio/engine';

interface PluginsPanelProps {
  lang: Language;
  pluginStates: Record<string, boolean>;
  togglePlugin: (id: string) => void;
  onClose: () => void;
  discordClientId: string;
  saveDiscordClientId: (v: string) => void;
  audio: PlayerAudio;
  // przy castowaniu lokalny silnik stoi na zerze, więc pozycję podaje okno
  getPosition?: () => number;
  onPlayTrack?: (track: Track, list: Track[]) => void;
  currentTrack?: Track | null;
  /** Same karty podanych wtyczek, bez okna i wyszukiwarki: wbudowane funkcje w ustawieniach. */
  only?: string[];
  /** Karta rozwinięta od razu po otwarciu, np. Pobrane z plakietki „Offline”. */
  openId?: string;
}

function PluginCard({
  enabled,
  name,
  description,
  onToggle,
  expanded,
  onExpand,
  settings,
  locked,
  t,
}: {
  locked?: boolean;
  enabled: boolean;
  name: string;
  description: string;
  onToggle: () => void;
  expanded: boolean;
  onExpand: () => void;
  settings?: React.ReactNode;
  t: (typeof translations)['en'];
}) {
  const cardRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!expanded) return;
    cardRef.current?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [expanded]);
  return (
    <div
      ref={cardRef}
      className={`plugin-card ${enabled ? 'enabled' : ''} ${expanded ? 'expanded' : ''}`}
    >
      <div className="plugin-card-header">
        <button
          className="plugin-card-expand"
          onClick={onExpand}
          aria-expanded={expanded}
          aria-label={name}
        >
          <ChevronDown size={18} className={`plugin-card-chevron ${expanded ? 'open' : ''}`} />
        </button>
        <div className="plugin-info" onClick={onExpand}>
          <span className="setting-label">{name}</span>
          <span className="plugin-desc">{description}</span>
        </div>
        {!locked && (
          <button
            role="switch"
            aria-checked={enabled}
            className={`plugin-toggle ${enabled ? 'on' : ''}`}
            data-testid={`plugin-toggle-${name}`}
            onClick={onToggle}
            aria-label={name}
          >
            <span className="plugin-toggle-knob" />
            <span className="plugin-toggle-tip" role="tooltip">
              {enabled ? t.pluginEnabled : t.pluginDisabled}
            </span>
          </button>
        )}
      </div>
      {expanded && settings && <div className="plugin-card-settings">{settings}</div>}
    </div>
  );
}

export function PluginsPanel({
  lang,
  pluginStates,
  togglePlugin,
  onClose,
  discordClientId,
  saveDiscordClientId,
  audio,
  getPosition,
  onPlayTrack,
  currentTrack,
  only,
  openId,
}: PluginsPanelProps) {
  const t = translations[lang];
  const [crossfadeSecs, setCrossfadeSecs] = useState(getCrossfadeSeconds);
  const [gapless, setGapless] = useState(getGaplessAlbums);
  const [automix, setAutomix] = useState(getAutomix);
  // zapisane wartości także przy wyłączonej wtyczce: po jej włączeniu zagra dokładnie to, co widać
  const [speedRate, setSpeedRate] = useState(() => getPlaybackSpeed(true));
  const [pitch, setPitch] = useState(() => getPlaybackPitch(true));
  const [reverb, setReverb] = useState(() => getPlaybackReverb(true));
  const [skipSilence, setSkipSilenceState] = useState(() => getSkipSilence(true));
  const [trimTails, setTrimTailsState] = useState(() => getTrimTails(true));
  const speedOn = Boolean(pluginStates['playback-speed']);
  const [overlayFont, setOverlayFont] = useState<OverlayFontSize>(getOverlayFontSize);
  const [overlayAlign, setOverlayAlignState] = useState(getOverlayAlign);
  const [overlayOpacity, setOverlayOpacityState] = useState(getOverlayOpacity);
  const [overlayHideMeta, setOverlayHideMetaState] = useState(getOverlayHideMeta);
  const [secondHideMeta, setSecondHideMetaState] = useState(getSecondScreenHideMeta);
  const [lyricsSyncOffset, setLyricsSyncOffsetState] = useState(getLyricsSyncOffset);
  const [expandedId, setExpandedId] = useState<string | null>(openId ?? null);
  const [query, setQuery] = useState('');
  const deferredQuery = useDeferredValue(query);
  const [preloadDepth, setPreloadDepthState] = useState(getPreloadDepth);
  const [fadeMs, setFadeMs] = useState(getFadePauseMs);
  const [webhookUrl, setWebhookUrlState] = useState(getWebhookUrl);
  const [duckLvl, setDuckLvl] = useState(getDuckLevel);
  const [duckSens, setDuckSens] = useState(getDuckSensitivity);
  const [hiContrast, setHiContrast] = useState(isHighContrastLyrics);
  const [roomCode, setRoomCode] = useState(getRoomCode);
  const [joinInput, setJoinInput] = useState('');
  const [roomBusy, setRoomBusy] = useState(false);
  const [roomError, setRoomError] = useState('');
  const [peers, setPeers] = useState(0);
  const [eqBands, setEqBandsState] = useState(getEqBands);
  const [eqPreset, setEqPresetState] = useState(getEqPreset);
  const [eqBass, setEqBassState] = useState(getEqBass);
  const [remoteInfo, setRemoteInfo] = useState<RemoteInfo | null>(null);
  const [fw, setFw] = useState<FirewallStatus | null>(null);
  const [fwBusy, setFwBusy] = useState(false);
  const [fwFailed, setFwFailed] = useState(false);
  const [lfm, setLfm] = useState<LastfmStatus | null>(null);
  const [lfmKey, setLfmKey] = useState('');
  const [lfmSecret, setLfmSecret] = useState('');
  const [lfmErr, setLfmErr] = useState('');
  const [lb, setLb] = useState<ListenbrainzStatus | null>(null);
  const [lbToken, setLbToken] = useState('');
  const [lbApi, setLbApi] = useState('');
  const [lbErr, setLbErr] = useState('');
  useEffect(() => {
    lastfmStatus().then(setLfm, () => setLfm(null));
    listenbrainzStatus().then(setLb, () => setLb(null));
  }, []);
  const lbRun = (p: Promise<ListenbrainzStatus>) =>
    p
      .then((st) => {
        setLb(st);
        setLbErr('');
        setLbToken('');
      })
      .catch((e) => setLbErr(listenbrainzErrorText(String(e), t)));
  const lfmRun = (p: Promise<LastfmStatus>) =>
    p
      .then((st) => {
        setLfm(st);
        setLfmErr('');
      })
      .catch((e) => setLfmErr(lastfmErrorText(String(e), t)));
  const [remotePort, setRemotePortState] = useState(() => String(getRemotePort()));
  const [remotePin, setRemotePinState] = useState(getRemotePin);
  const [remoteErr, setRemoteErr] = useState('');
  const [remotePair, setRemotePairState] = useState(getRemotePairMode);
  const [listenStats, setListenStats] = useState(getListenStats);
  const [history, setHistory] = useState(getListeningHistory);

  useEffect(() => {
    if (expandedId === 'stats-tracker') setListenStats(getListenStats());
    if (expandedId === 'stats-tracker' || expandedId === 'listening-history')
      setHistory(getListeningHistory());
  }, [expandedId]);

  useEffect(() => {
    if (!roomCode) return;
    const tick = () => {
      void refreshRoomPeerCount().then((n) => setPeers(n));
    };
    tick();
    const iv = window.setInterval(tick, 8000);
    return () => window.clearInterval(iv);
  }, [roomCode]);

  const remoteOn = Boolean(pluginStates['remote-control']);
  useEffect(() => {
    if (expandedId !== 'remote-control' || !remoteOn) {
      setRemoteInfo(null);
      return;
    }
    const tick = () => void getRemoteInfo().then((i) => setRemoteInfo(i));
    void getFirewallStatus().then(setFw);
    const first = window.setTimeout(tick, 300);
    const iv = window.setInterval(tick, 3000);
    return () => {
      window.clearTimeout(first);
      window.clearInterval(iv);
    };
  }, [expandedId, remoteOn]);

  const applyRemoteConfig = () => {
    const n = Number(remotePort);
    if (!Number.isInteger(n) || n < 1024 || n > 65535) {
      setRemotePortState(String(getRemotePort()));
      return;
    }
    const changed = n !== getRemotePort() || remotePin.trim() !== getRemotePin();
    setRemotePort(n);
    setRemotePin(remotePin);
    if (!changed || !remoteOn) return;
    setRemoteErr('');
    restartRemote()
      .then((i) => i && setRemoteInfo(i))
      .catch((e) => setRemoteErr(`${t.remoteError}: ${errorText(t, e)}`));
  };

  const renderSettings = (id: string) => {
    switch (id) {
      case 'crossfade':
        return (
          <>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.crossfadeDuration}</span>
                <span className="plugin-desc">{t.crossfadeDurationDesc}</span>
              </div>
              <div className="crossfade-secs-control">
                <input
                  type="range"
                  min={CROSSFADE_MIN_SECS}
                  max={CROSSFADE_MAX_SECS}
                  step={1}
                  value={crossfadeSecs}
                  onChange={(e) => {
                    const s = Number(e.target.value);
                    setCrossfadeSecs(s);
                    saveCrossfadeSeconds(s);
                  }}
                />
                <span className="crossfade-secs-value">{crossfadeSecs}s</span>
              </div>
            </div>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.gaplessAlbums}</span>
                <span className="plugin-desc">{t.gaplessAlbumsDesc}</span>
              </div>
              <button
                role="switch"
                aria-checked={gapless}
                aria-label={t.gaplessAlbums}
                type="button"
                data-testid="gapless-toggle"
                className={`plugin-toggle ${gapless ? 'on' : ''}`}
                onClick={() => {
                  const next = !gapless;
                  setGapless(next);
                  saveGaplessAlbums(next);
                  window.dispatchEvent(new Event(PLAN_CHANGED_EVENT));
                }}
              >
                <span className="plugin-toggle-knob" />
              </button>
            </div>
            {isNativeAudio() && (
              <div className="plugin-setting-row">
                <div className="plugin-setting-label">
                  <span>{t.automix}</span>
                  <span className="plugin-desc">{t.automixDesc}</span>
                </div>
                <button
                  role="switch"
                  aria-checked={automix}
                  aria-label={t.automix}
                  type="button"
                  className={`plugin-toggle ${automix ? 'on' : ''}`}
                  onClick={() => {
                    const next = !automix;
                    setAutomix(next);
                    saveAutomix(next);
                    window.dispatchEvent(new Event(PLAN_CHANGED_EVENT));
                  }}
                >
                  <span className="plugin-toggle-knob" />
                </button>
              </div>
            )}
          </>
        );
      case 'karaoke':
        return <KaraokeSettings t={t} />;
      case 'offline-downloads':
        return <DownloadsSettings t={t} currentTrack={currentTrack} onPlayTrack={onPlayTrack} />;
      case 'global-hotkeys':
        return <HotkeySettings t={t} />;
      case 'mini-player':
        return <MiniPlayerSettings t={t} />;
      case 'block-artists':
        return <BlockArtistsSettings t={t} currentTrack={currentTrack} />;
      case 'skip-ai-music': {
        const n = aiListSize();
        const link = (href: string, label: string) => (
          <a
            href={href}
            onClick={(e) => {
              e.preventDefault();
              void openUrl(href);
            }}
          >
            {label}
          </a>
        );
        return (
          <div className="plugin-setting-label">
            <span>{n ? t.aiListCount.replace('{n}', String(n)) : t.aiListPending}</span>
            <span className="plugin-desc">{t.aiListNote}</span>
            <span className="plugin-desc">
              {t.aiListCredit} {link('https://souloverai.com', 'Soul Over AI')} (CC BY 4.0){' '}
              {t.aiListAnd}{' '}
              {link('https://github.com/CennoxX/spotify-ai-blocker', 'Spotify AI Blocker')}{' '}
              (CennoxX, MIT), {t.aiListVia} {link('https://ailist.flow-tube.org', 'Flow AI list')}.
            </span>
          </div>
        );
      }
      case 'playback-speed': {
        const applySpeed = (r: number) => {
          setSpeedRate(r);
          setPlaybackSpeed(r);
          // przy wyłączonej wtyczce zmiana tylko się zapisuje, a dźwięk zostaje bez efektów
          if (!speedOn) return;
          audio.playbackRate = r;
          setMprisRate(r, getPosition?.() ?? (audio.currentTime || 0));
        };
        const applyPitch = (p: number) => {
          setPitch(p);
          setPlaybackPitch(p);
          if (speedOn) audio.setPitch(p);
        };
        const applyReverb = (w: number) => {
          setReverb(w);
          setPlaybackReverb(w);
          if (speedOn) audio.setReverb(w);
        };
        const preset = presetOf(speedRate, pitch, reverb);
        const presetLabel: Record<EffectPreset | 'custom', string> = {
          custom: t.presetCustom,
          normal: t.presetNormal,
          slowed: t.presetSlowed,
          nightcore: t.presetNightcore,
        };
        return (
          <>
            {isNativeAudio() && (
              <div className="plugin-setting-row">
                <div className="plugin-setting-label">
                  <span>{t.effectPreset}</span>
                  <span className="plugin-desc">{t.effectPresetDesc}</span>
                </div>
                <Select<EffectPreset | 'custom'>
                  value={preset}
                  ariaLabel={t.effectPreset}
                  options={(['normal', 'slowed', 'nightcore'] as const)
                    .map((k): EffectPreset | 'custom' => k)
                    .concat(preset === 'custom' ? ['custom'] : [])
                    .map((k) => ({ value: k, label: presetLabel[k] }))}
                  onChange={(k) => {
                    if (k === 'custom') return;
                    const p = EFFECT_PRESETS[k];
                    applySpeed(p.speed);
                    applyPitch(p.pitch);
                    applyReverb(p.reverb);
                  }}
                />
              </div>
            )}
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.playbackSpeed}</span>
                <span className="plugin-desc">{t.playbackSpeedDesc}</span>
              </div>
              <Select
                value={speedRate}
                ariaLabel={t.playbackSpeed}
                options={PLAYBACK_SPEEDS.map((r) => ({ value: r as number, label: `${r}×` }))}
                onChange={applySpeed}
              />
            </div>
            {isNativeAudio() && (
              <div className="plugin-setting-row">
                <div className="plugin-setting-label">
                  <span>{t.playbackPitch}</span>
                  <span className="plugin-desc">{t.playbackPitchDesc}</span>
                </div>
                <Select
                  value={pitch}
                  ariaLabel={t.playbackPitch}
                  options={PLAYBACK_PITCHES.map((p) => ({
                    value: p as number,
                    label: p > 0 ? `+${p}` : p < 0 ? `−${-p}` : '0',
                  }))}
                  onChange={applyPitch}
                />
              </div>
            )}
            {isNativeAudio() && (
              <div className="plugin-setting-row">
                <div className="plugin-setting-label">
                  <span>{t.reverb}</span>
                  <span className="plugin-desc">{t.reverbDesc}</span>
                </div>
                <Select
                  value={reverb}
                  ariaLabel={t.reverb}
                  options={PLAYBACK_REVERBS.map((w, i) => ({
                    value: w as number,
                    label: [t.reverbOff, t.reverbLight, t.reverbMedium, t.reverbStrong][i],
                  }))}
                  onChange={applyReverb}
                />
              </div>
            )}
            {isNativeAudio() && (
              <div className="plugin-setting-row">
                <div className="plugin-setting-label">
                  <span>{t.skipSilence}</span>
                  <span className="plugin-desc">{t.skipSilenceDesc}</span>
                </div>
                <button
                  role="switch"
                  aria-checked={skipSilence}
                  aria-label={t.skipSilence}
                  type="button"
                  className={`plugin-toggle ${skipSilence ? 'on' : ''}`}
                  onClick={() => {
                    const next = !skipSilence;
                    setSkipSilenceState(next);
                    saveSkipSilence(next);
                    if (speedOn) audio.setSkipSilence(next);
                  }}
                >
                  <span className="plugin-toggle-knob" />
                </button>
              </div>
            )}
            {isNativeAudio() && (
              <div className="plugin-setting-row">
                <div className="plugin-setting-label">
                  <span>{t.trimTails}</span>
                  <span className="plugin-desc">{t.trimTailsDesc}</span>
                </div>
                <button
                  role="switch"
                  aria-checked={trimTails}
                  aria-label={t.trimTails}
                  type="button"
                  className={`plugin-toggle ${trimTails ? 'on' : ''}`}
                  onClick={() => {
                    const next = !trimTails;
                    setTrimTailsState(next);
                    saveTrimTails(next);
                    if (speedOn) audio.setTrimTails(next);
                  }}
                >
                  <span className="plugin-toggle-knob" />
                </button>
              </div>
            )}
          </>
        );
      }
      case 'discord-rpc':
        return (
          <div className="plugin-setting-row">
            <div className="plugin-setting-label">
              <span>{t.discordAppId}</span>
              <span className="plugin-desc">{t.discordAppIdDesc}</span>
              <DiscordStatus
                connected={t.discordConnected}
                waiting={t.discordWaiting}
                noDiscord={t.discordNoApp}
                badId={t.discordBadId}
                rejected={t.discordRejected}
              />
            </div>
            <input
              className="settings-text-input"
              type="text"
              inputMode="numeric"
              placeholder={DEFAULT_CLIENT_ID}
              value={discordClientId}
              onChange={(e) => saveDiscordClientId(e.target.value)}
              spellCheck={false}
            />
          </div>
        );
      case 'lyrics-overlay':
        return (
          <>
            <LinuxNote t={t} about="noPin" />
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.highContrastLyrics}</span>
                <span className="plugin-desc">{t.highContrastLyricsDesc}</span>
              </div>
              <button
                role="switch"
                aria-checked={hiContrast}
                aria-label={t.highContrastLyrics}
                className={`plugin-toggle ${hiContrast ? 'on' : ''}`}
                onClick={() => {
                  const next = !hiContrast;
                  setHiContrast(next);
                  setHighContrastLyrics(next);
                }}
              >
                <span className="plugin-toggle-knob" />
              </button>
            </div>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.overlayFontSize}</span>
                <span className="plugin-desc">{t.overlayFontSizeDesc}</span>
              </div>
              <Select<OverlayFontSize>
                value={overlayFont}
                ariaLabel={t.overlayFontSize}
                options={[
                  { value: 'auto', label: t.overlaySizeAuto },
                  { value: 'sm', label: t.overlaySizeSm },
                  { value: 'md', label: t.overlaySizeMd },
                  { value: 'lg', label: t.overlaySizeLg },
                  { value: 'xl', label: t.overlaySizeXl },
                ]}
                onChange={(v) => {
                  setOverlayFont(v);
                  setOverlayFontSize(v);
                }}
              />
            </div>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.overlayPosition}</span>
                <span className="plugin-desc">{t.overlayPositionDesc}</span>
              </div>
              <Select<'bottom' | 'top' | 'center'>
                value={overlayAlign}
                ariaLabel={t.overlayPosition}
                options={[
                  { value: 'bottom', label: t.overlayPosBottom },
                  { value: 'center', label: t.overlayPosCenter },
                  { value: 'top', label: t.overlayPosTop },
                ]}
                onChange={(v) => {
                  setOverlayAlignState(v);
                  setOverlayAlign(v);
                }}
              />
            </div>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.overlayOpacity}</span>
                <span className="plugin-desc">{t.overlayOpacityDesc}</span>
              </div>
              <div className="crossfade-secs-control">
                <input
                  type="range"
                  min={0.45}
                  max={0.95}
                  step={0.01}
                  value={overlayOpacity}
                  onChange={(e) => {
                    const v = Number(e.target.value);
                    setOverlayOpacityState(v);
                    setOverlayOpacity(v);
                  }}
                />
                <span className="crossfade-secs-value">{Math.round(overlayOpacity * 100)}%</span>
              </div>
            </div>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.overlayHideMeta}</span>
                <span className="plugin-desc">{t.overlayHideMetaDesc}</span>
              </div>
              <button
                role="switch"
                aria-checked={overlayHideMeta}
                aria-label={t.overlayHideMeta}
                type="button"
                className={`plugin-toggle ${overlayHideMeta ? 'on' : ''}`}
                onClick={() => {
                  const next = !overlayHideMeta;
                  setOverlayHideMetaState(next);
                  setOverlayHideMeta(next);
                }}
                aria-pressed={overlayHideMeta}
              >
                <span className="plugin-toggle-knob" />
              </button>
            </div>
            <div className="plugin-setting-row plugin-setting-row--stacked">
              <div className="plugin-setting-label">
                <span>{t.lyricsSyncOffset}</span>
                <span className="plugin-desc">{t.lyricsSyncOffsetDesc}</span>
              </div>
              <div className="crossfade-secs-control">
                <input
                  type="range"
                  min={LYRICS_SYNC_OFFSET_MIN}
                  max={LYRICS_SYNC_OFFSET_MAX}
                  step={LYRICS_SYNC_OFFSET_STEP}
                  value={lyricsSyncOffset}
                  onChange={(e) => {
                    const v = Number(e.target.value);
                    setLyricsSyncOffsetState(v);
                    setLyricsSyncOffset(v);
                  }}
                />
                <span className="crossfade-secs-value">
                  {lyricsSyncOffset > 0 ? '+' : ''}
                  {lyricsSyncOffset} ms
                </span>
              </div>
            </div>
          </>
        );
      case 'second-screen-lyrics':
        return (
          <div className="plugin-setting-row">
            <div className="plugin-setting-label">
              <span>{t.secondScreenHideMeta}</span>
              <span className="plugin-desc">{t.secondScreenHideMetaDesc}</span>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={secondHideMeta}
              aria-label={t.secondScreenHideMeta}
              className={`plugin-toggle ${secondHideMeta ? 'on' : ''}`}
              onClick={() => {
                const next = !secondHideMeta;
                setSecondHideMetaState(next);
                setSecondScreenHideMeta(next);
              }}
            >
              <span className="plugin-toggle-knob" />
            </button>
          </div>
        );
      case 'preload-next':
        return (
          <div className="plugin-setting-row">
            <div className="plugin-setting-label">
              <span>{t.preloadDepth}</span>
              <span className="plugin-desc">{t.preloadDepthDesc}</span>
            </div>
            <Select
              value={preloadDepth}
              ariaLabel={t.preloadDepth}
              options={[1, 2, 3].map((n) => ({ value: n, label: String(n) }))}
              onChange={(n) => {
                setPreloadDepthState(n);
                setPreloadDepth(n);
              }}
            />
          </div>
        );
      case 'remember-session':
        return <RememberSettings t={t} />;
      case 'fade-on-pause':
        return (
          <div className="plugin-setting-row">
            <div className="plugin-setting-label">
              <span>{t.fadePauseMs}</span>
              <span className="plugin-desc">{t.fadePauseDesc}</span>
            </div>
            <div className="crossfade-secs-control">
              <input
                type="range"
                min={0}
                max={600}
                step={20}
                value={fadeMs}
                onChange={(e) => {
                  const v = Number(e.target.value);
                  setFadeMs(v);
                  setFadePauseMs(v);
                }}
              />
              <span className="crossfade-secs-value">{fadeMs}ms</span>
            </div>
          </div>
        );
      case 'webhook':
        return (
          <div className="plugin-setting-row">
            <div className="plugin-setting-label">
              <span>{t.webhookUrl}</span>
              <span className="plugin-desc">{t.webhookUrlDesc}</span>
            </div>
            <input
              className="settings-text-input"
              type="url"
              placeholder="https://discord.com/api/webhooks/..."
              value={webhookUrl}
              onChange={(e) => {
                setWebhookUrlState(e.target.value);
                setWebhookUrl(e.target.value);
              }}
              spellCheck={false}
            />
          </div>
        );
      case 'equalizer':
        return (
          <>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.eqPreset}</span>
              </div>
              <Select
                value={eqPreset}
                ariaLabel={t.eqPreset}
                options={[
                  ...Object.keys(EQ_PRESETS).map((k) => ({
                    value: k,
                    label: (t as unknown as Record<string, string>)[`eqP_${k}`] ?? k,
                  })),
                  ...(eqPreset === 'custom' ? [{ value: 'custom', label: t.eqCustom }] : []),
                ]}
                onChange={(k) => {
                  const b = EQ_PRESETS[k];
                  if (!b) return;
                  const bass = EQ_PRESET_BASS[k] ?? 0;
                  setEqPresetState(k);
                  setEqBandsState([...b]);
                  setEqBassState(bass);
                  setEqBands([...b], k, bass);
                }}
              />
            </div>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.eqBass}</span>
                <span className="plugin-desc">{t.eqBassDesc}</span>
              </div>
              <div className="crossfade-secs-control">
                <input
                  type="range"
                  min={0}
                  max={EQ_BASS_MAX_DB}
                  step={1}
                  value={eqBass}
                  aria-label={t.eqBass}
                  onChange={(e) => {
                    const v = Number(e.target.value);
                    setEqBassState(v);
                    setEqPresetState('custom');
                    setEqBands(eqBands, 'custom', v);
                  }}
                />
                <span className="crossfade-secs-value">
                  {eqBass > 0 ? `+${eqBass}` : eqBass} dB
                </span>
              </div>
            </div>
            {/* pionowe suwaki obok siebie, żeby krzywą korektora było widać naraz */}
            <div className="eq-bands">
              {eqBands.map((g, i) => (
                <label className="eq-band" key={EQ_LABELS[i]}>
                  <span className="eq-band-db">{g > 0 ? `+${g}` : g}</span>
                  <span className="eq-band-slot">
                    <input
                      type="range"
                      min={EQ_MIN_DB}
                      max={EQ_MAX_DB}
                      step={1}
                      value={g}
                      aria-label={`${EQ_LABELS[i]} Hz`}
                      aria-valuetext={`${g > 0 ? `+${g}` : g} dB`}
                      onChange={(e) => {
                        const next = [...eqBands];
                        next[i] = Number(e.target.value);
                        setEqBandsState(next);
                        setEqPresetState('custom');
                        setEqBands(next, 'custom');
                      }}
                    />
                  </span>
                  <span className="eq-band-hz">{EQ_LABELS[i]}</span>
                </label>
              ))}
            </div>
            <HeadphoneProfile lang={lang} />
          </>
        );
      case 'loudness-normalization':
        return <p className="plugin-desc">{t.loudnessHint}</p>;
      case 'lastfm-scrobbler':
        return (
          <>
            {lfm?.user ? (
              <div className="plugin-setting-row">
                <div className="plugin-setting-label">
                  <span>
                    {t.lastfmConnectedAs.replace('{user}', () => lfm.user ?? '')}
                    {lfm.service === 'librefm' ? ' · Libre.fm' : ''}
                  </span>
                </div>
                <button className="np-cancel-btn" onClick={() => lfmRun(lastfmLogout())}>
                  {t.lastfmDisconnect}
                </button>
              </div>
            ) : (
              <div className="plugin-setting-row">
                <div className="plugin-setting-label">
                  <span>{t.lfmService}</span>
                </div>
                <Select<LastfmStatus['service']>
                  value={lfm?.service ?? 'lastfm'}
                  ariaLabel={t.lfmService}
                  options={[
                    { value: 'lastfm', label: 'Last.fm' },
                    { value: 'librefm', label: 'Libre.fm' },
                  ]}
                  onChange={(v) => {
                    if (v !== (lfm?.service ?? 'lastfm')) lfmRun(lastfmSetService(v));
                  }}
                />
              </div>
            )}
            {lfm?.user ? null : !lfm?.configured ? (
              <>
                <p className="plugin-desc">
                  {t.lastfmKeysHint}{' '}
                  <a
                    href="#"
                    onClick={(e) => {
                      e.preventDefault();
                      void openUrl('https://www.last.fm/api/account/create');
                    }}
                  >
                    last.fm/api/account/create
                  </a>
                </p>
                <div className="plugin-setting-row">
                  <div className="plugin-setting-label">
                    <span>{t.lfmApiKey}</span>
                  </div>
                  <input
                    className="settings-text-input"
                    value={lfmKey}
                    aria-label={t.lfmApiKey}
                    onChange={(e) => setLfmKey(e.target.value)}
                    spellCheck={false}
                  />
                </div>
                <div className="plugin-setting-row">
                  <div className="plugin-setting-label">
                    <span>{t.lfmSecret}</span>
                  </div>
                  <input
                    className="settings-text-input"
                    type="password"
                    value={lfmSecret}
                    aria-label={t.lfmSecret}
                    onChange={(e) => setLfmSecret(e.target.value)}
                    spellCheck={false}
                  />
                </div>
                <div className="plugin-setting-row">
                  <span />
                  <button
                    className="np-cancel-btn"
                    onClick={() => lfmRun(lastfmSetKeys(lfmKey, lfmSecret))}
                  >
                    {t.lastfmSave}
                  </button>
                </div>
              </>
            ) : (
              <div className="plugin-setting-row">
                <div className="plugin-setting-label">
                  <span>
                    {(lfm.pending ? t.lastfmFinishHint : t.lastfmConnectHint).replace(
                      '{service}',
                      () => (lfm.service === 'librefm' ? 'Libre.fm' : 'Last.fm')
                    )}
                  </span>
                </div>
                {lfm.pending ? (
                  <button className="np-cancel-btn" onClick={() => lfmRun(lastfmFinishAuth())}>
                    {t.lastfmFinish}
                  </button>
                ) : (
                  <button
                    className="np-cancel-btn"
                    onClick={() =>
                      lfmRun(
                        lastfmBeginAuth().then((url) =>
                          openUrl(url).then(lastfmStatus, lastfmStatus)
                        )
                      )
                    }
                  >
                    {t.lastfmConnect}
                  </button>
                )}
              </div>
            )}
            {lfmErr && <p className="plugin-desc">{lfmErr}</p>}
          </>
        );
      case 'listenbrainz-scrobbler':
        return (
          <>
            {lb?.user != null ? (
              <div className="plugin-setting-row">
                <div className="plugin-setting-label">
                  <span>
                    {lb.user
                      ? t.lbConnectedAs.replace('{user}', () => lb.user ?? '')
                      : t.lbConnectedTo.replace('{server}', () => lb.server ?? '')}
                  </span>
                  {lb.user && lb.server && <span className="plugin-desc">{lb.server}</span>}
                </div>
                <button className="np-cancel-btn" onClick={() => lbRun(listenbrainzLogout())}>
                  {t.lastfmDisconnect}
                </button>
              </div>
            ) : (
              <>
                <p className="plugin-desc">
                  {t.lbTokenHint}{' '}
                  <a
                    href="#"
                    onClick={(e) => {
                      e.preventDefault();
                      void openUrl('https://listenbrainz.org/settings/');
                    }}
                  >
                    listenbrainz.org/settings
                  </a>
                </p>
                <div className="plugin-setting-row">
                  <div className="plugin-setting-label">
                    <span>{t.lbToken}</span>
                  </div>
                  <input
                    className="settings-text-input"
                    type="password"
                    value={lbToken}
                    aria-label={t.lbToken}
                    onChange={(e) => setLbToken(e.target.value)}
                    spellCheck={false}
                  />
                </div>
                <div className="plugin-setting-row">
                  <div className="plugin-setting-label">
                    <span>{t.lbServer}</span>
                    <span className="plugin-desc">{t.lbServerHint}</span>
                  </div>
                  <input
                    className="settings-text-input"
                    value={lbApi}
                    placeholder="https://api.listenbrainz.org/1"
                    aria-label={t.lbServer}
                    onChange={(e) => setLbApi(e.target.value)}
                    spellCheck={false}
                  />
                </div>
                <div className="plugin-setting-row">
                  <span />
                  <button
                    className="np-cancel-btn"
                    disabled={!lbToken.trim()}
                    onClick={() => lbRun(listenbrainzSetToken(lbToken, lbApi))}
                  >
                    {t.lastfmSave}
                  </button>
                </div>
              </>
            )}
            {lbErr && <p className="plugin-desc">{lbErr}</p>}
          </>
        );
      case 'remote-control':
        return (
          <>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.remoteUrl}</span>
                <span className="plugin-desc">{t.remoteUrlDesc}</span>
              </div>
              {remoteOn && remoteInfo?.url ? (
                <span
                  className="remote-url"
                  style={{
                    userSelect: 'text',
                    WebkitUserSelect: 'text',
                    fontWeight: 600,
                    textAlign: 'right',
                  }}
                >
                  {remoteInfo.url}
                  {remoteInfo.mdnsUrl && (
                    <span className="plugin-desc" style={{ display: 'block', fontWeight: 400 }}>
                      {remoteInfo.mdnsUrl}
                    </span>
                  )}
                </span>
              ) : (
                <span className="plugin-desc">{remoteOn ? t.remoteStarting : '-'}</span>
              )}
            </div>
            {remoteOn && fw?.windows && !fw.ruleOk && (
              <div className="remote-fw-warn" role="alert" data-testid="remote-fw-warn">
                <span>
                  {fwFailed
                    ? t.remoteFwFailed
                    : fw.publicNetwork
                      ? t.remoteFwPublic
                      : fw.blocked
                        ? t.remoteFwBlocked
                        : t.remoteFwMissing}
                </span>
                <button
                  type="button"
                  className="np-cancel-btn"
                  disabled={fwBusy}
                  onClick={async () => {
                    setFwBusy(true);
                    const ok = await allowThroughFirewall(fw.publicNetwork);
                    setFwBusy(false);
                    setFwFailed(!ok);
                    setFw(await getFirewallStatus());
                    if (!ok) setFw((f) => (f ? { ...f, ruleOk: false } : f));
                  }}
                >
                  {fwBusy ? t.remoteFwBusy : t.remoteFwFix}
                </button>
              </div>
            )}
            {remoteOn && fw?.openPort && !remoteInfo?.clients && (
              <div className="remote-fw-warn" data-testid="remote-open-port">
                <span>{t.remoteLinuxFw}</span>
                <pre className="plugin-desc linux-rules">{fw.openPort}</pre>
              </div>
            )}
            {remoteOn && remoteInfo?.qrSvg && (
              <div
                className="remote-qr"
                data-testid="remote-qr"
                role="img"
                aria-label={t.remoteQrAlt}
                dangerouslySetInnerHTML={{ __html: remoteInfo.qrSvg }}
              />
            )}
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.remotePairMode}</span>
                <span className="plugin-desc">{t.remotePairModeDesc}</span>
              </div>
              {/* bez PIN-u serwer i tak wpuszcza tylko sparowane telefony, więc link QR zostaje włączony */}
              <button
                role="switch"
                aria-checked={remotePair || !remotePin.trim()}
                aria-label={t.remotePairMode}
                type="button"
                disabled={!remotePin.trim()}
                className={`plugin-toggle ${remotePair || !remotePin.trim() ? 'on' : ''}`}
                onClick={() => {
                  const next = !remotePair;
                  setRemotePairState(next);
                  setRemotePairMode(next);
                  if (remoteOn)
                    restartRemote()
                      .then((i) => i && setRemoteInfo(i))
                      .catch((e) => setRemoteErr(`${t.remoteError}: ${errorText(t, e)}`));
                }}
              >
                <span className="plugin-toggle-knob" />
              </button>
            </div>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.remotePort}</span>
                <span className="plugin-desc">{t.remotePortDesc}</span>
              </div>
              <input
                className="settings-text-input"
                type="number"
                min={1024}
                max={65535}
                style={{ maxWidth: 110 }}
                value={remotePort}
                onChange={(e) => setRemotePortState(e.target.value)}
                onBlur={applyRemoteConfig}
                onKeyDown={(e) => e.key === 'Enter' && applyRemoteConfig()}
              />
            </div>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.remotePin}</span>
                <span className="plugin-desc">{t.remotePinDesc}</span>
              </div>
              <input
                className="settings-text-input"
                type="text"
                inputMode="numeric"
                maxLength={32}
                style={{ maxWidth: 140 }}
                value={remotePin}
                onChange={(e) => setRemotePinState(e.target.value)}
                onBlur={applyRemoteConfig}
                onKeyDown={(e) => e.key === 'Enter' && applyRemoteConfig()}
                spellCheck={false}
                autoComplete="off"
              />
            </div>
            {remoteOn && remoteInfo && (
              <div className="plugin-setting-row">
                <div className="plugin-setting-label">
                  <span>
                    {t.remoteClients}: {remoteInfo.clients}
                  </span>
                  <span className="plugin-desc">
                    {t.remotePaired}: {remoteInfo.pairedDevices}
                  </span>
                </div>
                {remoteInfo.pairedDevices > 0 && (
                  <button
                    type="button"
                    className="np-cancel-btn"
                    onClick={() => void forgetRemoteDevices().then((i) => i && setRemoteInfo(i))}
                  >
                    {t.remoteForget}
                  </button>
                )}
              </div>
            )}
            {remoteErr && <p className="plugin-desc">{remoteErr}</p>}
            <p className="plugin-desc">{t.remoteFirewall}</p>
            {remoteOn && <RelayRemoteSetting lang={lang} />}
          </>
        );
      case 'duck-on-voice':
        return (
          <>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.duckLevel}</span>
                <span className="plugin-desc">{t.duckLevelDesc}</span>
              </div>
              <div className="crossfade-secs-control">
                <input
                  type="range"
                  min={0.05}
                  max={0.5}
                  step={0.05}
                  value={duckLvl}
                  onChange={(e) => {
                    const v = Number(e.target.value);
                    setDuckLvl(v);
                    setDuckLevel(v);
                  }}
                />
                <span className="crossfade-secs-value">{Math.round(duckLvl * 100)}%</span>
              </div>
            </div>
            <div className="plugin-setting-row">
              <div className="plugin-setting-label">
                <span>{t.duckSensitivity}</span>
                <span className="plugin-desc">{t.duckSensitivityDesc}</span>
              </div>
              <div className="crossfade-secs-control">
                <input
                  type="range"
                  min={0.01}
                  max={0.12}
                  step={0.01}
                  value={duckSens}
                  onChange={(e) => {
                    const v = Number(e.target.value);
                    setDuckSens(v);
                    setDuckSensitivity(v);
                  }}
                />
                <span className="crossfade-secs-value">{Math.round(duckSens * 100)}%</span>
              </div>
            </div>
            <DuckMeter
              threshold={duckSens}
              label={t.duckMeter}
              idle={t.duckMeterIdle}
              listening={t.duckMeterListening}
              ducking={t.duckMeterDucking}
              noMic={t.duckMeterNoMic}
            />
          </>
        );
      case 'listening-room':
        return (
          <div className="plugin-setting-col">
            <p className="plugin-desc">{t.roomWebRtcHint}</p>
            {roomCode ? (
              <>
                <div className="room-code-display">
                  {t.roomCode}: <strong>{roomCode}</strong>
                </div>
                <p className="plugin-desc">
                  {t.roomPeers}: {peers}
                </p>
                <button
                  className="np-create-btn"
                  type="button"
                  onClick={() =>
                    leaveRoom().then(
                      () => {
                        setRoomCode('');
                        setPeers(0);
                        setRoomError('');
                      },
                      (e) => setRoomError(errorText(t, e))
                    )
                  }
                >
                  {t.roomLeave}
                </button>
              </>
            ) : (
              <>
                <button
                  className="np-create-btn"
                  type="button"
                  disabled={roomBusy}
                  onClick={() => {
                    setRoomBusy(true);
                    setRoomError('');
                    createRoom()
                      .then((c) => {
                        setRoomCode(c);
                        setPeers(roomPeerCount());
                      })
                      .catch(() => setRoomError(t.roomCreateFailed))
                      .finally(() => setRoomBusy(false));
                  }}
                >
                  {t.roomCreate}
                </button>
                <input
                  className="settings-text-input"
                  placeholder={t.roomJoinPlaceholder}
                  value={joinInput}
                  onChange={(e) => setJoinInput(e.target.value.toUpperCase())}
                  maxLength={6}
                />
                <button
                  className="np-create-btn"
                  type="button"
                  disabled={roomBusy}
                  onClick={() => {
                    setRoomBusy(true);
                    setRoomError('');
                    joinRoom(joinInput.trim())
                      .then((ok) => {
                        if (ok) {
                          setRoomCode(joinInput.trim().toUpperCase());
                          setPeers(roomPeerCount());
                        } else setRoomError(t.roomJoinFailed);
                      })
                      .finally(() => setRoomBusy(false));
                  }}
                >
                  {t.roomJoin}
                </button>
              </>
            )}
            {roomError ? <p className="plugin-desc">{roomError}</p> : null}
          </div>
        );
      case 'stats-tracker': {
        const hrs = Math.floor(listenStats.totalSeconds / 3600);
        const mins = Math.floor((listenStats.totalSeconds % 3600) / 60);
        return (
          <div className="plugin-setting-col">
            <div className="plugin-stats-grid">
              <div className="plugin-stat">
                <span className="plugin-stat-value">
                  {hrs} h {mins} min
                </span>
                <span className="plugin-desc">{t.statsTotalTime}</span>
              </div>
              <div className="plugin-stat">
                <span className="plugin-stat-value">{listenStats.sessions}</span>
                <span className="plugin-desc">{t.statsTrackStarts}</span>
              </div>
            </div>
            <div>
              <button
                type="button"
                className="np-cancel-btn"
                onClick={() => {
                  resetListenStats();
                  setListenStats(getListenStats());
                }}
              >
                {t.statsReset}
              </button>
            </div>
          </div>
        );
      }
      case 'listening-history':
        return (
          <div className="plugin-setting-col">
            {history.length === 0 ? (
              <p className="plugin-desc">{t.historyEmpty}</p>
            ) : (
              <ol className="plugin-mini-list">
                {history.slice(0, 12).map((h) => (
                  <li key={h.id}>
                    <button
                      type="button"
                      className="plugin-mini-list-btn"
                      disabled={!onPlayTrack}
                      onClick={() =>
                        onPlayTrack?.(
                          {
                            id: h.id,
                            type: 'track',
                            title: h.title,
                            artist: h.artist,
                            cover: h.cover || '',
                            coverSmall: h.cover,
                            coverLarge: h.cover,
                          },
                          history.map((x) => ({
                            id: x.id,
                            type: 'track' as const,
                            title: x.title,
                            artist: x.artist,
                            cover: x.cover || '',
                            coverSmall: x.cover,
                            coverLarge: x.cover,
                          }))
                        )
                      }
                    >
                      <span className="plugin-mini-list-title">{h.title}</span>
                      <span className="plugin-desc">
                        {h.artist} ·{' '}
                        {new Date(h.playedAt).toLocaleString(localeOf(lang), {
                          dateStyle: 'short',
                          timeStyle: 'short',
                        })}
                      </span>
                    </button>
                  </li>
                ))}
              </ol>
            )}
            {history.length > 0 && (
              <div>
                <button
                  type="button"
                  className="np-cancel-btn"
                  onClick={() => {
                    clearListeningHistory();
                    setHistory([]);
                  }}
                >
                  {t.historyClear}
                </button>
              </div>
            )}
          </div>
        );
      case 'zenith-stage':
        return <p className="plugin-desc">{t.stageHint}</p>;
      case 'dualsense-pad':
        return (
          <div>
            <p className="plugin-desc">{t.dualSenseHint}</p>
            <LinuxNote t={t} about="noPad" />
          </div>
        );
      default:
        return <p className="plugin-no-settings">{t.pluginNoSettings}</p>;
    }
  };

  const hasSettings = (id: string) =>
    [
      'crossfade',
      'offline-downloads',
      'block-artists',
      'skip-ai-music',
      'global-hotkeys',
      'playback-speed',
      'discord-rpc',
      'lyrics-overlay',
      'mini-player',
      'second-screen-lyrics',
      'preload-next',
      'remember-session',
      'fade-on-pause',
      'webhook',
      'remote-control',
      'equalizer',
      'loudness-normalization',
      'lastfm-scrobbler',
      'listenbrainz-scrobbler',
      'duck-on-voice',
      'listening-room',
      'zenith-stage',
      'dualsense-pad',
      'stats-tracker',
      'listening-history',
      'karaoke',
    ].includes(id);

  const card = (plugin: ZenithPlugin, text: { name: string; desc: string }) => (
    <PluginCard
      key={plugin.id}
      enabled={Boolean(pluginStates[plugin.id])}
      locked={plugin.core === 'always'}
      name={text.name}
      description={text.desc}
      onToggle={() => togglePlugin(plugin.id)}
      expanded={expandedId === plugin.id}
      onExpand={() => setExpandedId((prev) => (prev === plugin.id ? null : plugin.id))}
      settings={
        expandedId !== plugin.id
          ? undefined
          : hasSettings(plugin.id)
            ? renderSettings(plugin.id)
            : plugin.core
              ? undefined
              : renderSettings('default')
      }
      t={t}
    />
  );

  if (only) {
    return (
      <div className="plugin-category-list core-settings-list">
        {only.map((id) => {
          const plugin = pluginManager.plugins.find((p) => p.id === id);
          if (!plugin) return null;
          return card(
            plugin,
            pluginText(lang, plugin.id, { name: plugin.name, desc: plugin.description })
          );
        })}
      </div>
    );
  }

  return (
    <ModalOverlay onClick={onClose} testId="plugins-overlay">
      <div className="glass-modal-container plugins-modal" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>{t.plugins}</h2>
          <button
            type="button"
            className="modal-close-icon"
            aria-label={t.winClose}
            title={t.winClose}
            onClick={onClose}
          >
            <X size={26} />
          </button>
        </div>
        <div className="plugins-search">
          <Search size={16} aria-hidden />
          <input
            type="text"
            role="searchbox"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape' && query) {
                e.stopPropagation();
                setQuery('');
              }
            }}
            placeholder={t.pluginSearch}
            aria-label={t.pluginSearch}
            spellCheck={false}
            autoComplete="off"
            autoCorrect="off"
            autoCapitalize="off"
            data-testid="plugin-search"
          />
          {query && (
            <button
              type="button"
              className="plugins-search-clear"
              aria-label={t.pluginSearchClear}
              title={t.pluginSearchClear}
              onClick={() => setQuery('')}
            >
              <X size={14} aria-hidden />
            </button>
          )}
        </div>
        <div className="modal-body plugins-modal-body">
          {(() => {
            const q = deferredQuery.trim().toLowerCase();
            const groups = pluginManager.byCategory();
            let shown = 0;
            const blocks = PLUGIN_CATEGORY_ORDER.map((cat) => {
              const items = groups[cat]
                .filter((plugin) => !plugin.core)
                .map((plugin) => ({
                  plugin,
                  text: pluginText(lang, plugin.id, {
                    name: plugin.name,
                    desc: plugin.description,
                  }),
                }))
                .filter(({ plugin }) => {
                  if (!q) return true;
                  // nazwę wtyczki da się znaleźć w każdym języku, nie tylko w bieżącym
                  const all = LANGUAGES.flatMap(({ code }) => {
                    const o = pluginText(code, plugin.id, {
                      name: plugin.name,
                      desc: plugin.description,
                    });
                    return [o.name, o.desc];
                  });
                  return pluginQueryMatches(all, q);
                });
              if (items.length === 0) return null;
              shown += items.length;
              const Icon = CATEGORY_ICONS[cat];
              const onCount = items.filter(({ plugin }) => pluginStates[plugin.id]).length;
              return (
                <section key={cat} className="plugin-category-block" data-category={cat}>
                  <header className="plugin-category-head">
                    <span className="plugin-category-icon">
                      <Icon size={15} aria-hidden />
                    </span>
                    <h3 className="plugin-category-label">{t[`pluginCat_${cat}`]}</h3>
                    <span className="plugin-category-count">
                      {t.pluginOnCount
                        .replace('{on}', String(onCount))
                        .replace('{n}', String(items.length))}
                    </span>
                  </header>
                  <div className="plugin-category-list">
                    {items.map(({ plugin, text }) => card(plugin, text))}
                  </div>
                </section>
              );
            });
            return shown ? blocks : <p className="plugin-desc plugins-empty">{t.pluginNoMatch}</p>;
          })()}
          {!deferredQuery.trim() && isNativeAudio() && <UserPlugins t={t} />}
        </div>
      </div>
    </ModalOverlay>
  );
}

const CATEGORY_ICONS: Record<PluginCategory, typeof Play> = {
  playback: Play,
  sound: SlidersHorizontal,
  lyrics: Quote,
  control: Gamepad2,
  integrations: Share2,
  interface: LayoutDashboard,
};
