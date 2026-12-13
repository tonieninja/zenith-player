import type { LibraryCategory } from '../api/youtube';
import type { Strings } from '../i18n';

/** Zakładki Biblioteki; `account` znika bez zalogowania, bo nie ma czego pokazać. */
export const LIBRARY_CATEGORIES: {
  id: LibraryCategory;
  labelKey: keyof Strings;
  account?: boolean;
}[] = [
  { id: 'landing', labelKey: 'libAll' },
  { id: 'playlists', labelKey: 'libPlaylists' },
  { id: 'favorites', labelKey: 'favs' },
  { id: 'songs', labelKey: 'libSongs', account: true },
  { id: 'albums', labelKey: 'libAlbums' },
  { id: 'artists', labelKey: 'libArtists' },
  { id: 'subscriptions', labelKey: 'libSubscriptions', account: true },
  { id: 'podcasts', labelKey: 'libPodcasts' },
  { id: 'uploads', labelKey: 'libUploads', account: true },
  { id: 'collections', labelKey: 'libCollectionsTags' },
  { id: 'downloads', labelKey: 'settingDownloads' },
  { id: 'local', labelKey: 'libLocal' },
  { id: 'history', labelKey: 'libHistory' },
];

export const LIB_EMPTY_KEYS: Record<LibraryCategory, keyof Strings> = {
  landing: 'libraryNoItems',
  playlists: 'libEmptyPlaylists',
  favorites: 'favsEmptyDesc',
  songs: 'libEmptySongs',
  albums: 'libEmptyAlbums',
  artists: 'libEmptyArtists',
  subscriptions: 'libEmptySubscriptions',
  podcasts: 'libEmptyPodcasts',
  uploads: 'libEmptyUploads',
  uploadAlbums: 'libEmptyUploads',
  collections: 'libLocalEmpty',
  downloads: 'settingDownloadsDesc',
  local: 'libEmptyLocal',
  history: 'libEmptyHistory',
  heard: 'libEmptyHistory',
};
