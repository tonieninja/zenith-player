import {
  type RefObject,
  useCallback,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from 'react';
import { invoke } from '@tauri-apps/api/core';
import { LifeBuoy, Maximize2, Minus, Square, UserCircle, VenetianMask, X } from 'lucide-react';
import { forgetAccount, listAccounts } from '../../api/accounts';
import type { Track } from '../../api/youtube';
import { appWindow, IS_MAC } from '../../app/shared';
import type { Account } from '../../app/useAccount';
import type { AccountSwitch } from '../../app/useAccountSwitch';
import type { Dialogs } from '../../app/useDialogs';
import type { LibraryState } from '../../app/useLibraryState';
import type { MusicLinks } from '../../app/useMusicLinks';
import type { Navigation } from '../../app/useNavigation';
import { currentLang, type Language, type Strings, translations } from '../../i18n';
import { isPrivate, setPrivate, subscribePrivate } from '../../plugins/privateSession';
import { snapHoverEnd, snapHoverStart } from '../../utils/snapLayouts';
import { installMaximizeStateHandler } from '../../utils/windowOcclusion';
import { SearchBox, type SearchBoxHandle } from '../search/SearchBox';
import { pushToast } from '../Toast';
import { PopoverMenu } from '../ui/PopoverMenu';

interface TitleBarProps {
  nav: Navigation;
  account: Account;
  accountSwitch: AccountSwitch;
  links: MusicLinks;
  library: LibraryState;
  dialogs: Dialogs;
  searchInputRef: RefObject<HTMLInputElement | null>;
  searchBoxRef: RefObject<SearchBoxHandle | null>;
  lang: Language;
  t: Strings;
  handleSearch: (
    rawQuery: string,
    language?: 'en' | 'pl' | 'de' | 'es' | 'fr' | 'pt-BR' | 'it'
  ) => void;
  pickSuggestion: (item: Track) => undefined;
}

export function TitleBar({
  nav,
  account,
  accountSwitch,
  links,
  library,
  dialogs,
  searchInputRef,
  searchBoxRef,
  lang,
  t,
  handleSearch,
  pickSuggestion,
}: TitleBarProps) {
  const { openDownloads } = nav;
  const { handleLogin } = account;
  const { addAccount, switchToAccount } = accountSwitch;
  const { openMusicLink, hearing } = links;
  const { libAuthed, isOffline, libAccount, accounts, setAccounts } = library;
  const { setLogoutAsk, setChannelPick, setPaletteOpen } = dialogs;
  const openPalette = useCallback(() => setPaletteOpen(true), [setPaletteOpen]);
  const [isMaximized, setIsMaximized] = useState(false);
  const macDblClickAt = useRef<[number, number] | null>(null);
  const [safeMode, setSafeMode] = useState(false);
  useEffect(() => {
    void invoke<boolean>('safe_mode').then(
      (on) => {
        setSafeMode(on);
        if (on) pushToast(translations[currentLang()].safeModeHint, 'info', 20000);
      },
      () => undefined
    );
  }, []);
  const privateOn = useSyncExternalStore(subscribePrivate, isPrivate);
  useEffect(() => installMaximizeStateHandler(setIsMaximized), []);
  return (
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
          onPalette={openPalette}
          hearing={hearing}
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
                ...(libAuthed && !isOffline
                  ? [
                      {
                        key: 'channel',
                        label: t.accountChannels,
                        onSelect: () => setChannelPick([]),
                      },
                    ]
                  : []),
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
              {isOffline ? t.offlineBadge : libAuthed ? (libAccount?.name ?? t.loggedIn) : t.login}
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
  );
}
