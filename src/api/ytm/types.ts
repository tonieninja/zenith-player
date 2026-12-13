import { Language, translations } from '../../i18n';

export interface Track {
  id: string;
  type: 'track' | 'album' | 'playlist' | 'artist' | 'profile' | 'podcast';
  title: string;
  artist: string;
  cover: string;
  coverSmall?: string;
  coverLarge?: string;
  durationSec?: number;
  artistId?: string;
  albumId?: string;
  album?: string;
  explicit?: boolean;
  /** Tylko w kolejce: dołożony przez użytkownika, więc gra przed resztą źródła. */
  added?: boolean;
  /** Tylko w kolejce: dociągnięty z radia, gdy źródło się skończyło. */
  similar?: boolean;
  /** „1,2 mld odtworzeń”, gotowy napis YouTube. */
  playCount?: string;
  /** Tylko w historii konta: token, którym wpis z niej znika. */
  historyToken?: string;
  /** Tylko w kolejce: propozycja wpleciona między utwory listy przy losowaniu. */
  suggested?: boolean;
  /** Dopisek po wykonawcy: „Singiel • wczoraj” na karcie, tagi albo rozmiar pliku w Bibliotece. */
  note?: string;
  /** Tylko przy odcinku podcastu: strona audycji (MPSP…) albo pusto, gdy jej nie znamy. */
  show?: string;
  /** Tylko przy pliku wgranym na konto: id do usunięcia albo pusto, gdy YouTube go nie podał. */
  upload?: string;
  /** Tylko w kolekcjach: odsłuchy policzone od razu z listą, do sortowania. */
  own?: { plays: number; last: number | null };
}

export interface Section {
  /** Stały klucz półki, której tytuł zależy od języka, a YTM nie daje jej celu „Więcej”. */
  id?: string;
  title: string;
  items: Track[];
  more?: { browseId: string; params?: string };
  strapline?: string;
  layout?: 'list' | 'grid';
}

export interface LyricsLine {
  time: number;
  text: string;
  /** Drugi głos w duecie, rysowany po prawej. */
  right?: boolean;
  /** Chórki śpiewane w tle tej linii. */
  bg?: string;
  /** Czasy słów: [sekunda od początku linii, ile znaków już zaśpiewano]. */
  words?: [number, number][];
}

export interface LyricsFailure {
  provider: string;
  reason: string;
}

export interface LyricsResult {
  provider: string;
  text: string | null;
  synced?: LyricsLine[];
  matchScore?: number;
  failures?: LyricsFailure[];
  via?: string;
  upgradedFrom?: string;
  /** Żadne źródło nie odpowiedziało (brak sieci, limity), więc to nie znaczy „brak tekstu”. */
  unreachable?: boolean;
  /** Utwór ma tekst we własnym pliku: w `.lrc` obok albo w tagach. */
  ownFile?: boolean;
}

export type LyricsProvider =
  | 'Auto'
  | 'File'
  | 'LRCLib'
  | 'Musixmatch'
  | 'YouTube Music'
  | 'LyricsGenius'
  | 'Lyrics.ovh'
  | 'LyricsPlus'
  | 'Boidu'
  | 'Unison'
  | 'Netease'
  | 'QQ Music'
  | 'Kugou';

export type TranslationBundle = (typeof translations)[Language];
