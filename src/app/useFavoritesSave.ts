import { useEffect, useRef } from 'react';
import { pushToast } from '../components/Toast';
import { currentLang, type Strings, translations } from '../i18n';
import { FAVORITES_MAX, mergeFavoriteTracks, persistFavorites } from '../utils/favorites';
import { FAVORITES_ID } from './shared';
import type { FeedState } from './useFeedState';
import type { LibraryState } from './useLibraryState';
import type { Navigation } from './useNavigation';

interface FavoritesSaveDeps {
  feeds: FeedState;
  library: LibraryState;
  t: Strings;
  nav: Navigation;
}

export function useFavoritesSave({ feeds, library, t, nav }: FavoritesSaveDeps) {
  const { savedTracks, accountLikes } = library;
  const { activeTab } = nav;
  const { activeMood, setSections } = feeds;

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
    if (activeTab !== 'mood' || activeMood !== FAVORITES_ID) return;
    const items = mergeFavoriteTracks(savedTracks, accountLikes);
    setSections(items.length ? [{ title: t.favs, items }] : []);
  }, [activeTab, activeMood, savedTracks, accountLikes, t.favs, setSections]);
}
