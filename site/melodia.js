// Melodia ze strony: NUTY mówią, w której ósemce frazy gra który z pięciu dźwięków.
export const KROK = 60 / 96 / 2; // ósemka w sekundach
export const KROKOW = 128; // 16 taktów, czyli 40 s
export const NUTY = [
  [0, 3],
  [3, 4],
  [6, 3],
  [8, 2],
  [10, 1],
  [12, 2],
  [14, 3],
  [16, 4],
  [19, 3],
  [22, 1],
  [24, 2],
  [26, 1],
  [28, 0],
];
const DZWIEKI = [293.66, 349.23, 392, 440, 523.25];
const AKORDY = [
  [146.83, 220, 261.63, 329.63],
  [116.54, 220, 293.66, 349.23],
  [87.31, 220, 261.63, 329.63],
  [130.81, 196, 220, 329.63],
  [98, 233.08, 293.66, 349.23],
  [146.83, 220, 261.63, 349.23],
  [116.54, 220, 293.66, 349.23],
  [130.81, 196, 261.63, 329.63],
];
const TAKTY = [0, 1, 2, 3, 0, 1, 2, 3, 4, 5, 6, 7, 1, 3, 0, 2];

let szum;
function ton(ctx, cel, t, hz, typ, glosno, atak, trwa, filtr) {
  const o = ctx.createOscillator(),
    g = ctx.createGain();
  o.type = typ;
  o.frequency.value = hz;
  g.gain.setValueAtTime(0.0001, t);
  g.gain.exponentialRampToValueAtTime(glosno, t + atak);
  g.gain.exponentialRampToValueAtTime(0.0001, t + trwa);
  let w = o;
  if (filtr) {
    const f = ctx.createBiquadFilter();
    f.frequency.value = filtr;
    w = o.connect(f);
  }
  w.connect(g).connect(cel);
  o.start(t);
  o.stop(t + trwa + 0.02);
  return o;
}
function szmer(ctx, cel, t, hz, glosno, trwa) {
  if (szum?.sampleRate !== ctx.sampleRate) {
    szum = ctx.createBuffer(1, ctx.sampleRate / 2, ctx.sampleRate);
    const d = szum.getChannelData(0);
    for (let i = 0; i < d.length; i++) d[i] = Math.random() * 2 - 1;
  }
  const z = ctx.createBufferSource(),
    f = ctx.createBiquadFilter(),
    g = ctx.createGain();
  z.buffer = szum;
  f.type = 'highpass';
  f.frequency.value = hz;
  g.gain.setValueAtTime(glosno, t);
  g.gain.exponentialRampToValueAtTime(0.0001, t + trwa);
  z.connect(f).connect(g).connect(cel);
  z.start(t, Math.random() * 0.2, trwa + 0.05);
}

/** Echo i sufit głośności; zwraca wejście, do którego grają wszystkie instrumenty. */
export function tor(ctx, cel) {
  const we = ctx.createGain(),
    echo = ctx.createDelay(1),
    ile = ctx.createGain(),
    wraca = ctx.createGain(),
    ciemniej = ctx.createBiquadFilter();
  const sufit = ctx.createDynamicsCompressor();
  echo.delayTime.value = KROK * 3;
  ile.gain.value = 0.22;
  wraca.gain.value = 0.38;
  ciemniej.frequency.value = 2200;
  sufit.threshold.value = -10;
  sufit.ratio.value = 12;
  sufit.attack.value = 0.004;
  sufit.release.value = 0.16;
  we.connect(sufit);
  we.connect(ile).connect(echo).connect(ciemniej).connect(sufit);
  ciemniej.connect(wraca).connect(echo);
  sufit.connect(cel);
  return we;
}

/** Planuje wszystkie dźwięki jednej ósemki; zwraca numer nuty, która właśnie zabrzmiała, albo -1. */
export function krok(ctx, cel, i, t) {
  const takt = i >> 3,
    w = i & 7,
    czesc = takt >> 2,
    a = AKORDY[TAKTY[takt]];
  if (i % 2) t += 0.028;
  if (!w)
    for (const hz of a.slice(1))
      for (const d of [-1.2, 1.2])
        ton(ctx, cel, t, hz + d, 'sawtooth', 0.02, 0.35, 2.9, [700, 1100, 1700, 800][czesc]);
  if (czesc && (w === 0 || w === 3 || w === 6))
    ton(
      ctx,
      cel,
      t,
      a[0] / (a[0] > 120 ? 2 : 1),
      'triangle',
      w ? 0.16 : 0.24,
      0.012,
      w === 3 ? 0.5 : 0.62,
      420
    );
  if (czesc === 1 || czesc === 2) {
    if (w === 0 || w === 4 || (czesc === 2 && w === 7))
      ton(ctx, cel, t, 105, 'sine', 0.34, 0.004, 0.26).frequency.exponentialRampToValueAtTime(
        44,
        t + 0.11
      );
    szmer(ctx, cel, t, 7500, w % 2 ? 0.05 : 0.025, 0.05);
    if (czesc === 2 && (w === 2 || w === 6)) szmer(ctx, cel, t, 1700, 0.09, 0.13);
  }
  const p = NUTY.findIndex(([s]) => s === i % 32);
  if (p < 0) return -1;
  const hz = DZWIEKI[NUTY[p][1]];
  ton(ctx, cel, t, hz, 'sine', 0.2, 0.006, 1.1);
  ton(ctx, cel, t, hz * 4, 'sine', 0.035, 0.003, 0.22);
  ton(ctx, cel, t, hz * 2, 'triangle', czesc === 2 ? 0.06 : 0.025, 0.006, 0.5);
  return p;
}
