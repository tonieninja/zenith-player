import { useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import {
  type AccountInfo,
  type ChannelInfo,
  listAccounts,
  pickChannel,
  rememberAccount,
  switchAccount,
} from '../api/accounts';
import {
  clearAuthCache,
  clearCaches,
  clearHomeBrowseCache,
  invalidateLibraryCache,
  resolveLoginState,
} from '../api/youtube';
import { pushToast } from '../components/Toast';
import { type Language, translations } from '../i18n';
import type { Dialogs } from './useDialogs';
import type { FeedState } from './useFeedState';
import type { HomeFeed } from './useHome';
import type { LibraryActions } from './useLibrary';
import type { LibraryState } from './useLibraryState';
import type { PlayerState } from './usePlayerState';

interface AccountSwitchDeps {
  feeds: FeedState;
  player: PlayerState;
  dialogs: Dialogs;
  library: LibraryState;
  lang: Language;
  home: HomeFeed;
  libraryActions: LibraryActions;
  handleLogin: () => Promise<void>;
}

export function useAccountSwitch({
  feeds,
  player,
  dialogs,
  library,
  lang,
  home,
  libraryActions,
  handleLogin,
}: AccountSwitchDeps) {
  const {
    libAccount,
    addingAccountRef,
    libReqIdRef,
    setUserPlaylists,
    setAccountLikes,
    setLibSections,
    setLibAccount,
    setAccounts,
    setLibAuthed,
    setSessionExpired,
    setLibCategory,
  } = library;
  const { feedSeqRef } = feeds;
  const { userPlaylistsSeqRef, loadLibrary, loadUserPlaylists, refreshAccountProfile } =
    libraryActions;
  const { streamCacheRef } = player;
  const { homeKeyRef, loadHome } = home;
  const { setChannelPick } = dialogs;

  const addAccount = useCallback(async () => {
    if (libAccount) await rememberAccount(libAccount).catch(() => undefined);
    // czysty profil okna logowania, inaczej Google od razu wpuściłby na obecne konto
    await invoke('clear_login_webview_data').catch(() => undefined);
    addingAccountRef.current = true;
    await handleLogin();
  }, [addingAccountRef, handleLogin, libAccount]);

  const reloadAccount = useCallback(
    async (name: string) => {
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
        translations[lang].accountSwitched.replace('{name}', () => name),
        'success'
      );
      loadHome(lang);
      setLibCategory('landing');
      void loadLibrary('landing');
      void loadUserPlaylists();
      void refreshAccountProfile();
    },
    [
      feedSeqRef,
      homeKeyRef,
      lang,
      libReqIdRef,
      loadHome,
      loadLibrary,
      loadUserPlaylists,
      refreshAccountProfile,
      setAccountLikes,
      setAccounts,
      setLibAccount,
      setLibAuthed,
      setLibCategory,
      setLibSections,
      setSessionExpired,
      setUserPlaylists,
      streamCacheRef,
      userPlaylistsSeqRef,
    ]
  );

  const switchToAccount = useCallback(
    async (a: AccountInfo) => {
      try {
        await switchAccount(a.id);
      } catch {
        pushToast(translations[lang].accountSwitchFailed, 'error');
        return;
      }
      await reloadAccount(a.name);
    },
    [lang, reloadAccount]
  );

  const switchToChannel = useCallback(
    async (to: ChannelInfo, from?: ChannelInfo) => {
      setChannelPick(null);
      try {
        await pickChannel(to);
        clearAuthCache();
        if (!(await resolveLoginState(lang, true))) throw new Error('channel refused');
      } catch {
        if (from) await pickChannel(from).catch(() => undefined);
        clearAuthCache();
        pushToast(translations[lang].accountChannelFailed, 'error');
        return;
      }
      await reloadAccount(to.name);
    },
    [lang, reloadAccount, setChannelPick]
  );

  return { addAccount, switchToAccount, switchToChannel };
}

export type AccountSwitch = ReturnType<typeof useAccountSwitch>;
