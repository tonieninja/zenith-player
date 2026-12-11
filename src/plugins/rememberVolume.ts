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

const CURVE_KEY = 'zenith_volume_curve';

// suwak przeszedł z liniowego na v³; pierwiastek z zapisanej wartości daje po aktualizacji tę samą głośność
function migrateToCurve() {
  if (localStorage.getItem(CURVE_KEY)) return;
  for (const key of [STORAGE_KEY, FIXED_KEY]) {
    const raw = localStorage.getItem(key);
    const v = Number(raw);
    if (raw !== null && Number.isFinite(v) && v > 0 && v <= 1)
      localStorage.setItem(key, String(Math.cbrt(v)));
  }
  localStorage.setItem(CURVE_KEY, '1');
}

export function startupVolume(): number | null {
  migrateToCurve();
  return remembers('volume') ? getRememberedVolume() : getFixedVolume();
}
