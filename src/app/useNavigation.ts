import { type RefObject, useCallback, useRef, useState } from 'react';
import type { ShelfView } from '../api/library';
import type { LibraryCategory, OpenedCollection } from '../api/youtube';
import type { SearchBoxHandle } from '../components/search/SearchBox';
import type { SettingsCategory, SettingsTarget } from '../components/settings/registry';
import { useLatest } from '../hooks/useLatest';
import { setActiveLyricLine } from '../lyrics/active';
import type { ViewTab } from '../types/views';
import { BACK_LIMIT, type BackEntry, backKey } from './pageHistory';
import type { FeedState } from './useFeedState';
import type { LibraryState } from './useLibraryState';
import type { LyricsState } from './useLyricsState';

interface NavigationDeps {
  feeds: FeedState;
  searchBoxRef: RefObject<SearchBoxHandle | null>;
  lyricsState: LyricsState;
  library: LibraryState;
}

export function useNavigation({ feeds, searchBoxRef, lyricsState, library }: NavigationDeps) {
  const {
    activeMood,
    browseTitle,
    browseEmptyKind,
    sections,
    searchQuery,
    searchChips,
    artistPage,
  } = feeds;
  const { libCategory, libView, showLibrary } = library;
  const { activeLyricLineRef } = lyricsState;
  const [settingsAt, setSettingsAt] = useState<SettingsTarget>({ cat: 'account' });
  const [activeTab, setActiveTab] = useState<ViewTab>('home');
  const [prevTab, setPrevTab] = useState<ViewTab>('home');
  const activeTabRef = useLatest<ViewTab>(activeTab);

  const lastCollectionRef = useRef<OpenedCollection | null>(null);
  const pageSnapRef = useLatest<Omit<BackEntry, 'scrollTop'> & { prevTab: ViewTab }>({
    tab: activeTab,
    prevTab,
    activeMood,
    browseTitle,
    browseEmptyKind,
    sections,
    searchQuery,
    searchChips,
    libCategory,
    libView,
    collection: lastCollectionRef.current,
    artistPage,
  });
  const backStackRef = useRef<BackEntry[]>([]);
  const [backDepth, setBackDepth] = useState(0);
  const forwardStackRef = useRef<BackEntry[]>([]);
  const [forwardDepth, setForwardDepth] = useState(0);
  const skipBackPushRef = useRef(false);
  const currentPageEntry = useCallback((): BackEntry => {
    const cur = pageSnapRef.current;
    const scrollTop =
      document.querySelector<HTMLElement>('.content-area .content-scrollable')?.scrollTop ?? 0;
    return { ...cur, tab: cur.tab === 'player' ? cur.prevTab : cur.tab, scrollTop };
  }, [pageSnapRef]);
  const navigateTo = useCallback(
    (tab: ViewTab, newPage = false) => {
      const from = currentPageEntry();
      const sameMain = tab === from.tab && !newPage && tab !== 'mood' && tab !== 'search';
      if (!skipBackPushRef.current && tab !== 'player' && !sameMain) {
        const stack = backStackRef.current;
        const top = stack[stack.length - 1];
        if (top && backKey(top) === backKey(from)) stack[stack.length - 1] = from;
        else stack.push(from);
        if (stack.length > BACK_LIMIT) stack.shift();
        setBackDepth(stack.length);
        forwardStackRef.current = [];
        setForwardDepth(0);
      }
      if (tab === 'library') lastCollectionRef.current = null;
      if (tab !== 'player') {
        setPrevTab(tab);
        document
          .querySelector<HTMLElement>('.content-area .content-scrollable')
          ?.scrollTo({ top: 0, behavior: 'instant' });
        if (tab !== 'search') searchBoxRef.current?.setText('');
      }
      setActiveTab(tab);
    },
    [currentPageEntry, searchBoxRef]
  );
  const openSettings = useCallback(
    (cat?: SettingsCategory, id?: string, focus = false) => {
      setSettingsAt((at) => ({
        cat: cat ?? (at.cat === 'plugins' ? 'account' : at.cat),
        id,
        focus,
      }));
      navigateTo('settings');
    },
    [navigateTo]
  );
  const openLibrary = useCallback(
    (category: LibraryCategory, view: ShelfView | null = null) => {
      const here = pageSnapRef.current;
      if (here.tab === 'library' && here.libCategory === category && here.libView === view) return;
      navigateTo('library', view !== null);
      showLibrary(category, view);
    },
    [navigateTo, pageSnapRef, showLibrary]
  );
  const openDownloads = useCallback(() => openLibrary('downloads'), [openLibrary]);

  const openPlayer = useCallback(() => {
    setPrevTab((prev) => (prev === 'player' ? 'home' : prev));
    setActiveLyricLine(activeLyricLineRef.current);
    setActiveTab('player');
  }, [activeLyricLineRef]);

  return {
    settingsAt,
    setSettingsAt,
    activeTab,
    setActiveTab,
    prevTab,
    setPrevTab,
    activeTabRef,
    lastCollectionRef,
    pageSnapRef,
    backStackRef,
    backDepth,
    setBackDepth,
    forwardStackRef,
    forwardDepth,
    setForwardDepth,
    skipBackPushRef,
    currentPageEntry,
    navigateTo,
    openSettings,
    openLibrary,
    openDownloads,
    openPlayer,
  };
}

export type Navigation = ReturnType<typeof useNavigation>;
