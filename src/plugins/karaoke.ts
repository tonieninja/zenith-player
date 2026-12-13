import { invoke } from '@tauri-apps/api/core';
export type KaraokeStatus = { supported: boolean; installed: boolean; downloadMb: number };

export type KaraokeEvent =
  | { kind: 'install'; done: number; total: number }
  | { kind: 'progress'; id: string; value: number }
  | { kind: 'ready'; id: string }
  | { kind: 'failed'; id: string; error: string; vc?: { arch: string; url: string } | null };

export const VOCALS_OFF_KEY = 'zenith_karaoke_vocals_off';
const LEVEL_KEY = 'zenith_karaoke_vocals_level';

export const getVocalLevel = () =>
  Math.max(0, Math.min(100, Math.round(Number(localStorage.getItem(LEVEL_KEY)) || 0)));
export const saveVocalLevel = (v: number) => localStorage.setItem(LEVEL_KEY, String(v));

export const karaokeStatus = () => invoke<KaraokeStatus>('karaoke_status');
export const karaokeInstall = () => invoke<void>('karaoke_install');
export const karaokeRemove = () => invoke<void>('karaoke_remove');
export const karaokeSet = (on: boolean, ids: string[], level: number) =>
  invoke<string[]>('karaoke_set', { on, ids, vocals: level / 100 });
