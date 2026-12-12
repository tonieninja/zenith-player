import { invoke } from '@tauri-apps/api/core';
import { emitTo } from '@tauri-apps/api/event';
import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import type { OverlayPayload } from '../overlay/types';
import { lyricsFix, saveLyricsFix } from '../lyrics/fixes';
import { ZenithPlugin } from './types';

export const HIGH_CONTRAST_KEY = 'zenith_lyrics_high_contrast';

export function isHighContrastLyrics(): boolean {
  return localStorage.getItem(HIGH_CONTRAST_KEY) !== '0';
}

export function setHighContrastLyrics(on: boolean) {
  localStorage.setItem(HIGH_CONTRAST_KEY, on ? '1' : '0');
}

export const OVERLAY_FONT_KEY = 'zenith_overlay_font';
export const OVERLAY_ALIGN_KEY = 'zenith_overlay_align';
export const OVERLAY_OPACITY_KEY = 'zenith_overlay_opacity';
export const OVERLAY_HIDE_META_KEY = 'zenith_overlay_hide_meta';
export const LYRICS_SYNC_OFFSET_KEY = 'zenith_lyrics_sync_offset_ms';

export const LYRICS_SYNC_OFFSET_MIN = -3000;
export const LYRICS_SYNC_OFFSET_MAX = 3000;
export const LYRICS_SYNC_OFFSET_STEP = 50;

/** Korekta dla wszystkich utworów (opóźnienie słuchawek) razem z przesunięciem podanego utworu. */
export function getLyricsSyncOffset(trackId?: string | null): number {
  const v = Number(localStorage.getItem(LYRICS_SYNC_OFFSET_KEY)) || 0;
  const all = Math.max(LYRICS_SYNC_OFFSET_MIN, Math.min(LYRICS_SYNC_OFFSET_MAX, v));
  return all + (lyricsFix(trackId).offsetMs ?? 0);
}

export function setSongLyricsOffset(trackId: string, ms: number) {
  saveLyricsFix(trackId, { offsetMs: ms || undefined });
  window.dispatchEvent(new CustomEvent('zenith-lyrics-sync-changed'));
  notifySettingsChanged();
}

export function setLyricsSyncOffset(ms: number) {
  const clamped = Math.max(LYRICS_SYNC_OFFSET_MIN, Math.min(LYRICS_SYNC_OFFSET_MAX, ms));
  localStorage.setItem(LYRICS_SYNC_OFFSET_KEY, String(clamped));
  window.dispatchEvent(new CustomEvent('zenith-lyrics-sync-changed', { detail: clamped }));
  notifySettingsChanged();
}

export const OVERLAY_SETTINGS_EVENT = 'zenith-overlay-settings-changed';

function notifySettingsChanged() {
  window.dispatchEvent(new CustomEvent(OVERLAY_SETTINGS_EVENT));
}

export function resetOverlaySettings() {
  for (const key of [
    HIGH_CONTRAST_KEY,
    OVERLAY_FONT_KEY,
    OVERLAY_ALIGN_KEY,
    OVERLAY_OPACITY_KEY,
    OVERLAY_HIDE_META_KEY,
    SECOND_HIDE_META_KEY,
  ])
    localStorage.removeItem(key);
  notifySettingsChanged();
}

export type OverlayFontSize = 'sm' | 'md' | 'lg' | 'xl' | 'auto';

export function getOverlayFontSize(): OverlayFontSize {
  const v = localStorage.getItem(OVERLAY_FONT_KEY);
  if (v === 'sm' || v === 'md' || v === 'lg' || v === 'xl' || v === 'auto') return v;
  return 'auto';
}

export function setOverlayFontSize(size: OverlayFontSize) {
  localStorage.setItem(OVERLAY_FONT_KEY, size);
  notifySettingsChanged();
}

export function getOverlayAlign(): 'bottom' | 'top' | 'center' {
  const v = localStorage.getItem(OVERLAY_ALIGN_KEY);
  if (v === 'top' || v === 'center') return v;
  return 'bottom';
}

export function setOverlayAlign(align: 'bottom' | 'top' | 'center') {
  localStorage.setItem(OVERLAY_ALIGN_KEY, align);
  notifySettingsChanged();
}

export function getOverlayOpacity(): number {
  const v = Number(localStorage.getItem(OVERLAY_OPACITY_KEY));
  if (Number.isFinite(v) && v >= 0.4 && v <= 0.98) return v;
  return 0.88;
}

export function setOverlayOpacity(opacity: number) {
  localStorage.setItem(OVERLAY_OPACITY_KEY, String(opacity));
  notifySettingsChanged();
}

export function getOverlayHideMeta(): boolean {
  return localStorage.getItem(OVERLAY_HIDE_META_KEY) === '1';
}

export function setOverlayHideMeta(hide: boolean) {
  localStorage.setItem(OVERLAY_HIDE_META_KEY, hide ? '1' : '0');
  notifySettingsChanged();
}

export const SECOND_HIDE_META_KEY = 'zenith_second_hide_meta';

export function getSecondScreenHideMeta(): boolean {
  return localStorage.getItem(SECOND_HIDE_META_KEY) === '1';
}

export function setSecondScreenHideMeta(hide: boolean) {
  localStorage.setItem(SECOND_HIDE_META_KEY, hide ? '1' : '0');
  notifySettingsChanged();
}

export type OverlaySettings = Pick<
  OverlayPayload,
  | 'fontSize'
  | 'align'
  | 'opacity'
  | 'highContrast'
  | 'secondScreen'
  | 'hideTrackMeta'
  | 'syncOffsetMs'
>;

export function overlaySettings(secondScreen: boolean, trackId?: string): OverlaySettings {
  return {
    fontSize: getOverlayFontSize(),
    align: secondScreen ? 'center' : getOverlayAlign(),
    opacity: getOverlayOpacity(),
    highContrast: isHighContrastLyrics(),
    secondScreen,
    hideTrackMeta: secondScreen ? getSecondScreenHideMeta() : getOverlayHideMeta(),
    syncOffsetMs: getLyricsSyncOffset(trackId),
  };
}

async function openOverlayWindow() {
  const existing = await WebviewWindow.getByLabel('lyrics-overlay').catch(() => null);
  const shown = await existing?.show().then(
    () => true,
    () => false
  );
  if (!shown) await invoke('open_lyrics_overlay');
}

async function closeOverlayWindow() {
  try {
    await invoke('close_window', { label: 'lyrics-overlay' });
  } catch {
    const win = await WebviewWindow.getByLabel('lyrics-overlay');
    if (win) await win.destroy();
  }
}

let lastOverlaySig = '';
let lastLyricsKey = '';
let lastClock = { at: 0, progress: 0, rate: 1 };
let miniTarget = false;

export function setMiniLyricsTarget(on: boolean) {
  // świeżo włączony tekst w mini oknie potrzebuje pełnej paczki, nie samego zegara
  if (on && !miniTarget) lastOverlaySig = lastLyricsKey = '';
  miniTarget = on;
}

export async function pushLyricsOverlay(
  payload: Omit<
    OverlayPayload,
    'fontSize' | 'align' | 'opacity' | 'highContrast' | 'secondScreen' | 'hideTrackMeta'
  >,
  opts?: { secondScreen?: boolean; force?: boolean }
) {
  const sig = [
    payload.title,
    payload.artist,
    payload.coverUrl ?? '',
    payload.synced?.length ?? 0,
    payload.activeLyricIndex ?? -1,
    payload.isPlaying ? 1 : 0,
    payload.text?.length ?? 0,
  ].join('|');
  const progress = payload.progress || 0;
  const now = Date.now();
  const c = lastClock;
  const expected = c.progress + (payload.isPlaying ? ((now - c.at) / 1000) * c.rate : 0);
  // okna same doliczają czas: paczka przy zmianie, skoku (seek) albo raz na 5 s na dryf, a nie co sekundę
  const clockOk = Math.abs(progress - expected) < 0.5 && now - c.at < 5000;
  if (!opts?.force && sig === lastOverlaySig && clockOk) return;
  lastOverlaySig = sig;
  lastClock = { at: now, progress, rate: payload.rate && payload.rate > 0 ? payload.rate : 1 };
  const lines = payload.synced;
  const lyricsKey = [
    payload.trackId ?? payload.title,
    lines?.length ?? 0,
    payload.text?.length ?? 0,
    lines?.[0]?.time ?? '',
    lines?.[lines.length - 1]?.time ?? '',
    lines?.[lines.length - 1]?.text ?? '',
  ].join('|');
  // tekst z czasami słów to dziesiątki KB, a paczka idzie co sekundę, więc wysyłamy go tylko po zmianie
  const lyricsSame = !opts?.force && lyricsKey === lastLyricsKey;
  lastLyricsKey = lyricsKey;

  const full: OverlayPayload = {
    ...payload,
    ...(lyricsSame ? { synced: undefined, text: undefined, lyricsSame: true } : {}),
    ...overlaySettings(false, payload.trackId),
  };
  try {
    // osobna nazwa zdarzenia, bo listen w nakładce łapie paczki wysłane do każdego okna
    if (miniTarget) await emitTo('mini-player', 'zenith-mini-lyrics', full);
    await emitTo('lyrics-overlay', 'zenith-lyrics-overlay', full);
    if (opts?.secondScreen) {
      await emitTo('lyrics-second', 'zenith-lyrics-overlay', {
        ...full,
        ...overlaySettings(true, payload.trackId),
      });
    }
  } catch {
    lastOverlaySig = '';
    lastLyricsKey = '';
  }
}

export const lyricsOverlayPlugin: ZenithPlugin = {
  id: 'lyrics-overlay',
  name: 'Lyrics overlay',
  description: 'Always-on-top transparent overlay with synced lyrics and automatic font size.',
  defaultEnabled: false,
  async onEnable() {
    await openOverlayWindow();
  },
  async onDisable() {
    await closeOverlayWindow();
  },
};
