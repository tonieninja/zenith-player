import { getCurrentWindow } from '@tauri-apps/api/window';
import type { Track } from '../api/youtube';
import type { FeedLoadTab } from '../types/views';
import { isMac } from '../utils/auxWindow';
import type { ArtistPageState } from '../utils/uiSnapshot';

export const appWindow = getCurrentWindow();
export const IS_MAC = isMac();
export const FAVORITES_ID = '__favorites';
export const FOR_YOU_ID = '__foryou';
export const SIDEBAR_COLLAPSED_KEY = 'zenith_sidebar_collapsed';
export const MANUAL_FADE_SECS = 0.35;

export const FEED_LOADING_INITIAL: Record<FeedLoadTab, boolean> = {
  home: false,
  explore: false,
  mood: false,
  search: false,
};

export const artistSongsTrack = (p: ArtistPageState, id: string): Track => ({
  id,
  type: 'artist',
  title: p.header?.name || p.avatar.title,
  artist: p.header?.name || p.avatar.title,
  cover: p.avatar.cover,
  coverSmall: p.avatar.coverSmall,
  coverLarge: p.avatar.coverLarge,
});
