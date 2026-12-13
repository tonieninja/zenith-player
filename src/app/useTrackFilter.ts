import { useMemo, useSyncExternalStore } from 'react';
import { filtersSnapshot, subscribeFilters, trackFilter } from '../plugins/hiddenTracks';

interface TrackFilterDeps {
  pluginStates: Record<string, boolean>;
}

export function useTrackFilter({ pluginStates }: TrackFilterDeps) {
  // ukryte utwory i zablokowani wykonawcy znikają z półek, wyników i stron kolekcji
  const filters = useSyncExternalStore(subscribeFilters, filtersSnapshot);
  const blockOn = !!pluginStates['block-artists'];
  const restricted = !!pluginStates['restricted-mode'];
  const explicitOff = !!pluginStates['hide-explicit'] || restricted;
  const filterOn = useMemo(
    () => ({ block: blockOn, explicit: explicitOff }),
    [blockOn, explicitOff]
  );
  const keepTrack = useMemo(() => trackFilter(filters, filterOn), [filters, filterOn]);

  return { filters, restricted, explicitOff, filterOn, keepTrack };
}

export type TrackFilterState = ReturnType<typeof useTrackFilter>;
