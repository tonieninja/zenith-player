import { useEffect, useRef } from 'react';
import { pushToast } from '../components/Toast';
import { currentLang, type Strings, translations } from '../i18n';
import { FAVORITES_MAX, mergeFavoriteTracks, persistFavorites } from '../utils/favorites';
import { FAVORITES_ID } from './shared';
import type { LibraryState } from './useLibraryState';

interface FavoritesSaveDeps {
  library: LibraryState;
  t: Strings;
}

export function useFavoritesSave({ library, t }: FavoritesSaveDeps) {
  const { savedTracks, accountLikes, libCategory, setLibSections } = library;

  const favSyncedRef = useRef(false);
  useEffect(() => {
    // pusta lista przy starcie to zwykle nieudany odczyt, a jej zapis skasowałby ulubione na dysku
    if (!favSyncedRef.current) {
      favSyncedRef.current = true;
      if (!savedTracks.length) return;
    }
    const body = JSON.stringify(savedTracks.slice(0, FAVORITES_MAX));
    localStorage.removeItem('zenith_saved');
    persistFavorites(body).catch(() =>
      pushToast(translations[currentLang()].pmSaveFailed, 'error')
    );
    try {
      localStorage.setItem('zenith_saved_tracks', body);
    } catch {
      localStorage.removeItem('zenith_saved_tracks');
    }
  }, [savedTracks]);

  useEffect(() => {
    if (libCategory !== 'favorites') return;
    const items = mergeFavoriteTracks(savedTracks, accountLikes);
    setLibSections(items.length ? [{ id: FAVORITES_ID, title: t.favs, items }] : []);
  }, [libCategory, savedTracks, accountLikes, t.favs, setLibSections]);
}
