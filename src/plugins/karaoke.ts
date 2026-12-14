import { useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { storedFlag } from '../lyrics/flag';

export const KARAOKE_MODELS = ['light', 'balanced', 'best'] as const;
export type KaraokeModel = (typeof KARAOKE_MODELS)[number];
export type KaraokeStatus = {
  supported: boolean;
  gpu: boolean;
  models: { id: KaraokeModel; installed: boolean; downloadMb: number }[];
};

export type KaraokeEvent =
  | { kind: 'install'; done: number; total: number }
  | { kind: 'progress'; id: string; value: number }
  | { kind: 'ready'; id: string }
  | { kind: 'failed'; id: string; error: string; vc?: { arch: string; url: string } | null };

export const VOCALS_OFF_KEY = 'zenith_karaoke_vocals_off';
const LEVEL_KEY = 'zenith_karaoke_vocals_level';

/** Ile wokalu zostaje przy włączonym karaoke, 0–100. */
export const getVocalLevel = () =>
  Math.max(0, Math.min(100, Math.round(Number(localStorage.getItem(LEVEL_KEY)) || 0)));
export const saveVocalLevel = (v: number) => localStorage.setItem(LEVEL_KEY, String(v));

export const karaokeGpu = storedFlag('zenith_karaoke_gpu', () => true);

const MODEL_KEY = 'zenith_karaoke_model';
const modelListeners = new Set<() => void>();
export const getKaraokeModel = () =>
  KARAOKE_MODELS.find((m) => m === localStorage.getItem(MODEL_KEY)) ?? 'light';
export const setKaraokeModel = (m: KaraokeModel) => {
  localStorage.setItem(MODEL_KEY, m);
  modelListeners.forEach((l) => l());
};
const onModel = (cb: () => void) => {
  modelListeners.add(cb);
  return () => modelListeners.delete(cb);
};
export const useKaraokeModel = () => useSyncExternalStore(onModel, getKaraokeModel);

export const karaokeStatus = () => invoke<KaraokeStatus>('karaoke_status');
export const karaokeInstall = (model: KaraokeModel) => invoke<void>('karaoke_install', { model });
export const karaokeRemove = () => invoke<void>('karaoke_remove');
/** Bieżący utwór i następne do przygotowania; wraca lista tych, które mają już wersję bez wokalu. */
export const karaokeSet = (
  ids: string[],
  choice: { on: boolean; level: number; model: KaraokeModel; gpu: boolean }
) => {
  const { level, ...rest } = choice;
  return invoke<string[]>('karaoke_set', {
    ids,
    choice: { ...rest, vocals: level / 100, limitMb: getKaraokeLimit() },
  });
};

const LIMIT_KEY = 'zenith_karaoke_limit_mb';
export const KARAOKE_LIMITS_MB = [256, 512, 1024, 2048, 5120, 10_240];
export const getKaraokeLimit = () => {
  const mb = Number(localStorage.getItem(LIMIT_KEY));
  return KARAOKE_LIMITS_MB.includes(mb) ? mb : 512;
};
/** Zapisuje limit i od razu zwalnia miejsce; wraca, ile bajtów zajmują przygotowane utwory. */
export const setKaraokeLimit = (mb: number) => {
  localStorage.setItem(LIMIT_KEY, String(mb));
  return invoke<number>('karaoke_limit', { mb });
};
