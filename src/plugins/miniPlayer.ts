import { invoke } from '@tauri-apps/api/core';
import { emit } from '@tauri-apps/api/event';
import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { storedFlag, type StoredFlag } from '../lyrics/flag';
import { ZenithPlugin } from './types';

// tekst pod sterowaniem; przełącznik działa z mini okna i z ustawień wtyczki
export const miniLyrics = storedFlag('zenith_mini_lyrics');
// kwadrat z okładką na całe okno zamiast paska
export const miniCard = storedFlag('zenith_mini_card');

export const MINI_PARTS = ['play', 'seek', 'like', 'prev', 'next', 'volume'] as const;
export type MiniPart = (typeof MINI_PARTS)[number];

// zapisujemy ukrycie, więc brak wpisu (np. nowa instalacja) znaczy, że element jest widoczny
export const miniHidden = Object.fromEntries(
  MINI_PARTS.map((p) => [p, storedFlag(`zenith_mini_hide_${p}`)])
) as Record<MiniPart, StoredFlag>;

export interface MiniPlayerPayload {
  title: string;
  artist: string;
  trackId?: string;
  coverUrl?: string;
  coverLarge?: string;
  progress: number;
  rate?: number;
  duration: number;
  isPlaying: boolean;
  liked?: boolean;
  volume?: number;
}

export async function pushMiniPlayerState(payload: MiniPlayerPayload) {
  await emit('zenith-mini-state', payload);
}

async function openMini() {
  const existing = await WebviewWindow.getByLabel('mini-player').catch(() => null);
  const shown = await existing?.show().then(
    () => true,
    () => false
  );
  if (!shown) await invoke('open_mini_player');
}

async function closeMini() {
  try {
    await invoke('close_window', { label: 'mini-player' });
  } catch {
    const win = await WebviewWindow.getByLabel('mini-player');
    if (win) await win.destroy();
  }
}

export const miniPlayerPlugin: ZenithPlugin = {
  id: 'mini-player',
  name: 'Mini player',
  description:
    'Compact always-on-top player with cover, a seekable timeline, volume, like button and optional synced lyrics.',
  defaultEnabled: false,
  async onEnable() {
    await openMini();
  },
  async onDisable() {
    await closeMini();
  },
};

export type MiniLayout = Record<'play' | 'seek' | 'prev' | 'next' | 'volume', boolean> & {
  lyrics: boolean;
  card: boolean;
};

/** Rozmiar okna z widocznych części: w pasku przyciski dokładają tylko swoje miejsce, kwadrat ma stały bok. */
export function miniSize(show: MiniLayout): { w: number; h: number } {
  if (show.card) return { w: 288, h: show.lyrics ? 354 : 288 };
  const btns = [show.prev && 32, show.play && 36, show.next && 32].filter(Boolean) as number[];
  // padding okna 28, okładka z odstępem 68, tytuł 198; sterowanie: przyciski, odstępy 6 i 12 od tytułu
  const controls = btns.length ? btns.reduce((a, b) => a + b, 0) + (btns.length - 1) * 6 + 12 : 0;
  const rail = show.seek || show.volume;
  return { w: 28 + 68 + 198 + controls, h: (rail ? 104 : 82) + (show.lyrics ? 66 : 0) };
}

type Spot = { x: number; y: number };
type Box = { width: number; height: number };

/** Miejsce okna po zmianie rozmiaru: zostaje przy bliższym boku ekranu i w całości w obszarze roboczym. */
export function miniSpot(pos: Spot, old: Box, size: Box, area: Spot & Box): Spot {
  const right = pos.x + old.width / 2 > area.x + area.width / 2;
  const x = right ? pos.x + old.width - size.width : pos.x;
  return {
    x: Math.max(area.x, Math.min(x, area.x + area.width - size.width)),
    y: Math.max(area.y, Math.min(pos.y, area.y + area.height - size.height)),
  };
}
