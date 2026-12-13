export const BANDS = 48;
const LOW_HZ = 40;
const HIGH_HZ = 16_000;
export const MIN_DB = -90;
export const MAX_DB = -10;
const BYTES_PER_DB = 255 / (MAX_DB - MIN_DB);

const edge = (i: number) => LOW_HZ * (HIGH_HZ / LOW_HZ) ** (i / BANDS);

export function toBands(bins: Uint8Array, sampleRate: number): Uint8Array {
  const at = (hz: number) =>
    Math.min(bins.length - 1, Math.floor((hz * bins.length * 2) / sampleRate));
  return Uint8Array.from({ length: BANDS }, (_, i) =>
    Math.max(...bins.subarray(at(edge(i)), at(edge(i + 1)) + 1))
  );
}

const TILT = (3 * Math.log2(HIGH_HZ / LOW_HZ) * BYTES_PER_DB) / BANDS;
const RANGE = 42 * BYTES_PER_DB;
const RISE_S = 0.035;
const FALL_PER_S = 1.5;

export class Levels {
  readonly bars = new Float32Array(BANDS);
  private peak = RANGE;

  step(raw: Uint8Array | null, dt: number): boolean {
    const level = (i: number) => (raw ? raw[i] + (raw[i] && TILT * i) : 0);
    let top = RANGE;
    for (let i = 0; i < BANDS; i++) top = Math.max(top, level(i));
    this.peak = Math.max(top, this.peak - 6 * BYTES_PER_DB * dt);
    let moving = false;
    for (let i = 0; i < BANDS; i++) {
      const want = Math.max(0, 1 - (this.peak - level(i)) / RANGE) ** 2;
      const now = this.bars[i];
      this.bars[i] =
        want > now
          ? now + (want - now) * (1 - Math.exp(-dt / RISE_S))
          : Math.max(want, now - FALL_PER_S * dt);
      moving ||= this.bars[i] > 0.001;
    }
    return moving;
  }
}
