import {
  useDeferredValue,
  useLayoutEffect,
  useRef,
  useEffect,
  useState,
  type ReactNode,
} from 'react';
import {
  Ban,
  Captions,
  Info,
  Keyboard,
  LibraryBig,
  MonitorCog,
  Palette,
  Play,
  Puzzle,
  Search,
  Smartphone,
  UserCircle,
  Volume2,
  Wrench,
  X,
} from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { openUrl } from '@tauri-apps/plugin-opener';
import { getRememberLogin, setRememberLogin, type Track } from '../../api/youtube';
import { setBalance, useBalance } from '../../audio/listening';
import { LANGUAGES, translations, type Language } from '../../i18n';
import { pluginManager } from '../../plugins';
import {
  getLyricsSyncOffset,
  LYRICS_SYNC_OFFSET_MAX,
  LYRICS_SYNC_OFFSET_MIN,
  LYRICS_SYNC_OFFSET_STEP,
  setLyricsSyncOffset,
} from '../../plugins/lyricsOverlay';
import { DISCORD_URL, DONATE_URL, GITHUB_RELEASES } from '../../utils/appUpdate';
import { GITHUB_REPO } from '../../utils/report';
import { QUICK_PICKS_SHELF, type HiddenShelf } from '../../utils/feed';
import { releaseNotify } from '../../utils/releases';
import { AudioOutputSettings } from '../AudioOutputSettings';
import { AutostartSetting } from '../AutostartSetting';
import { AutoUpdateSetting } from '../AutoUpdateSetting';
import { BackupSetting } from '../BackupSetting';
import { BrowserImport } from '../BrowserImport';
import { CustomCssSetting } from '../CustomCssSetting';
import { HiddenTracksSetting } from '../HiddenTracksSetting';
import { LicenseDialog } from '../LicenseDialog';
import { QualitySettings } from '../QualitySettings';
import { LocalApiSetting } from '../LocalApiSetting';
import { LinuxNote } from '../plugins/LinuxNotes';
import { ProxySetting } from '../ProxySetting';
import { LocalFilesSetting } from '../LocalFilesSetting';
import { LogsSetting, ReportSetting } from '../LogsSetting';
import { LyricsSourcesSettings } from '../LyricsSourcesSettings';
import {
  AppIconSetting,
  ColorOptions,
  FontSetting,
  GlassSelect,
  SkinSelect,
  ThemeSelect,
  ZoomSelect,
} from '../AppearanceSetting';
import { PanelGapSetting } from '../PanelGapSetting';
import { DownloadsSettings } from '../plugins/DownloadsSettings';
import { KaraokeSettings } from '../plugins/KaraokeSettings';
import { RegionSetting } from '../RegionSetting';
import { HandoffSetting } from '../RelaySettings';
import { StartPageSetting } from '../StartPageSetting';
import { pushToast } from '../Toast';
import { ArmedButton } from '../ui/ArmedButton';
import { RangeRow, Switch } from '../ui/OptionRow';
import { Select } from '../ui/Select';
import { useUserPlugins, UserPlugins } from '../UserPlugins';
import { NEEDS_SETUP, PLUGIN_OPTIONS, PluginOptions } from './PluginOptions';
import {
  findSettings,
  loadSearchTexts,
  pluginOf,
  SETTINGS,
  SETTINGS_CATEGORIES,
  settingHidden,
  settingText,
  settingUnavailable,
  type SettingEntry,
  type SettingsCategory,
  type SettingsTarget,
} from './registry';
import { SettingRow } from './SettingRow';
import './settings.css';

const ICONS: Record<SettingsCategory, typeof Play> = {
  account: UserCircle,
  playback: Play,
  sound: Volume2,
  filters: Ban,
  lyrics: Captions,
  look: Palette,
  library: LibraryBig,
  shortcuts: Keyboard,
  devices: Smartphone,
  system: MonitorCog,
  advanced: Wrench,
  about: Info,
  plugins: Puzzle,
};

export type UpdateState = {
  version: string;
  status: {
    kind: 'newer' | 'current' | 'ahead' | 'unpublished' | 'failed';
    tag?: string;
    url?: string;
    installable?: boolean;
  } | null;
  busy: boolean;
  installing: number | null | false;
  onCheck: () => void;
  onInstall: () => void;
};

export type SettingsPageProps = {
  lang: Language;
  target: SettingsTarget;
  onCategory: (cat: SettingsCategory) => void;
  pluginStates: Record<string, boolean>;
  togglePlugin: (id: string) => void;
  currentTrack: Track | null;
  onPlayTrack: (track: Track, list: Track[]) => void;
  onDownloads: () => void;
  account: { name: string; email?: string; avatarUrl?: string } | null;
  onSignIn: () => void;
  onSignOut: () => void;
  onTaste: () => void;
  onMoveMusic: () => void;
  onImportSession: () => Promise<boolean>;
  onRememberLogin: () => Promise<void>;
  discordClientId: string;
  onDiscordClientId: (id: string) => void;
  onLanguage: (lang: Language) => void;
  onRegion: () => void;
  hiddenShelves: Record<string, HiddenShelf>;
  onShowShelf: (key: string) => void;
  onPlaylistManager?: () => void;
  onReplayOnboarding: () => void;
  update: UpdateState;
};

type PluginFilter = 'all' | 'on' | 'sound' | 'control' | 'integrations';

export function SettingsPage(props: SettingsPageProps) {
  const { lang, target, onCategory, pluginStates, togglePlugin } = props;
  const t = translations[lang];
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<PluginFilter>('all');
  // po „Przywróć domyślne” wiersze montują się od nowa, bo trzymają wartości odczytane przy otwarciu
  const [version, setVersion] = useState(0);
  const deferred = useDeferredValue(query).trim();
  const [, setSearchReady] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const userPlugins = useUserPlugins(t, target.cat === 'plugins' || deferred !== '');

  const [shownTarget, setShownTarget] = useState(target);
  if (shownTarget !== target) {
    setShownTarget(target);
    setQuery('');
  }
  useLayoutEffect(() => {
    root.current?.closest('.content-scrollable')?.scrollTo({ top: 0, behavior: 'instant' });
    if (target.focus) search.current?.focus();
    if (!target.id) return;
    // pod leniwie doczytanym wierszem lista jeszcze rośnie, więc przewijamy po pierwszym przerysowaniu
    const id = window.requestAnimationFrame(() =>
      root.current
        ?.querySelector(`[data-setting="${target.id}"]`)
        ?.scrollIntoView({ block: 'center', behavior: 'instant' })
    );
    return () => window.cancelAnimationFrame(id);
  }, [target]);

  const catName = (cat: SettingsCategory) =>
    cat === 'plugins' ? t.plugins : t[`settingsCat_${cat}`];

  const hidden = (e: SettingEntry) => settingHidden(e, !!props.account, props.hiddenShelves);

  const restore = async (cat: SettingsCategory) => {
    const entries = SETTINGS.filter((e) => e.cat === cat);
    for (const e of entries) {
      e.flag?.reset();
      const p = e.text ? undefined : pluginOf(e.id);
      if (p && !p.always) pluginManager.setEnabled(p.id, p.defaultEnabled);
    }
    await Promise.allSettled(entries.map((e) => e.reset?.()));
    if (cat === 'look') props.onRegion();
    setVersion((v) => v + 1);
    pushToast(t.settingsRestored, 'success');
  };

  const row = (e: SettingEntry, openOptions: boolean) => {
    const unavailable = settingUnavailable(e, t);
    const { name, desc } = settingText(e, lang);
    return (
      <div
        // zmiana powodu otwarcia montuje wiersz od nowa, żeby zadziałało defaultOpen
        key={`${e.id}:${version}:${openOptions}`}
        className={`setting-entry${unavailable ? ' is-unavailable' : ''}${
          e.id === target.id && !deferred ? ' is-target' : ''
        }`}
        data-setting={e.id}
      >
        {unavailable ? (
          <SettingRow t={t} name={name} desc={unavailable} />
        ) : (
          <SettingBody
            {...props}
            entry={e}
            name={name}
            desc={desc}
            openOptions={openOptions}
            on={!!pluginStates[e.id]}
            onToggle={() => togglePlugin(e.id)}
          />
        )}
      </div>
    );
  };

  const hits = deferred ? findSettings(deferred) : null;
  const userHits = deferred ? userPlugins.find(deferred) : null;
  const groups = hits
    ? SETTINGS_CATEGORIES.map((cat) => ({
        cat,
        entries: SETTINGS.filter(
          (e) => e.cat === cat && e.id !== 'user-plugins' && hits.has(e.id) && !hidden(e)
        ),
      })).filter((g) => g.entries.length || (g.cat === 'plugins' && userHits?.length))
    : null;

  const extras = SETTINGS.filter((e) => e.cat === 'plugins' && e.id !== 'user-plugins');
  const filters: [PluginFilter, string][] = [
    ['all', t.pluginFilterAll],
    ['on', t.pluginFilterOn],
    ['sound', t.pluginCat_sound],
    ['control', t.pluginCat_control],
    ['integrations', t.pluginCat_integrations],
  ];
  const shownExtras = extras.filter(
    (e) =>
      filter === 'all' || (filter === 'on' ? pluginStates[e.id] : pluginOf(e.id)?.extra === filter)
  );
  const userEntry = SETTINGS.find((e) => e.id === 'user-plugins')!;
  const userReason = settingUnavailable(userEntry, t);

  return (
    <div className="settings-page" ref={root}>
      <div className="settings-side">
        <div className="settings-search">
          <Search size={16} aria-hidden />
          <input
            ref={search}
            type="text"
            role="searchbox"
            data-find
            data-testid="settings-search"
            value={query}
            placeholder={t.settingsSearch}
            aria-label={t.settingsSearch}
            onFocus={() => void loadSearchTexts().then(() => setSearchReady(true))}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key !== 'Escape' || !query) return;
              e.stopPropagation();
              setQuery('');
            }}
            spellCheck={false}
            autoComplete="off"
          />
          {query && (
            <button
              type="button"
              aria-label={t.pluginSearchClear}
              title={t.pluginSearchClear}
              onClick={() => {
                setQuery('');
                search.current?.focus();
              }}
            >
              <X size={14} aria-hidden />
            </button>
          )}
        </div>
        <nav className="settings-nav" aria-label={t.settings}>
          {SETTINGS_CATEGORIES.map((cat) => {
            const Icon = ICONS[cat];
            const current = !groups && cat === target.cat;
            return (
              <button
                key={cat}
                type="button"
                className={`settings-nav-item${current ? ' active' : ''}`}
                aria-current={current ? 'page' : undefined}
                data-testid={`settings-cat-${cat}`}
                onClick={() => onCategory(cat)}
              >
                <Icon size={18} aria-hidden />
                <span>{catName(cat)}</span>
              </button>
            );
          })}
        </nav>
      </div>
      <div className="settings-main">
        {groups ? (
          <>
            {groups.map(({ cat, entries }) => (
              <section key={cat} className="settings-section">
                <h2 className="settings-section-title">
                  <button type="button" onClick={() => onCategory(cat)}>
                    {catName(cat)}
                  </button>
                </h2>
                {entries.length > 0 && (
                  <div className="settings-list">
                    {entries.map((e) => row(e, hits?.get(e.id) === 'options'))}
                  </div>
                )}
                {cat === 'plugins' && !!userHits?.length && (
                  <UserPlugins t={t} state={userPlugins} list={userHits} />
                )}
              </section>
            ))}
            {groups.length === 0 && (
              <p className="plugin-desc settings-empty" role="status">
                {t.settingsNoMatch.replace('{q}', () => deferred)}
              </p>
            )}
          </>
        ) : (
          <section className="settings-section">
            <header className="settings-head">
              <h1>{catName(target.cat)}</h1>
              {target.cat !== 'about' && (
                <ArmedButton
                  key={target.cat}
                  label={t.settingsRestore}
                  armedLabel={t.confirmClick}
                  onConfirm={() => void restore(target.cat)}
                />
              )}
            </header>
            {target.cat === 'plugins' ? (
              <>
                <p className="plugin-desc settings-intro">{t.pluginsIntro}</p>
                <div className="library-chips-row" role="group" aria-label={t.plugins}>
                  {filters.map(([id, label]) => (
                    <button
                      key={id}
                      type="button"
                      className={`library-chip${filter === id ? ' active' : ''}`}
                      aria-pressed={filter === id}
                      onClick={() => setFilter(id)}
                    >
                      {label}
                    </button>
                  ))}
                </div>
                {shownExtras.length > 0 && (
                  <div className="settings-list">
                    {shownExtras.map((e) => row(e, e.id === target.id))}
                  </div>
                )}
                {(filter === 'all' || filter === 'on') &&
                  (userReason ? (
                    <div className="settings-list">{row(userEntry, false)}</div>
                  ) : (
                    <UserPlugins
                      t={t}
                      state={userPlugins}
                      list={filter === 'on' ? userPlugins.list.filter((p) => p.enabled) : undefined}
                    />
                  ))}
              </>
            ) : (
              <div className="settings-list">
                {SETTINGS.filter((e) => e.cat === target.cat && !hidden(e)).map((e) =>
                  row(e, e.id === target.id)
                )}
              </div>
            )}
          </section>
        )}
      </div>
    </div>
  );
}

type BodyProps = SettingsPageProps & {
  entry: SettingEntry;
  name: string;
  desc: string;
  openOptions: boolean;
  on: boolean;
  onToggle: () => void;
};

function SettingBody(p: BodyProps): ReactNode {
  const { entry: e, lang, name, desc, openOptions } = p;
  const t = translations[lang];
  if (e.id === 'release-notify') return <ReleaseNotifySetting {...p} />;
  if (e.flag) return <FlagSetting {...p} flag={e.flag} />;
  switch (e.id) {
    case 'google-account':
      return (
        <SettingRow
          t={t}
          name={p.account?.name ?? t.signIn}
          desc={
            p.account
              ? [p.account.email, t.settingAccountDesc].filter(Boolean).join(' · ')
              : t.libraryEmptyDesc
          }
          leading={
            p.account?.avatarUrl ? (
              <img src={p.account.avatarUrl} alt="" className="setting-avatar" />
            ) : (
              <UserCircle size={36} className="setting-avatar" aria-hidden />
            )
          }
        >
          <button
            type="button"
            className={p.account ? 'np-cancel-btn' : 'np-create-btn'}
            onClick={p.account ? p.onSignOut : p.onSignIn}
          >
            {p.account ? t.logout : t.signIn}
          </button>
        </SettingRow>
      );
    case 'music-taste':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <button type="button" className="np-cancel-btn" onClick={p.onTaste}>
            {t.tasteChoose}
          </button>
        </SettingRow>
      );
    case 'remember-login':
      return <RememberLogin {...p} />;
    case 'browser-session':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <BrowserImport lang={lang} className="np-cancel-btn" onImported={p.onImportSession} />
        </SettingRow>
      );
    case 'audio-output':
      return <AudioOutputSettings lang={lang} />;
    case 'audio-quality':
      return <QualitySettings lang={lang} />;
    case 'hidden-tracks':
      return <HiddenTracksSetting lang={lang} />;
    case 'hidden-shelves':
      return (
        <SettingRow
          t={t}
          name={name}
          desc={Object.entries(p.hiddenShelves).map(([key, { title }]) => {
            const shelf = key === QUICK_PICKS_SHELF ? t.quickPicks : title;
            return (
              <span key={key} className="local-files-folder">
                <span title={shelf}>{shelf}</span>
                <button
                  type="button"
                  className="np-cancel-btn"
                  aria-label={`${t.hiddenShelvesRestore}: ${shelf}`}
                  onClick={() => p.onShowShelf(key)}
                >
                  {t.hiddenShelvesRestore}
                </button>
              </span>
            );
          })}
        />
      );
    case 'lyrics-sources':
      return (
        <SettingRow
          t={t}
          name={name}
          desc={desc}
          options={() => <LyricsSourcesSettings lang={lang} />}
          defaultOpen={openOptions}
        />
      );
    case 'balance':
      return <Balance {...p} />;
    case 'lyrics-offset':
      return <LyricsOffset {...p} />;
    case 'karaoke':
      return (
        <SettingRow
          t={t}
          name={name}
          desc={desc}
          options={() => <KaraokeSettings t={t} />}
          defaultOpen={openOptions}
        />
      );
    case 'language':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <Select
            value={lang}
            ariaLabel={t.language}
            options={LANGUAGES.map((l) => ({ value: l.code, label: l.name }))}
            onChange={p.onLanguage}
          />
        </SettingRow>
      );
    case 'region':
      return <RegionSetting lang={lang} onChanged={p.onRegion} />;
    case 'start-page':
      return <StartPageSetting lang={lang} />;
    case 'theme':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <ThemeSelect t={t} />
        </SettingRow>
      );
    case 'skin':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <SkinSelect t={t} />
        </SettingRow>
      );
    case 'colors':
      return (
        <SettingRow
          t={t}
          name={name}
          desc={desc}
          options={() => <ColorOptions t={t} />}
          defaultOpen={openOptions}
        />
      );
    case 'window-glass':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <GlassSelect t={t} />
        </SettingRow>
      );
    case 'font':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <FontSetting t={t} />
        </SettingRow>
      );
    case 'app-icon':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <AppIconSetting t={t} />
        </SettingRow>
      );
    case 'zoom':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <ZoomSelect t={t} />
        </SettingRow>
      );
    case 'panel-gap':
      return <PanelGapSetting lang={lang} />;
    case 'custom-css':
      return <CustomCssSetting lang={lang} />;
    case 'local-files':
      return <LocalFilesSetting lang={lang} />;
    case 'downloads':
      return (
        <SettingRow
          t={t}
          name={name}
          desc={desc}
          defaultOpen={openOptions}
          options={() => (
            <DownloadsSettings t={t} onPlayTrack={p.onPlayTrack} onOpenList={p.onDownloads} />
          )}
        />
      );
    case 'playlist-manager':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <button type="button" className="np-cancel-btn" onClick={p.onPlaylistManager}>
            {t.openAction}
          </button>
        </SettingRow>
      );
    case 'move-music':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <button type="button" className="np-cancel-btn" onClick={p.onMoveMusic}>
            {t.openAction}
          </button>
        </SettingRow>
      );
    case 'backup':
      return <BackupSetting lang={lang} />;
    case 'handoff':
      return <HandoffSetting lang={lang} />;
    case 'autostart':
      return <AutostartSetting lang={lang} />;
    case 'updates':
      return <UpdateRow {...p} />;
    case 'auto-update':
      return <AutoUpdateSetting lang={lang} />;
    case 'local-api':
      return <LocalApiSetting lang={lang} />;
    case 'proxy':
      return <ProxySetting lang={lang} />;
    case 'logs':
      return <LogsSetting lang={lang} />;
    case 'report':
      return <ReportSetting lang={lang} />;
    case 'releases':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <button
            type="button"
            className="np-cancel-btn"
            onClick={() => void openUrl(p.update.status?.url || GITHUB_RELEASES)}
          >
            {t.openRelease}
          </button>
        </SettingRow>
      );
    case 'replay-onboarding':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <button type="button" className="np-cancel-btn" onClick={p.onReplayOnboarding}>
            {t.onbTourCta}
          </button>
        </SettingRow>
      );
    case 'license':
      return <LicenseRow {...p} />;
    case 'community':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <button type="button" className="np-cancel-btn" onClick={() => void openUrl(DISCORD_URL)}>
            {t.communityJoin}
          </button>
        </SettingRow>
      );
    case 'support':
      return (
        <SettingRow t={t} name={name} desc={desc}>
          <button type="button" className="np-cancel-btn" onClick={() => void openUrl(DONATE_URL)}>
            {t.supportAppBtn}
          </button>
        </SettingRow>
      );
    case 'track-notify':
      return <NotifySetting {...p} />;
    default:
      return <PluginSetting {...p} />;
  }
}

function PluginSetting(p: BodyProps) {
  const { entry, name, desc, on } = p;
  const t = translations[p.lang];
  const plugin = pluginOf(entry.id);
  return (
    <SettingRow
      t={t}
      name={name}
      desc={desc}
      tag={plugin?.extra && t[`pluginCat_${plugin.extra}`]}
      options={PLUGIN_OPTIONS[entry.id] && (() => <PluginOptions id={entry.id} on={on} ctx={p} />)}
      defaultOpen={p.openOptions}
      openWhen={on && NEEDS_SETUP.has(entry.id)}
    >
      {plugin?.always ? (
        <span className="plugin-desc">{t.settingAlwaysOn}</span>
      ) : (
        <Switch on={on} label={name} onChange={p.onToggle} />
      )}
    </SettingRow>
  );
}

function useBlockedNote(on: boolean, lang: Language): string {
  const [blocked, setBlocked] = useState(false);
  useEffect(() => {
    if (on) void invoke<boolean>('song_notify_blocked').then(setBlocked, () => undefined);
  }, [on]);
  return on && blocked ? ` ${translations[lang].notifyBlocked}` : '';
}

function NotifySetting(p: BodyProps) {
  return <PluginSetting {...p} desc={p.desc + useBlockedNote(p.on, p.lang)} />;
}

function ReleaseNotifySetting(p: BodyProps) {
  const note = useBlockedNote(releaseNotify.useValue(), p.lang);
  return <FlagSetting {...p} flag={releaseNotify} desc={p.desc + note} />;
}

function FlagSetting({
  flag,
  lang,
  name,
  desc,
}: BodyProps & { flag: NonNullable<SettingEntry['flag']> }) {
  const on = flag.useValue();
  return (
    <SettingRow t={translations[lang]} name={name} desc={desc}>
      <Switch on={on} label={name} onChange={() => flag.set(!on)} />
    </SettingRow>
  );
}

function RememberLogin({ lang, name, desc, onRememberLogin }: BodyProps) {
  const [on, setOn] = useState(getRememberLogin);
  return (
    <SettingRow
      t={translations[lang]}
      name={name}
      desc={
        <>
          {desc}
          {on && <LinuxNote t={translations[lang]} about="noKeyring" />}
        </>
      }
    >
      <Switch
        on={on}
        label={name}
        onChange={() => {
          setOn(!on);
          setRememberLogin(!on);
          if (on) void invoke('forget_ytm_session_file').catch(() => undefined);
          else void onRememberLogin();
        }}
      />
    </SettingRow>
  );
}

function Balance({ name, desc }: BodyProps) {
  const value = useBalance();
  const side = value ? ` ${value < 0 ? 'L' : 'R'}` : '';
  return (
    <RangeRow
      label={name}
      desc={desc}
      min={-100}
      max={100}
      step={5}
      value={value}
      shown={`${Math.abs(value)}%${side}`}
      onChange={setBalance}
    />
  );
}

function LyricsOffset({ name, desc }: BodyProps) {
  const [ms, setMs] = useState(() => getLyricsSyncOffset());
  return (
    <RangeRow
      label={name}
      desc={desc}
      min={LYRICS_SYNC_OFFSET_MIN}
      max={LYRICS_SYNC_OFFSET_MAX}
      step={LYRICS_SYNC_OFFSET_STEP}
      value={ms}
      shown={`${ms > 0 ? '+' : ''}${ms} ms`}
      onChange={(v) => {
        setMs(v);
        setLyricsSyncOffset(v);
      }}
    />
  );
}

function UpdateRow({ lang, name, update }: BodyProps) {
  const t = translations[lang];
  const { version, status, busy, installing } = update;
  const text = status && {
    newer: t.updateAvailableTag.replace('{tag}', () => status.tag || ''),
    ahead: t.updateAhead
      .replace('{current}', () => version)
      .replace('{tag}', () => status.tag || ''),
    current: `${t.upToDate} (${status.tag})`,
    unpublished: t.updateNotPublished,
    failed: t.updateCheckFailed,
  };
  const tone = { newer: 'success', current: 'success', ahead: 'info', unpublished: 'info' };
  return (
    <SettingRow
      t={t}
      name={name}
      desc={
        <>
          {t.appVersion} {version}
          {status && text && (
            <span
              className={`settings-update-status tone-${status.kind === 'failed' ? 'error' : tone[status.kind]}`}
              role="status"
            >
              {text[status.kind]}
            </span>
          )}
        </>
      }
    >
      {status?.installable ? (
        <button
          type="button"
          className="np-create-btn"
          disabled={installing !== false}
          onClick={update.onInstall}
        >
          {installing === false
            ? t.updateNow
            : `${t.updateDownloading}${installing != null ? ` ${installing}%` : ''}`}
        </button>
      ) : (
        <button type="button" className="np-cancel-btn" disabled={busy} onClick={update.onCheck}>
          {busy ? t.checkingUpdates : t.checkUpdatesShort}
        </button>
      )}
    </SettingRow>
  );
}

function LicenseRow({ lang, name, desc, update }: BodyProps) {
  const t = translations[lang];
  const [open, setOpen] = useState(false);
  return (
    <SettingRow t={t} name={name} desc={desc}>
      {/* AGPL: źródło tej wersji, która działa, a nie bieżące main */}
      <button
        type="button"
        className="np-cancel-btn"
        onClick={() => void openUrl(`https://github.com/${GITHUB_REPO}/tree/v${update.version}`)}
      >
        {t.licenseView}
      </button>
      <button type="button" className="np-cancel-btn" onClick={() => setOpen(true)}>
        {t.licenseRead}
      </button>
      {open && <LicenseDialog t={t} onClose={() => setOpen(false)} />}
    </SettingRow>
  );
}
