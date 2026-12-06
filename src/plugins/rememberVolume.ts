import { remembers } from './rememberSession';

const STORAGE_KEY = 'zenith_volume';

export function getRememberedVolume(): number | null {
  const v = Number(localStorage.getItem(STORAGE_KEY));
  if (Number.isFinite(v) && v > 0 && v <= 1) return v;
  return null;
}

export function saveRememberedVolume(v: number) {
  localStorage.setItem(STORAGE_KEY, String(Math.max(0, Math.min(1, v))));
}

const FIXED_KEY = 'zenith_volume_fixed';

export function getFixedVolume(): number {
  const raw = localStorage.getItem(FIXED_KEY);
  const v = Number(raw);
  return raw !== null && Number.isFinite(v) && v >= 0 && v <= 1 ? v : 0.5;
}

export function setFixedVolume(v: number) {
  localStorage.setItem(FIXED_KEY, String(Math.max(0, Math.min(1, v))));
}

export function startupVolume(): number | null {
  return remembers('volume') ? getRememberedVolume() : getFixedVolume();
}
