import { lazy, Suspense } from 'react';
import type { Account } from '../app/useAccount';
import type { AppUpdate } from '../app/useAppUpdate';
import type { Dialogs } from '../app/useDialogs';
import type { FeedState } from '../app/useFeedState';
import type { HomeFeed } from '../app/useHome';
import type { LibraryState } from '../app/useLibraryState';
import type { Navigation } from '../app/useNavigation';
import type { PlayerState } from '../app/usePlayerState';
import type { PlayItems } from '../app/usePlayItems';
import type { PluginStatesBag } from '../app/usePluginStates';
import type { Language, Strings } from '../i18n';
import { resetOnboarding } from '../utils/onboarding';

const SettingsPage = lazy(() =>
  import('../components/settings/SettingsPage').then((m) => ({ default: m.SettingsPage }))
);

interface SettingsViewProps {
  feeds: FeedState;
  player: PlayerState;
  dialogs: Dialogs;
  library: LibraryState;
  lang: Language;
  t: Strings;
  persistSessionIfWanted: () => Promise<void>;
  update: AppUpdate;
  plugins: PluginStatesBag;
  nav: Navigation;
  home: HomeFeed;
  account: Account;
  playItems: PlayItems;
}

export function SettingsView({
  feeds,
  player,
  dialogs,
  library,
  lang,
  t,
  persistSessionIfWanted,
  update,
  plugins,
  nav,
  home,
  account,
  playItems,
}: SettingsViewProps) {
  const { settingsAt, setSettingsAt } = nav;
  const { pluginChoices, togglePlugin, discordClientId, saveDiscordClientId } = plugins;
  const { currentTrack } = player;
  const { handleItemClick } = playItems;
  const { libAuthed, libAccount } = library;
  const { handleLogin, importBrowserSession } = account;
  const { setLogoutAsk, setPmOpen, setTasteOpen, setMoveLink, setShowOnboarding } = dialogs;
  const { changeLanguage, changeRegion, showShelf } = home;
  const { hiddenShelves } = feeds;
  const {
    appVersion,
    updateStatus,
    updateBusy,
    updateInstalling,
    checkForAppUpdate,
    installAppUpdate,
  } = update;

  return (
    <Suspense fallback={null}>
      <SettingsPage
        lang={lang}
        target={settingsAt}
        onCategory={(cat) => setSettingsAt({ cat })}
        pluginStates={pluginChoices}
        togglePlugin={togglePlugin}
        currentTrack={currentTrack}
        onPlayTrack={(track, list) => void handleItemClick(track, t.settingDownloads, list)}
        onDownloads={nav.openDownloads}
        account={libAuthed ? (libAccount ?? { name: t.loggedIn }) : null}
        onSignIn={() => void handleLogin()}
        onSignOut={() => setLogoutAsk(true)}
        onTaste={() => setTasteOpen(true)}
        onMoveMusic={() => setMoveLink('')}
        onImportSession={importBrowserSession}
        onRememberLogin={persistSessionIfWanted}
        discordClientId={discordClientId}
        onDiscordClientId={saveDiscordClientId}
        onLanguage={changeLanguage}
        onRegion={changeRegion}
        hiddenShelves={hiddenShelves}
        onShowShelf={showShelf}
        onPlaylistManager={libAuthed ? () => setPmOpen(true) : undefined}
        onReplayOnboarding={() => {
          resetOnboarding();
          setShowOnboarding(true);
        }}
        update={{
          version: appVersion,
          status: updateStatus,
          busy: updateBusy,
          installing: updateInstalling,
          onCheck: () => void checkForAppUpdate(),
          onInstall: () => void installAppUpdate(),
        }}
      />
    </Suspense>
  );
}
