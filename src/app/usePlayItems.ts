import { useCallback } from 'react';
import {
  getArtistPage,
  isGeneratedMixId,
  loadPlaylistItems,
  type Section,
  toPlainPlaylistId,
  type Track,
} from '../api/youtube';
import type { ArtistPlayMode } from '../components/feed/ArtistView';
import { pushToast } from '../components/Toast';
import { type Language, translations } from '../i18n';
import { isAlbumCollectionId } from '../plugins/crossfade';
import { dropExplicit } from '../plugins/hideExplicit';
import { asSource } from '../utils/queue';
import { smartShuffle } from '../utils/smartShuffle';
import { itemClickPlan, playingFromItem, withCollectionMeta } from '../utils/tracks';
import type { ArtistPageState } from '../utils/uiSnapshot';
import { artistSongsTrack } from './shared';
import type { Browse } from './useBrowse';
import type { FeedState } from './useFeedState';
import type { Navigation } from './useNavigation';
import type { Playback } from './usePlayback';
import type { PlayerState } from './usePlayerState';

interface PlayItemsDeps {
  feeds: FeedState;
  player: PlayerState;
  lang: Language;
  nav: Navigation;
  browse: Browse;
  playback: Playback;
  resetRadio: () => void;
  loadRadioChips: (videoId: string, playlistId: string) => void;
}

export function usePlayItems({
  feeds,
  player,
  lang,
  nav,
  browse,
  playback,
  resetRadio,
  loadRadioChips,
}: PlayItemsDeps) {
  const { openCollectionPage, openBrowsePage } = browse;
  const {
    collectionReqRef,
    queueRef,
    setQueue,
    setQueueIndex,
    setShuffleOn,
    originalQueueRef,
    setPlayingFrom,
    playingFromIdRef,
    playingAlbumRef,
    playingFrom,
  } = player;
  const { openPlayer, lastCollectionRef } = nav;
  const { loadTrack } = playback;
  const { artistPage, sections } = feeds;

  const handleCollectionClick = useCallback(
    async (collection: Track, opts?: { shuffle?: boolean; sourceId?: string }) => {
      if (toPlainPlaylistId(collection.id) === 'SE') {
        await openCollectionPage(collection);
        return;
      }

      const req = ++collectionReqRef.current;
      const L = translations[lang];
      const slowHint = window.setTimeout(() => {
        if (req === collectionReqRef.current) {
          pushToast(
            L.openingPlaylist.replace('{name}', () => collection.title),
            'info',
            2000
          );
        }
      }, 700);
      const sourceId = opts?.sourceId ?? toPlainPlaylistId(collection.id);
      const start = (itemsWithCover: Track[]) => {
        window.clearTimeout(slowHint);
        const list = opts?.shuffle ? smartShuffle(itemsWithCover) : itemsWithCover;
        queueRef.current = list;
        setQueue(list);
        setQueueIndex(0);
        setShuffleOn(!!opts?.shuffle);
        originalQueueRef.current = opts?.shuffle ? itemsWithCover : null;
        setPlayingFrom(collection.title);
        playingFromIdRef.current = sourceId;
        resetRadio();
        if (isGeneratedMixId(collection.id) && list[0]) {
          loadRadioChips(list[0].id, toPlainPlaylistId(collection.id));
        }
        // lista utworów wykonawcy ma id OLAK5uy jak album, ale to składanka, więc bez gapless i z crossfade
        playingAlbumRef.current =
          !opts?.sourceId && (collection.type === 'album' || isAlbumCollectionId(collection.id));
        openPlayer();
        return loadTrack(list[0]);
      };
      // bez losowania gramy już z pierwszej strony; długa lista doczytuje się kilkanaście sekund
      let started: Track[] | null = null;
      const onPage = opts?.shuffle
        ? undefined
        : (items: Track[]) => {
            if (started || !items.length || req !== collectionReqRef.current) return;
            const page = dropExplicit(withCollectionMeta(collection, items, L.variousArtists));
            if (!page.length) return;
            started = page;
            void start(started);
          };
      try {
        openPlayer();
        const res = await loadPlaylistItems(
          collection.id,
          lang,
          onPage,
          () => req !== collectionReqRef.current
        );
        if (req !== collectionReqRef.current) return;
        const first = started as Track[] | null;
        if (first) {
          const all = dropExplicit(withCollectionMeta(collection, res.items, L.variousArtists));
          if (all.length <= first.length || playingFromIdRef.current !== sourceId) return;
          const tail = all.slice(first.length);
          const q = queueRef.current;
          const have = new Set(q.map((t) => t.id));
          const next =
            q === first ? [...q, ...tail] : [...q, ...tail.filter((t) => !have.has(t.id))];
          queueRef.current = next;
          setQueue(next);
          return;
        }
        const all = dropExplicit(withCollectionMeta(collection, res.items, L.variousArtists));
        if (!all.length) {
          await openCollectionPage(collection);
          return;
        }
        await start(all);
      } catch {
        if (req === collectionReqRef.current) pushToast(L.playlistOpenFailed, 'error');
      } finally {
        window.clearTimeout(slowHint);
      }
    },
    [
      collectionReqRef,
      lang,
      openCollectionPage,
      queueRef,
      setQueue,
      setQueueIndex,
      setShuffleOn,
      originalQueueRef,
      setPlayingFrom,
      playingFromIdRef,
      resetRadio,
      playingAlbumRef,
      openPlayer,
      loadTrack,
      loadRadioChips,
    ]
  );

  const handleItemClick = useCallback(
    async (
      track: Track,
      sectionTitle?: string,
      sectionItems?: Track[],
      play = false,
      startAt = 0
    ) => {
      const plan = itemClickPlan(track, play);
      if (plan.kind === 'browse-page') {
        // parser karuzel nie zna strony albumu ani playlisty i zrobiłby z niej sekcję z jednym utworem
        if (track.type === 'artist' || track.type === 'profile') openBrowsePage(track);
        else void openCollectionPage(track);
        return;
      }
      if (plan.kind === 'play-collection') {
        await handleCollectionClick(track);
        return;
      }
      // wybór użytkownika unieważnia playlistę, która jeszcze się wczytuje
      ++collectionReqRef.current;
      resetRadio();
      openPlayer();
      const items = asSource(sectionItems || []).filter(
        (i) =>
          (i.type === 'track' || /^[\w-]{11}$/.test(i.id)) &&
          (i.id === track.id || dropExplicit([i]).length > 0)
      );
      setShuffleOn(false);
      originalQueueRef.current = null;
      if (items.length > 0) {
        const idx = Math.max(
          0,
          items.findIndex((i) => i.id === track.id)
        );
        setQueue(items);
        setQueueIndex(idx);
        setPlayingFrom(sectionTitle || null);
      } else {
        setQueue(asSource([track]));
        setQueueIndex(0);
        setPlayingFrom(null);
      }
      // utwór ze strony albumu gra dalej bez przerw, tak jak album puszczony w całości
      const col = lastCollectionRef.current;
      const fromPage =
        !!col && !!sectionTitle && col.title === sectionTitle && col.type !== 'artist';
      const fromAlbum = fromPage && (col.type === 'album' || isAlbumCollectionId(col.id));
      playingFromIdRef.current = fromPage ? toPlainPlaylistId(col.id) : null;
      playingAlbumRef.current = fromAlbum;
      await loadTrack(track, true, undefined, startAt);
    },
    [
      collectionReqRef,
      resetRadio,
      openPlayer,
      setShuffleOn,
      originalQueueRef,
      lastCollectionRef,
      playingFromIdRef,
      playingAlbumRef,
      loadTrack,
      openBrowsePage,
      openCollectionPage,
      handleCollectionClick,
      setQueue,
      setQueueIndex,
      setPlayingFrom,
    ]
  );

  const playArtistFrom = useCallback(
    (page: ArtistPageState, pageSections: Section[], mode: ArtistPlayMode) => {
      const h = page.header;
      if (!h) return;
      const sourceId = page.id;
      if (mode === 'radio' && h.radioId) {
        void handleCollectionClick(artistSongsTrack(page, h.radioId), { sourceId });
        return;
      }
      if (h.songsId) {
        void handleCollectionClick(artistSongsTrack(page, h.songsId), {
          sourceId,
          shuffle: mode === 'shuffle',
        });
        return;
      }
      // wykonawca z kilkoma utworami nie ma listy „Pokaż wszystkie”, zostają najpopularniejsze
      const top = pageSections.find((s) => s.title === h.songsTitle)?.items ?? [];
      const list = mode === 'shuffle' ? smartShuffle(top) : top;
      if (!list.length) return;
      // ostatnio otwarty album o tej samej nazwie włączyłby tryb albumu dla przypadkowych utworów
      lastCollectionRef.current = null;
      void handleItemClick(list[0], h.name, list);
      if (mode === 'shuffle') {
        setShuffleOn(true);
        originalQueueRef.current = top;
      }
    },
    [handleCollectionClick, handleItemClick, lastCollectionRef, originalQueueRef, setShuffleOn]
  );
  const openPlayingFrom = useCallback(() => {
    const id = playingFromIdRef.current;
    if (!id || !playingFrom) return;
    const item = playingFromItem(id, playingFrom);
    if (item.type === 'artist') openBrowsePage(item);
    else void openCollectionPage(item);
  }, [playingFromIdRef, playingFrom, openBrowsePage, openCollectionPage]);
  const playArtist = useCallback(
    (mode: ArtistPlayMode) => {
      if (artistPage) playArtistFrom(artistPage, sections, mode);
    },
    [artistPage, sections, playArtistFrom]
  );
  // najlepszy wynik wyszukiwania gra wykonawcę bez wchodzenia na jego stronę, jak w YouTube Music
  const playArtistItem = useCallback(
    (avatar: Track, mode: ArtistPlayMode) => {
      void getArtistPage(avatar.id, lang).then(
        (page) =>
          playArtistFrom({ id: avatar.id, avatar, header: page.header }, page.sections, mode),
        () => pushToast(translations[lang].loadFailed, 'error')
      );
    },
    [lang, playArtistFrom]
  );

  const showArtistSongs = useCallback(() => {
    if (artistPage?.header?.songsId) {
      void openCollectionPage(artistSongsTrack(artistPage, artistPage.header.songsId));
    }
  }, [artistPage, openCollectionPage]);

  return {
    handleCollectionClick,
    handleItemClick,
    openPlayingFrom,
    playArtist,
    playArtistItem,
    showArtistSongs,
  };
}

export type PlayItems = ReturnType<typeof usePlayItems>;
