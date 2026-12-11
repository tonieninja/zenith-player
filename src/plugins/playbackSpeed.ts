import { ZenithPlugin } from './types';

export const PLAYBACK_SPEED_KEY = 'zenith_playback_speed';
export const PLAYBACK_SPEEDS = [0.75, 0.85, 1, 1.15, 1.25, 1.5, 1.75, 2] as const;

export function getPlaybackSpeed(enabled: boolean): number {
  if (!enabled) return 1;
  const v = Number(localStorage.getItem(PLAYBACK_SPEED_KEY));
  if (PLAYBACK_SPEEDS.includes(v as (typeof PLAYBACK_SPEEDS)[number])) return v;
  return 1;
}

export function setPlaybackSpeed(rate: number) {
  localStorage.setItem(PLAYBACK_SPEED_KEY, String(rate));
}

export const PLAYBACK_PITCH_KEY = 'zenith_playback_pitch';
export const PLAYBACK_PITCHES = [-6, -5, -4, -3, -2, -1, 0, 1, 2, 3, 4, 5, 6] as const;

export function getPlaybackPitch(enabled: boolean): number {
  if (!enabled) return 0;
  const v = Number(localStorage.getItem(PLAYBACK_PITCH_KEY));
  return PLAYBACK_PITCHES.includes(v as (typeof PLAYBACK_PITCHES)[number]) ? v : 0;
}

export function setPlaybackPitch(semitones: number) {
  localStorage.setItem(PLAYBACK_PITCH_KEY, String(semitones));
}

export const PLAYBACK_REVERB_KEY = 'zenith_playback_reverb';
export const PLAYBACK_REVERBS = [0, 0.12, 0.22, 0.35] as const;

export function getPlaybackReverb(enabled: boolean): number {
  if (!enabled) return 0;
  const v = Number(localStorage.getItem(PLAYBACK_REVERB_KEY));
  return PLAYBACK_REVERBS.includes(v as (typeof PLAYBACK_REVERBS)[number]) ? v : 0;
}

export function setPlaybackReverb(wet: number) {
  localStorage.setItem(PLAYBACK_REVERB_KEY, String(wet));
}

// nightcore i slowed to dawny gramofon: tempo i wysokość razem, 12·log2(tempo) półtonów
export const EFFECT_PRESETS = {
  normal: { speed: 1, pitch: 0, reverb: 0 },
  slowed: { speed: 0.85, pitch: -3, reverb: 0.35 },
  nightcore: { speed: 1.25, pitch: 4, reverb: 0 },
} as const;
export type EffectPreset = keyof typeof EFFECT_PRESETS;

export function presetOf(speed: number, pitch: number, reverb: number): EffectPreset | 'custom' {
  const hit = (Object.keys(EFFECT_PRESETS) as EffectPreset[]).find((k) => {
    const p = EFFECT_PRESETS[k];
    return p.speed === speed && p.pitch === pitch && p.reverb === reverb;
  });
  return hit ?? 'custom';
}

export const SKIP_SILENCE_KEY = 'zenith_skip_silence';

export function getSkipSilence(enabled: boolean): boolean {
  return enabled && localStorage.getItem(SKIP_SILENCE_KEY) === '1';
}

export function saveSkipSilence(on: boolean) {
  localStorage.setItem(SKIP_SILENCE_KEY, on ? '1' : '0');
}

export const TRIM_TAILS_KEY = 'zenith_trim_tails';

export function getTrimTails(enabled: boolean): boolean {
  return enabled && localStorage.getItem(TRIM_TAILS_KEY) === '1';
}

export function saveTrimTails(on: boolean) {
  localStorage.setItem(TRIM_TAILS_KEY, on ? '1' : '0');
}

export const playbackSpeedPlugin: ZenithPlugin = {
  id: 'playback-speed',
  name: 'Variable speed',
  category: 'playback',
  description: 'Play tracks faster or slower, change the key, add reverb or skip silence.',
  defaultEnabled: false,
};
