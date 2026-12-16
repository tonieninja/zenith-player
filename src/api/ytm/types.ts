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
  added?: boolean;
  similar?: boolean;
  playCount?: string;
  historyToken?: string;
  suggested?: boolean;
  note?: string;
  show?: string;
  upload?: string;
  own?: { plays: number; last: number | null };
}

export interface Section {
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
  right?: boolean;
  bg?: string;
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
  unreachable?: boolean;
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
