import type { UiSnapshot } from '../utils/uiSnapshot';

/** Strona do przycisku Wstecz: dane zostają w pamięci, więc powrót nie pobiera niczego od nowa. */
export type BackEntry = Pick<
  UiSnapshot,
  | 'tab'
  | 'activeMood'
  | 'browseTitle'
  | 'browseEmptyKind'
  | 'sections'
  | 'searchQuery'
  | 'searchChips'
  | 'libCategory'
  | 'libView'
  | 'collection'
  | 'artistPage'
  | 'scrollTop'
>;
export const BACK_LIMIT = 30;
export const backKey = (e: Omit<BackEntry, 'scrollTop'>) =>
  [
    e.tab,
    e.activeMood,
    e.searchQuery,
    e.browseTitle,
    e.artistPage?.id,
    e.libCategory,
    e.libView,
  ].join('|');
