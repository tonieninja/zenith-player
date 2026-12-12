import { MAX_DB, MIN_DB, toBands } from './spectrum';
import {
  EQ_FREQS,
  EQ_Q,
  type PeqBand,
  type NormLevel,
  type PeqProfile,
} from '../plugins/equalizer';

export { EQ_FREQS };

const NORM_BLOCKS = 30;
// cel, największe ściszenie i podbicie w dB, jak NormLevel w dsp.rs
const NORM: Record<NormLevel, [number, number, number]> = {
  quiet: [-21, -15, 0],
  normal: [-16, -10, 0],
  loud: [-12, -10, 9],
};

export function normGainDb(sum: number, n: number, level: NormLevel = 'normal'): number | null {
  if (n < 5) return null;
  const mean = 10 * Math.log10(sum / n);
  const [target, cut, boost] = NORM[level];
  // ciche intro nie może podbić całego utworu, więc pełne podbicie czeka na pełny pomiar
  const most = (boost * Math.min(n, NORM_BLOCKS)) / NORM_BLOCKS;
  return Math.max(cut, Math.min(most, target - mean));
}

// BiquadFilterNode pomija dobroć półek, więc profil liczy te same współczynniki co dsp.rs
function profileFilter(ctx: BaseAudioContext, { kind, freq, gain, q }: PeqBand): AudioNode {
  const a = 10 ** (gain / 40);
  const w = (2 * Math.PI * freq) / ctx.sampleRate;
  const c = Math.cos(w);
  const al = Math.sin(w) / (2 * q);
  if (kind === 'peak')
    return ctx.createIIRFilter([1 + al * a, -2 * c, 1 - al * a], [1 + al / a, -2 * c, 1 - al / a]);
  const s = kind === 'lowShelf' ? 1 : -1;
  const k = 2 * Math.sqrt(a) * al;
  const up = a + 1 - s * (a - 1) * c;
  const down = a + 1 + s * (a - 1) * c;
  return ctx.createIIRFilter(
    [a * (up + k), 2 * s * a * (a - 1 - s * (a + 1) * c), a * (up - k)],
    [down + k, -2 * s * (a - 1 + s * (a + 1) * c), down - k]
  );
}

// ten sam tor co w Ruście: profil słuchawek, pasma, półka basowa, odcięcie poniżej 22 Hz, limiter
export function fxChain(ctx: BaseAudioContext) {
  const input = ctx.createGain();
  const filter = (type: BiquadFilterType, hz: number, q: number) => {
    const b = ctx.createBiquadFilter();
    b.type = type;
    b.frequency.value = hz;
    b.Q.value = q;
    b.gain.value = 0;
    return b;
  };
  const bands = EQ_FREQS.map((f) => filter('peaking', f, EQ_Q));
  const bass = filter('lowshelf', 90, 0);
  // dla highpass przeglądarka liczy Q w decybelach: -3,01 dB to 0,707, czyli brak podbicia
  const hp = filter('highpass', 22, 20 * Math.log10(Math.SQRT1_2));
  const lim = ctx.createDynamicsCompressor();
  lim.threshold.value = -1.5;
  lim.knee.value = 0;
  lim.ratio.value = 20;
  lim.attack.value = 0.003;
  lim.release.value = 0.15;
  // kompresor sam podgłaśnia całość o 0,6 tego, co ścina przy pełnej skali; tu to wraca
  const output = ctx.createGain();
  output.gain.value = 10 ** ((-0.6 * (1.5 - 1.5 / 20)) / 20);
  const link = (nodes: AudioNode[]) => nodes.reduce((from, to) => from.connect(to));
  link([input, ...bands, bass, hp, lim, output]);
  let profile: AudioNode[] = [];
  let sent = 'null';
  return {
    input,
    output,
    set(gains: number[], bassDb: number, at: number) {
      bands.forEach((f, i) => f.gain.setTargetAtTime(gains[i] ?? 0, at, 0.05));
      bass.gain.setTargetAtTime(bassDb, at, 0.05);
    },
    setPeq(p: PeqProfile | null) {
      const key = JSON.stringify(p);
      if (key === sent) return;
      sent = key;
      [input, ...profile].forEach((n) => n.disconnect());
      profile = (p?.bands ?? [])
        .filter((b) => b.freq < ctx.sampleRate * 0.47)
        .map((b) => profileFilter(ctx, b));
      input.gain.value = 10 ** ((p?.preamp ?? 0) / 20);
      link([input, ...profile, bands[0]]);
    },
  };
}

type Deck = {
  el: HTMLAudioElement;
  src: MediaElementAudioSourceNode;
  gain: GainNode;
  an: AnalyserNode;
  sum: number;
  n: number;
  timer: number;
};

export class WebFx {
  private ctx: AudioContext | null = null;
  private decks: Deck[] = [];
  private chain: ReturnType<typeof fxChain> | null = null;
  private bassDb = 0;
  private peq: PeqProfile | null = null;
  private bands: number[] = EQ_FREQS.map(() => 0);
  private norm: NormLevel | null = null;
  private buf = new Float32Array(2048);
  private waiting = false;
  private sleepTimer = 0;

  constructor(
    private readonly els: HTMLAudioElement[],
    private readonly reloadActive: () => void
  ) {}

  get active() {
    return this.ctx !== null;
  }

  get state(): string {
    return this.ctx ? this.ctx.state : this.waiting ? 'waiting-for-gesture' : 'off';
  }

  configure(
    bands: number[] | null,
    norm: NormLevel | null,
    bass = 0,
    peq: PeqProfile | null = null
  ) {
    this.bands = bands ? bands.slice(0, EQ_FREQS.length) : EQ_FREQS.map(() => 0);
    this.norm = norm;
    this.bassDb = bass;
    this.peq = peq;
    const wanted =
      Boolean(bands && bands.some((b) => b !== 0)) || bass > 0 || norm !== null || peq !== null;
    if (!this.ctx && wanted) this.build();
    this.apply();
  }

  private build() {
    const activated =
      typeof navigator !== 'undefined' &&
      (navigator as Navigator & { userActivation?: { hasBeenActive: boolean } }).userActivation
        ?.hasBeenActive;
    if (activated === false) {
      if (this.waiting) return;
      this.waiting = true;
      const go = () => {
        window.removeEventListener('pointerdown', go, true);
        window.removeEventListener('keydown', go, true);
        this.waiting = false;
        this.build();
        this.apply();
      };
      window.addEventListener('pointerdown', go, true);
      window.addEventListener('keydown', go, true);
      return;
    }
    let ctx: AudioContext;
    try {
      ctx = new AudioContext({ latencyHint: 'playback' });
    } catch {
      return;
    }
    this.ctx = ctx;
    const chain = fxChain(ctx);
    this.chain = chain;
    chain.output.connect(ctx.destination);
    this.els.forEach((el) => {
      el.crossOrigin = 'anonymous';
      const src = ctx.createMediaElementSource(el);
      const gain = ctx.createGain();
      const an = ctx.createAnalyser();
      an.fftSize = 2048;
      an.minDecibels = MIN_DB;
      an.maxDecibels = MAX_DB;
      an.smoothingTimeConstant = 0;
      src.connect(gain);
      src.connect(an);
      gain.connect(chain.input);
      this.decks.push({ el, src, gain, an, sum: 0, n: 0, timer: 0 });
    });
    this.reloadActive();
    const resume = () => {
      if (ctx.state !== 'running') void ctx.resume();
    };
    resume();
    const nap = () => {
      window.clearTimeout(this.sleepTimer);
      this.sleepTimer = window.setTimeout(() => {
        if (ctx.state === 'running' && this.els.every((el) => el.paused)) void ctx.suspend();
      }, 4000);
    };
    this.els.forEach((el) => {
      el.addEventListener('play', resume);
      el.addEventListener('play', () => this.apply());
      el.addEventListener('pause', nap);
      el.addEventListener('ended', nap);
      el.addEventListener('emptied', nap);
    });
  }

  private apply() {
    if (!this.ctx) return;
    const t = this.ctx.currentTime;
    this.chain?.set(this.bands, this.bassDb, t);
    this.chain?.setPeq(this.peq);
    for (const d of this.decks) {
      if (!this.norm) {
        this.stopMeasure(d);
        d.gain.gain.setTargetAtTime(1, t, 0.3);
      } else {
        this.setNormGain(d, 0.3);
        if (!d.timer && d.n < NORM_BLOCKS && !d.el.paused) this.startMeasure(d);
      }
    }
  }

  /** Widmo grającego utworu; bez korektora i normalizacji toru audio jeszcze nie ma, więc powstaje tutaj. */
  spectrum(): Uint8Array | null {
    if (!this.ctx) {
      this.build();
      this.apply();
    }
    const d = this.decks.find((x) => !x.el.paused);
    if (!d || !this.ctx) return null;
    const bins = new Uint8Array(d.an.frequencyBinCount);
    d.an.getByteFrequencyData(bins);
    return toBands(bins, this.ctx.sampleRate);
  }

  trackChanged(el: HTMLAudioElement) {
    const d = this.decks.find((x) => x.el === el);
    if (!d || !this.ctx) return;
    this.stopMeasure(d);
    d.sum = 0;
    d.n = 0;
    d.gain.gain.cancelScheduledValues(this.ctx.currentTime);
    d.gain.gain.value = 1;
    if (this.norm) this.startMeasure(d);
  }

  private startMeasure(d: Deck) {
    if (d.timer) return;
    d.timer = window.setInterval(() => this.measure(d), 400);
  }

  private stopMeasure(d: Deck) {
    if (d.timer) clearInterval(d.timer);
    d.timer = 0;
  }

  private measure(d: Deck) {
    // na pauzie licznik stoi; zdarzenie play wznawia pomiar przez apply()
    if (!this.ctx || !this.norm || d.el.paused) return this.stopMeasure(d);
    // 0,008 to 0,2 na suwaku po krzywej v³
    if (d.el.readyState < 3 || d.el.muted || d.el.volume < 0.008) return;
    d.an.getFloatTimeDomainData(this.buf);
    let p = 0;
    for (let i = 0; i < this.buf.length; i += 1) p += this.buf[i] * this.buf[i];
    p /= this.buf.length * d.el.volume * d.el.volume;
    const db = 10 * Math.log10(p || 1e-12);
    if (db < -50) return;
    d.sum += p;
    d.n += 1;
    this.setNormGain(d, 0.4);
    if (d.n >= NORM_BLOCKS) this.stopMeasure(d);
  }

  private setNormGain(d: Deck, seconds: number) {
    const g = this.norm && normGainDb(d.sum, d.n, this.norm);
    if (!this.ctx || g === null) return;
    d.gain.gain.setTargetAtTime(10 ** (g / 20), this.ctx.currentTime, seconds);
  }
}
