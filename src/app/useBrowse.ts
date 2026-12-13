import { useCallback } from 'react';
import { getLocalRecs } from '../api/localRecs';
import {
  clearHomeBrowseCache,
  getArtistPage,
  getExplore,
  getForYou,
  getMoodPage,
  getMoodPlaylist,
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
import { FOR_YOU_ID } from './shared';
import type { FeedState } from './useFeedState';
import type { Navigation } from './useNavigation';

interface BrowseDeps {
  feeds: FeedState;
  lang: Language;
  t: Strings;
  nav: Navigation;
}

export function useBrowse({ feeds, lang, t, nav }: BrowseDeps) {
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
    let mixes: Section[] = [];
    let local: Section[] = [];
    let yt: Section[] = [];
    const show = () => {
      const all = [...mixes, ...local, ...yt];
      if (stale() || !all.length) return;
      setSections(all);
      setFeedTabLoading('mood', false);
    };
    const fromMixes = import('../api/ownMixes')
      .then((m) => m.ownMixShelf(lang))
      .then((data) => {
        mixes = data;
        show();
      })
      .catch(() => undefined);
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
    void Promise.all([fromMixes, fromHistory, fromYtm]).finally(() => {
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
    openForYou,
    openMoodById,
  };
}

export type Browse = ReturnType<typeof useBrowse>;
