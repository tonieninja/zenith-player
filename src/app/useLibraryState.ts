import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { type AccountInfo, listAccounts } from '../api/accounts';
import type { AccountProfile, LibraryCategory, Section, Track } from '../api/youtube';
import { useLatest } from '../hooks/useLatest';
import { readSavedTracks } from '../utils/favorites';

export function useLibraryState() {
  const [libAuthed, setLibAuthed] = useState(false);
  const [sessionExpired, setSessionExpired] = useState(false);
  const [isOffline, setIsOffline] = useState(() => !navigator.onLine);
  useEffect(() => {
    const on = () => setIsOffline(false);
    const off = () => setIsOffline(true);
    window.addEventListener('online', on);
    window.addEventListener('offline', off);
    return () => {
      window.removeEventListener('online', on);
      window.removeEventListener('offline', off);
    };
  }, []);
  const [authBootstrapping, setAuthBootstrapping] = useState(true);
  const [libError, setLibError] = useState<string | null>(null);
  const [libAccount, setLibAccount] = useState<AccountProfile | null>(null);
  const [accounts, setAccounts] = useState<AccountInfo[]>([]);
  useEffect(() => {
    void listAccounts().then(setAccounts);
  }, []);
  const [loginBusy, setLoginBusy] = useState(false);
  const [userPlaylists, setUserPlaylists] = useState<Track[]>([]);
  const [libSections, setLibSections] = useState<Section[]>([]);
  const expireSession = useCallback(() => {
    setLibAuthed(false);
    setUserPlaylists([]);
    setLibAccount(null);
    setLibSections([]);
    setSessionExpired(true);
  }, []);
  const [libLoading, setLibLoading] = useState(false);
  const [libCategory, setLibCategory] = useState<LibraryCategory>('landing');
  const libReqIdRef = useRef(0);
  const loginFinishingRef = useRef(false);
  const loginClosingRef = useRef(false);
  const loginDoneRef = useRef(false);
  // „Dodaj konto” otwiera logowanie mimo ważnej sesji obecnego konta
  const addingAccountRef = useRef(false);

  const [savedTracks, setSavedTracks] = useState<Track[]>(() =>
    readSavedTracks(localStorage.getItem('zenith_saved_tracks'))
  );
  const [accountLikes, setAccountLikes] = useState<Track[]>([]);
  const likedIdSet = useMemo(() => {
    const ids = new Set(savedTracks.map((x) => x.id));
    for (const x of accountLikes) ids.add(x.id);
    return ids;
  }, [savedTracks, accountLikes]);
  const likedIdSetRef = useLatest(likedIdSet);
  const savedTracksRef = useLatest(savedTracks);
  const libAuthedRef = useLatest(libAuthed);

  return {
    libAuthed,
    setLibAuthed,
    sessionExpired,
    setSessionExpired,
    isOffline,
    setIsOffline,
    authBootstrapping,
    setAuthBootstrapping,
    libError,
    setLibError,
    libAccount,
    setLibAccount,
    accounts,
    setAccounts,
    loginBusy,
    setLoginBusy,
    userPlaylists,
    setUserPlaylists,
    libSections,
    setLibSections,
    expireSession,
    libLoading,
    setLibLoading,
    libCategory,
    setLibCategory,
    libReqIdRef,
    loginFinishingRef,
    loginClosingRef,
    loginDoneRef,
    addingAccountRef,
    savedTracks,
    setSavedTracks,
    accountLikes,
    setAccountLikes,
    likedIdSet,
    likedIdSetRef,
    savedTracksRef,
    libAuthedRef,
  };
}

export type LibraryState = ReturnType<typeof useLibraryState>;
