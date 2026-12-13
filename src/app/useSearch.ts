import { useCallback, useEffect, useRef } from 'react';
import { searchMusicPage } from '../api/youtube';
import { MAX_SEARCH_LENGTH } from '../components/search/SearchBox';
import { useLatest } from '../hooks/useLatest';
import type { Language } from '../i18n';
import { stableOrderSections } from '../utils/feed';
import type { FeedState } from './useFeedState';
import type { Navigation } from './useNavigation';

interface SearchDeps {
  feeds: FeedState;
  lang: Language;
  nav: Navigation;
}

export function useSearch({ feeds, lang, nav }: SearchDeps) {
  const {
    setSearchQuery,
    setSearchChips,
    feedSeqRef,
    setFeedTabLoading,
    setSearchFailed,
    searchQuery,
    setSections,
    setActiveMood,
    setBrowseEmptyKind,
  } = feeds;
  const { activeTabRef, navigateTo } = nav;

  const handleSearch = useCallback(
    (rawQuery: string, language: Language = lang) => {
      const query = rawQuery.trim().slice(0, MAX_SEARCH_LENGTH).trim();
      if (!query) return;
      setSearchQuery(query);
      setSearchChips([]);
      const dataSeq = ++feedSeqRef.current.search;
      // wyszukiwanie i strony przeglądania piszą do tych samych `sections`, więc nowe unieważnia oba tory
      ++feedSeqRef.current.mood;
      setFeedTabLoading('mood', false);
      setFeedTabLoading('search', true);
      setSearchFailed(false);
      setSections([]);
      // timer starszego żądania nie może zdjąć spinnera nowszego
      const safety = window.setTimeout(() => {
        if (dataSeq === feedSeqRef.current.search) setFeedTabLoading('search', false);
      }, 15000);
      navigateTo('search');
      setActiveMood(null);
      setBrowseEmptyKind(null);
      searchMusicPage(query, language)
        .then((data) => {
          if (dataSeq !== feedSeqRef.current.search) return;
          setSections(stableOrderSections(data.sections));
          setSearchChips(data.chips);
        })
        .catch(() => {
          if (dataSeq !== feedSeqRef.current.search) return;
          setSections(stableOrderSections([]));
          setSearchFailed(true);
        })
        .finally(() => {
          window.clearTimeout(safety);
          if (dataSeq === feedSeqRef.current.search) setFeedTabLoading('search', false);
        });
    },
    [
      feedSeqRef,
      lang,
      navigateTo,
      setActiveMood,
      setBrowseEmptyKind,
      setFeedTabLoading,
      setSearchChips,
      setSearchFailed,
      setSearchQuery,
      setSections,
    ]
  );

  // wyniki i chipy mają nazwy w języku zapytania, więc zmiana języka na stronie wyników szuka od nowa
  const searchLangRef = useRef(lang);
  const searchQueryRef = useLatest(searchQuery);
  useEffect(() => {
    if (searchLangRef.current === lang) return;
    searchLangRef.current = lang;
    if (searchQueryRef.current && activeTabRef.current === 'search') {
      handleSearch(searchQueryRef.current, lang);
    }
  }, [lang, handleSearch, activeTabRef, searchQueryRef]);

  return { handleSearch };
}
