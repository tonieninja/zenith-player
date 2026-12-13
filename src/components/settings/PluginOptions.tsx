import { useState, type ReactNode } from 'react';
import type { Track } from '../../api/youtube';
import { isNativeAudio } from '../../audio/engine';
import { errorText, translations, type Language, type Strings } from '../../i18n';
import {
  DEFAULT_CLIENT_ID,
  DISCORD_LISTS,
  discordButtons,
  discordOnPause,
  getDiscordList,
  refreshDiscord,
  setDiscordList,
} from '../../plugins/discordPresence';
import {
  automix,
  CROSSFADE_MAX_SECS,
  CROSSFADE_MIN_SECS,
  getCrossfadeSeconds,
  saveCrossfadeSeconds,
} from '../../plugins/crossfade';
import {
  getDuckLevel,
  getDuckSensitivity,
  setDuckLevel,
  setDuckSensitivity,
} from '../../plugins/duckOnVoice';
import { getNormLevel, NORM_LEVELS, setNormLevel } from '../../plugins/equalizer';
import { getFadePauseMs, setFadePauseMs } from '../../plugins/fadeOnPause';
import { getSecondScreenHideMeta, setSecondScreenHideMeta } from '../../plugins/lyricsOverlay';
import { clearPlayHistory, importTakeout } from '../../plugins/playHistory';
import { getPreloadDepth, setPreloadDepth } from '../../plugins/preloadNext';
import { aiListSize } from '../../plugins/skipAiMusic';
import { getWebhookUrl, setWebhookUrl } from '../../plugins/webhook';
import { BlockArtistsSettings } from '../plugins/BlockArtistsSettings';
import { DiscordStatus } from '../plugins/DiscordStatus';
import { DuckMeter } from '../plugins/DuckMeter';
import { EqualizerOptions } from '../plugins/EqualizerOptions';
import { HotkeySettings } from '../plugins/HotkeySettings';
import { LastfmOptions } from '../plugins/LastfmOptions';
import { LinuxNote } from '../plugins/LinuxNotes';
import { ListenbrainzOptions } from '../plugins/ListenbrainzOptions';
import { MiniPlayerSettings } from '../plugins/MiniPlayerSettings';
import { OverlayOptions } from '../plugins/OverlayOptions';
import { RememberSettings } from '../plugins/RememberSettings';
import { RemoteOptions } from '../plugins/RemoteOptions';
import { RoomOptions } from '../plugins/RoomOptions';
import { WindowKeysSettings } from '../plugins/WindowKeysSettings';
import { pushToast } from '../Toast';
import { ArmedButton } from '../ui/ArmedButton';
import { ExternalLink } from '../ui/ExternalLink';
import { FlagRow } from '../ui/FlagRow';
import { OptionRow, RangeRow, Switch } from '../ui/OptionRow';
import { Select } from '../ui/Select';

export type OptionContext = {
  lang: Language;
  currentTrack: Track | null;
  discordClientId: string;
  onDiscordClientId: (id: string) => void;
};
type Props = OptionContext & { t: Strings; on: boolean };

function CrossfadeOptions({ t }: Props) {
  const [secs, setSecs] = useState(getCrossfadeSeconds);
  return (
    <>
      <RangeRow
        label={t.crossfadeDuration}
        desc={t.crossfadeDurationDesc}
        min={CROSSFADE_MIN_SECS}
        max={CROSSFADE_MAX_SECS}
        value={secs}
        shown={`${secs} s`}
        onChange={(s) => {
          setSecs(s);
          saveCrossfadeSeconds(s);
        }}
      />
      {isNativeAudio() && <FlagRow flag={automix} label={t.automix} desc={t.automixDesc} />}
    </>
  );
}

function NormOptions({ t }: Props) {
  const [level, setLevel] = useState(getNormLevel);
  const names = { quiet: t.normQuiet, normal: t.normNormal, loud: t.normLoud };
  return (
    <>
      <OptionRow label={t.normLevel} desc={level === 'loud' ? t.normLoudDesc : undefined}>
        <Select
          value={level}
          ariaLabel={t.normLevel}
          options={NORM_LEVELS.map((l) => ({ value: l, label: names[l] }))}
          onChange={(l) => {
            setLevel(l);
            setNormLevel(l);
          }}
        />
      </OptionRow>
      <p className="plugin-desc">{t.loudnessHint}</p>
    </>
  );
}

function FadeOptions({ t }: Props) {
  const [ms, setMs] = useState(getFadePauseMs);
  return (
    <RangeRow
      label={t.fadePauseMs}
      desc={t.fadePauseDesc}
      min={0}
      max={600}
      step={20}
      value={ms}
      shown={`${ms} ms`}
      onChange={(v) => {
        setMs(v);
        setFadePauseMs(v);
      }}
    />
  );
}

function PreloadOptions({ t }: Props) {
  const [depth, setDepth] = useState(getPreloadDepth);
  return (
    <OptionRow label={t.preloadDepth} desc={t.preloadDepthDesc}>
      <Select
        value={depth}
        ariaLabel={t.preloadDepth}
        options={[1, 2, 3].map((n) => ({ value: n, label: String(n) }))}
        onChange={(n) => {
          setDepth(n);
          setPreloadDepth(n);
        }}
      />
    </OptionRow>
  );
}

function SecondScreenOptions({ t }: Props) {
  const [hide, setHide] = useState(getSecondScreenHideMeta);
  return (
    <OptionRow label={t.secondScreenHideMeta} desc={t.secondScreenHideMetaDesc}>
      <Switch
        on={hide}
        label={t.secondScreenHideMeta}
        onChange={() => {
          setHide(!hide);
          setSecondScreenHideMeta(!hide);
        }}
      />
    </OptionRow>
  );
}

function WebhookOptions({ t }: Props) {
  const [url, setUrl] = useState(getWebhookUrl);
  return (
    <OptionRow label={t.webhookUrl} desc={t.webhookUrlDesc}>
      <input
        className="settings-text-input"
        type="url"
        placeholder="https://discord.com/api/webhooks/..."
        aria-label={t.webhookUrl}
        value={url}
        onChange={(e) => {
          setUrl(e.target.value);
          setWebhookUrl(e.target.value);
        }}
        spellCheck={false}
      />
    </OptionRow>
  );
}

function DiscordOptions({ t, discordClientId, onDiscordClientId }: Props) {
  const [list, setList] = useState(getDiscordList);
  const names = { song: t.npTitle, artist: t.typeArtist, app: 'Zenith' };
  const changed = () => void refreshDiscord();
  return (
    <>
      <OptionRow label={t.discordList} desc={t.discordListDesc}>
        <Select
          value={list}
          ariaLabel={t.discordList}
          options={DISCORD_LISTS.map((l) => ({ value: l, label: names[l] }))}
          onChange={(l) => {
            setList(l);
            setDiscordList(l);
            changed();
          }}
        />
      </OptionRow>
      <FlagRow flag={discordOnPause} label={t.discordOnPause} onChanged={changed} />
      <FlagRow
        flag={discordButtons}
        label={t.discordButtons}
        desc={t.discordButtonsDesc}
        onChanged={changed}
      />
      <OptionRow
        label={t.discordAppId}
        desc={
          <>
            {t.discordAppIdDesc}
            <DiscordStatus
              connected={t.discordConnected}
              waiting={t.discordWaiting}
              noDiscord={t.discordNoApp}
              badId={t.discordBadId}
              rejected={t.discordRejected}
            />
          </>
        }
      >
        <input
          className="settings-text-input"
          inputMode="numeric"
          placeholder={DEFAULT_CLIENT_ID}
          aria-label={t.discordAppId}
          value={discordClientId}
          onChange={(e) => onDiscordClientId(e.target.value)}
          spellCheck={false}
        />
      </OptionRow>
    </>
  );
}

function AiMusicOptions({ t }: Props) {
  const n = aiListSize();
  return (
    <div className="plugin-setting-label">
      <span>{n ? t.aiListCount.replace('{n}', String(n)) : t.aiListPending}</span>
      <span className="plugin-desc">{t.aiListNote}</span>
      <span className="plugin-desc">
        {t.aiListCredit} <ExternalLink href="https://souloverai.com">Soul Over AI</ExternalLink> (CC
        BY 4.0) {t.aiListAnd}{' '}
        <ExternalLink href="https://github.com/CennoxX/spotify-ai-blocker">
          Spotify AI Blocker
        </ExternalLink>{' '}
        (CennoxX, MIT), {t.aiListVia}{' '}
        <ExternalLink href="https://ailist.flow-tube.org">Flow AI list</ExternalLink>.
      </span>
    </div>
  );
}

function DuckOptions({ t }: Props) {
  const [level, setLevel] = useState(getDuckLevel);
  const [sensitivity, setSensitivity] = useState(getDuckSensitivity);
  return (
    <>
      <RangeRow
        label={t.duckLevel}
        desc={t.duckLevelDesc}
        min={0.05}
        max={0.5}
        step={0.05}
        value={level}
        shown={`${Math.round(level * 100)}%`}
        onChange={(v) => {
          setLevel(v);
          setDuckLevel(v);
        }}
      />
      <RangeRow
        label={t.duckSensitivity}
        desc={t.duckSensitivityDesc}
        min={0.01}
        max={0.12}
        step={0.01}
        value={sensitivity}
        shown={`${Math.round(sensitivity * 100)}%`}
        onChange={(v) => {
          setSensitivity(v);
          setDuckSensitivity(v);
        }}
      />
      <DuckMeter
        threshold={sensitivity}
        label={t.duckMeter}
        idle={t.duckMeterIdle}
        listening={t.duckMeterListening}
        ducking={t.duckMeterDucking}
        noMic={t.duckMeterNoMic}
      />
    </>
  );
}

function HistoryOptions({ t, lang }: Props) {
  const [busy, setBusy] = useState(false);
  const day = new Intl.DateTimeFormat(lang, { dateStyle: 'medium' });
  const importFile = async () => {
    setBusy(true);
    try {
      const r = await importTakeout();
      if (!r) return;
      if (!r.found) return pushToast(t.historyImportNone, 'error', 8000);
      pushToast(
        r.added
          ? t.historyImported
              .replace('{n}', () => r.added.toLocaleString(lang))
              .replace('{from}', () => day.format(r.from!))
              .replace('{to}', () => day.format(r.to!))
          : t.historyImportSame,
        r.added ? 'success' : 'info',
        8000
      );
    } catch (e) {
      pushToast(errorText(t, e), 'error');
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <OptionRow
        label={t.historyImport}
        desc={
          <>
            {t.historyImportDesc}{' '}
            <ExternalLink href="https://takeout.google.com/settings/takeout/custom/youtube">
              Google Takeout
            </ExternalLink>
          </>
        }
      >
        <button
          type="button"
          className="np-cancel-btn"
          disabled={busy}
          aria-busy={busy}
          onClick={() => void importFile()}
        >
          {t.historyImportPick}
        </button>
      </OptionRow>
      <OptionRow label={t.historyClear} desc={t.historyClearDesc}>
        <ArmedButton
          label={t.historyClear}
          armedLabel={t.confirmClick}
          onConfirm={() =>
            void clearPlayHistory().then(
              () => pushToast(t.historyCleared, 'success'),
              (e) => pushToast(errorText(t, e), 'error')
            )
          }
        />
      </OptionRow>
    </>
  );
}

/** Opcje pod wierszem wtyczki; montują się dopiero po rozwinięciu, więc same wtedy czytają stan. */
export const PLUGIN_OPTIONS: Record<string, (p: Props) => ReactNode> = {
  'remember-session': ({ t }) => <RememberSettings t={t} />,
  crossfade: CrossfadeOptions,
  'fade-on-pause': FadeOptions,
  'preload-next': PreloadOptions,
  'loudness-normalization': NormOptions,
  equalizer: ({ lang }) => <EqualizerOptions lang={lang} />,
  'block-artists': ({ t, currentTrack }) => (
    <BlockArtistsSettings t={t} currentTrack={currentTrack} />
  ),
  'skip-ai-music': AiMusicOptions,
  'lyrics-overlay': ({ t }) => <OverlayOptions t={t} />,
  'second-screen-lyrics': SecondScreenOptions,
  'mini-player': ({ t }) => <MiniPlayerSettings t={t} />,
  'play-history': HistoryOptions,
  'keyboard-shortcuts': ({ t }) => <WindowKeysSettings t={t} />,
  'global-hotkeys': ({ t }) => <HotkeySettings t={t} />,
  'remote-control': ({ lang, on }) => <RemoteOptions lang={lang} on={on} />,
  'discord-rpc': DiscordOptions,
  'lastfm-scrobbler': ({ t }) => <LastfmOptions t={t} />,
  'listenbrainz-scrobbler': ({ t }) => <ListenbrainzOptions t={t} />,
  webhook: WebhookOptions,
  'duck-on-voice': DuckOptions,
  'listening-room': ({ t }) => <RoomOptions t={t} />,
  'dualsense-pad': ({ t }) => (
    <>
      <p className="plugin-desc">{t.dualSenseHint}</p>
      <LinuxNote t={t} about="noPad" />
    </>
  ),
};

/** Bez uzupełnienia tych opcji samo włączenie nic nie daje, więc wiersz rozwija się od razu. */
export const NEEDS_SETUP = new Set([
  'lastfm-scrobbler',
  'listenbrainz-scrobbler',
  'remote-control',
  'webhook',
  'listening-room',
  'block-artists',
]);

export function PluginOptions({ id, on, ctx }: { id: string; on: boolean; ctx: OptionContext }) {
  const Options = PLUGIN_OPTIONS[id];
  return <Options t={translations[ctx.lang]} on={on} {...ctx} />;
}
