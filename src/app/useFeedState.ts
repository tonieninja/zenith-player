import { useCallback, useRef, useState } from 'react';
import type { HomeChip, SearchChip, Section, Track } from '../api/youtube';
import type { FeedLoadTab } from '../types/views';
import { loadHiddenShelves } from '../utils/feed';
import type { ArtistPageState } from '../utils/uiSnapshot';
import { FEED_LOADING_INITIAL } from './shared';

export function useFeedState() {
  const [sections, setSections] = useState<Section[]>([]);
  const [homeSections, setHomeSections] = useState<Section[]>([]);
  const [exploreSections, setExploreSections] = useState<Section[]>([]);
  const [feedLoading, setFeedLoading] =
    useState<Record<FeedLoadTab, boolean>>(FEED_LOADING_INITIAL);
  // zatwierdzone zapytanie; wpisywany tekst trzyma SearchBox, żeby znaki nie renderowały App
  const [searchQuery, setSearchQuery] = useState('');
  const [searchChips, setSearchChips] = useState<SearchChip[]>([]);
  const [quickPicks, setQuickPicks] = useState<Track[]>([]);
  const [homeChips, setHomeChips] = useState<HomeChip[]>([]);
  const [homeHasMore, setHomeHasMore] = useState(false);
  const [homeMoreTick, setHomeMoreTick] = useState(0);
  // bez wskaźnika pod listą koniec Głównej offline wygląda jak koniec treści
  const [homeMore, setHomeMore] = useState<'idle' | 'loading' | 'error'>('idle');
  const [hiddenShelves, setHiddenShelves] = useState(loadHiddenShelves);
  const [activeMood, setActiveMood] = useState<string | null>(null);
  const [browseTitle, setBrowseTitle] = useState<string | null>(null);
  const [artistPage, setArtistPage] = useState<ArtistPageState | null>(null);
  const [browseEmptyKind, setBrowseEmptyKind] = useState<'episodes' | 'collection' | null>(null);
  const [searchFailed, setSearchFailed] = useState(false);

  const feedSeqRef = useRef<Record<FeedLoadTab, number>>({
    home: 0,
    explore: 0,
    mood: 0,
    search: 0,
  });

  const setFeedTabLoading = useCallback((tab: FeedLoadTab, on: boolean) => {
    setFeedLoading((prev) => (prev[tab] === on ? prev : { ...prev, [tab]: on }));
  }, []);

  return {
    sections,
    setSections,
    homeSections,
    setHomeSections,
    exploreSections,
    setExploreSections,
    feedLoading,
    setFeedLoading,
    searchQuery,
    setSearchQuery,
    searchChips,
    setSearchChips,
    quickPicks,
    setQuickPicks,
    homeChips,
    setHomeChips,
    homeHasMore,
    setHomeHasMore,
    homeMoreTick,
    setHomeMoreTick,
    homeMore,
    setHomeMore,
    hiddenShelves,
    setHiddenShelves,
    activeMood,
    setActiveMood,
    browseTitle,
    setBrowseTitle,
    artistPage,
    setArtistPage,
    browseEmptyKind,
    setBrowseEmptyKind,
    searchFailed,
    setSearchFailed,
    feedSeqRef,
    setFeedTabLoading,
  };
}

export type FeedState = ReturnType<typeof useFeedState>;
