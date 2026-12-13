import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { clearCaches } from '../api/youtube';
import { useLatest } from '../hooks/useLatest';
import { currentLang } from '../i18n';
import {
  checkExplicit,
  dropExplicit,
  setHideExplicit,
  skipIfExplicit,
} from '../plugins/hideExplicit';
import { clearHomeSnapshot } from '../utils/feed';
import type { FeedState } from './useFeedState';
import type { HomeFeed } from './useHome';
import type { PlayerState } from './usePlayerState';
import type { TrackFilterState } from './useTrackFilter';

interface ExplicitFilterDeps {
  feeds: FeedState;
  player: PlayerState;
  filter: TrackFilterState;
  home: HomeFeed;
}

export function useExplicitFilter({ feeds, player, filter, home }: ExplicitFilterDeps) {
  const { reloadFeeds } = home;
  const { restricted, explicitOff } = filter;
  const {
    streamCacheRef,
    queueRef,
    queueIndexRef,
    setQueue,
    setQueueIndex,
    currentTrack,
    queue,
    queueIndex,
  } = player;
  const { setSections } = feeds;
  const reloadFeedsRef = useLatest(reloadFeeds);
  useEffect(() => {
    void invoke<boolean>('set_restricted', { on: restricted }).then(
      (changed) => {
        if (!changed) return;
        clearCaches();
        clearHomeSnapshot();
        streamCacheRef.current.clear();
        // otwarta strona pochodzi sprzed zmiany, więc wraca Główna
        setSections([]);
        reloadFeedsRef.current(currentLang(), true);
      },
      () => undefined
    );
  }, [restricted, reloadFeedsRef, setSections, streamCacheRef]);
  const [explicitFound, setExplicitFound] = useState(0);
  useEffect(() => {
    setHideExplicit(explicitOff);
    if (!explicitOff) return;
    const q = queueRef.current;
    const at = queueIndexRef.current;
    const before = dropExplicit(q.slice(0, at));
    const after = dropExplicit(q.slice(at + 1));
    if (before.length + after.length + 1 < q.length) {
      const next = [...before, ...q.slice(at, at + 1), ...after];
      queueRef.current = next;
      queueIndexRef.current = before.length;
      setQueue(next);
      setQueueIndex(before.length);
    }
    if (currentTrack) skipIfExplicit(currentTrack);
    // 25 naprzód: tyle dokleja radio, a dalsze utwory sprawdzą się, gdy kolejka do nich dojdzie
    void checkExplicit(q.slice(at, at + 25)).then((more) => more && setExplicitFound((n) => n + 1));
  }, [
    queue,
    queueIndex,
    currentTrack,
    explicitOff,
    explicitFound,
    queueRef,
    queueIndexRef,
    setQueue,
    setQueueIndex,
  ]);
}
