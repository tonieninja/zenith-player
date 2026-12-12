import { useSyncExternalStore } from 'react';
import { storedFlag } from '../lyrics/flag';

export const nightMode = storedFlag('zenith_night_mode');
export const monoAudio = storedFlag('zenith_mono_audio');

const BALANCE_KEY = 'zenith_balance';
const listeners = new Set<() => void>();

/** Balans w procentach: -100 to tylko lewy kanał, 100 tylko prawy. */
export const getBalance = () =>
  Math.max(-100, Math.min(100, Math.round(Number(localStorage.getItem(BALANCE_KEY)) || 0)));

export function setBalance(v: number) {
  localStorage.setItem(BALANCE_KEY, String(v));
  listeners.forEach((l) => l());
}

export const useBalance = () =>
  useSyncExternalStore((cb) => {
    listeners.add(cb);
    return () => listeners.delete(cb);
  }, getBalance);
