import { invoke } from '@tauri-apps/api/core';
import type { ZenithPlugin } from './types';

export type KaraokeStatus = { supported: boolean; installed: boolean; downloadMb: number };

export type KaraokeEvent =
  | { kind: 'install'; done: number; total: number }
  | { kind: 'progress'; id: string; value: number }
  | { kind: 'ready'; id: string }
  | { kind: 'failed'; id: string; error: string; vc?: { arch: string; url: string } | null };

export const VOCALS_OFF_KEY = 'zenith_karaoke_vocals_off';

export const karaokeStatus = () => invoke<KaraokeStatus>('karaoke_status');
export const karaokeInstall = () => invoke<void>('karaoke_install');
export const karaokeRemove = () => invoke<void>('karaoke_remove');
/** Bieżący utwór i następne do przygotowania; wraca lista tych, które mają już wersję bez wokalu. */
export const karaokeSet = (on: boolean, ids: string[]) =>
  invoke<string[]>('karaoke_set', { on, ids });

export const karaokePlugin: ZenithPlugin = {
  id: 'karaoke',
  name: 'Karaoke',
  category: 'playback',
  description:
    'Removes the vocals on this computer, ahead of time for the next songs in the queue.',
  defaultEnabled: false,
  onDisable() {
    void karaokeSet(false, []).catch(() => undefined);
  },
};
