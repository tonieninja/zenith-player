import type { UiSnapshot } from '../utils/uiSnapshot';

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
  | 'collection'
  | 'artistPage'
  | 'scrollTop'
>;
export const BACK_LIMIT = 30;
export const backKey = (e: Omit<BackEntry, 'scrollTop'>) =>
  [e.tab, e.activeMood, e.searchQuery, e.browseTitle, e.artistPage?.id, e.libCategory].join('|');
