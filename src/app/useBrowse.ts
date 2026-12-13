import { useCallback, useRef } from 'react';
import { getLocalRecs } from '../api/localRecs';
import {
  clearHomeBrowseCache,
  getArtistPage,
  getExplore,
  getForYou,
  getLibrary,
  getMoodPage,
  getMoodPlaylist,
  isLoggedIn,
  loadPlaylistItems,
  moodBrowseIdFor,
  type OpenedCollection,
  type PlaylistInfo,
  type Section,
  toPlainPlaylistId,
  type Track,
} from '../api/youtube';
import { pushToast } from '../components/Toast';
import { type Language, type Strings, translations } from '../i18n';
import { stableOrderSections } from '../utils/feed';
import { browseMoodId, withCollectionMeta } from '../utils/tracks';
import { FAVORITES_ID, FOR_YOU_ID } from './shared';
import type { FeedState } from './useFeedState';
import type { LibraryState } from './useLibraryState';
import type { Navigation } from './useNavigation';

interface BrowseDeps {
  feeds: FeedState;
  library: LibraryState;
  lang: Language;
  t: Strings;
  nav: Navigation;
}

export function useBrowse({ feeds, library, lang, t, nav }: BrowseDeps) {
  const {
    feedSeqRef,
    setFeedTabLoading,
    setSearchQuery,
    setActiveMood,
    setBrowseEmptyKind,
    setExploreSections,
    setBrowseTitle,
    setSections,
    setArtistPage,
  } = feeds;
  const { navigateTo, lastCollectionRef } = nav;
  const { savedTracks, accountLikes, setAccountLikes } = library;

  const loadExplore = useCallback(
    (language: Language = lang) => {
      const dataSeq = ++feedSeqRef.current.explore;
      setFeedTabLoading('explore', true);
      navigateTo('explore');
      setSearchQuery('');
      setActiveMood(null);
      setBrowseEmptyKind(null);
      clearHomeBrowseCache();
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.explore) setFeedTabLoading('explore', false);
      }, 8000);
      getExplore(language)
        .then((data) => {
          if (dataSeq !== feedSeqRef.current.explore) return;
          setExploreSections(stableOrderSections(data));
        })
        .catch(() => undefined)
        .finally(() => {
          window.clearTimeout(safety);
          if (dataSeq === feedSeqRef.current.explore) setFeedTabLoading('explore', false);
        });
    },
    [
      feedSeqRef,
      lang,
      navigateTo,
      setActiveMood,
      setBrowseEmptyKind,
      setExploreSections,
      setFeedTabLoading,
      setSearchQuery,
    ]
  );

  const loadMood = useCallback(
    (categoryId: string, browseId: string, title?: string, language: Language = lang) => {
      const dataSeq = ++feedSeqRef.current.mood;
      ++feedSeqRef.current.search;
      setFeedTabLoading('search', false);
      setFeedTabLoading('mood', true);
      navigateTo('mood');
      setSearchQuery('');
      setBrowseTitle(title ?? null);
      setBrowseEmptyKind(null);
      setActiveMood(categoryId);
      setSections([]);
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
      }, 8000);
      getMoodPage(browseId, title, language)
        .then((data) => {
          if (dataSeq !== feedSeqRef.current.mood) return;
          setSections(stableOrderSections(data));
        })
        .catch(() => {
          if (dataSeq !== feedSeqRef.current.mood) return;
          setSections(stableOrderSections([]));
        })
        .finally(() => {
          window.clearTimeout(safety);
          if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
        });
    },
    [
      feedSeqRef,
      lang,
      navigateTo,
      setActiveMood,
      setBrowseEmptyKind,
      setBrowseTitle,
      setFeedTabLoading,
      setSearchQuery,
      setSections,
    ]
  );

  const openBrowsePage = useCallback(
    (item: Track) => {
      const dataSeq = ++feedSeqRef.current.mood;
      ++feedSeqRef.current.search;
      setFeedTabLoading('search', false);
      setFeedTabLoading('mood', true);
      setSearchQuery('');
      setActiveMood(browseMoodId(item.id));
      setBrowseTitle(item.title);
      setBrowseEmptyKind(null);
      setSections([]);
      navigateTo('mood');
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
      }, 12000);
      // kanał z params („Występy na żywo”, „Playlisty”) to zwykła siatka browse, nie strona wykonawcy
      const isArtist = item.id.startsWith('UC') && !item.id.includes('::');
      // „Ponów” podaje pustą okładkę, więc zostawiamy awatar z pierwszego wejścia na ten sam kanał
      setArtistPage((prev) =>
        isArtist
          ? {
              id: item.id,
              avatar: prev?.id === item.id && !item.cover ? prev.avatar : item,
              header: null,
            }
          : null
      );
      const load = isArtist
        ? getArtistPage(item.id, lang).then((page) => {
            if (dataSeq === feedSeqRef.current.mood) {
              setArtistPage((prev) => prev && { ...prev, header: page.header });
            }
            return page.sections;
          })
        : getMoodPlaylist(item.id, lang);
      load
        .then((data) => {
          if (dataSeq !== feedSeqRef.current.mood) return;
          // siatka bez nagłówka (np. „Nowości” po „Więcej”) nosi tytuł strony zamiast ogólnego „Odkrywaj”
          const untitled =
            data.length === 1 && data[0].title === translations[lang].defaultSectionTitle;
          setSections(stableOrderSections(untitled ? [{ ...data[0], title: item.title }] : data));
        })
        .catch(() => {
          if (dataSeq !== feedSeqRef.current.mood) return;
          setSections(stableOrderSections([]));
          pushToast(translations[lang].playlistOpenFailed, 'error');
        })
        .finally(() => {
          window.clearTimeout(safety);
          if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
        });
    },
    [
      feedSeqRef,
      lang,
      navigateTo,
      setActiveMood,
      setArtistPage,
      setBrowseEmptyKind,
      setBrowseTitle,
      setFeedTabLoading,
      setSearchQuery,
      setSections,
    ]
  );

  const openCollectionPage = useCallback(
    async (collection: Track) => {
      const dataSeq = ++feedSeqRef.current.mood;
      ++feedSeqRef.current.search;
      setFeedTabLoading('search', false);
      lastCollectionRef.current = { ...collection, partial: true };
      const plain = toPlainPlaylistId(collection.id);
      const emptyKind = plain === 'SE' ? 'episodes' : 'collection';
      setFeedTabLoading('mood', true);
      setSearchQuery('');
      setActiveMood(browseMoodId(collection.id));
      setBrowseTitle(collection.title);
      setBrowseEmptyKind(null);
      setSections([]);
      navigateTo('mood');
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
      }, 45000);
      try {
        const various = translations[lang].variousArtists;
        // kolekcja z wklejonego linku przychodzi bez nazwy, więc bierzemy ją z nagłówka strony
        let named: OpenedCollection = collection;
        const learn = (info: PlaylistInfo = {}, partial = true) => {
          const { playlistId, saved, suggest } = info;
          const title = collection.title || info.title || '';
          named = { ...collection, title, playlistId, saved, suggest, partial };
          lastCollectionRef.current = named;
          if (!collection.title && info.title) setBrowseTitle(info.title);
        };
        const res = await loadPlaylistItems(
          collection.id,
          lang,
          (items, info) => {
            if (dataSeq !== feedSeqRef.current.mood) return;
            learn(info);
            setSections([{ title: named.title, items: withCollectionMeta(named, items, various) }]);
            setFeedTabLoading('mood', false);
          },
          () => dataSeq !== feedSeqRef.current.mood
        );
        if (dataSeq !== feedSeqRef.current.mood) return;
        learn(res, !!res.cut);
        if (res.items.length) {
          setBrowseEmptyKind(null);
          setSections([
            { title: named.title, items: withCollectionMeta(named, res.items, various) },
          ]);
          return;
        }
        setSections([]);
        setBrowseEmptyKind(res.status === 'failed' ? null : emptyKind);
      } catch {
        if (dataSeq === feedSeqRef.current.mood) {
          setSections([]);
          setBrowseEmptyKind(emptyKind);
          pushToast(translations[lang].playlistOpenFailed, 'error');
        }
      } finally {
        window.clearTimeout(safety);
        if (dataSeq === feedSeqRef.current.mood) setFeedTabLoading('mood', false);
      }
    },
    [
      feedSeqRef,
      lang,
      lastCollectionRef,
      navigateTo,
      setActiveMood,
      setBrowseEmptyKind,
      setBrowseTitle,
      setFeedTabLoading,
      setSearchQuery,
      setSections,
    ]
  );

  const likesAtRef = useRef(0);
  const openFavorites = useCallback(() => {
    const seq = ++feedSeqRef.current.mood;
    ++feedSeqRef.current.search;
    setFeedTabLoading('search', false);
    navigateTo('mood');
    setSearchQuery('');
    setBrowseTitle(t.favs);
    setBrowseEmptyKind(null);
    setActiveMood(FAVORITES_ID);
    if (savedTracks.length === 0) setFeedTabLoading('mood', true);
    else setFeedTabLoading('mood', false);
    // pełna lista polubionych to do 51 stron; przy każdym wejściu w zakładkę to proszenie się o limit zapytań
    if (accountLikes.length && Date.now() - likesAtRef.current < 3 * 60_000) {
      setFeedTabLoading('mood', false);
      return;
    }
    void (async () => {
      let remote: Track[] = [];
      try {
        if (await isLoggedIn()) {
          const playlist = await loadPlaylistItems('VLLM', lang);
          remote = playlist.items.filter((item) => item.type === 'track');
          if (!remote.length) {
            const songs = await getLibrary('songs', lang);
            remote = songs
              .flatMap((section) => section.items)
              .filter((item) => item.type === 'track');
          }
        }
      } catch {
        remote = [];
      }
      if (seq !== feedSeqRef.current.mood) return;
      likesAtRef.current = remote.length ? Date.now() : 0;
      setAccountLikes(remote);
      setFeedTabLoading('mood', false);
    })();
  }, [
    feedSeqRef,
    setFeedTabLoading,
    navigateTo,
    setSearchQuery,
    setBrowseTitle,
    t.favs,
    setBrowseEmptyKind,
    setActiveMood,
    savedTracks.length,
    accountLikes.length,
    setAccountLikes,
    lang,
  ]);

  const openForYou = useCallback(() => {
    const seq = ++feedSeqRef.current.mood;
    ++feedSeqRef.current.search;
    setFeedTabLoading('search', false);
    setFeedTabLoading('mood', true);
    navigateTo('mood');
    setSearchQuery('');
    setBrowseTitle(t.forYou);
    setBrowseEmptyKind(null);
    setActiveMood(FOR_YOU_ID);
    setSections([]);
    const stale = () => seq !== feedSeqRef.current.mood;
    let local: Section[] = [];
    let yt: Section[] = [];
    const show = () => {
      if (stale() || !(local.length + yt.length)) return;
      setSections([...local, ...yt]);
      setFeedTabLoading('mood', false);
    };
    const fromHistory = getLocalRecs(lang)
      .then((data) => {
        local = data;
        show();
      })
      .catch(() => undefined);
    const fromYtm = getForYou(
      lang,
      (data) => {
        yt = data;
        show();
      },
      stale
    )
      .then((data) => {
        yt = data;
        show();
      })
      .catch(() => undefined);
    void Promise.all([fromHistory, fromYtm]).finally(() => {
      if (!stale()) setFeedTabLoading('mood', false);
    });
  }, [
    feedSeqRef,
    lang,
    navigateTo,
    setActiveMood,
    setBrowseEmptyKind,
    setBrowseTitle,
    setFeedTabLoading,
    setSearchQuery,
    setSections,
    t.forYou,
  ]);

  const openMoodById = useCallback(
    (categoryId: string, title?: string) => {
      const browseId = moodBrowseIdFor(categoryId) ?? moodBrowseIdFor('focus');
      if (browseId) loadMood(categoryId, browseId, title);
    },
    [loadMood]
  );

  return {
    loadExplore,
    loadMood,
    openBrowsePage,
    openCollectionPage,
    likesAtRef,
    openFavorites,
    openForYou,
    openMoodById,
  };
}

export type Browse = ReturnType<typeof useBrowse>;
