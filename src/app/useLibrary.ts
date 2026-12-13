import { useCallback, useEffect, useEffectEvent, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import { listAccounts, rememberAccount } from '../api/accounts';
import { loadLocalLibrary } from '../api/localLibrary';
import {
  clearAuthCache,
  extendLibrarySections,
  getAccountProfile,
  getLibrary,
  getUserPlaylists,
  isLoggedIn,
  type LibraryCategory,
  peekLibraryCache,
  prefetchLibrary,
  type Section,
  SessionExpiredError,
} from '../api/youtube';
import { nextLibraryViewState } from '../constants/library';
import { type Language, translations } from '../i18n';
import { guestSections } from '../utils/guestLibrary';
import type { LibraryState } from './useLibraryState';
import type { Navigation } from './useNavigation';

interface LibraryDeps {
  library: LibraryState;
  lang: Language;
  nav: Navigation;
}

export function useLibrary({ library, lang, nav }: LibraryDeps) {
  const {
    setUserPlaylists,
    setLibAccount,
    setAccounts,
    libCategory,
    libReqIdRef,
    setLibError,
    setLibSections,
    setLibLoading,
    setLibAuthed,
    savedTracksRef,
    setSessionExpired,
    authBootstrapping,
    libAuthed,
    setLibCategory,
  } = library;
  const { activeTab } = nav;

  const userPlaylistsSeqRef = useRef(0);
  const loadUserPlaylists = useCallback(async () => {
    // odpowiedź sprzed wylogowania albo starsza od nowszego zapytania nie może nadpisać list
    const seq = ++userPlaylistsSeqRef.current;
    if (!(await isLoggedIn())) {
      if (seq === userPlaylistsSeqRef.current) setUserPlaylists([]);
      return;
    }
    const playlists = await getUserPlaylists(lang);
    if (seq === userPlaylistsSeqRef.current) setUserPlaylists(playlists);
  }, [lang, setUserPlaylists]);

  const refreshAccountProfile = useCallback(async () => {
    if (!(await isLoggedIn())) {
      setLibAccount(null);
      return;
    }
    const profile = await getAccountProfile(lang);
    if (!profile) return;
    setLibAccount(profile);
    // każde wczytanie profilu odświeża zapis konta, więc lista zna też sesję sprzed dodania nowego
    void rememberAccount(profile)
      .then(listAccounts)
      .then(setAccounts)
      .catch(() => undefined);
  }, [lang, setAccounts, setLibAccount]);

  const loadLibrary = useCallback(
    async (category: LibraryCategory = libCategory) => {
      const reqId = ++libReqIdRef.current;
      setLibError(null);
      if (category === 'local') {
        // pliki z dysku nie potrzebują konta YouTube Music
        const show = (local: Section[], done: boolean) => {
          if (reqId !== libReqIdRef.current) return false;
          // lista już na ekranie czeka na komplet, bo skrócona do pierwszej strony zgubiłaby przewinięcie
          setLibSections((prev) => (!done && prev[0]?.id === 'local' ? prev : local));
          setLibLoading(false);
          return true;
        };
        await loadLocalLibrary(translations[lang].libLocalSection, show).catch(() =>
          show([], true)
        );
        return;
      }
      const cached = peekLibraryCache(category, lang);
      if (cached?.length) {
        setLibSections(cached);
        setLibLoading(false);
      } else {
        setLibLoading(true);
      }
      const safety = window.setTimeout(() => {
        if (reqId === libReqIdRef.current) setLibLoading(false);
      }, 8000);
      try {
        if (!(await isLoggedIn())) {
          clearAuthCache();
          if (!(await isLoggedIn())) {
            if (reqId !== libReqIdRef.current) return;
            setLibAuthed(false);
            const own = await guestSections(category, savedTracksRef.current, translations[lang]);
            if (reqId === libReqIdRef.current) setLibSections(own);
            return;
          }
        }
        if (reqId !== libReqIdRef.current) return;
        let sections = await getLibrary(category, lang);
        if (sections.length === 0) {
          await new Promise((r) => setTimeout(r, 400));
          clearAuthCache();
          sections = await getLibrary(category, lang, { bypassCache: true, strict: true });
        }
        void loadUserPlaylists();
        void refreshAccountProfile();
        if (reqId !== libReqIdRef.current) return;
        setLibSections(sections);
        setLibLoading(false);
        window.clearTimeout(safety);
        prefetchLibrary(lang, category);
        void extendLibrarySections(category, lang, sections).then((more) => {
          if (reqId !== libReqIdRef.current) return;
          if (more !== sections) setLibSections(more);
        });
      } catch (e) {
        if (reqId === libReqIdRef.current && e instanceof SessionExpiredError) {
          setLibAuthed(false);
          setLibSections([]);
          setSessionExpired(true);
        } else if (reqId === libReqIdRef.current && !cached?.length) {
          setLibSections([]);
          setLibError(translations[lang].libraryLoadError);
        }
      } finally {
        window.clearTimeout(safety);
        if (reqId === libReqIdRef.current) {
          setLibLoading(false);
        }
      }
    },
    [
      lang,
      libCategory,
      libReqIdRef,
      loadUserPlaylists,
      refreshAccountProfile,
      savedTracksRef,
      setLibAuthed,
      setLibError,
      setLibLoading,
      setLibSections,
      setSessionExpired,
    ]
  );

  const loadLibraryOnOpen = useEffectEvent((category: LibraryCategory) => {
    void loadLibrary(category);
  });
  useEffect(() => {
    if (activeTab === 'library' && !authBootstrapping) loadLibraryOnOpen(libCategory);
  }, [activeTab, libAuthed, authBootstrapping, libCategory]);
  useEffect(() => {
    if (activeTab !== 'library' || libCategory !== 'local') return;
    const off = listen<{ done: boolean }>('local-scan', (e) => {
      if (e.payload.done) loadLibraryOnOpen('local');
    });
    return () => void off.then((f) => f());
  }, [activeTab, libCategory]);

  const changeLibCategory = useCallback(
    (category: LibraryCategory) => {
      const plan = nextLibraryViewState(libCategory, category);
      if (!plan.clear) return;
      setLibSections([]);
      setLibLoading(true);
      setLibCategory(plan.category);
    },
    [libCategory, setLibCategory, setLibLoading, setLibSections]
  );

  return {
    userPlaylistsSeqRef,
    loadUserPlaylists,
    refreshAccountProfile,
    loadLibrary,
    changeLibCategory,
  };
}

export type LibraryActions = ReturnType<typeof useLibrary>;
