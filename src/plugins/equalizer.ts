import { invoke } from '@tauri-apps/api/core';
import { ZenithPlugin } from './types';

export const EQ_BANDS_KEY = 'zenith_eq_bands';
export const EQ_PRESET_KEY = 'zenith_eq_preset';
export const EQ_BASS_KEY = 'zenith_eq_bass';
export const EQ_BASS_MAX_DB = 12;
export const EQ_FREQS = [
  25, 40, 63, 100, 160, 250, 400, 630, 1000, 1600, 2500, 4000, 6300, 10000, 16000,
] as const;
export const EQ_Q = 1.4;
export const EQ_LABELS = EQ_FREQS.map((f) =>
  f >= 1000 ? `${(f / 1000).toString().replace(/\.0$/, '')}k` : String(f)
);
export const EQ_MIN_DB = -12;
export const EQ_MAX_DB = 12;

// sam bas robi półka 90 Hz, tu tylko lekko wycięte 250-400 Hz, żeby nie zamulało, i trochę góry dla czytelności
export const BASS_BOOST_BANDS: readonly number[] = [
  0, 0, 0, 0, 0, -1.5, -1, 0, 0, 0, 0.5, 0.8, 0.8, 0.5, 0.3,
];

export const EQ_PRESET_BASS: Record<string, number> = { bass: 9 };

const LEGACY_FREQS = [32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

export function fromLegacyBands(old: number[]): number[] {
  const lf = LEGACY_FREQS.map(Math.log2);
  return EQ_FREQS.map((f) => {
    const x = Math.log2(f);
    if (x <= lf[0]) return old[0];
    if (x >= lf[lf.length - 1]) return old[old.length - 1];
    let i = 0;
    while (lf[i + 1] < x) i += 1;
    const t = (x - lf[i]) / (lf[i + 1] - lf[i]);
    return Math.round((old[i] + (old[i + 1] - old[i]) * t) * 10) / 10;
  });
}

const flat = () => EQ_FREQS.map(() => 0);

export const EQ_PRESETS: Record<string, number[]> = {
  flat: flat(),
  bass: [...BASS_BOOST_BANDS],
  treble: fromLegacyBands([0, 0, 0, 0, 0, 1, 2, 4, 5, 6]),
  vocal: fromLegacyBands([-2, -2, -1, 1, 3, 4, 3, 1, 0, -1]),
  rock: fromLegacyBands([4, 3, 1, -1, -2, -1, 1, 3, 4, 4]),
  electronic: fromLegacyBands([5, 4, 1, 0, -2, 1, 0, 1, 4, 5]),
  acoustic: fromLegacyBands([3, 2, 1, 1, 2, 2, 3, 3, 2, 1]),
  loudness: fromLegacyBands([5, 3, 0, 0, -1, 0, 0, 1, 3, 4]),
};

const clampDb = (x: number) => Math.max(EQ_MIN_DB, Math.min(EQ_MAX_DB, x));

export function getEqBands(): number[] {
  try {
    // nazwa presetu zostaje tylko, gdy nikt nie ruszał suwaków, więc zapisany Bass Boost bierze aktualną krzywą
    const preset = getEqPreset();
    if (EQ_PRESET_BASS[preset] !== undefined) return [...EQ_PRESETS[preset]!];
    const v = JSON.parse(localStorage.getItem(EQ_BANDS_KEY) || 'null');
    if (Array.isArray(v) && v.every((x) => typeof x === 'number')) {
      if (v.length === EQ_FREQS.length) return v.map(clampDb);
      if (v.length === LEGACY_FREQS.length) {
        const preset = getEqPreset();
        if (EQ_PRESETS[preset]) return [...EQ_PRESETS[preset]];
        return fromLegacyBands(v).map(clampDb);
      }
    }
  } catch {
    return flat();
  }
  return flat();
}

export function getEqBass(): number {
  const raw = localStorage.getItem(EQ_BASS_KEY);
  if (raw === null) return EQ_PRESET_BASS[getEqPreset()] ?? 0;
  const v = Number(raw);
  if (Number.isFinite(v)) return Math.max(0, Math.min(EQ_BASS_MAX_DB, v));
  return 0;
}

export function getEqPreset(): string {
  return localStorage.getItem(EQ_PRESET_KEY) || 'flat';
}

export const NORM_LEVELS = ['quiet', 'normal', 'loud'] as const;
export type NormLevel = (typeof NORM_LEVELS)[number];
const NORM_LEVEL_KEY = 'zenith_norm_level';

/** Poziom, do którego wyrównujemy utwory; `loud` podbija też ciche nagrania. */
export const getNormLevel = (): NormLevel =>
  NORM_LEVELS.find((l) => l === localStorage.getItem(NORM_LEVEL_KEY)) ?? 'normal';

export function setNormLevel(level: NormLevel) {
  localStorage.setItem(NORM_LEVEL_KEY, level);
  push();
}

type FxTarget = {
  // null wyłącza wyrównywanie głośności
  setFx(bands: number[] | null, norm: NormLevel | null, bass: number, peq: PeqProfile | null): void;
};
let target: FxTarget | null = null;
let eqOn = false;
let normOn = false;

export const PEQ_KEY = 'zenith_peq';

export type PeqBand = {
  kind: 'peak' | 'lowShelf' | 'highShelf';
  freq: number;
  gain: number;
  q: number;
};
export type PeqProfile = { name: string; preamp: number; bands: PeqBand[] };

const KINDS = ['peak', 'lowShelf', 'highShelf'];

// profil może przyjść z cudzej kopii zapasowej; jedna zła liczba zatrzymałaby cały tor dźwięku
export function getPeq(): PeqProfile | null {
  try {
    const v = JSON.parse(localStorage.getItem(PEQ_KEY) || 'null') as PeqProfile | null;
    const ok =
      v &&
      typeof v.name === 'string' &&
      Number.isFinite(v.preamp) &&
      Array.isArray(v.bands) &&
      v.bands.every(
        (b) => KINDS.includes(b.kind) && b.q > 0 && b.freq > 0 && Number.isFinite(b.gain)
      );
    return ok ? v : null;
  } catch {
    return null;
  }
}

let sentPeq = '';
// profil słuchawek idzie do silnika tylko przy zmianie, bo przebudowa filtrów przy każdym suwaku trzaskałaby
function pushPeq() {
  const p = eqOn ? getPeq() : null;
  const body = { bands: p?.bands ?? [], preamp: p?.preamp ?? 0 };
  const key = JSON.stringify(body);
  if (key === sentPeq) return;
  sentPeq = key;
  void invoke('zaudio_set_peq', body).catch(() => undefined);
}

export function setPeq(p: PeqProfile | null) {
  if (p) localStorage.setItem(PEQ_KEY, JSON.stringify(p));
  else localStorage.removeItem(PEQ_KEY);
  push();
}

function push() {
  const norm = normOn ? getNormLevel() : null;
  target?.setFx(eqOn ? getEqBands() : null, norm, eqOn ? getEqBass() : 0, eqOn ? getPeq() : null);
  pushPeq();
}

export function bindFx(audio: FxTarget, eq: boolean, norm: boolean) {
  const changed = audio !== target || eq !== eqOn || norm !== normOn;
  target = audio;
  eqOn = eq;
  normOn = norm;
  if (changed) push();
}

export function setEqBands(bands: number[], preset: string, bass = getEqBass()) {
  localStorage.setItem(EQ_BANDS_KEY, JSON.stringify(bands));
  localStorage.setItem(EQ_PRESET_KEY, preset);
  localStorage.setItem(EQ_BASS_KEY, String(bass));
  push();
}

export const equalizerPlugin: ZenithPlugin = {
  id: 'equalizer',
  name: 'Equalizer',
  description:
    '15-band graphic equalizer with a clean bass boost and presets (treble, vocal, rock, electronic...). A limiter keeps it from clipping instead of turning everything down.',
  defaultEnabled: false,
};

export const loudnessPlugin: ZenithPlugin = {
  id: 'loudness-normalization',
  name: 'Loudness Normalization',
  description:
    'Evens out volume between tracks: every song plays at the level you pick, and the loud one also brings quiet songs up.',
  defaultEnabled: true,
};
