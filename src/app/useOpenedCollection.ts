import { useCallback, useMemo } from 'react';
import { collectionOf, removeFromCollection, tagOf, useOwnShelf } from '../api/library';
import { classifyPlaylist } from '../api/playlistManager';
import {
  invalidateLibraryCache,
  isEditablePlaylist,
  type LibraryCategory,
  type OpenedCollection,
  toPlainPlaylistId,
  type Track,
  type TrackLikeStatus,
  ytmAction,
} from '../api/youtube';
import { pushToast } from '../components/Toast';
import { useLatest } from '../hooks/useLatest';
import { errorText, type Language, type Strings } from '../i18n';
import { getMixSize, autoLiked } from '../plugins/autoDownloads';
import { refuseDownload } from '../plugins/downloadMarks';
import { trackFilter } from '../plugins/hiddenTracks';
import { deleteDownload, DOWNLOADS_ID } from '../plugins/offlineDownloads';
import { tracksLabel } from '../utils/playlists';
import { smartShuffle } from '../utils/smartShuffle';
import { browseIdFromMood, browseMoodId, isBrowseMood } from '../utils/tracks';
import { FAVORITES_ID } from './shared';
import type { FeedState } from './useFeedState';
import type { LibraryActions } from './useLibrary';
import type { LibraryState } from './useLibraryState';
import type { Navigation } from './useNavigation';
import type { PlayerState } from './usePlayerState';
import type { PlayItems } from './usePlayItems';
import type { TrackActions } from './useTrackActions';
import type { TrackFilterState } from './useTrackFilter';

/** Zakładki Biblioteki, które są jedną listą utworów. */
const TRACK_LISTS: Partial<Record<LibraryCategory, { id: string; title: keyof Strings }>> = {
  favorites: { id: FAVORITES_ID, title: 'favs' },
  songs: { id: '__songs', title: 'libSongs' },
  downloads: { id: DOWNLOADS_ID, title: 'settingDownloads' },
  local: { id: '__local', title: 'libLocal' },
  uploads: { id: '__uploads', title: 'libUploads' },
};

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
  loadLibrary: LibraryActions['loadLibrary'];
  askUploads: (tracks: Track[]) => void;
}

async function dropDownloads(tracks: Track[]) {
  for (const { id } of tracks) {
    await deleteDownload(id);
    // bez tego utwór usunięty ręcznie pobrałby się sam od nowa
    if (autoLiked.get() || getMixSize()) refuseDownload(id);
  }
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
  loadLibrary,
  askUploads,
}: OpenedCollectionDeps) {
  const { activeTab, lastCollectionRef } = nav;
  const { artistPage, activeMood, sections, browseTitle, feedSeqRef, setSections } = feeds;
  const { userPlaylists, libAccount, setLibSections, libSections, libCategory, libView } = library;
  const { filters, filterOn } = filter;
  const { removeFromOpenPlaylist } = trackActions;
  const { handleItemClick, handleCollectionClick } = playItems;
  const { setShuffleOn, originalQueueRef } = player;

  const artistHeader =
    activeTab === 'mood' && artistPage && browseIdFromMood(activeMood) === artistPage.id
      ? artistPage.header
      : null;

  const { collections } = useOwnShelf();
  const ownCollection = collections.find((c) => c.id === collectionOf(libView));
  const libraryList = useMemo(() => {
    if (activeTab !== 'library' || libSections.length > 1) return null;
    const items = libSections[0]?.items ?? [];
    const page = (id: string, title: string, artist = '') => ({
      collection: { id, type: 'playlist' as const, title, artist, cover: '' },
      items,
    });
    // pusta kolekcja też ma stronę, bo tam zmienia się jej nazwę i regułę; skasowana już nie
    if (libCategory === 'collections') {
      const tag = tagOf(libView);
      const title =
        libView === 'all' ? t.libAllSaved : tag !== null ? `#${tag}` : ownCollection?.name;
      return libView && title !== undefined ? page(libView, title) : null;
    }
    const list = TRACK_LISTS[libCategory];
    if (!list || !items.length || !items.every((i) => i.type === 'track')) return null;
    return page(list.id, t[list.title], libSections[0].strapline);
  }, [activeTab, libSections, libCategory, libView, ownCollection?.name, t]);

  // playlista albo album: jedna sekcja samych utworów, którą lepiej czytać jako listę niż karuzelę
  const browsedList = useMemo(() => {
    if (activeTab !== 'mood' || artistHeader || sections.length !== 1) return null;
    if (!isBrowseMood(activeMood)) return null;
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
  const collectionPage = libraryList || browsedList;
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
  // ukryty utwór dalej zajmuje miejsce na dysku, więc w pobranych zostaje
  const shownCollectionItems = useMemo(
    () =>
      collectionPage?.items.filter(
        collectionPage.collection.id === DOWNLOADS_ID ? () => true : keepInCollection
      ) ?? [],
    [collectionPage, keepInCollection]
  );

  const removeOpenedRef = useLatest(async (tracks: Track[]) => {
    if (!collectionPage) return false;
    if (ownPlaylist) return removeFromOpenPlaylist(tracks, collectionPage.collection);
    if (libCategory === 'uploads') {
      askUploads(tracks);
      return false;
    }
    const batch = { tail: Promise.resolve<unknown>(null) };
    try {
      if (ownCollection) await removeFromCollection(ownCollection.id, tracks);
      else if (libCategory === 'downloads') {
        await dropDownloads(tracks).finally(() => loadLibrary('downloads'));
      } else for (const x of tracks) applyTrackRating('INDIFFERENT', x, batch);
    } catch (e) {
      pushToast(errorText(t, e), 'error');
      return false;
    }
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

  const removeLabel = ownPlaylist
    ? t.pmRemove
    : !libraryList
      ? undefined
      : libCategory === 'favorites'
        ? t.ctxRemoveFav
        : libCategory === 'downloads'
          ? t.dlDelete
          : libCategory === 'uploads'
            ? t.upDelete
            : ownCollection && !ownCollection.rule
              ? t.libRemoveFromCollection
              : undefined;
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
