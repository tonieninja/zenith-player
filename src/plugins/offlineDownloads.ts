import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Track } from '../api/youtube';
import { currentLang } from '../i18n';
import { storedFlag } from '../lyrics/flag';
import { guestLyricsConfig } from '../lyrics/prefs';
import { isYouTubeVideoId } from '../utils/covers';
import { keepDownloads } from './downloadMarks';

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

/** Lista pobranych w Bibliotece nie jest playlistą z YouTube Music, więc ma własne id. */
export const DOWNLOADS_ID = '__downloads';

export function listDownloads(): Promise<DownloadEntry[]> {
  return invoke<DownloadEntry[]>('downloads_list').catch(() => []);
}

/** `auto`: pobiera się samo, więc samo też zniknie, gdy przestanie być potrzebne. */
export function downloadTrack(t: Track, duration = 0, auto = false): Promise<DownloadEntry> {
  if (!auto) keepDownloads([t.id]);
  return invoke<DownloadEntry>('downloads_add', {
    meta: {
      id: t.id,
      title: t.title,
      artist: (t.artist || '').split(' • ')[0],
      album: t.album ?? '',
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

type Bulk = { lists: string[]; done: number; total: number };
let bulk: Bulk | null = null;
let waiting: Track[] = [];
const bulkListeners = new Set<() => void>();

function setBulk(next: Bulk | null) {
  bulk = next;
  bulkListeners.forEach((cb) => cb());
}

/** Trwające „Pobierz całość”; jedno na całą aplikację, kolejne listy się do niego dopisują. */
export const getBulk = () => bulk;

export function subscribeBulk(cb: () => void): () => void {
  bulkListeners.add(cb);
  return () => void bulkListeners.delete(cb);
}

/** Bieżący utwór pobiera się do końca, reszta odpada. */
export function stopBulk() {
  waiting = [];
  if (bulk) setBulk({ ...bulk, total: bulk.done + 1 });
}

/** Zatrzymuje tylko to, co pobiera się samo; album wybrany ręcznie idzie dalej. */
export function stopAutoBulk() {
  if (bulk?.lists.every((l) => l === 'auto')) stopBulk();
}

// tyle niepowodzeń z rzędu to brak sieci albo blokada YouTube, a nie kilka niedostępnych utworów
const BULK_GIVE_UP = 5;

/** Wynik dostaje tylko ten, kto zaczął; null to lista dopisana do trwającego pobierania. */
export async function downloadAll(listId: string, tracks: Track[], auto = false) {
  if (!auto) keepDownloads(tracks.map((t) => t.id));
  const have = new Set((await listDownloads()).map((d) => d.id));
  for (const t of waiting) have.add(t.id);
  const add = tracks.filter(
    (t) => isYouTubeVideoId(t.id) && !have.has(t.id) && have.add(t.id) !== undefined
  );
  // wybrane ręcznie nie czeka na setki utworów pobieranych w tle
  if (bulk?.lists[0] === 'auto') waiting.unshift(...add);
  else waiting.push(...add);
  if (bulk) {
    setBulk({ ...bulk, lists: [...bulk.lists, listId], total: bulk.total + add.length });
    return null;
  }
  const result = { saved: 0, failed: 0, error: undefined as unknown };
  if (!add.length) return result;
  setBulk({ lists: [listId], done: 0, total: add.length });
  let inRow = 0;
  for (let t = waiting.shift(); t; t = waiting.shift()) {
    try {
      await downloadTrack(t, t.durationSec ?? 0, auto);
      result.saved += 1;
      inRow = 0;
    } catch (e) {
      // utwór usunięty w trakcie albo pobierany osobno z menu to nie błąd listy
      if (!/cancelled|already downloading/.test(String(e))) {
        result.failed += 1;
        result.error = e;
        inRow += 1;
        if (inRow >= BULK_GIVE_UP || /downloads limit/.test(String(e))) waiting = [];
      }
    }
    if (bulk) setBulk({ ...(bulk as Bulk), done: (bulk as Bulk).done + 1 });
  }
  setBulk(null);
  return result;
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
  stopBulk();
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
  return {
    id: d.id,
    type: 'track',
    title: d.title,
    artist: d.artist,
    cover: d.cover,
    album: d.album || undefined,
    durationSec: Math.round(d.duration) || undefined,
    note: formatBytes(d.size),
  };
}
