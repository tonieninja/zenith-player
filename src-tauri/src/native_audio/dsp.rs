use std::f64::consts::PI;
use symphonia::core::audio::Channels;

pub const EQ_FREQS: [f64; 15] = [
    25.0, 40.0, 63.0, 100.0, 160.0, 250.0, 400.0, 630.0, 1000.0, 1600.0, 2500.0, 4000.0, 6300.0,
    10000.0, 16000.0,
];
pub const EQ_Q: f64 = 1.4;
pub const BASS_HZ: f64 = 90.0;
// S=1, najstromsza półka bez przerzutu, więc bas rośnie bez dudnienia
const SHELF_Q: f64 = 0.707;
// poniżej 22 Hz nikt nie słyszy, a te częstotliwości zjadają zapas przed limiterem
const HPF_HZ: f64 = 22.0;
const STAGES: usize = EQ_FREQS.len() + 1;
const GLIDE_FRAMES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

const UNITY: Coefs = Coefs {
    b0: 1.0,
    b1: 0.0,
    b2: 0.0,
    a1: 0.0,
    a2: 0.0,
};

fn biquad(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Coefs {
    Coefs {
        b0: b0 / a0,
        b1: b1 / a0,
        b2: b2 / a0,
        a1: a1 / a0,
        a2: a2 / a0,
    }
}

pub fn peaking(freq: f64, q: f64, gain_db: f64, sr: f64) -> Coefs {
    if gain_db.abs() < 0.01 || freq >= sr * 0.47 {
        return UNITY;
    }
    let a = 10f64.powf(gain_db / 40.0);
    let (s, c) = (2.0 * PI * freq / sr).sin_cos();
    let al = s / (2.0 * q);
    biquad(
        1.0 + al * a,
        -2.0 * c,
        1.0 - al * a,
        1.0 + al / a,
        -2.0 * c,
        1.0 - al / a,
    )
}

pub fn low_shelf(freq: f64, q: f64, gain_db: f64, sr: f64) -> Coefs {
    if gain_db.abs() < 0.01 {
        return UNITY;
    }
    let a = 10f64.powf(gain_db / 40.0);
    let (s, c) = (2.0 * PI * freq / sr).sin_cos();
    let k = 2.0 * a.sqrt() * s / (2.0 * q);
    biquad(
        a * ((a + 1.0) - (a - 1.0) * c + k),
        2.0 * a * ((a - 1.0) - (a + 1.0) * c),
        a * ((a + 1.0) - (a - 1.0) * c - k),
        (a + 1.0) + (a - 1.0) * c + k,
        -2.0 * ((a - 1.0) + (a + 1.0) * c),
        (a + 1.0) + (a - 1.0) * c - k,
    )
}

pub fn high_shelf(freq: f64, q: f64, gain_db: f64, sr: f64) -> Coefs {
    if gain_db.abs() < 0.01 || freq >= sr * 0.47 {
        return UNITY;
    }
    let a = 10f64.powf(gain_db / 40.0);
    let (s, c) = (2.0 * PI * freq / sr).sin_cos();
    let k = 2.0 * a.sqrt() * s / (2.0 * q);
    biquad(
        a * ((a + 1.0) + (a - 1.0) * c + k),
        -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
        a * ((a + 1.0) + (a - 1.0) * c - k),
        (a + 1.0) - (a - 1.0) * c + k,
        2.0 * ((a - 1.0) - (a + 1.0) * c),
        (a + 1.0) - (a - 1.0) * c - k,
    )
}

pub fn high_pass(freq: f64, q: f64, sr: f64) -> Coefs {
    let (s, c) = (2.0 * PI * freq / sr).sin_cos();
    let al = s / (2.0 * q);
    biquad(
        (1.0 + c) / 2.0,
        -(1.0 + c),
        (1.0 + c) / 2.0,
        1.0 + al,
        -2.0 * c,
        1.0 - al,
    )
}

fn stage(k: usize, gain_db: f64, sr: f64) -> Coefs {
    if k < EQ_FREQS.len() {
        peaking(EQ_FREQS[k], EQ_Q, gain_db, sr)
    } else {
        low_shelf(BASS_HZ, SHELF_Q, gain_db, sr)
    }
}

// filtry żyją cały czas, a wzmocnienia dojeżdżają do celu w ~30 ms, więc suwak nie trzeszczy
#[derive(Clone)]
pub struct Eq {
    sr: f64,
    target: [f64; STAGES],
    cur: [f64; STAGES],
    coefs: [Coefs; STAGES],
    hp: Coefs,
    z: [[[f64; 4]; 2]; STAGES + 1],
    tick: usize,
}

impl Eq {
    pub fn new(bands: &[f64], sr: f64) -> Self {
        let mut eq = Eq {
            sr,
            target: [0.0; STAGES],
            cur: [0.0; STAGES],
            coefs: [UNITY; STAGES],
            hp: high_pass(HPF_HZ, SHELF_Q, sr),
            z: [[[0.0; 4]; 2]; STAGES + 1],
            tick: 0,
        };
        eq.set(bands, 0.0);
        eq.cur = eq.target;
        for k in 0..STAGES {
            eq.coefs[k] = stage(k, eq.cur[k], sr);
        }
        eq
    }

    pub fn set(&mut self, bands: &[f64], bass: f64) {
        for (k, t) in self.target.iter_mut().take(EQ_FREQS.len()).enumerate() {
            *t = bands.get(k).copied().unwrap_or(0.0).clamp(-24.0, 12.0);
        }
        self.target[STAGES - 1] = bass.clamp(0.0, 12.0);
    }

    pub fn is_flat(&self) -> bool {
        self.target.iter().chain(&self.cur).all(|g| g.abs() < 0.01)
    }

    fn glide(&mut self) {
        let k = 1.0 - (-(GLIDE_FRAMES as f64) / (0.03 * self.sr)).exp();
        for i in 0..STAGES {
            let d = self.target[i] - self.cur[i];
            if d == 0.0 {
                continue;
            }
            self.cur[i] = if d.abs() < 0.01 {
                self.target[i]
            } else {
                self.cur[i] + d * k
            };
            self.coefs[i] = stage(i, self.cur[i], self.sr);
        }
    }

    pub fn process(&mut self, stereo: &mut [f32]) {
        if self.is_flat() {
            self.z = [[[0.0; 4]; 2]; STAGES + 1];
            return;
        }
        for fr in stereo.as_chunks_mut::<2>().0 {
            if self.tick == 0 {
                self.glide();
            }
            self.tick = (self.tick + 1) % GLIDE_FRAMES;
            for (ch, v) in fr.iter_mut().enumerate() {
                let mut x = *v as f64;
                for (c, z) in std::iter::once(&self.hp)
                    .chain(self.coefs.iter())
                    .zip(self.z.iter_mut())
                {
                    let s = &mut z[ch];
                    let y = c.b0 * x + c.b1 * s[0] + c.b2 * s[1] - c.a1 * s[2] - c.a2 * s[3];
                    s[1] = s[0];
                    s[0] = x;
                    s[3] = s[2];
                    s[2] = if y.abs() < 1e-30 { 0.0 } else { y };
                    x = y;
                }
                *v = x as f32;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PeqKind {
    Peak,
    LowShelf,
    HighShelf,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PeqBand {
    pub kind: PeqKind,
    pub freq: f64,
    pub gain: f64,
    pub q: f64,
}

pub const PEQ_MAX: usize = 20;

impl PeqBand {
    /// Wartości z pliku albo z okna przycinamy do tego, co filtr zniesie bez niestabilności.
    pub fn clamped(self) -> Self {
        PeqBand {
            kind: self.kind,
            freq: if self.freq.is_finite() {
                self.freq.clamp(10.0, 22_000.0)
            } else {
                1000.0
            },
            gain: if self.gain.is_finite() {
                self.gain.clamp(-30.0, 30.0)
            } else {
                0.0
            },
            q: if self.q.is_finite() {
                self.q.clamp(0.1, 20.0)
            } else {
                0.707
            },
        }
    }

    fn coefs(&self, sr: f64) -> Coefs {
        match self.kind {
            PeqKind::Peak => peaking(self.freq, self.q, self.gain, sr),
            PeqKind::LowShelf => low_shelf(self.freq, self.q, self.gain, sr),
            PeqKind::HighShelf => high_shelf(self.freq, self.q, self.gain, sr),
        }
    }
}

/// Profil słuchawek (AutoEq, EqualizerAPO): przedwzmocnienie i filtry przed korektorem graficznym.
// tablice zamiast Vec: profil zmienia się w wątku audio, a tam alokacja potrafi trwać dłużej niż bufor
pub struct Peq {
    sr: f64,
    gain: f64,
    n: usize,
    coefs: [Coefs; PEQ_MAX],
    z: [[[f64; 4]; 2]; PEQ_MAX],
}

impl Peq {
    pub fn new(sr: f64) -> Self {
        Peq {
            sr,
            gain: 1.0,
            n: 0,
            coefs: [UNITY; PEQ_MAX],
            z: [[[0.0; 4]; 2]; PEQ_MAX],
        }
    }

    // shortcut: profil przełącza się bez płynnego przejścia (możliwy krótki trzask), wystarczy przy rzadkiej zmianie
    pub fn set(&mut self, bands: &[PeqBand], preamp_db: f64) {
        self.n = bands.len().min(PEQ_MAX);
        for (c, b) in self.coefs.iter_mut().zip(bands) {
            *c = b.clamped().coefs(self.sr);
        }
        self.z = [[[0.0; 4]; 2]; PEQ_MAX];
        self.gain = 10f64.powf(preamp_db.clamp(-30.0, 10.0) / 20.0);
    }

    pub fn is_flat(&self) -> bool {
        self.n == 0 && self.gain == 1.0
    }

    pub fn process(&mut self, stereo: &mut [f32]) {
        if self.is_flat() {
            return;
        }
        for fr in stereo.as_chunks_mut::<2>().0 {
            for (ch, v) in fr.iter_mut().enumerate() {
                let mut x = *v as f64 * self.gain;
                for (c, z) in self.coefs[..self.n].iter().zip(self.z.iter_mut()) {
                    let s = &mut z[ch];
                    let y = c.b0 * x + c.b1 * s[0] + c.b2 * s[1] - c.a1 * s[2] - c.a2 * s[3];
                    s[1] = s[0];
                    s[0] = x;
                    s[3] = s[2];
                    s[2] = if y.abs() < 1e-30 { 0.0 } else { y };
                    x = y;
                }
                *v = x as f32;
            }
        }
    }
}

/// Plik EqualizerAPO, w jakim AutoEq podaje profile: „Preamp: -6 dB” i „Filter 1: ON PK Fc 105 Hz Gain 5.5 dB Q 0.70”.
pub fn parse_equalizer_apo(text: &str) -> Result<(f64, Vec<PeqBand>), String> {
    let num = |words: &[&str], key: &str| -> Option<f64> {
        let i = words.iter().position(|w| w.eq_ignore_ascii_case(key))?;
        words.get(i + 1)?.parse().ok()
    };
    let mut preamp: f64 = 0.0;
    let mut bands = Vec::new();
    for line in text.lines().map(str::trim) {
        let words: Vec<&str> = line.split_whitespace().collect();
        if let Some(rest) = line.strip_prefix("Preamp:") {
            preamp = rest
                .trim()
                .trim_end_matches("dB")
                .trim()
                .parse()
                .map_err(|_| "bad preamp")?;
            continue;
        }
        if !line.starts_with("Filter") || !words.contains(&"ON") {
            continue;
        }
        let kind = if words.contains(&"PK") || words.contains(&"PEQ") {
            PeqKind::Peak
        } else if words.contains(&"LSC") || words.contains(&"LS") {
            PeqKind::LowShelf
        } else if words.contains(&"HSC") || words.contains(&"HS") {
            PeqKind::HighShelf
        } else {
            continue;
        };
        let (Some(freq), Some(gain)) = (num(&words, "Fc"), num(&words, "Gain")) else {
            continue;
        };
        let q = num(&words, "Q").unwrap_or(0.707);
        bands.push(
            PeqBand {
                kind,
                freq,
                gain,
                q,
            }
            .clamped(),
        );
    }
    if bands.is_empty() {
        return Err("no filters".into());
    }
    if bands.len() > PEQ_MAX {
        return Err(format!("more than {PEQ_MAX} filters"));
    }
    Ok((preamp.clamp(-30.0, 10.0), bands))
}

// -0.5 dBFS zostawia miejsce na szczyty między próbkami po przetworniku
pub const LIMIT_CEIL: f32 = 0.944;

// zamiast przyciszać cały miks o największe podbicie EQ, ścinamy tylko szczyty;
// 5 ms wyprzedzenia i 150 ms powrotu, żeby nie modulować pojedynczych okresów basu
pub struct Limiter {
    sr: u32,
    delay: Vec<[f32; 2]>,
    // minimum okna w kolejce rosnących wartości: O(1) na ramkę zamiast skanu 240 wpisów przy głośnym materiale
    win: std::collections::VecDeque<(u64, f32)>,
    t: u64,
    held: Vec<f32>,
    sum: f64,
    i: usize,
    j: usize,
    gain: f32,
    rel: f32,
}

impl Limiter {
    pub fn new(sr: u32) -> Self {
        let n = (sr as usize / 200).max(8);
        Limiter {
            sr,
            delay: vec![[0.0; 2]; n - 1],
            win: std::collections::VecDeque::with_capacity(n + 1),
            t: 0,
            held: vec![1.0; n],
            sum: n as f64,
            i: 0,
            j: 0,
            gain: 1.0,
            rel: 1.0 - (-1.0 / (0.15 * sr as f32)).exp(),
        }
    }

    pub fn reset(&mut self) {
        *self = Limiter::new(self.sr);
    }

    pub fn process(&mut self, stereo: &mut [f32]) {
        let n = self.held.len();
        for fr in stereo.as_chunks_mut::<2>().0 {
            let peak = fr[0].abs().max(fr[1].abs());
            let want = if peak > LIMIT_CEIL {
                LIMIT_CEIL / peak
            } else {
                1.0
            };
            while self.win.back().is_some_and(|&(_, v)| v >= want) {
                self.win.pop_back();
            }
            self.win.push_back((self.t, want));
            while self
                .win
                .front()
                .is_some_and(|&(at, _)| at + n as u64 <= self.t)
            {
                self.win.pop_front();
            }
            self.t += 1;
            let h = self.win.front().map_or(1.0, |&(_, v)| v);
            self.sum += h as f64 - self.held[self.i] as f64;
            self.held[self.i] = h;
            self.i = (self.i + 1) % n;
            let smooth = (self.sum / n as f64) as f32;
            self.gain = if smooth < self.gain {
                smooth
            } else {
                self.gain + (smooth - self.gain) * self.rel
            };
            let out = std::mem::replace(&mut self.delay[self.j], [fr[0], fr[1]]);
            self.j = (self.j + 1) % self.delay.len();
            fr[0] = out[0] * self.gain;
            fr[1] = out[1] * self.gain;
        }
    }
}

const TAPS: usize = 32;
const PHASES: usize = 256;

pub struct Resampler {
    step: f64,
    table: Vec<f32>,
    buf: Vec<f32>,
    pos: f64,
}

fn bessel_i0(x: f64) -> f64 {
    let mut s = 1.0;
    let mut t = 1.0;
    for k in 1..30 {
        t *= (x / (2.0 * k as f64)).powi(2);
        s += t;
    }
    s
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Option<Self> {
        if from == to || from == 0 || to == 0 {
            return None;
        }
        let ratio = to as f64 / from as f64;
        let cutoff = ratio.min(1.0) * 0.93;
        let beta = 8.0;
        let half = (TAPS / 2) as f64;
        let mut table = vec![0f32; (PHASES + 1) * TAPS];
        for p in 0..=PHASES {
            let frac = p as f64 / PHASES as f64;
            let mut sum = 0.0;
            let row: Vec<f64> = (0..TAPS)
                .map(|k| {
                    let x = k as f64 - (half - 1.0) - frac;
                    let sinc = if x.abs() < 1e-9 {
                        1.0
                    } else {
                        (PI * x * cutoff).sin() / (PI * x)
                    };
                    let r = x / half;
                    let w = if r.abs() >= 1.0 {
                        0.0
                    } else {
                        bessel_i0(beta * (1.0 - r * r).sqrt()) / bessel_i0(beta)
                    };
                    let v = sinc * w;
                    sum += v;
                    v
                })
                .collect();
            for (k, v) in row.into_iter().enumerate() {
                table[p * TAPS + k] = (v / sum) as f32;
            }
        }
        Some(Resampler {
            step: from as f64 / to as f64,
            table,
            buf: vec![0.0; TAPS * 2],
            pos: (TAPS / 2 - 1) as f64,
        })
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.buf.extend_from_slice(input);
        let frames = self.buf.len() / 2;
        while (self.pos as usize) + TAPS / 2 + 1 < frames {
            let ip = self.pos.floor();
            let frac = (self.pos - ip) * PHASES as f64;
            let p0 = frac.floor() as usize;
            let t = (frac - p0 as f64) as f32;
            let start = ip as usize + 1 - TAPS / 2;
            let r0 = &self.table[p0 * TAPS..p0 * TAPS + TAPS];
            let r1 = &self.table[(p0 + 1) * TAPS..(p0 + 1) * TAPS + TAPS];
            let (mut l, mut r) = (0f32, 0f32);
            for k in 0..TAPS {
                let w = r0[k] + (r1[k] - r0[k]) * t;
                let i = (start + k) * 2;
                l += self.buf[i] * w;
                r += self.buf[i + 1] * w;
            }
            out.push(l);
            out.push(r);
            self.pos += self.step;
        }
        let keep_from = (self.pos as usize).saturating_sub(TAPS);
        if keep_from > 0 {
            self.buf.drain(..keep_from * 2);
            self.pos -= keep_from as f64;
        }
    }
}

pub struct Wsola {
    rate: f64,
    ov: usize,
    delta: usize,
    buf: Vec<f32>,
    nominal: f64,
    prev: Vec<f32>,
    natural: usize,
    started: bool,
}

impl Wsola {
    pub fn new(rate: f64, sr: u32) -> Self {
        let ov = (sr as usize * 20 / 1000).max(64);
        Wsola {
            rate,
            ov,
            delta: (sr as usize * 10 / 1000).max(16),
            buf: Vec::new(),
            nominal: 0.0,
            prev: vec![0.0; ov * 2],
            natural: 0,
            started: false,
        }
    }

    fn best(&self, target: usize) -> usize {
        let ov = self.ov;
        let lo = target.saturating_sub(self.delta);
        let hi = target + self.delta;
        let nat = self.natural;
        let score = |k: usize, stride: usize| -> f32 {
            let mut s = 0f32;
            let mut e = 1e-9f32;
            let mut i = 0;
            while i < ov {
                let a = self.buf[(k + i) * 2] + self.buf[(k + i) * 2 + 1];
                let b = self.buf[(nat + i) * 2] + self.buf[(nat + i) * 2 + 1];
                s += a * b;
                e += a * a;
                i += stride;
            }
            s / e.sqrt()
        };
        let mut best = target;
        let mut bs = f32::MIN;
        let mut k = lo;
        while k <= hi {
            let v = score(k, 4);
            if v > bs {
                bs = v;
                best = k;
            }
            k += 4;
        }
        let (a, b) = (best.saturating_sub(3).max(lo), (best + 3).min(hi));
        for k in a..=b {
            let v = score(k, 1);
            if v > bs {
                bs = v;
                best = k;
            }
        }
        best
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.buf.extend_from_slice(input);
        let ov = self.ov;
        loop {
            let frames = self.buf.len() / 2;
            let target = self.nominal.round() as usize;
            if target + self.delta + 2 * ov >= frames || self.natural + ov >= frames {
                break;
            }
            let k = if self.started {
                self.best(target)
            } else {
                target
            };
            for i in 0..ov {
                let w = 0.5 - 0.5 * (PI as f32 * i as f32 / ov as f32).cos();
                for ch in 0..2 {
                    let p = if self.started {
                        self.prev[i * 2 + ch]
                    } else {
                        0.0
                    };
                    let n = self.buf[(k + i) * 2 + ch];
                    out.push(if self.started {
                        p * (1.0 - w) + n * w
                    } else {
                        n
                    });
                }
            }
            self.prev
                .copy_from_slice(&self.buf[(k + ov) * 2..(k + 2 * ov) * 2]);
            self.started = true;
            self.natural = k + ov;
            self.nominal += ov as f64 * self.rate;
            let drop = self
                .natural
                .min(self.nominal.floor() as usize)
                .saturating_sub(self.delta + 1);
            if drop > 0 {
                self.buf.drain(..drop * 2);
                self.natural -= drop;
                self.nominal -= drop as f64;
            }
        }
    }
}

pub struct Loudness {
    sum: f64,
    n: usize,
    block: usize,
}

impl Loudness {
    pub fn new(sr: u32) -> Self {
        Loudness {
            sum: 0.0,
            n: 0,
            block: (sr as usize * 2 / 5).max(1),
        }
    }

    pub fn feed(&mut self, stereo: &[f32]) -> Vec<f64> {
        let mut out = Vec::new();
        for fr in stereo.as_chunks::<2>().0 {
            self.sum += (fr[0] as f64).powi(2) + (fr[1] as f64).powi(2);
            self.n += 1;
            if self.n >= self.block {
                let p = self.sum / (2 * self.n) as f64;
                out.push(10.0 * p.max(1e-12).log10());
                self.sum = 0.0;
                self.n = 0;
            }
        }
        out
    }
}

pub const NORM_BLOCKS: u32 = 30;

/// Poziom, do którego wyrównujemy utwory: docelowe dB, największe ściszenie i podbicie.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NormLevel {
    Quiet,
    #[default]
    Normal,
    /// Podbija też ciche nagrania, a szczyty ponad skalę łapie limiter miksera.
    Loud,
}

impl NormLevel {
    const fn target(self) -> (f64, f64, f64) {
        match self {
            NormLevel::Quiet => (-21.0, -15.0, 0.0),
            NormLevel::Normal => (-16.0, -10.0, 0.0),
            NormLevel::Loud => (-12.0, -10.0, 9.0),
        }
    }

    /// Wzmocnienie startowe z loudnessDb YouTube, liczonego względem -14 LUFS.
    pub fn youtube_pregain(self, loudness_db: f64) -> f64 {
        let (target, cut, boost) = self.target();
        10f64.powf((target + 14.0 - loudness_db).clamp(cut, boost) / 20.0)
    }

    /// Poprawka w dB ze średniej pomiarów; None, gdy jest ich za mało, żeby coś znaczyły.
    pub fn measured(self, sum: f64, n: u32) -> Option<f64> {
        if n < 5 {
            return None;
        }
        let (target, cut, boost) = self.target();
        // ciche intro nie może podbić całego utworu, więc pełne podbicie czeka na pełny pomiar
        let boost = boost * f64::from(n.min(NORM_BLOCKS)) / f64::from(NORM_BLOCKS);
        let mean_db = 10.0 * (sum / f64::from(n)).log10();
        Some((target - mean_db).clamp(cut, boost))
    }
}

pub fn norm_update(sum: &mut f64, n: &mut u32, rms_db: f64, level: NormLevel) -> Option<f64> {
    if !rms_db.is_finite() || rms_db < -50.0 {
        return None;
    }
    *sum += 10f64.powf(rms_db / 10.0);
    *n += 1;
    level.measured(*sum, *n)
}

const NIGHT_BLOCK: usize = 32;
const NIGHT_FROM_DB: f64 = -32.0;
const NIGHT_KNEE_DB: f64 = 10.0;
// 2,5:1; podbicie oddaje tyle, żeby muzyka o zwykłej głośności -16 dB została tam, gdzie była
const NIGHT_SLOPE: f64 = 1.0 - 1.0 / 2.5;
const NIGHT_MAKEUP_DB: f64 = 16.0 * NIGHT_SLOPE;

/// Tryb nocny: cichsze głośne miejsca i głośniejsze ciche, żeby nie sięgać po głośność.
pub struct Night {
    sr: f64,
    power: f64,
    gain: f32,
}

impl Night {
    pub fn new(sr: u32) -> Self {
        Night {
            sr: f64::from(sr),
            power: 1e-12,
            gain: 1.0,
        }
    }

    pub fn process(&mut self, stereo: &mut [f32], on: bool) {
        if !on && (self.gain - 1.0).abs() < 1e-3 {
            self.gain = 1.0;
            return;
        }
        for block in stereo.chunks_mut(NIGHT_BLOCK * 2) {
            let n = block.len() as f64 / 2.0;
            let follow = |seconds: f64| 1.0 - (-n / (seconds * self.sr)).exp();
            let now = block.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / (2.0 * n);
            let k = follow(if now > self.power { 0.01 } else { 0.25 });
            self.power += (now - self.power) * k;
            let want = if on { night_gain(self.power) } else { 1.0 };
            let to = self.gain + (want - self.gain) * follow(0.02) as f32;
            let step = (to - self.gain) / n as f32;
            for fr in block.as_chunks_mut::<2>().0 {
                self.gain += step;
                fr[0] *= self.gain;
                fr[1] *= self.gain;
            }
        }
    }
}

fn night_gain(power: f64) -> f32 {
    let over = 10.0 * power.max(1e-12).log10() - NIGHT_FROM_DB;
    let half = NIGHT_KNEE_DB / 2.0;
    let cut = match over {
        o if o <= -half => 0.0,
        o if o < half => NIGHT_SLOPE * (o + half).powi(2) / (2.0 * NIGHT_KNEE_DB),
        o => NIGHT_SLOPE * o,
    };
    10f64.powf((NIGHT_MAKEUP_DB - cut) / 20.0) as f32
}

/// Mono i balans: ile lewego i prawego kanału trafia na każde wyjście, z płynnym przejściem po zmianie.
pub struct Spread {
    k: f32,
    now: [f32; 4],
}

const AS_IS: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

impl Spread {
    pub fn new(sr: u32) -> Self {
        Spread {
            k: 1.0 - (-1.0 / (0.02 * sr as f32)).exp(),
            now: AS_IS,
        }
    }

    /// `balance` od -1 (tylko lewy) do 1 (tylko prawy).
    pub fn process(&mut self, stereo: &mut [f32], mono: bool, balance: f32) {
        let (l, r) = ((1.0 - balance).min(1.0), (1.0 + balance).min(1.0));
        let want = if mono {
            [0.5 * l, 0.5 * l, 0.5 * r, 0.5 * r]
        } else {
            [l, 0.0, 0.0, r]
        };
        let settled = self
            .now
            .iter()
            .zip(&want)
            .all(|(a, b)| (a - b).abs() < 1e-4);
        if settled {
            self.now = want;
            if want == AS_IS {
                return;
            }
        }
        for fr in stereo.as_chunks_mut::<2>().0 {
            if !settled {
                for (a, b) in self.now.iter_mut().zip(&want) {
                    *a += (b - *a) * self.k;
                }
            }
            let [x, y] = *fr;
            let [ll, rl, lr, rr] = self.now;
            *fr = [x * ll + y * rl, x * lr + y * rr];
        }
    }
}

/// Udział każdego kanału w lewym i prawym wyjściu: centrum i tył −3 dB jak w ITU-R BS.775.
pub fn downmix(layout: impl IntoIterator<Item = Channels>) -> Vec<[f32; 2]> {
    use Channels as C;
    const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let left = C::FRONT_LEFT | C::FRONT_LEFT_CENTRE | C::FRONT_LEFT_WIDE;
    let right = C::FRONT_RIGHT | C::FRONT_RIGHT_CENTRE | C::FRONT_RIGHT_WIDE;
    let back_left = C::REAR_LEFT
        | C::SIDE_LEFT
        | C::REAR_LEFT_CENTRE
        | C::TOP_FRONT_LEFT
        | C::TOP_REAR_LEFT
        | C::FRONT_LEFT_HIGH;
    let back_right = C::REAR_RIGHT
        | C::SIDE_RIGHT
        | C::REAR_RIGHT_CENTRE
        | C::TOP_FRONT_RIGHT
        | C::TOP_REAR_RIGHT
        | C::FRONT_RIGHT_HIGH;
    let centre = C::FRONT_CENTRE | C::TOP_CENTRE | C::TOP_FRONT_CENTRE | C::FRONT_CENTRE_HIGH;
    // shortcut: tryb wyłączny omija limiter, więc głośny miks 5.1 może się tam przyciąć; normalizować, gdy ktoś zgłosi
    layout
        .into_iter()
        .map(|c| match c {
            c if c.intersects(left) => [1.0, 0.0],
            c if c.intersects(right) => [0.0, 1.0],
            c if c.intersects(back_left) => [H, 0.0],
            c if c.intersects(back_right) => [0.0, H],
            c if c.intersects(centre) => [H, H],
            // LFE −6 dB, bo muzyczne miksy 5.1 bywają z basem tylko w nim; szczyty łapie limiter miksera
            c if c.intersects(C::REAR_CENTRE | C::TOP_REAR_CENTRE | C::LFE1 | C::LFE2) => {
                [0.5, 0.5]
            }
            _ => [0.0, 0.0],
        })
        .collect()
}

/// Kolejność kanałów Opus i Vorbis (RFC 7845, rodzina 1); nieznany układ zostaje przy dwóch pierwszych.
pub fn vorbis_layout(ch: usize) -> Vec<Channels> {
    use Channels as C;
    let (l, r, c) = (C::FRONT_LEFT, C::FRONT_RIGHT, C::FRONT_CENTRE);
    match ch {
        1 => vec![c],
        3 => vec![l, c, r],
        4 => vec![l, r, C::REAR_LEFT, C::REAR_RIGHT],
        5 => vec![l, c, r, C::REAR_LEFT, C::REAR_RIGHT],
        6 => vec![l, c, r, C::REAR_LEFT, C::REAR_RIGHT, C::LFE1],
        7 => vec![
            l,
            c,
            r,
            C::SIDE_LEFT,
            C::SIDE_RIGHT,
            C::REAR_CENTRE,
            C::LFE1,
        ],
        8 => vec![
            l,
            c,
            r,
            C::SIDE_LEFT,
            C::SIDE_RIGHT,
            C::REAR_LEFT,
            C::REAR_RIGHT,
            C::LFE1,
        ],
        _ => vec![l, r],
    }
}

// jedna próbka NaN albo nieskończona z uszkodzonego pakietu na stałe zatruwa stan filtrów IIR, więc wchodzi jako cisza
fn finite(s: f32) -> f32 {
    if s.is_finite() {
        s
    } else {
        0.0
    }
}

pub fn to_stereo(src: &[f32], ch: usize, mix: &[[f32; 2]], out: &mut Vec<f32>) {
    match ch {
        0 => {}
        1 => {
            for s in src {
                out.push(finite(*s));
                out.push(finite(*s));
            }
        }
        2 => out.extend(src.iter().map(|s| finite(*s))),
        _ => {
            for fr in src.chunks_exact(ch) {
                let (mut l, mut r) = (0.0, 0.0);
                for (s, g) in fr.iter().zip(mix) {
                    l += finite(*s) * g[0];
                    r += finite(*s) * g[1];
                }
                out.push(l);
                out.push(r);
            }
        }
    }
}

// strojenie Freeverb dla 44,1 kHz; prawy kanał dłuższy o 23 próbki, żeby pogłos był szeroki, a nie w środku
const REV_COMB: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const REV_AP: [usize; 4] = [556, 441, 341, 225];
const REV_SPREAD: usize = 23;
const REV_ROOM: f32 = 0.84;
const REV_DAMP: f32 = 0.2;

struct Comb {
    buf: Vec<f32>,
    i: usize,
    low: f32,
}

struct Allpass {
    buf: Vec<f32>,
    i: usize,
}

pub struct Reverb {
    comb: [Vec<Comb>; 2],
    ap: [Vec<Allpass>; 2],
    dirty: bool,
}

impl Reverb {
    pub fn new(sr: u32) -> Self {
        let k = sr as f64 / 44100.0;
        let len = |n: usize| ((n as f64 * k) as usize).max(1);
        let combs = |extra: usize| -> Vec<Comb> {
            REV_COMB
                .iter()
                .map(|&n| Comb {
                    buf: vec![0.0; len(n + extra)],
                    i: 0,
                    low: 0.0,
                })
                .collect()
        };
        let aps = |extra: usize| -> Vec<Allpass> {
            REV_AP
                .iter()
                .map(|&n| Allpass {
                    buf: vec![0.0; len(n + extra)],
                    i: 0,
                })
                .collect()
        };
        Reverb {
            comb: [combs(0), combs(REV_SPREAD)],
            ap: [aps(0), aps(REV_SPREAD)],
            dirty: false,
        }
    }

    // po wyłączeniu stary ogon nie może wrócić przy następnym włączeniu
    pub fn clear(&mut self) {
        if !std::mem::take(&mut self.dirty) {
            return;
        }
        for c in self.comb.iter_mut().flatten() {
            c.buf.fill(0.0);
            c.low = 0.0;
        }
        for a in self.ap.iter_mut().flatten() {
            a.buf.fill(0.0);
        }
    }

    pub fn process(&mut self, stereo: &mut [f32], wet: f32) {
        self.dirty = true;
        // sucha ścieżka lekko cichnie, żeby włączenie pogłosu nie podgłaśniało utworu
        let dry = 1.0 - wet * 0.5;
        for fr in stereo.as_chunks_mut::<2>().0.iter_mut() {
            let input = (fr[0] + fr[1]) * 0.015;
            for (ch, s) in fr.iter_mut().enumerate() {
                let mut acc = 0.0;
                for c in self.comb[ch].iter_mut() {
                    let y = c.buf[c.i];
                    c.low = y * (1.0 - REV_DAMP) + c.low * REV_DAMP;
                    // wygasający ogon schodzi do liczb subnormalnych, a te na x86 są wielokrotnie wolniejsze
                    if c.low.abs() < 1e-18 {
                        c.low = 0.0;
                    }
                    c.buf[c.i] = input + c.low * REV_ROOM;
                    c.i += 1;
                    if c.i == c.buf.len() {
                        c.i = 0;
                    }
                    acc += y;
                }
                for a in self.ap[ch].iter_mut() {
                    let b = a.buf[a.i];
                    a.buf[a.i] = acc + b * 0.5;
                    a.i += 1;
                    if a.i == a.buf.len() {
                        a.i = 0;
                    }
                    acc = b - acc;
                }
                *s = *s * dry + acc * wet * 3.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_autoeq_file_and_skips_off_filters() {
        let txt = "Preamp: -6.0 dB\nFilter 1: ON LSC Fc 105 Hz Gain 5.5 dB Q 0.70\nFilter 2: ON PK Fc 180 Hz Gain -3.3 dB Q 0.57\nFilter 3: OFF PK Fc 900 Hz Gain 3 dB Q 1\nFilter 4: ON HSC Fc 10000 Hz Gain -1.1 dB Q 0.70\n";
        let (pre, b) = parse_equalizer_apo(txt).unwrap();
        assert_eq!(pre, -6.0);
        assert_eq!(b.len(), 3);
        assert_eq!(b[0].kind, PeqKind::LowShelf);
        assert_eq!((b[1].freq, b[1].gain, b[1].q), (180.0, -3.3, 0.57));
        assert_eq!(b[2].kind, PeqKind::HighShelf);
        assert!(parse_equalizer_apo("hello").is_err());
    }

    #[test]
    fn peq_peak_boosts_its_frequency_and_preamp_scales() {
        let sr = 48_000.0;
        let tone = |f: f64| -> Vec<f32> {
            (0..9600)
                .flat_map(|i| {
                    let v = (2.0 * PI * f * i as f64 / sr).sin() as f32 * 0.1;
                    [v, v]
                })
                .collect()
        };
        let peak = |buf: &[f32]| buf[4800..].iter().fold(0f32, |m, v| m.max(v.abs()));
        let mut p = Peq::new(sr);
        p.set(
            &[PeqBand {
                kind: PeqKind::Peak,
                freq: 1000.0,
                gain: 6.0,
                q: 1.0,
            }],
            -6.0,
        );
        let mut at = tone(1000.0);
        p.process(&mut at);
        // +6 dB filtra i -6 dB przedwzmocnienia dają prawie tę samą głośność w środku pasma
        assert!((peak(&at) / 0.1 - 1.0).abs() < 0.05, "{}", peak(&at));
        let mut p = Peq::new(sr);
        p.set(
            &[PeqBand {
                kind: PeqKind::HighShelf,
                freq: 8000.0,
                gain: 6.0,
                q: 0.7,
            }],
            0.0,
        );
        let mut low = tone(200.0);
        p.process(&mut low);
        assert!((peak(&low) / 0.1 - 1.0).abs() < 0.05);
    }

    fn sine(freq: f64, sr: u32, secs: f64, amp: f32) -> Vec<f32> {
        let n = (sr as f64 * secs) as usize;
        let mut v = Vec::with_capacity(n * 2);
        for i in 0..n {
            let s = amp * (2.0 * PI * freq * i as f64 / sr as f64).sin() as f32;
            v.push(s);
            v.push(s);
        }
        v
    }

    fn rms(v: &[f32]) -> f64 {
        (v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt()
    }

    fn db(a: f64, b: f64) -> f64 {
        20.0 * (a / b).log10()
    }

    #[test]
    fn reverb_adds_a_tail_and_clear_silences_it() {
        let mut r = Reverb::new(48000);
        let mut buf = vec![0.0f32; 48000];
        buf[0] = 1.0;
        buf[1] = 1.0;
        r.process(&mut buf, 0.3);
        assert!((buf[0] - 0.85).abs() < 1e-3, "suchy sygnał: {}", buf[0]);
        assert!(buf.iter().all(|s| s.is_finite()));
        // pierwszy grzebień ma 1116 próbek przy 44,1 kHz, czyli ~1215 przy 48 kHz
        assert!(rms(&buf[2 * 1300..]) > 1e-4, "brak ogona");
        assert!(rms(&buf[2..2 * 1000]) < 1e-6, "ogon przed opóźnieniem");
        r.clear();
        let mut quiet = vec![0.0f32; 4800];
        r.process(&mut quiet, 0.3);
        assert!(quiet.iter().all(|&s| s == 0.0), "ogon po wyczyszczeniu");
    }

    #[test]
    fn flat_eq_is_bypassed() {
        assert!(Eq::new(&[0.0; 15], 48000.0).is_flat());
        assert!(Eq::new(&[], 48000.0).is_flat());
        assert!(!Eq::new(&[3.0], 48000.0).is_flat());
    }

    #[test]
    fn eq_band_boosts_its_frequency_only() {
        let mut bands = [0.0; 15];
        bands[8] = 6.0;
        for sr in [44100u32, 48000] {
            let mut eq = Eq::new(&bands, sr as f64);
            let mut at = sine(1000.0, sr, 1.0, 0.25);
            eq.process(&mut at);
            let g = db(rms(&at[sr as usize..]), rms(&sine(1000.0, sr, 0.5, 0.25)));
            assert!((g - 6.0).abs() < 0.3, "{g}");
            let mut eq = Eq::new(&bands, sr as f64);
            let mut far = sine(100.0, sr, 1.0, 0.25);
            eq.process(&mut far);
            let g = db(rms(&far[sr as usize..]), rms(&sine(100.0, sr, 0.5, 0.25)));
            assert!(g.abs() < 0.3, "{g}");
        }
    }

    #[test]
    fn eq_cut_and_top_band_stay_stable() {
        let mut bands = [0.0; 15];
        bands[0] = -24.0;
        bands[14] = 12.0;
        let mut eq = Eq::new(&bands, 44100.0);
        let mut v = sine(25.0, 44100, 2.0, 0.5);
        eq.process(&mut v);
        let g = db(rms(&v[44100..]), rms(&sine(25.0, 44100, 1.0, 0.5)));
        assert!(g < -18.0, "{g}");
        assert!(v.iter().all(|x| x.is_finite()));
    }

    #[test]
    fn bass_shelf_is_strong_and_stays_low() {
        let sr = 48000u32;
        let gain = |freq: f64| {
            let mut eq = Eq::new(&[0.0; 15], sr as f64);
            eq.set(&[0.0; 15], 9.0);
            let mut v = sine(freq, sr, 2.0, 0.1);
            eq.process(&mut v);
            db(rms(&v[sr as usize * 2..]), rms(&sine(freq, sr, 1.0, 0.1)))
        };
        let low = gain(45.0);
        assert!((low - 8.5).abs() < 1.0, "{low}");
        let mid = gain(1000.0);
        assert!(mid.abs() < 0.3, "{mid}");
        let sub = gain(10.0);
        assert!(
            sub < low - 12.0,
            "sub rumble stays far below the boosted bass: {sub}"
        );
    }

    #[test]
    fn eq_change_glides_without_clicks() {
        let sr = 48000u32;
        let src = sine(200.0, sr, 0.5, 0.3);
        let max_step = |v: &[f32]| {
            v.as_chunks::<2>()
                .0
                .iter()
                .map(|f| f[0])
                .collect::<Vec<_>>()
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0f32, f32::max)
        };
        let mut eq = Eq::new(&[0.0; 15], sr as f64);
        eq.set(&[0.0; 15], 1.0);
        let mut v = src.clone();
        let half = v.len() / 2;
        eq.process(&mut v[..half]);
        eq.set(&[0.0; 15], 9.0);
        eq.process(&mut v[half..]);
        // +9 dB na 200 Hz to ok. 1.6x amplitudy, skok ponad to byłby trzaskiem
        assert!(
            max_step(&v) < max_step(&src) * 2.2,
            "{} vs {}",
            max_step(&v),
            max_step(&src)
        );
    }

    #[test]
    fn limiter_holds_ceiling_and_leaves_quiet_audio_alone() {
        let mut l = Limiter::new(48000);
        let src = sine(1000.0, 48000, 0.5, 0.5);
        let mut v = src.clone();
        l.process(&mut v);
        let lag = (48000 / 200 - 1) * 2;
        assert!(v[lag..].iter().zip(&src).all(|(a, b)| (a - b).abs() < 1e-6));
        let mut l = Limiter::new(48000);
        let mut loud = sine(60.0, 48000, 1.0, 2.0);
        l.process(&mut loud);
        assert!(loud.iter().all(|x| x.abs() <= LIMIT_CEIL + 1e-5));
        let g = db(
            rms(&loud[48000..]),
            rms(&sine(60.0, 48000, 0.5, LIMIT_CEIL)),
        );
        assert!(g > -0.5, "{g}");
    }

    fn pumping(secs: usize) -> Vec<f32> {
        (0..48000 * secs)
            .flat_map(|i| {
                let t = i as f32 / 48000.0;
                let env = 0.3 + 1.7 * (0.5 + 0.5 * (t * 1.3).sin());
                let x = env
                    * ((t * 440.0 * std::f32::consts::TAU).sin() * 0.6
                        + (t * 97.0 * std::f32::consts::TAU).sin() * 0.4);
                [x, -x * 0.8]
            })
            .collect()
    }

    // wersja skanująca całe okno; porównanie w tym samym procesie, bo sin() z libm różni się między systemami
    fn limiter_by_scan(sr: u32, stereo: &mut [f32]) {
        let n = (sr as usize / 200).max(8);
        let mut wants = vec![1.0f32; n];
        let mut delay = vec![[0.0f32; 2]; n - 1];
        let (mut held, mut sum, mut gain) = (vec![1.0f32; n], n as f64, 1.0f32);
        let rel = 1.0 - (-1.0 / (0.15 * sr as f32)).exp();
        for (k, fr) in stereo.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let peak = fr[0].abs().max(fr[1].abs());
            wants[k % n] = if peak > LIMIT_CEIL {
                LIMIT_CEIL / peak
            } else {
                1.0
            };
            let h = wants.iter().copied().fold(f32::INFINITY, f32::min);
            sum += h as f64 - held[k % n] as f64;
            held[k % n] = h;
            let smooth = (sum / n as f64) as f32;
            gain = if smooth < gain {
                smooth
            } else {
                gain + (smooth - gain) * rel
            };
            let out = std::mem::replace(&mut delay[k % (n - 1)], [fr[0], fr[1]]);
            fr[0] = out[0] * gain;
            fr[1] = out[1] * gain;
        }
    }

    #[test]
    fn limiter_output_is_unchanged_on_a_pumping_signal() {
        let input = pumping(4);
        let (mut fast, mut slow) = (input.clone(), input);
        Limiter::new(48000).process(&mut fast);
        limiter_by_scan(48000, &mut slow);
        let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        assert!(
            bits(&fast) == bits(&slow),
            "kolejka monotoniczna ma dawać bit w bit to samo co skan"
        );
    }

    #[test]
    #[ignore]
    fn limiter_speed() {
        let mut l = Limiter::new(48000);
        let mut v = pumping(60);
        let t = std::time::Instant::now();
        for c in v.chunks_mut(2 * 480) {
            l.process(c);
        }
        println!("LIMITER 60 s audio in {:?}", t.elapsed());
    }

    #[test]
    fn resampler_keeps_pitch_and_level() {
        let mut r = Resampler::new(44100, 48000).unwrap();
        let input = sine(1000.0, 44100, 1.0, 0.5);
        let mut out = Vec::new();
        for c in input.chunks(2 * 441) {
            r.process(c, &mut out);
        }
        let frames = out.len() / 2;
        assert!((frames as i64 - 48000).abs() < 100, "{frames}");
        let tail = &out[4000..out.len() - 4000];
        assert!((db(rms(tail), rms(&input)).abs()) < 0.2);
        let mono: Vec<f32> = tail.iter().step_by(2).cloned().collect();
        let zc = mono
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count() as f64;
        let hz = zc / (mono.len() as f64 / 48000.0);
        assert!((hz - 1000.0).abs() < 5.0, "{hz}");
        assert!(Resampler::new(48000, 48000).is_none());
    }

    #[test]
    fn resampler_rejects_aliases() {
        let mut r = Resampler::new(48000, 44100).unwrap();
        let input = sine(23500.0, 48000, 0.5, 0.5);
        let mut out = Vec::new();
        r.process(&input, &mut out);
        assert!(db(rms(&out[2000..]), rms(&input)) < -30.0);
    }

    #[test]
    fn wsola_changes_length_not_pitch() {
        for rate in [0.75, 1.5, 2.0] {
            let sr = 48000;
            let input = sine(440.0, sr, 4.0, 0.5);
            let mut w = Wsola::new(rate, sr);
            let mut out = Vec::new();
            for c in input.chunks(2 * 1024) {
                w.process(c, &mut out);
            }
            let want = 4.0 * sr as f64 / rate;
            let got = (out.len() / 2) as f64;
            assert!(
                (got - want).abs() / want < 0.04,
                "rate {rate}: {got} vs {want}"
            );
            let mono: Vec<f32> = out[4000..out.len() - 4000]
                .iter()
                .step_by(2)
                .cloned()
                .collect();
            let zc = mono
                .windows(2)
                .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
                .count() as f64;
            let hz = zc / (mono.len() as f64 / sr as f64);
            assert!((hz - 440.0).abs() < 8.0, "rate {rate}: {hz} Hz");
            assert!((db(rms(&out[4000..out.len() - 4000]), rms(&input))).abs() < 1.0);
        }
    }

    #[test]
    fn loudness_blocks_are_400ms() {
        let mut l = Loudness::new(48000);
        let v = l.feed(&sine(440.0, 48000, 2.0, 0.708));
        assert_eq!(v.len(), 5);
        assert!((v[2] + 6.0).abs() < 0.1, "{}", v[2]);
    }

    #[test]
    fn youtube_loudness_sets_the_starting_gain() {
        let youtube_pregain = |db| NormLevel::Normal.youtube_pregain(db);
        assert_eq!(youtube_pregain(-5.0), 1.0);
        assert!((youtube_pregain(4.0) - 10f64.powf(-6.0 / 20.0)).abs() < 1e-9);
        assert!((youtube_pregain(30.0) - 10f64.powf(-10.0 / 20.0)).abs() < 1e-9);
    }

    #[test]
    fn the_loud_level_boosts_quiet_songs_but_not_from_the_intro_alone() {
        let db = |g: f64| (20.0 * g.log10() * 10.0).round() / 10.0;
        assert_eq!(db(NormLevel::Loud.youtube_pregain(-6.0)), 8.0);
        assert_eq!(db(NormLevel::Loud.youtube_pregain(-30.0)), 9.0);
        assert_eq!(db(NormLevel::Quiet.youtube_pregain(0.0)), -7.0);
        assert_eq!(db(NormLevel::Quiet.youtube_pregain(-30.0)), 0.0);
        let (mut s, mut n) = (0.0, 0);
        let mut at = |times: usize| {
            (0..times)
                .filter_map(|_| norm_update(&mut s, &mut n, -30.0, NormLevel::Loud))
                .last()
                .unwrap()
        };
        assert!(at(5) < 2.0);
        assert!((at(25) - 9.0).abs() < 1e-6);
    }

    #[test]
    fn night_mode_narrows_the_gap_between_quiet_and_loud_places() {
        let mut night = Night::new(48000);
        let mut settle = |amp: f32, on: bool| {
            let mut v: Vec<f32> = (0..96_000)
                .flat_map(|i| [(i as f32 * 0.05).sin() * amp; 2])
                .collect();
            night.process(&mut v, on);
            let tail = &v[v.len() - 9600..];
            let p = tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32;
            10.0 * p.log10()
        };
        // ta sama różnica 34 dB na wejściu
        let (loud, quiet) = (settle(0.7, true), settle(0.014, true));
        assert!((-14.0..-8.0).contains(&loud), "{loud}");
        assert!((-33.0..-29.0).contains(&quiet), "{quiet}");
        assert!((settle(0.22, true) + 16.2).abs() < 1.0);
        // wyłączony po chwili nie rusza dźwięku wcale
        settle(0.5, false);
        let mut v = [0.3f32, -0.2];
        night.process(&mut v, false);
        assert_eq!(v, [0.3, -0.2]);
    }

    #[test]
    fn mono_and_balance_settle_without_a_step() {
        let mut s = Spread::new(48000);
        let mut run = |mono, balance| {
            let mut v = [0.4f32, -0.2].repeat(24_000);
            s.process(&mut v, mono, balance);
            let jump = v
                .as_chunks::<2>()
                .0
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).abs());
            assert!(jump.fold(0.0, f32::max) < 0.01);
            [v[v.len() - 2], v[v.len() - 1]].map(|x| (x * 1000.0).round() / 1000.0)
        };
        assert_eq!(run(false, 0.0), [0.4, -0.2]);
        assert_eq!(run(true, 0.0), [0.1, 0.1]);
        assert_eq!(run(false, 1.0), [0.0, -0.2]);
        assert_eq!(run(false, -0.5), [0.4, -0.1]);
        assert_eq!(run(false, 0.0), [0.4, -0.2]);
    }

    #[test]
    fn normalization_only_attenuates() {
        let (mut s, mut n) = (0.0, 0);
        for _ in 0..4 {
            assert!(norm_update(&mut s, &mut n, -8.0, NormLevel::Normal).is_none());
        }
        let g = norm_update(&mut s, &mut n, -8.0, NormLevel::Normal).unwrap();
        assert!((g + 8.0).abs() < 0.01, "{g}");
        let (mut s, mut n) = (0.0, 0);
        let mut g = None;
        for _ in 0..6 {
            g = norm_update(&mut s, &mut n, -30.0, NormLevel::Normal);
        }
        assert_eq!(g, Some(0.0));
        assert!(norm_update(&mut s, &mut n, -70.0, NormLevel::Normal).is_none());
    }

    #[test]
    fn downmix_and_upmix() {
        let mut o = Vec::new();
        to_stereo(&[0.5, -0.5], 1, &[], &mut o);
        assert_eq!(o, vec![0.5, 0.5, -0.5, -0.5]);
        o.clear();
        // 5.1 w kolejności WAVE: FL FR FC LFE BL BR
        let wave = downmix(Channels::from_bits_truncate(0x3f).iter());
        to_stereo(&[0.0, 0.0, 0.4, 0.0, 0.0, 0.0], 6, &wave, &mut o);
        assert!(
            (o[0] - 0.2828).abs() < 1e-3 && (o[1] - 0.2828).abs() < 1e-3,
            "{o:?}"
        );
        o.clear();
        to_stereo(&[0.1, 0.2, 0.0, 0.4, 0.3, 0.0], 6, &wave, &mut o);
        assert!(
            (o[0] - (0.1 + 0.2 + 0.3 * std::f32::consts::FRAC_1_SQRT_2)).abs() < 1e-3,
            "{o:?}"
        );
        assert!((o[1] - (0.2 + 0.2)).abs() < 1e-3, "{o:?}");
        o.clear();
        // ta sama treść w kolejności Opus: FL FC FR BL BR LFE
        to_stereo(
            &[0.1, 0.0, 0.2, 0.3, 0.0, 0.4],
            6,
            &downmix(vorbis_layout(6)),
            &mut o,
        );
        assert!(
            (o[0] - (0.1 + 0.2 + 0.3 * std::f32::consts::FRAC_1_SQRT_2)).abs() < 1e-3,
            "{o:?}"
        );
        assert!((o[1] - (0.2 + 0.2)).abs() < 1e-3, "{o:?}");
        o.clear();
        // 7.1 Opus: tył i boki zostają po swojej stronie, centrum tylne po równo
        let m = downmix(vorbis_layout(8));
        to_stereo(&[0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.5, 0.0], 8, &m, &mut o);
        assert!(
            (o[0] - 0.3536).abs() < 1e-3 && (o[1] - 0.3536).abs() < 1e-3,
            "{o:?}"
        );
        assert_eq!(downmix(vorbis_layout(7))[5], [0.5, 0.5]);
    }

    #[test]
    fn a_broken_sample_enters_as_silence_and_the_filters_keep_playing() {
        let mut o = Vec::new();
        to_stereo(&[f32::NAN], 1, &[], &mut o);
        to_stereo(&[0.5, f32::NEG_INFINITY], 2, &[], &mut o);
        let wave = downmix(Channels::from_bits_truncate(0x3f).iter());
        to_stereo(&[f32::INFINITY, 0.0, 0.4, 0.0, 0.0, 0.0], 6, &wave, &mut o);
        assert_eq!(&o[..4], &[0.0, 0.0, 0.5, 0.0]);
        assert!((o[4] - 0.2828).abs() < 1e-3, "{o:?}");
        let mut eq = Eq::new(&[6.0; 15], 48000.0);
        eq.process(&mut o);
        // 1 kHz przy 48 kHz; stała wartość nie wystarczy, bo filtr górnoprzepustowy ją wygasza
        let mut tone: Vec<f32> = (0..9600)
            .map(|i| 0.25 * ((i / 2) as f32 * 0.1309).sin())
            .collect();
        eq.process(&mut tone);
        let tail = &tone[4800..];
        let rms = (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt();
        assert!(tone.iter().all(|s| s.is_finite()) && rms > 0.1, "{rms}");
    }
}
