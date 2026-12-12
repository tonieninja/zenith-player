import { invoke } from '@tauri-apps/api/core';

export const QUALITIES = ['auto', 'low', 'normal', 'high'] as const;
export type Quality = (typeof QUALITIES)[number];

/** Zwykła sieć, sieć taryfowa i pliki pobierane na dysk. */
const KEYS = {
  stream: 'zenith_quality',
  metered: 'zenith_quality_metered',
  file: 'zenith_quality_file',
};
export type QualityUse = keyof typeof KEYS;

export function getQuality(use: QualityUse): Quality {
  const v = localStorage.getItem(KEYS[use]) as Quality;
  return QUALITIES.includes(v) ? v : 'auto';
}

export const pushQuality = () =>
  void invoke('quality_set', {
    prefs: {
      stream: getQuality('stream'),
      metered: getQuality('metered'),
      file: getQuality('file'),
    },
  }).catch(() => undefined);

export function setQuality(use: QualityUse, v: Quality) {
  if (v === 'auto') localStorage.removeItem(KEYS[use]);
  else localStorage.setItem(KEYS[use], v);
  pushQuality();
}

export function resetQuality() {
  for (const k of Object.values(KEYS)) localStorage.removeItem(k);
  pushQuality();
}
