import { useSyncExternalStore } from 'react';
import { flushPrefs } from './prefsMirror';

const KEY = 'zenith_zoom';
export const ZOOMS = [0.8, 0.9, 1, 1.1, 1.25, 1.5];
const listeners = new Set<() => void>();

export function readZoom(): number {
  const v = Number(localStorage.getItem(KEY));
  return ZOOMS.includes(v) ? v : 1;
}

/** Powiększa samo okno WebView, a ono o zmianie wie z bazy, więc zapis idzie tam od razu. */
export function setZoom(zoom: number) {
  if (zoom === 1) localStorage.removeItem(KEY);
  else localStorage.setItem(KEY, String(zoom));
  listeners.forEach((f) => f());
  void flushPrefs();
}

export const stepZoom = (by: 1 | -1) =>
  setZoom(ZOOMS[ZOOMS.indexOf(readZoom()) + by] ?? readZoom());

export const useZoom = () =>
  useSyncExternalStore((f) => {
    listeners.add(f);
    return () => listeners.delete(f);
  }, readZoom);
