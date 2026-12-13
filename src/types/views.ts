export type ViewTab =
  | 'home'
  | 'explore'
  | 'library'
  | 'search'
  | 'player'
  | 'mood'
  | 'moods_genres'
  | 'new_releases'
  | 'charts'
  | 'recap'
  | 'settings';

export type LoopMode = 'off' | 'all' | 'one';

/** Strony, które wczytują półki z sieci i mają własny licznik zapytań. */
export type FeedLoadTab = 'home' | 'explore' | 'mood' | 'search';
