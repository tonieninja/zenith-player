import { type RefObject, useCallback, useEffect } from 'react';
import type { SearchBoxHandle } from '../components/search/SearchBox';
import { useLatest } from '../hooks/useLatest';
import { browseMoodId } from '../utils/tracks';
import { restoreScroll } from '../utils/uiSnapshot';
import { BACK_LIMIT, type BackEntry, backKey } from './pageHistory';
import type { Browse } from './useBrowse';
import type { FeedState } from './useFeedState';
import type { HomeFeed } from './useHome';
import type { LibraryState } from './useLibraryState';
import type { Navigation } from './useNavigation';

interface HistoryNavDeps {
  feeds: FeedState;
  searchBoxRef: RefObject<SearchBoxHandle | null>;
  library: LibraryState;
  nav: Navigation;
  home: HomeFeed;
  browse: Browse;
}

export function useHistoryNav({ feeds, searchBoxRef, library, nav, home, browse }: HistoryNavDeps) {
  const {
    prevTab,
    navigateTo,
    lastCollectionRef,
    skipBackPushRef,
    activeTab,
    backStackRef,
    pageSnapRef,
    setBackDepth,
    forwardStackRef,
    currentPageEntry,
    setForwardDepth,
  } = nav;
  const {
    homeSections,
    quickPicks,
    feedLoading,
    exploreSections,
    feedSeqRef,
    setFeedTabLoading,
    setSections,
    setSearchQuery,
    setSearchChips,
    setActiveMood,
    setBrowseTitle,
    setArtistPage,
    setBrowseEmptyKind,
  } = feeds;
  const { loadHome } = home;
  const { loadExplore, openCollectionPage } = browse;
  const { showLibrary } = library;

  const leavePlayer = useCallback(() => {
    const dest = prevTab === 'player' ? 'home' : prevTab;
    if (dest === 'home' && homeSections.length === 0 && quickPicks.length === 0) {
      if (feedLoading.home) {
        navigateTo('home');
        return;
      }
      loadHome();
      return;
    }
    if (dest === 'explore' && exploreSections.length === 0) {
      if (feedLoading.explore) {
        navigateTo('explore');
        return;
      }
      loadExplore();
      return;
    }
    navigateTo(dest);
  }, [
    prevTab,
    homeSections.length,
    quickPicks.length,
    exploreSections.length,
    feedLoading.home,
    feedLoading.explore,
    loadHome,
    loadExplore,
    navigateTo,
  ]);

  const showPageEntry = useCallback(
    (e: BackEntry) => {
      // wczytania w toku piszą do tych samych `sections`, więc powrót je unieważnia
      ++feedSeqRef.current.mood;
      ++feedSeqRef.current.search;
      setFeedTabLoading('mood', false);
      setFeedTabLoading('search', false);
      setSections(e.sections);
      setSearchQuery(e.searchQuery);
      setSearchChips(e.searchChips ?? []);
      setActiveMood(e.activeMood);
      setBrowseTitle(e.browseTitle);
      setArtistPage(e.artistPage ?? null);
      setBrowseEmptyKind(e.browseEmptyKind);
      showLibrary(e.libCategory, e.libView);
      lastCollectionRef.current = e.collection;
      skipBackPushRef.current = true;
      try {
        // Główna z pamięci podręcznej dokleja też strony doczytane w międzyczasie przez „Dla ciebie”
        if (e.tab === 'home') loadHome();
        else if (e.tab === 'explore' && exploreSections.length === 0) loadExplore();
        else if (e.collection?.partial && e.activeMood === browseMoodId(e.collection.id))
          void openCollectionPage(e.collection);
        else navigateTo(e.tab);
      } finally {
        skipBackPushRef.current = false;
      }
      if (e.tab === 'search') searchBoxRef.current?.setText(e.searchQuery);
      restoreScroll(e.scrollTop);
    },
    [
      feedSeqRef,
      setFeedTabLoading,
      setSections,
      setSearchQuery,
      setSearchChips,
      setActiveMood,
      setBrowseTitle,
      setArtistPage,
      setBrowseEmptyKind,
      showLibrary,
      lastCollectionRef,
      skipBackPushRef,
      searchBoxRef,
      loadHome,
      exploreSections.length,
      loadExplore,
      openCollectionPage,
      navigateTo,
    ]
  );

  const goBack = useCallback(() => {
    if (activeTab === 'player') {
      leavePlayer();
      return;
    }
    const stack = backStackRef.current;
    const here = backKey(pageSnapRef.current);
    let e = stack.pop();
    while (e && backKey(e) === here) e = stack.pop();
    setBackDepth(stack.length);
    if (!e) return;
    const fwd = forwardStackRef.current;
    fwd.push(currentPageEntry());
    if (fwd.length > BACK_LIMIT) fwd.shift();
    setForwardDepth(fwd.length);
    showPageEntry(e);
  }, [
    activeTab,
    backStackRef,
    pageSnapRef,
    setBackDepth,
    forwardStackRef,
    currentPageEntry,
    setForwardDepth,
    showPageEntry,
    leavePlayer,
  ]);

  const goForward = useCallback(() => {
    const e = forwardStackRef.current.pop();
    setForwardDepth(forwardStackRef.current.length);
    if (!e) return;
    const stack = backStackRef.current;
    stack.push(currentPageEntry());
    if (stack.length > BACK_LIMIT) stack.shift();
    setBackDepth(stack.length);
    showPageEntry(e);
  }, [
    backStackRef,
    currentPageEntry,
    forwardStackRef,
    setBackDepth,
    setForwardDepth,
    showPageEntry,
  ]);

  // boczne przyciski myszy „wstecz” i „dalej” działają jak w przeglądarce
  const goBackRef = useLatest(goBack);
  const goForwardRef = useLatest(goForward);
  useEffect(() => {
    const onUp = (e: MouseEvent) => {
      if (e.button !== 3 && e.button !== 4) return;
      e.preventDefault();
      if (e.button === 3) goBackRef.current();
      else goForwardRef.current();
    };
    window.addEventListener('mouseup', onUp);
    return () => window.removeEventListener('mouseup', onUp);
  }, [goBackRef, goForwardRef]);

  return { leavePlayer, goBack, goForward, goBackRef, goForwardRef };
}

export type HistoryNav = ReturnType<typeof useHistoryNav>;
