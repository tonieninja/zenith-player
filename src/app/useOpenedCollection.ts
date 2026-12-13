import { useCallback, useMemo } from 'react';
import { classifyPlaylist } from '../api/playlistManager';
import {
  invalidateLibraryCache,
  isEditablePlaylist,
  type OpenedCollection,
  toPlainPlaylistId,
  type Track,
  type TrackLikeStatus,
  ytmAction,
} from '../api/youtube';
import { pushToast } from '../components/Toast';
import { useLatest } from '../hooks/useLatest';
import type { Language, Strings } from '../i18n';
import { trackFilter } from '../plugins/hiddenTracks';
import { tracksLabel } from '../utils/playlists';
import { smartShuffle } from '../utils/smartShuffle';
import { browseIdFromMood, browseMoodId, isBrowseMood } from '../utils/tracks';
import { FAVORITES_ID } from './shared';
import type { FeedState } from './useFeedState';
import type { LibraryState } from './useLibraryState';
import type { Navigation } from './useNavigation';
import type { PlayerState } from './usePlayerState';
import type { PlayItems } from './usePlayItems';
import type { TrackActions } from './useTrackActions';
import type { TrackFilterState } from './useTrackFilter';

interface OpenedCollectionDeps {
  feeds: FeedState;
  player: PlayerState;
  library: LibraryState;
  lang: Language;
  t: Strings;
  filter: TrackFilterState;
  nav: Navigation;
  playItems: PlayItems;
  applyTrackRating: (
    next: TrackLikeStatus,
    picked?: Track,
    batch?: { tail: Promise<unknown> } | undefined
  ) => void;
  addCurrentToPlaylist: (pl: Track, allowDuplicate?: boolean, picked?: Track) => Promise<boolean>;
  trackActions: TrackActions;
}

export function useOpenedCollection({
  feeds,
  player,
  library,
  lang,
  t,
  filter,
  nav,
  playItems,
  applyTrackRating,
  addCurrentToPlaylist,
  trackActions,
}: OpenedCollectionDeps) {
  const { activeTab, lastCollectionRef } = nav;
  const { artistPage, activeMood, sections, browseTitle, feedSeqRef, setSections } = feeds;
  const { userPlaylists, libAccount, setLibSections } = library;
  const { filters, filterOn } = filter;
  const { removeFromOpenPlaylist } = trackActions;
  const { handleItemClick, handleCollectionClick } = playItems;
  const { setShuffleOn, originalQueueRef } = player;

  const artistHeader =
    activeTab === 'mood' && artistPage && browseIdFromMood(activeMood) === artistPage.id
      ? artistPage.header
      : null;

  // playlista, album albo ulubione: jedna sekcja samych utworów, którą lepiej czytać jako listę niż karuzelę
  const collectionPage = useMemo(() => {
    if (activeTab !== 'mood' || artistHeader || sections.length !== 1) return null;
    if (!isBrowseMood(activeMood) && activeMood !== FAVORITES_ID) return null;
    const section = sections[0];
    if (!section.items.length || !section.items.every((i) => i.type === 'track')) return null;
    const last = lastCollectionRef.current;
    const collection: Track =
      last && browseMoodId(last.id) === activeMood
        ? last
        : {
            id: activeMood ?? '',
            type: 'playlist',
            title: browseTitle || section.title,
            artist: '',
            cover: '',
          };
    return { collection, items: section.items };
  }, [activeTab, artistHeader, sections, activeMood, lastCollectionRef, browseTitle]);
  const collectionPlainId = collectionPage ? toPlainPlaylistId(collectionPage.collection.id) : null;
  // „zapisane” playlisty innych osób też są na liście użytkownika, a usuwać można tylko z własnej
  const ownPlaylist = userPlaylists.some(
    (p) =>
      toPlainPlaylistId(p.id) === collectionPlainId &&
      isEditablePlaylist(p.id) &&
      classifyPlaylist(p, libAccount?.name ?? null) === 'own'
  );
  const keepInCollection = useMemo(
    () => trackFilter(filters, filterOn, collectionPlainId),
    [filters, filterOn, collectionPlainId]
  );
  const shownCollectionItems = useMemo(
    () => collectionPage?.items.filter(keepInCollection) ?? [],
    [collectionPage, keepInCollection]
  );

  const removeOpenedRef = useLatest((tracks: Track[]) => {
    if (!collectionPage) return;
    if (ownPlaylist) return removeFromOpenPlaylist(tracks, collectionPage.collection);
    const batch = { tail: Promise.resolve<unknown>(null) };
    for (const x of tracks) applyTrackRating('INDIFFERENT', x, batch);
    pushToast(
      t.pmRemoved.replace('{count}', () => tracksLabel(tracks.length, t)),
      'success'
    );
  });
  const historyRemoval = {
    label: t.historyRemove,
    run: async (tracks: Track[]) => {
      const tokens = new Set(tracks.map((x) => x.historyToken));
      try {
        await ytmAction('feedback', { feedbackTokens: [...tokens] }, lang);
      } catch {
        pushToast(t.pmActionFailed, 'error');
        return false;
      }
      invalidateLibraryCache();
      setLibSections((prev) =>
        prev
          .map((s) => ({ ...s, items: s.items.filter((i) => !tokens.has(i.historyToken)) }))
          .filter((s) => s.items.length)
      );
      pushToast(
        t.pmRemoved.replace('{count}', () => tracksLabel(tracks.length, t)),
        'success'
      );
    },
  };

  const addSuggestedRef = useLatest(async (track: Track) => {
    const list = collectionPage?.collection;
    const page = feedSeqRef.current.mood;
    if (!list || !(await addCurrentToPlaylist(list, false, track))) return false;
    if (page === feedSeqRef.current.mood)
      setSections((prev) =>
        prev.map((s) =>
          s.items.some((i) => i.id === track.id) ? s : { ...s, items: [...s.items, track] }
        )
      );
    return true;
  });
  const addSuggested = useCallback((x: Track) => addSuggestedRef.current(x), [addSuggestedRef]);

  const removeLabel =
    activeMood === FAVORITES_ID ? t.ctxRemoveFav : ownPlaylist ? t.pmRemove : undefined;
  const collectionRemoval = useMemo(
    () =>
      removeLabel
        ? { label: removeLabel, run: (tracks: Track[]) => removeOpenedRef.current(tracks) }
        : undefined,
    [removeLabel, removeOpenedRef]
  );

  const playCollectionPage = useCallback(
    (mode: 'all' | 'shuffle', items: Track[]) => {
      if (!collectionPage || !items.length) return;
      const list = mode === 'shuffle' ? smartShuffle(items) : items;
      void handleItemClick(list[0], collectionPage.collection.title, list);
      if (mode === 'shuffle') {
        setShuffleOn(true);
        originalQueueRef.current = items;
      }
    },
    [collectionPage, handleItemClick, originalQueueRef, setShuffleOn]
  );

  const playCollectionRadio = useCallback(
    (c: OpenedCollection) =>
      void handleCollectionClick(
        {
          id: `RDAMPL${c.playlistId}`,
          type: 'playlist',
          title: c.title,
          artist: '',
          cover: c.cover,
        },
        { sourceId: toPlainPlaylistId(c.id) }
      ),
    [handleCollectionClick]
  );

  return {
    artistHeader,
    collectionPage,
    ownPlaylist,
    keepInCollection,
    shownCollectionItems,
    historyRemoval,
    addSuggested,
    collectionRemoval,
    playCollectionPage,
    playCollectionRadio,
  };
}

export type OpenedCollectionState = ReturnType<typeof useOpenedCollection>;
