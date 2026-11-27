import { useSyncExternalStore } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { refreshCoverTheme } from './coverTheme';
import { applyTheme, isLightTheme } from './themes';

export type Appearance = 'dark' | 'light' | 'system';

const KEY = 'zenith_appearance';
const systemLight = () => window.matchMedia?.('(prefers-color-scheme: light)');
const EVENT = 'zenith-appearance';

const subscribe = (f: () => void) => {
  window.addEventListener(EVENT, f);
  return () => window.removeEventListener(EVENT, f);
};
export const useLightTheme = () => useSyncExternalStore(subscribe, isLightTheme);

export function currentAppearance(): Appearance {
  const v = localStorage.getItem(KEY);
  return v === 'light' || v === 'system' ? v : 'dark';
}

let watching = false;

export function applyAppearance(mode?: Appearance) {
  if (mode) localStorage.setItem(KEY, mode);
  const m = mode ?? currentAppearance();
  const light = m === 'light' || (m === 'system' && !!systemLight()?.matches);
  const root = document.documentElement;
  const changed = !watching || (root.dataset.theme === 'light') !== light;
  if (light) root.dataset.theme = 'light';
  else delete root.dataset.theme;
  if (!watching) {
    watching = true;
    systemLight()?.addEventListener('change', () => {
      if (currentAppearance() === 'system') applyAppearance();
    });
    window.addEventListener('storage', (e) => {
      if (e.key === KEY) applyAppearance();
    });
  }
  if (!changed) return;
  applyTheme();
  refreshCoverTheme();
  window.dispatchEvent(new Event(EVENT));
  void invoke('set_window_light', { light }).catch(() => undefined);
}
