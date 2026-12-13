import { useEffect } from 'react';
import type { Track } from '../api/youtube';
import { pluginManager } from '../plugins';
import { getPreloadDepth } from '../plugins/preloadNext';
import type { FeedState } from './useFeedState';
import type { Navigation } from './useNavigation';
import type { PlayerState } from './usePlayerState';
import type { PluginStatesBag } from './usePluginStates';
import type { Streams } from './useStreams';

interface PrefetchDeps {
  plugins: PluginStatesBag;
  feeds: FeedState;
  player: PlayerState;
  streams: Streams;
  nav: Navigation;
}

export function usePrefetch({ plugins, feeds, player, streams, nav }: PrefetchDeps) {
  const { pluginStates } = plugins;
  const { activeTab } = nav;
  const { sections } = feeds;
  const { prefetchStream } = streams;
  const { queue, queueIndex, preloadDoneRef } = player;

  useEffect(() => {
    if (activeTab !== 'search' || !sections.length) return;
    const timer = window.setTimeout(() => {
      const picks: Track[] = [];
      for (const section of sections) {
        for (const item of section.items) {
          if (item.type === 'track' && picks.length < 2) picks.push(item);
        }
        if (picks.length >= 2) break;
      }
      picks.reverse().forEach((t) => prefetchStream(t));
    }, 250);
    return () => window.clearTimeout(timer);
  }, [activeTab, sections, prefetchStream]);

  const preloadNextOn = pluginStates['preload-next'];
  useEffect(() => {
    if (!pluginManager.isEnabled('preload-next')) return;
    const depth = getPreloadDepth();
    const upcoming = queue.slice(queueIndex + 1, queueIndex + 1 + depth);
    const upcomingIds = new Set(upcoming.map((t) => t.id));
    for (const id of preloadDoneRef.current) {
      if (!upcomingIds.has(id)) preloadDoneRef.current.delete(id);
    }
    for (const item of upcoming) {
      if (preloadDoneRef.current.has(item.id)) continue;
      preloadDoneRef.current.add(item.id);
      prefetchStream(item);
    }
  }, [prefetchStream, queue, queueIndex, preloadNextOn, preloadDoneRef]);
}
