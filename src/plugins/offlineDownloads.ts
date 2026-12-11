import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Track } from '../api/youtube';
import { currentLang } from '../i18n';
import { storedFlag } from '../lyrics/flag';
import { guestLyricsConfig } from '../lyrics/prefs';
import { ZenithPlugin } from './types';

export const downloadTags = storedFlag('zenith_download_tags');
// tekst siedzi w tagach, więc działa tylko razem z downloadTags
export const downloadLyrics = storedFlag('zenith_download_lyrics', () => true);

export const DOWNLOAD_LIMITS_GB = [0, 1, 2, 5, 10, 20, 50];
const LIMIT_KEY = 'zenith_download_limit_gb';
const GB = 1024 ** 3;

/** Limit łącznego rozmiaru pobranych w GB; 0 to brak limitu. */
export function getDownloadLimitGb(): number {
  const gb = Number(localStorage.getItem(LIMIT_KEY));
  return DOWNLOAD_LIMITS_GB.includes(gb) ? gb : 0;
}

export function setDownloadLimitGb(gb: number) {
  localStorage.setItem(LIMIT_KEY, String(gb));
}

/** Ostrzeżenie od 90% limitu, żeby zdążyć zrobić miejsce, zanim pobieranie odmówi. */
export const nearDownloadLimit = (total: number, gb: number) => gb > 0 && total >= gb * GB * 0.9;

export interface DownloadEntry {
  id: string;
  title: string;
  artist: string;
  album: string;
  cover: string;
  duration: number;
  size: number;
  savedAt: number;
}

export interface DownloadProgress {
  id: string;
  done: number;
  total: number;
  finished?: boolean;
}

export function listDownloads(): Promise<DownloadEntry[]> {
  return invoke<DownloadEntry[]>('downloads_list').catch(() => []);
}

export function downloadTrack(t: Track, duration = 0): Promise<DownloadEntry> {
  return invoke<DownloadEntry>('downloads_add', {
    meta: {
      id: t.id,
      title: t.title,
      artist: (t.artist || '').split(' • ')[0],
      album: '',
      cover: t.coverLarge || t.cover || '',
      duration,
      size: 0,
      savedAt: 0,
    },
    tags: downloadTags.get(),
    lyrics: downloadTags.get() && downloadLyrics.get() ? guestLyricsConfig(currentLang()) : null,
    limit: getDownloadLimitGb() * GB || null,
  });
}

export type ExportFormat = 'original' | 'mp3' | 'flac' | 'wav';
export const EXPORT_FORMATS: ExportFormat[] = ['original', 'mp3', 'flac', 'wav'];
const EXPORT_KEY = 'zenith_export_format';

export function getExportFormat(): ExportFormat {
  const v = localStorage.getItem(EXPORT_KEY) as ExportFormat | null;
  return v && EXPORT_FORMATS.includes(v) ? v : 'mp3';
}

export function setExportFormat(f: ExportFormat) {
  localStorage.setItem(EXPORT_KEY, f);
}

/** Systemowe okno wyboru folderu; null, gdy zamknięte bez wyboru. */
export function pickExportFolder(): Promise<string | null> {
  return invoke<string | null>('local_pick_folder');
}

/** Kopia pobranego utworu w folderze użytkownika; zwraca ścieżkę zapisanego pliku. */
export function exportDownload(id: string, format: ExportFormat, dir: string): Promise<string> {
  return invoke<string>('downloads_export', { id, format, dir });
}

export function deleteDownload(id: string): Promise<void> {
  return invoke<void>('downloads_delete', { id });
}

export function openDownloadsFolder(): Promise<void> {
  return invoke<void>('downloads_open_folder');
}

export function clearDownloads(): Promise<number> {
  return invoke<number>('downloads_clear');
}

export function onDownloadProgress(cb: (p: DownloadProgress) => void): () => void {
  let un: (() => void) | null = null;
  let dead = false;
  void listen<DownloadProgress>('download-progress', (e) => cb(e.payload)).then((fn) => {
    if (dead) fn();
    else un = fn;
  });
  return () => {
    dead = true;
    un?.();
  };
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
  if (n < 1024 * 1024 * 1024) return `${(n / 1024 / 1024).toFixed(1)} MB`;
  return `${(n / 1024 / 1024 / 1024).toFixed(2)} GB`;
}

export function entryToTrack(d: DownloadEntry): Track {
  return { id: d.id, type: 'track', title: d.title, artist: d.artist, cover: d.cover };
}

export const offlineDownloadsPlugin: ZenithPlugin = {
  id: 'offline-downloads',
  name: 'Offline downloads',
  category: 'playback',
  description: 'Save tracks to disk and play them without internet.',
  defaultEnabled: false,
};
