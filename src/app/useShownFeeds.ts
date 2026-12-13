import { useCallback, useMemo } from 'react';
import type { Strings } from '../i18n';
import { filterSections } from '../plugins/hiddenTracks';
import { arrangeLibrary, type FolderState } from '../utils/playlists';
import { FOR_YOU_ID } from './shared';
import type { FeedState } from './useFeedState';
import type { LibraryState } from './useLibraryState';
import type { Navigation } from './useNavigation';
import type { PlayItems } from './usePlayItems';
import type { TrackFilterState } from './useTrackFilter';

interface ShownFeedsDeps {
  feeds: FeedState;
  library: LibraryState;
  plShelf: FolderState;
  t: Strings;
  filter: TrackFilterState;
  nav: Navigation;
  playItems: PlayItems;
}

export function useShownFeeds({
  feeds,
  library,
  plShelf,
  t,
  filter,
  nav,
  playItems,
}: ShownFeedsDeps) {
  const { activeTab } = nav;
  const { feedLoading, homeSections, quickPicks, exploreSections, sections, activeMood } = feeds;
  const { handleItemClick } = playItems;
  const { keepTrack } = filter;
  const { libSections, libCategory } = library;

  const showFeedSkeleton = useMemo(() => {
    if (activeTab === 'home') {
      return feedLoading.home && homeSections.length === 0 && quickPicks.length === 0;
    }
    if (activeTab === 'explore') {
      return feedLoading.explore && exploreSections.length === 0;
    }
    if (activeTab === 'mood') return feedLoading.mood && sections.length === 0;
    if (activeTab === 'search') return feedLoading.search && sections.length === 0;
    return false;
  }, [activeTab, feedLoading, homeSections, exploreSections, sections, quickPicks]);

  const tabHasFeedContent = useMemo(() => {
    if (activeTab === 'home') return homeSections.length > 0 || quickPicks.length > 0;
    if (activeTab === 'explore') return exploreSections.length > 0;
    if (activeTab === 'mood' || activeTab === 'search') return sections.length > 0;
    return true;
  }, [activeTab, homeSections, exploreSections, sections, quickPicks]);
  const homeHeroTrack = useMemo(
    () => (activeTab === 'home' ? (quickPicks[0] ?? homeSections[0]?.items[0] ?? null) : null),
    [activeTab, quickPicks, homeSections]
  );
  const forYouHero = useMemo(
    () =>
      activeTab === 'mood' && activeMood === FOR_YOU_ID ? (sections[0]?.items[0] ?? null) : null,
    [activeTab, activeMood, sections]
  );
  const playForYouHero = useCallback(() => {
    if (forYouHero) void handleItemClick(forYouHero, sections[0].title, undefined, true);
  }, [forYouHero, handleItemClick, sections]);
  // FeedHero jest w memo; lambda w JSX psułaby je przy każdym znaku wpisanym w wyszukiwarkę
  const playHomeHero = useCallback(() => {
    if (homeHeroTrack) {
      void handleItemClick(
        homeHeroTrack,
        t.quickPicks,
        quickPicks.length ? quickPicks : undefined,
        true
      );
    }
  }, [homeHeroTrack, handleItemClick, t.quickPicks, quickPicks]);
  const shownSections = useMemo(() => filterSections(sections, keepTrack), [sections, keepTrack]);
  const shownHome = useMemo(
    () => filterSections(homeSections, keepTrack),
    [homeSections, keepTrack]
  );
  const shownExplore = useMemo(
    () => filterSections(exploreSections, keepTrack),
    [exploreSections, keepTrack]
  );
  const shownQuickPicks = useMemo(() => quickPicks.filter(keepTrack), [quickPicks, keepTrack]);
  const shownLibrary = useMemo(() => {
    const own = arrangeLibrary(plShelf, libSections, libCategory);
    return libCategory === 'landing' && plShelf.pins?.length
      ? [{ id: 'pinned', title: t.pinned, items: plShelf.pins }, ...own]
      : own;
  }, [plShelf, libSections, libCategory, t]);

  return {
    showFeedSkeleton,
    tabHasFeedContent,
    homeHeroTrack,
    forYouHero,
    playForYouHero,
    playHomeHero,
    shownSections,
    shownHome,
    shownExplore,
    shownQuickPicks,
    shownLibrary,
  };
}

export type ShownFeeds = ReturnType<typeof useShownFeeds>;
