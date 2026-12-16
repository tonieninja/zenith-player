import type { LyricsLine } from '../api/ytm/types';

export interface OverlayPayload {
  title: string;
  artist: string;
  trackId?: string;
  coverUrl?: string;
  progress: number;
  rate?: number;
  activeLyricIndex?: number;
  isPlaying: boolean;
  synced?: LyricsLine[];
  text?: string | null;
  fontSize: 'sm' | 'md' | 'lg' | 'xl' | 'auto';
  align: 'bottom' | 'top' | 'center';
  opacity: number;
  highContrast: boolean;
  secondScreen: boolean;
  hideTrackMeta?: boolean;
  syncOffsetMs?: number;
  lyricsSame?: boolean;
  lyricsPending?: boolean;
}
