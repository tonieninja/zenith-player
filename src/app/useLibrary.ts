import { useCallback, useEffect, useEffectEvent, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { listAccounts, rememberAccount } from '../api/accounts';
import { loadShelfTracks, useOwnShelf } from '../api/library';
import { loadLocalLibrary } from '../api/localLibrary';
import { deleteUploads, type UploadProgress, uploadSummary } from '../api/uploads';
import {
  clearAuthCache,
  extendLibrarySections,
  getAccountProfile,
  getLibrary,
  getUserPlaylists,
  invalidateLibraryCache,
  isLoggedIn,
  isOwnCategory,
  type LibraryCategory,
  loadPlaylistItems,
  type OwnCategory,
  peekLibraryCache,
  prefetchLibrary,
  type Section,
  SessionExpiredError,
  type Track,
} from '../api/youtube';
import { pushToast } from '../components/Toast';
import { errorText, type Language, translations } from '../i18n';
import {
  DOWNLOADS_ID,
  entryToTrack,
  formatBytes,
  listDownloads,
  onDownloadProgress,
} from '../plugins/offlineDownloads';
import { TRANSFER_SAVED } from '../api/transfer';
import { mergeFavoriteTracks } from '../utils/favorites';
import { guestSections, ownHistory } from '../utils/guestLibrary';
import { tracksLabel } from '../utils/playlists';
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
    libView,
    libReqIdRef,
    setLibError,
    setLibSections,
    setLibLoading,
    setLibAuthed,
    savedTracksRef,
    setSavedTracks,
    setSessionExpired,
    authBootstrapping,
    libAuthed,
    accountLikes,
    setAccountLikes,
    likesAtRef,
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

  useEffect(() => {
    const saved = (e: Event) => {
      const own = (e as CustomEvent<Track[]>).detail;
      if (own.length) setSavedTracks((prev) => mergeFavoriteTracks(own, prev));
      likesAtRef.current = 0;
      void loadUserPlaylists();
    };
    window.addEventListener(TRANSFER_SAVED, saved);
    return () => window.removeEventListener(TRANSFER_SAVED, saved);
  }, [likesAtRef, loadUserPlaylists, setSavedTracks]);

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

  const loadLikes = useCallback(async () => {
    // pełna lista polubionych to do 51 stron; przy każdym wejściu w zakładkę to proszenie się o limit zapytań
    if (accountLikes.length && Date.now() - likesAtRef.current < 3 * 60_000) return;
    const songs = (items: Track[]) => items.filter((x) => x.type === 'track');
    let likes: Track[] = [];
    if (await isLoggedIn()) {
      likes = songs((await loadPlaylistItems('VLLM', lang)).items);
      if (!likes.length) likes = songs((await getLibrary('songs', lang)).flatMap((x) => x.items));
    }
    likesAtRef.current = likes.length ? Date.now() : 0;
    setAccountLikes(likes);
  }, [accountLikes.length, lang, likesAtRef, setAccountLikes]);

  const loadOwn = useCallback(
    async (category: OwnCategory, reqId: number) => {
      const live = () => reqId === libReqIdRef.current;
      const show = (own: Section[], done = true) => {
        if (!live()) return false;
        // lista już na ekranie czeka na komplet, bo skrócona do pierwszej strony zgubiłaby przewinięcie
        setLibSections((prev) => (!done && prev[0] && prev[0].id === own[0]?.id ? prev : own));
        setLibLoading(false);
        return true;
      };
      const t = translations[lang];
      try {
        if (category === 'local') await loadLocalLibrary(t.libLocalSection, show);
        else if (category === 'heard') show(await ownHistory(t));
        else if (category === 'downloads') {
          const files = await listDownloads();
          const strapline = formatBytes(files.reduce((n, f) => n + f.size, 0));
          const items = files.map(entryToTrack);
          show(items.length ? [{ id: DOWNLOADS_ID, title: '', strapline, items }] : []);
        } else if (category === 'favorites') {
          // wiersze układa useFavoritesSave, razem z zapisanymi na tym komputerze
          if (savedTracksRef.current.length) setLibLoading(false);
          await loadLikes();
        } else if (libView) await loadShelfTracks(libView, '', show);
      } catch {
        if (live() && category !== 'favorites') setLibError(t.libraryLoadError);
      } finally {
        if (live()) setLibLoading(false);
      }
    },
    [
      lang,
      libReqIdRef,
      libView,
      loadLikes,
      savedTracksRef,
      setLibError,
      setLibLoading,
      setLibSections,
    ]
  );

  const loadLibrary = useCallback(
    async (category: LibraryCategory = libCategory) => {
      const reqId = ++libReqIdRef.current;
      setLibError(null);
      if (isOwnCategory(category)) return loadOwn(category, reqId);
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
            const own = await guestSections(category, savedTracksRef.current, lang);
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
        const show = (more: Section[]) => {
          if (reqId === libReqIdRef.current && more !== sections) setLibSections(more);
        };
        void extendLibrarySections(category, lang, sections, show).then(show);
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
      loadOwn,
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
  const open = activeTab === 'library' ? libCategory : null;
  // lista z tego komputera nie czeka na konto
  const ready = open !== null && (!authBootstrapping || isOwnCategory(open));
  const ownShelf = useOwnShelf();
  const shelfSeen = open === 'collections' ? ownShelf : null;
  useEffect(() => {
    if (ready) loadLibraryOnOpen(libCategory);
  }, [ready, libAuthed, libCategory, libView, shelfSeen]);
  useEffect(() => {
    if (open !== 'local') return;
    const off = listen<{ done: boolean }>('local-scan', (e) => {
      if (e.payload.done) loadLibraryOnOpen('local');
    });
    return () => void off.then((f) => f());
  }, [open]);
  useEffect(() => {
    if (open !== 'downloads') return;
    return onDownloadProgress((p) => {
      if (p.finished) loadLibraryOnOpen('downloads');
    });
  }, [open]);

  const [uploads, setUploads] = useState<UploadProgress | null>(null);
  const onUploads = useEffectEvent((now: UploadProgress) => {
    setUploads(now.report ? null : now);
    if (!now.report) return;
    const t = translations[lang];
    const { added, big, failed, expired } = now.report;
    const text = uploadSummary(now.report, t);
    if (text) pushToast(text, big.length + failed.length ? 'error' : 'success', 8000);
    if (expired) setSessionExpired(true);
    if (!added) return;
    invalidateLibraryCache();
    if (open === 'uploads' || open === 'uploadAlbums') void loadLibrary(open);
  });
  useEffect(() => {
    const off = listen<UploadProgress>('uploads', (e) => onUploads(e.payload));
    return () => void off.then((f) => f());
  }, []);
  const removeUploads = async (tracks: Track[]) => {
    const t = translations[lang];
    const { gone, error } = await deleteUploads(tracks, lang);
    if (error) pushToast(errorText(t, error), 'error');
    if (!gone.size) return;
    invalidateLibraryCache();
    setLibSections((prev) =>
      prev
        .map((s) => ({ ...s, items: s.items.filter((i) => !gone.has(i.id)) }))
        .filter((s) => s.items.length)
    );
    pushToast(
      t.pmRemoved.replace('{count}', () => tracksLabel(gone.size, t)),
      'success'
    );
  };

  return {
    uploads,
    removeUploads,
    userPlaylistsSeqRef,
    loadUserPlaylists,
    refreshAccountProfile,
    loadLibrary,
  };
}

export type LibraryActions = ReturnType<typeof useLibrary>;
