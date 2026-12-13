import { useCallback, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { forgetAccount, listAccounts, listChannels } from '../api/accounts';
import {
  clearAuthCache,
  clearCaches,
  clearHomeBrowseCache,
  getRememberLogin,
  invalidateLibraryCache,
  isLoggedIn,
  lastSessionCheckWasInconclusive,
  lastSessionCheckWasNetworkError,
  resolveLoginState,
  waitForLogin,
} from '../api/youtube';
import { pushToast } from '../components/Toast';
import { type Language, type Strings, translations } from '../i18n';
import { pluginManager } from '../plugins';
import { appWindow, FEED_LOADING_INITIAL } from './shared';
import type { Dialogs } from './useDialogs';
import type { FeedState } from './useFeedState';
import type { HomeFeed } from './useHome';
import type { LibraryActions } from './useLibrary';
import type { LibraryState } from './useLibraryState';
import type { PlayerState } from './usePlayerState';

const YTM_HISTORY_ASKED = 'zenith_ytm_history_asked';

interface AccountDeps {
  feeds: FeedState;
  player: PlayerState;
  dialogs: Dialogs;
  library: LibraryState;
  lang: Language;
  t: Strings;
  persistSessionIfWanted: () => Promise<void>;
  home: HomeFeed;
  libraryActions: LibraryActions;
}

export function useAccount({
  feeds,
  player,
  dialogs,
  library,
  lang,
  t,
  persistSessionIfWanted,
  home,
  libraryActions,
}: AccountDeps) {
  const {
    setIsOffline,
    setSessionExpired,
    setLibAuthed,
    setUserPlaylists,
    setLibAccount,
    setAuthBootstrapping,
    libAuthedRef,
    loginFinishingRef,
    loginDoneRef,
    setLoginBusy,
    loginClosingRef,
    setLibCategory,
    libReqIdRef,
    setAccountLikes,
    setLibSections,
    setLibError,
    setLibLoading,
    setAccounts,
    addingAccountRef,
    expireSession,
    loginBusy,
  } = library;
  const { loadUserPlaylists, refreshAccountProfile, loadLibrary, userPlaylistsSeqRef } =
    libraryActions;
  const { homeKeyRef, loadHome } = home;
  const { setChannelPick } = dialogs;
  const {
    feedSeqRef,
    setHomeChips,
    setHomeHasMore,
    setSections,
    setHomeSections,
    setExploreSections,
    setQuickPicks,
    setFeedLoading,
  } = feeds;
  const { streamCacheRef } = player;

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
          restored = await invoke<boolean>('restore_ytm_session').catch((e: unknown) => {
            if (String(e).includes('keyring'))
              pushToast(translations[lang].keyringLocked, 'error', 12000);
            return false;
          });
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
  }, [
    lang,
    loadUserPlaylists,
    persistSessionIfWanted,
    refreshAccountProfile,
    setAuthBootstrapping,
    setIsOffline,
    setLibAccount,
    setLibAuthed,
    setSessionExpired,
    setUserPlaylists,
  ]);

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
  }, [
    lang,
    loadHome,
    loadUserPlaylists,
    refreshAccountProfile,
    libAuthedRef,
    setSessionExpired,
    setLibAuthed,
    homeKeyRef,
  ]);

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
      // biblioteka bywa na koncie marki, a logowanie wybiera zawsze główny kanał
      void listChannels(lang).then(
        (list) => list.length > 1 && setChannelPick(list),
        () => undefined
      );
    } finally {
      loginFinishingRef.current = false;
    }
  }, [
    lang,
    loadHome,
    loadLibrary,
    loadUserPlaylists,
    loginClosingRef,
    loginDoneRef,
    loginFinishingRef,
    persistSessionIfWanted,
    refreshAccountProfile,
    setChannelPick,
    setLibAuthed,
    setLibCategory,
    setLoginBusy,
    setSessionExpired,
  ]);

  const importBrowserSession = useCallback(async () => {
    loginDoneRef.current = false;
    await completeLogin();
    return loginDoneRef.current;
  }, [completeLogin, loginDoneRef]);

  const finalizeLoginFromPopup = useCallback(async () => {
    if (loginFinishingRef.current || loginDoneRef.current) return;
    const captured = await invoke<boolean>('capture_ytm_login_session').catch(() => false);
    if (!captured) return;
    await completeLogin();
  }, [completeLogin, loginDoneRef, loginFinishingRef]);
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
  }, [
    feedSeqRef,
    homeKeyRef,
    lang,
    libReqIdRef,
    loadHome,
    loginDoneRef,
    loginFinishingRef,
    setAccountLikes,
    setAccounts,
    setExploreSections,
    setFeedLoading,
    setHomeChips,
    setHomeHasMore,
    setHomeSections,
    setLibAccount,
    setLibAuthed,
    setLibCategory,
    setLibError,
    setLibLoading,
    setLibSections,
    setLoginBusy,
    setQuickPicks,
    setSections,
    setSessionExpired,
    setUserPlaylists,
    streamCacheRef,
    userPlaylistsSeqRef,
  ]);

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
    addingAccountRef,
    lang,
    setIsOffline,
    setLibAuthed,
    setLoginBusy,
    loginDoneRef,
    setSessionExpired,
    loadHome,
    loadLibrary,
    refreshAccountProfile,
    finalizeLoginFromPopup,
    loginClosingRef,
    loginFinishingRef,
    t.loginWindowTitle,
  ]);

  const cancelLogin = useCallback(async () => {
    loginDoneRef.current = true;
    setLoginBusy(false);
    await invoke('close_google_login').catch(() => undefined);
  }, [loginDoneRef, setLoginBusy]);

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
      expireSession();
      pushToast(translations[lang].sessionExpired, 'error');
    })();
  }, [
    lang,
    expireSession,
    setIsOffline,
    setSessionExpired,
    setLibAuthed,
    loadLibrary,
    loadUserPlaylists,
    refreshAccountProfile,
    loadHome,
  ]);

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
  }, [loginBusy, finalizeLoginFromPopup, loginDoneRef, loginFinishingRef]);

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

  return { importBrowserSession, handleLogout, handleLogin, cancelLogin, refreshAuth };
}

export type Account = ReturnType<typeof useAccount>;
