import { useSyncExternalStore } from 'react';
import { storedFlag } from '../lyrics/flag';

export const PLAYBACK_SPEEDS: readonly number[] = [0.75, 0.85, 1, 1.15, 1.25, 1.5, 1.75, 2];
export const PLAYBACK_PITCHES: readonly number[] = [-6, -5, -4, -3, -2, -1, 0, 1, 2, 3, 4, 5, 6];
export const PLAYBACK_REVERBS: readonly number[] = [0, 0.12, 0.22, 0.35];

export type Effects = { speed: number; pitch: number; reverb: number };

// nightcore i slowed to dawny gramofon: tempo i wysokość razem, 12·log2(tempo) półtonów
export const EFFECT_PRESETS = {
  normal: { speed: 1, pitch: 0, reverb: 0 },
  slowed: { speed: 0.85, pitch: -3, reverb: 0.35 },
  nightcore: { speed: 1.25, pitch: 4, reverb: 0 },
} as const;
export type EffectPreset = keyof typeof EFFECT_PRESETS;

export function presetOf({ speed, pitch, reverb }: Effects): EffectPreset | 'custom' {
  const hit = (Object.keys(EFFECT_PRESETS) as EffectPreset[]).find((k) => {
    const p = EFFECT_PRESETS[k];
    return p.speed === speed && p.pitch === pitch && p.reverb === reverb;
  });
  return hit ?? 'custom';
}

const STORED: Record<keyof Effects, { key: string; allowed: readonly number[] }> = {
  speed: { key: 'zenith_playback_speed', allowed: PLAYBACK_SPEEDS },
  pitch: { key: 'zenith_playback_pitch', allowed: PLAYBACK_PITCHES },
  reverb: { key: 'zenith_playback_reverb', allowed: PLAYBACK_REVERBS },
};
const FIELDS = Object.keys(STORED) as (keyof Effects)[];

function read(): Effects {
  const out: Effects = { ...EFFECT_PRESETS.normal };
  for (const f of FIELDS) {
    const raw = localStorage.getItem(STORED[f].key);
    if (raw !== null && STORED[f].allowed.includes(Number(raw))) out[f] = Number(raw);
  }
  return out;
}

let effects = read();
const listeners = new Set<() => void>();

export const getEffects = () => effects;

export function setEffects(patch: Partial<Effects>) {
  effects = { ...effects, ...patch };
  for (const f of FIELDS) localStorage.setItem(STORED[f].key, String(effects[f]));
  for (const l of listeners) l();
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
}

export const useEffects = () => useSyncExternalStore(subscribe, getEffects, getEffects);

export const skipSilence = storedFlag('zenith_skip_silence');
export const trimTails = storedFlag('zenith_trim_tails');

export function resetPlaybackEffects() {
  setEffects(EFFECT_PRESETS.normal);
  skipSilence.reset();
  trimTails.reset();
}
