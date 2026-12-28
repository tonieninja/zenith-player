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

impl Coefs {
    /// `s` to dwie ostatnie próbki wejścia i dwie wyjścia.
    #[inline]
    pub fn run(&self, s: &mut [f64; 4], x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * s[0] + self.b2 * s[1] - self.a1 * s[2] - self.a2 * s[3];
        s[1] = s[0];
        s[0] = x;
        s[3] = s[2];
        s[2] = if y.abs() < 1e-30 { 0.0 } else { y };
        y
    }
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

pub fn low_pass(freq: f64, q: f64, sr: f64) -> Coefs {
    let (s, c) = (2.0 * PI * freq.min(sr * 0.47) / sr).sin_cos();
    let al = s / (2.0 * q);
    biquad(
        (1.0 - c) / 2.0,
        1.0 - c,
        (1.0 - c) / 2.0,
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
    // udział dźwięku po filtrach: sam filtr 22 Hz znikający w jednej próbce to trzask
    mix: f32,
    // zapas pod podbicia, żeby ogranicznik nie ściszał całej muzyki w takt stopy
    room: f64,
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
            mix: 0.0,
            room: 1.0,
        };
        eq.set(bands, 0.0);
        eq.cur = eq.target;
        eq.room = headroom(&eq.cur);
        eq.mix = if eq.is_flat() { 0.0 } else { 1.0 };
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

    /// Płaski i już wygaszony: dopiero teraz pominięcie go nie zmienia ani jednej próbki.
    pub fn idle(&self) -> bool {
        self.is_flat() && self.mix == 0.0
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
        self.room = headroom(&self.cur);
    }

    pub fn process(&mut self, stereo: &mut [f32]) {
        let to = if self.is_flat() { 0.0 } else { 1.0 };
        if to == 0.0 && self.mix == 0.0 {
            self.z = [[[0.0; 4]; 2]; STAGES + 1];
            return;
        }
        let step = fade_step(self.sr);
        for fr in stereo.as_chunks_mut::<2>().0 {
            if self.tick == 0 {
                self.glide();
            }
            self.tick = (self.tick + 1) % GLIDE_FRAMES;
            self.mix = toward(self.mix, to, step);
            for (ch, v) in fr.iter_mut().enumerate() {
                let mut x = *v as f64 * self.room;
                for (c, z) in std::iter::once(&self.hp)
                    .chain(self.coefs.iter())
                    .zip(self.z.iter_mut())
                {
                    x = c.run(&mut z[ch], x);
                }
                *v = *v * (1.0 - self.mix) + x as f32 * self.mix;
            }
        }
    }
}

/// Ściszenie przed filtrami: trzecia część podbicia ponad 3 dB; resztę łapie ogranicznik.
pub(super) fn headroom(gains: &[f64]) -> f64 {
    let top = gains.iter().fold(0.0f64, |a, g| a.max(*g));
    10f64.powf(-(top - 3.0).max(0.0) / 3.0 / 20.0)
}

const FADE_SECS: f64 = 0.02;

pub(super) fn fade_step(sr: f64) -> f32 {
    (1.0 / (FADE_SECS * sr)) as f32
}

pub(super) fn toward(v: f32, to: f32, step: f32) -> f32 {
    v + (to - v).clamp(-step, step)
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

/// Podbicie basu jako jeszcze jeden filtr, do policzenia, co naprawdę gra.
pub fn bass_band(gain: f64) -> PeqBand {
    PeqBand {
        kind: PeqKind::LowShelf,
        freq: BASS_HZ,
        gain,
        q: SHELF_Q,
    }
}

/// Ile dB dodają filtry profilu przy danej częstotliwości, bez przedwzmocnienia.
pub fn peq_gain(bands: &[PeqBand], freq: f64) -> f64 {
    const SR: f64 = 48_000.0;
    let w = 2.0 * PI * freq / SR;
    let power = |a: f64, b: f64, c: f64| {
        let re = a + b * w.cos() + c * (2.0 * w).cos();
        let im = b * w.sin() + c * (2.0 * w).sin();
        re * re + im * im
    };
    bands
        .iter()
        .map(|b| {
            let c = b.clamped().coefs(SR);
            10.0 * (power(c.b0, c.b1, c.b2) / power(1.0, c.a1, c.a2)).log10()
        })
        .sum()
}

/// Profil słuchawek (AutoEq, EqualizerAPO): przedwzmocnienie i filtry przed korektorem graficznym.
// tablice zamiast Vec: profil zmienia się w wątku audio, a tam alokacja potrafi trwać dłużej niż bufor
pub struct Peq {
    sr: f64,
    now: Profile,
    // poprzedni profil gaśnie obok nowego, bo podmiana w jednej próbce trzaska
    old: Profile,
    mix: f32,
}

struct Profile {
    gain: f64,
    n: usize,
    coefs: [Coefs; PEQ_MAX],
    z: [[[f64; 4]; 2]; PEQ_MAX],
}

impl Profile {
    fn flat() -> Self {
        Profile {
            gain: 1.0,
            n: 0,
            coefs: [UNITY; PEQ_MAX],
            z: [[[0.0; 4]; 2]; PEQ_MAX],
        }
    }

    fn is_flat(&self) -> bool {
        self.n == 0 && self.gain == 1.0
    }

    fn run(&mut self, v: f32, ch: usize) -> f32 {
        let mut x = v as f64 * self.gain;
        for (c, z) in self.coefs[..self.n].iter().zip(self.z.iter_mut()) {
            let s = &mut z[ch];
            let y = c.b0 * x + c.b1 * s[0] + c.b2 * s[1] - c.a1 * s[2] - c.a2 * s[3];
            s[1] = s[0];
            s[0] = x;
            s[3] = s[2];
            s[2] = if y.abs() < 1e-30 { 0.0 } else { y };
            x = y;
        }
        x as f32
    }
}

impl Peq {
    pub fn new(sr: f64) -> Self {
        Peq {
            sr,
            now: Profile::flat(),
            old: Profile::flat(),
            mix: 1.0,
        }
    }

    pub fn set(&mut self, bands: &[PeqBand], preamp_db: f64) {
        let mut next = Profile::flat();
        next.n = bands.len().min(PEQ_MAX);
        for (c, b) in next.coefs.iter_mut().zip(bands) {
            *c = b.clamped().coefs(self.sr);
        }
        next.gain = 10f64.powf(preamp_db.clamp(-30.0, 10.0) / 20.0);
        self.old = std::mem::replace(&mut self.now, next);
        self.mix = 0.0;
    }

    pub fn is_flat(&self) -> bool {
        self.now.is_flat() && (self.mix == 1.0 || self.old.is_flat())
    }

    /// Trwa przejście między profilami; następny musi zaczekać, bo miejsce jest tylko na dwa.
    pub fn fading(&self) -> bool {
        self.mix < 1.0
    }

    pub fn process(&mut self, stereo: &mut [f32]) {
        if self.is_flat() {
            self.mix = 1.0;
            return;
        }
        let step = fade_step(self.sr);
        for fr in stereo.as_chunks_mut::<2>().0 {
            self.mix = toward(self.mix, 1.0, step);
            for (ch, v) in fr.iter_mut().enumerate() {
                let new = self.now.run(*v, ch);
                *v = if self.mix < 1.0 {
                    self.old.run(*v, ch) * (1.0 - self.mix) + new * self.mix
                } else {
                    new
                };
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

// sama proporcja staje w f32 tuż pod 1.0 i limiter liczyłby odtąd każdą próbkę do końca utworu
fn climb(gain: f32, to: f32, rel: f32) -> f32 {
    toward(gain, to, ((to - gain) * rel).max(f32::EPSILON))
}

impl Limiter {
    pub fn new(sr: u32) -> Self {
        let n = (sr as usize / 200).max(8);
        Limiter {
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

    // w miejscu, bo woła to wątek audio, a nowe bufory to za każdym razem kilka alokacji
    pub fn reset(&mut self) {
        self.delay.fill([0.0; 2]);
        self.release();
        self.gain = 1.0;
    }

    fn release(&mut self) {
        self.win.clear();
        self.held.fill(1.0);
        self.sum = self.held.len() as f64;
    }

    /// Samo opóźnienie, co do bitu; włączony potem korektor nie wnosi 5 ms ciszy.
    pub fn delay(&mut self, stereo: &mut [f32]) {
        self.release();
        for fr in stereo.as_chunks_mut::<2>().0 {
            *fr = std::mem::replace(&mut self.delay[self.j], *fr);
            self.j = if self.j + 1 == self.delay.len() {
                0
            } else {
                self.j + 1
            };
            // ściszenie sprzed wyłączenia korektora wraca do 1.0 płynnie; skok byłby słychać jako trzask
            if self.gain != 1.0 {
                self.gain = toward(self.gain, 1.0, self.rel);
                *fr = fr.map(|v| v * self.gain);
            }
        }
    }

    pub fn process(&mut self, stereo: &mut [f32]) {
        let n = self.held.len();
        // nic do ściszenia ani w tym buforze, ani w oknie: samo opóźnienie daje te same bity dużo taniej
        let still = self.gain == 1.0 && self.sum == n as f64;
        if still
            && self.win.front().is_none_or(|w| w.1 == 1.0)
            && stereo.iter().all(|s| s.abs() <= LIMIT_CEIL)
        {
            return self.delay(stereo);
        }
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
            self.i = if self.i + 1 == n { 0 } else { self.i + 1 };
            let smooth = (self.sum / n as f64) as f32;
            self.gain = if smooth < self.gain {
                smooth
            } else {
                climb(self.gain, smooth, self.rel)
            };
            let out = std::mem::replace(&mut self.delay[self.j], [fr[0], fr[1]]);
            self.j = if self.j + 1 == self.delay.len() {
                0
            } else {
                self.j + 1
            };
            fr[0] = out[0] * self.gain;
            fr[1] = out[1] * self.gain;
        }
    }
}

// z 44,1 na 48 kHz przy 20 kHz 64 próbki ścinają 0,65 dB, 96 tylko 0,09 dB za 0,1% rdzenia więcej
const TAPS: usize = 96;
const PHASES: usize = 256;

pub struct Resampler {
    step: f64,
    // przy schodzeniu z 96 czy 192 kHz filtr musi być dłuższy, inaczej to, co ponad pasmem, wraca jako szum
    taps: usize,
    table: Vec<f32>,
    buf: Vec<f32>,
    pos: f64,
    started: bool,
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

/// Cztery ramki stereo na każde cztery wagi z miejsca `t` między wierszami filtra `a` i `b`.
#[cfg(any(test, not(target_arch = "x86_64")))]
fn weigh_plain(frames: &[[f32; 8]], a: &[[f32; 4]], b: &[[f32; 4]], t: f32) -> [f32; 2] {
    let mut sum = [0f32; 2];
    for (x, (a, b)) in frames.iter().zip(a.iter().zip(b)) {
        for k in 0..8 {
            sum[k % 2] += x[k] * (a[k / 2] + (b[k / 2] - a[k / 2]) * t);
        }
    }
    sum
}

#[cfg(not(target_arch = "x86_64"))]
use weigh_plain as weigh;

/// To samo wprost na SSE2: silnik kompiluje się na rozmiar, a wtedy zwykła pętla liczy cztery razy dłużej.
#[cfg(target_arch = "x86_64")]
fn weigh(frames: &[[f32; 8]], a: &[[f32; 4]], b: &[[f32; 4]], t: f32) -> [f32; 2] {
    use std::arch::x86_64::*;
    // SAFETY: SSE2 ma każdy procesor x86_64, a odczyty i zapis mieszczą się w tablicach po 4 i 8 liczb
    unsafe {
        let (t, mut lo, mut hi) = (_mm_set1_ps(t), _mm_setzero_ps(), _mm_setzero_ps());
        for (x, (a, b)) in frames.iter().zip(a.iter().zip(b)) {
            let a = _mm_loadu_ps(a.as_ptr());
            let w = _mm_add_ps(a, _mm_mul_ps(_mm_sub_ps(_mm_loadu_ps(b.as_ptr()), a), t));
            lo = _mm_add_ps(
                lo,
                _mm_mul_ps(_mm_loadu_ps(x.as_ptr()), _mm_unpacklo_ps(w, w)),
            );
            hi = _mm_add_ps(
                hi,
                _mm_mul_ps(_mm_loadu_ps(x.as_ptr().add(4)), _mm_unpackhi_ps(w, w)),
            );
        }
        let four = _mm_add_ps(lo, hi);
        let mut out = [0f32; 4];
        _mm_storeu_ps(
            out.as_mut_ptr(),
            _mm_add_ps(four, _mm_movehl_ps(four, four)),
        );
        [out[0], out[1]]
    }
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Option<Self> {
        if from == to || from == 0 || to == 0 {
            return None;
        }
        let ratio = to as f64 / from as f64;
        let cutoff = ratio.min(1.0) * 0.95;
        let beta = 9.0;
        let taps = ((TAPS as f64 / ratio.min(1.0) / 2.0).ceil() as usize * 2)
            .next_multiple_of(4)
            .min(TAPS * 8);
        let half = (taps / 2) as f64;
        let mut table = vec![0f32; (PHASES + 1) * taps];
        for p in 0..=PHASES {
            let frac = p as f64 / PHASES as f64;
            let mut sum = 0.0;
            let row: Vec<f64> = (0..taps)
                .map(|k| {
                    let x = k as f64 - (half - 1.0) - frac;
                    let sinc = if x.abs() < 1e-9 {
                        cutoff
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
                table[p * taps + k] = (v / sum) as f32;
            }
        }
        Some(Resampler {
            step: from as f64 / to as f64,
            taps,
            table,
            buf: Vec::new(),
            pos: (taps / 2) as f64,
            started: false,
        })
    }

    // przed początkiem i za końcem stoi odbicie fali: z zerami utwory sklejone bez przerwy trzaskałyby na styku
    fn mirror(&self, at: usize, step: isize) -> impl Iterator<Item = [f32; 2]> + '_ {
        let f = |i: usize| [self.buf[i * 2], self.buf[i * 2 + 1]];
        let edge = f(at);
        (1..=self.taps as isize / 2 + 1).map(move |k| {
            let v = f((at as isize + k * step) as usize);
            [2.0 * edge[0] - v[0], 2.0 * edge[1] - v[1]]
        })
    }

    /// Ostatnie próbki, na które filtr czekał z powodu braku dalszych.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        // plik krótszy niż filtr nie ma czego odbijać
        if self.buf.len() / 2 <= self.taps / 2 + 1 {
            return;
        }
        let tail: Vec<[f32; 2]> = self.mirror(self.buf.len() / 2 - 1, -1).collect();
        self.process(tail.as_flattened(), out);
        (self.started, self.pos) = (false, (self.taps / 2) as f64);
        self.buf.clear();
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.buf.extend_from_slice(input);
        let taps = self.taps;
        if !self.started {
            if self.buf.len() / 2 <= taps / 2 + 1 {
                return;
            }
            let mut head: Vec<[f32; 2]> = self.mirror(0, 1).take(taps / 2).collect();
            head.reverse();
            self.buf.splice(..0, head.as_flattened().iter().copied());
            self.started = true;
        }
        let frames = self.buf.len() / 2;
        // krok nie jest dokładny w f64: bez zapasu równe 12 s dawało jedną próbkę za dużo, czyli trzask na styku
        while (self.pos + 1e-4) as usize + taps / 2 + 1 < frames {
            let ip = self.pos.floor();
            let frac = (self.pos - ip) * PHASES as f64;
            let p0 = frac.floor() as usize;
            let t = (frac - p0 as f64) as f32;
            let start = ip as usize + 1 - taps / 2;
            let r0 = &self.table[p0 * taps..(p0 + 1) * taps];
            let r1 = &self.table[(p0 + 1) * taps..(p0 + 2) * taps];
            let frames = self.buf[start * 2..(start + taps) * 2].as_chunks().0;
            out.extend(weigh(frames, r0.as_chunks().0, r1.as_chunks().0, t));
            self.pos += self.step;
        }
        let keep_from = (self.pos as usize).saturating_sub(taps);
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

    fn best(&self, target: usize, lo: usize, hi: usize) -> usize {
        let ov = self.ov;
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

    /// Reszta za ostatnim pełnym oknem; ostatnie próbki to koniec pliku, żeby następny utwór wszedł bez skoku.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        let len = self.buf.len() / 2;
        let left = |s: &Self| ((len as f64 - s.nominal).max(0.0) / s.rate).round() as usize;
        // zwolnione tempo potrzebuje na koniec więcej dźwięku, niż go zostało, więc powtarza podobny kawałek
        let last = len.saturating_sub(2 * self.ov);
        while self.started && last > 0 && left(self) > len - self.natural.min(len) {
            let target = (self.nominal.round() as usize).min(last);
            let hi = (target + self.delta).min(last);
            let k = self.best(target, target - self.delta.min(target), hi);
            self.splice(k, out);
        }
        let from = self.natural.min(len);
        let n = left(self).min(len - from);
        let fade = n.min(self.ov);
        for i in 0..n {
            let t = (i + fade + 1).saturating_sub(n) as f32 / (fade + 1) as f32;
            let w = 0.5 - 0.5 * (PI as f32 * t).cos();
            for ch in 0..2 {
                let (a, b) = (
                    self.buf[(from + i) * 2 + ch],
                    self.buf[(len - n + i) * 2 + ch],
                );
                out.push(a * (1.0 - w) + b * w);
            }
        }
        self.buf.clear();
        (self.nominal, self.natural, self.started) = (0.0, 0, false);
    }

    fn splice(&mut self, k: usize, out: &mut Vec<f32>) {
        let ov = self.ov;
        for i in 0..ov {
            let w = 0.5 - 0.5 * (PI as f32 * i as f32 / ov as f32).cos();
            for ch in 0..2 {
                let n = self.buf[(k + i) * 2 + ch];
                out.push(if self.started {
                    self.prev[i * 2 + ch] * (1.0 - w) + n * w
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
                self.best(
                    target,
                    target.saturating_sub(self.delta),
                    target + self.delta,
                )
            } else {
                target
            };
            self.splice(k, out);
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
/// Ściskanie 1,6:1, 2,5:1 i 5:1 dla siły od 1 do 3; zero wyłącza.
fn night_slope(strength: u8) -> f64 {
    match strength {
        0 => 0.0,
        1 => 1.0 - 1.0 / 1.6,
        2 => 1.0 - 1.0 / 2.5,
        _ => 1.0 - 1.0 / 5.0,
    }
}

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

    pub fn idle(&self) -> bool {
        self.gain == 1.0
    }

    pub fn process(&mut self, stereo: &mut [f32], strength: u8) {
        let (on, slope) = (strength > 0, night_slope(strength));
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
            let want = if on {
                night_gain(self.power, slope)
            } else {
                1.0
            };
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

fn night_gain(power: f64, slope: f64) -> f32 {
    let over = 10.0 * power.max(1e-12).log10() - NIGHT_FROM_DB;
    let half = NIGHT_KNEE_DB / 2.0;
    let cut = match over {
        o if o <= -half => 0.0,
        o if o < half => slope * (o + half).powi(2) / (2.0 * NIGHT_KNEE_DB),
        o => slope * o,
    };
    // podbicie oddaje tyle, żeby muzyka o zwykłej głośności -16 dB została tam, gdzie była
    10f64.powf((16.0 * slope - cut) / 20.0) as f32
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

    pub fn idle(&self) -> bool {
        self.now == AS_IS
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

const FEED_HZ: f64 = 700.0;
/// Różnica między uszami w basie: im mniejsza, tym mocniejszy crossfeed.
pub const FEED_DB: [f64; 3] = [9.5, 4.5, 3.0];

/// Crossfeed: na słuchawkach każde ucho słyszy też drugi kanał, ciszej i bez góry, jak z kolumn w pokoju.
// proporcje jak w popularnym układzie 700 Hz / 4,5 dB; suma kanałów w basie zostaje bez zmian
pub struct Feed {
    sr: u32,
    strength: u8,
    // [b, a] filtru dolnego dla drugiego ucha i [a0, a1, b1] półki dla własnego
    lo: [f32; 2],
    hi: [f32; 3],
    gain: f32,
    zlo: [f32; 2],
    zhi: [f32; 2],
    last: [f32; 2],
    mix: f32,
    step: f32,
}

impl Feed {
    pub fn new(sr: u32) -> Self {
        Self::strong(sr, 2)
    }

    fn strong(sr: u32, strength: u8) -> Self {
        let db = |v: f64| 10f64.powf(v / 20.0);
        let apart = FEED_DB[usize::from(strength.clamp(1, 3)) - 1];
        let low_db = -apart * 5.0 / 6.0 - 3.0;
        let (low, high) = (db(low_db), 1.0 - db(apart / 6.0 - 3.0));
        let high_hz = FEED_HZ * 2f64.powf((low_db - 20.0 * high.log10()) / 12.0);
        let pole = |hz: f64| (-2.0 * std::f64::consts::PI * hz / f64::from(sr)).exp();
        let (l, h) = (pole(FEED_HZ), pole(high_hz));
        Feed {
            sr,
            strength,
            lo: [(low * (1.0 - l)) as f32, l as f32],
            hi: [(1.0 - high * (1.0 - h)) as f32, -h as f32, h as f32],
            gain: (1.0 / (1.0 - high + low)) as f32,
            zlo: [0.0; 2],
            zhi: [0.0; 2],
            last: [0.0; 2],
            mix: 0.0,
            step: fade_step(f64::from(sr)),
        }
    }

    pub fn idle(&self) -> bool {
        self.mix == 0.0
    }

    pub fn process(&mut self, stereo: &mut [f32], strength: u8) {
        // inna siła to inne filtry: najpierw wygasa stara, bo skok współczynników byłby trzaskiem
        let on = strength > 0 && (strength == self.strength || self.idle());
        if on && strength != self.strength {
            *self = Self::strong(self.sr, strength);
        }
        if !on && self.idle() {
            (self.zlo, self.zhi, self.last) = Default::default();
            return;
        }
        let to = if on { 1.0 } else { 0.0 };
        for fr in stereo.as_chunks_mut::<2>().0 {
            self.mix = toward(self.mix, to, self.step);
            for ch in 0..2 {
                self.zlo[ch] = self.lo[0] * fr[ch] + self.lo[1] * self.zlo[ch];
                self.zhi[ch] =
                    self.hi[0] * fr[ch] + self.hi[1] * self.last[ch] + self.hi[2] * self.zhi[ch];
            }
            self.last = *fr;
            for (ch, v) in fr.iter_mut().enumerate() {
                let wet = (self.zhi[ch] + self.zlo[1 - ch]) * self.gain;
                *v += (wet - *v) * self.mix;
            }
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
    // tryb wyłączny omija limiter, więc głośny miks 5.1 może się tam przyciąć; normalizować, gdy ktoś zgłosi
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
    wet: f32,
    fed: f32,
    step: f32,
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
            wet: 0.0,
            fed: 0.0,
            step: 0.5 * fade_step(sr as f64),
        }
    }

    /// Wyłączony pogłos jeszcze przez chwilę cichnie.
    pub fn sounds(&self) -> bool {
        self.wet > 0.0
    }

    // po wyłączeniu stary ogon nie może wrócić przy następnym włączeniu
    pub fn clear(&mut self) {
        (self.wet, self.fed) = (0.0, 0.0);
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
        let to = wet;
        for fr in stereo.as_chunks_mut::<2>().0.iter_mut() {
            self.wet = toward(self.wet, to, self.step);
            let wet = self.wet;
            // sucha ścieżka lekko cichnie, żeby włączenie pogłosu nie podgłaśniało utworu
            let dry = 1.0 - wet * 0.5;
            // linie opóźniające powtarzają początek wejścia, więc fala ucięta w środku trzasnęłaby 25 ms później
            self.fed = toward(self.fed, 1.0, self.step);
            let input = (fr[0] + fr[1]) * 0.015 * self.fed;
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
    fn peq_gain_matches_the_filters() {
        let band = |kind, freq, gain| PeqBand {
            kind,
            freq,
            gain,
            q: 0.7,
        };
        let peak = [band(PeqKind::Peak, 1000.0, 6.0)];
        assert!((peq_gain(&peak, 1000.0) - 6.0).abs() < 1e-6);
        assert!(peq_gain(&peak, 30.0).abs() < 0.1);
        let both = [band(PeqKind::LowShelf, 200.0, 4.0), peak[0]];
        assert!((peq_gain(&both, 20.0) - 4.0).abs() < 0.2);
        assert!((peq_gain(&[bass_band(12.0)], 25.0) - 12.0).abs() < 0.5);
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
        // pogłos wchodzi przez 20 ms, więc impuls idzie dopiero po nich
        r.process(&mut vec![0.0f32; 9600], 0.3);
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
    fn crossfeed_shares_the_bass_and_keeps_the_top_apart() {
        // (własne ucho, drugie ucho) w dB dla tonu tylko z lewej, potem ten sam ton z obu stron
        let hear = |hz: f64, strength: u8| {
            let mut one = sine(hz, 48000, 0.5, 0.5);
            let mut both = one.clone();
            one.iter_mut().skip(1).step_by(2).for_each(|s| *s = 0.0);
            let was = rms(&both[24000..]);
            Feed::new(48000).process(&mut one, strength);
            Feed::new(48000).process(&mut both, strength);
            let ear = |ch: usize| {
                let v: Vec<f32> = one[24000..].iter().skip(ch).step_by(2).copied().collect();
                db(rms(&v), was)
            };
            (ear(0), ear(1), db(rms(&both[24000..]), was))
        };
        for hz in [60.0, 700.0, 8000.0] {
            println!("crossfeed {hz} Hz: {:.1?} dB", hear(hz, 2));
        }
        for (strength, apart) in (1..).zip(FEED_DB) {
            let (low, high) = (hear(60.0, strength), hear(8000.0, strength));
            assert!((low.0 - low.1 - apart).abs() < 0.3, "{low:?}");
            assert!(low.2.abs() < 0.2, "bas z obu stron ma zostać: {low:?}");
            assert!(high.0 - high.1 > 20.0, "{high:?}");
        }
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
        let room = db(headroom(&bands), 1.0);
        assert!((room + 1.0).abs() < 1e-9);
        for sr in [44100u32, 48000] {
            let mut eq = Eq::new(&bands, sr as f64);
            let mut at = sine(1000.0, sr, 1.0, 0.25);
            eq.process(&mut at);
            let g = db(rms(&at[sr as usize..]), rms(&sine(1000.0, sr, 0.5, 0.25)));
            assert!((g - room - 6.0).abs() < 0.3, "{g}");
            let mut eq = Eq::new(&bands, sr as f64);
            let mut far = sine(100.0, sr, 1.0, 0.25);
            eq.process(&mut far);
            let g = db(rms(&far[sr as usize..]), rms(&sine(100.0, sr, 0.5, 0.25)));
            assert!((g - room).abs() < 0.3, "{g}");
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
                - db(headroom(&[9.0]), 1.0)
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
                climb(gain, smooth, rel)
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
        // buforami jak w wyjściu, bo cichy bufor idzie krótszą drogą
        let mut l = Limiter::new(48000);
        fast.chunks_mut(960).for_each(|c| l.process(c));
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
    fn both_filter_loops_give_the_same_sound() {
        let v = |n: usize, k: f32| (0..n).map(|i| (i as f32 * k).sin()).collect::<Vec<f32>>();
        let (x, a, b) = (v(192, 0.31), v(96, 0.07), v(96, 0.11));
        let (x, a, b) = (x.as_chunks().0, a.as_chunks().0, b.as_chunks().0);
        for t in [0.0, 0.37, 1.0] {
            let (p, q) = (weigh_plain(x, a, b, t), weigh(x, a, b, t));
            assert!(
                (p[0] - q[0]).abs() < 1e-4 && (p[1] - q[1]).abs() < 1e-4,
                "{p:?} {q:?}"
            );
        }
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
    fn a_resampled_song_is_exactly_as_long_as_the_original() {
        let song = sine(440.0, 44100, 12.0, 0.3);
        let mut r = Resampler::new(44100, 48000).unwrap();
        let mut out = Vec::new();
        for c in song.chunks(2 * 4096) {
            r.process(c, &mut out);
        }
        r.finish(&mut out);
        assert_eq!(out.len() / 2, 12 * 48000);
    }

    #[test]
    fn a_cd_keeps_its_treble_at_48_khz() {
        let mut r = Resampler::new(44100, 48000).unwrap();
        let tone = sine(20_000.0, 44100, 1.0, 0.5);
        let mut out = Vec::new();
        r.process(&tone, &mut out);
        let lost = db(rms(&out[out.len() / 4..out.len() / 2]), rms(&tone));
        assert!(lost > -0.2, "20 kHz at {lost} dB");
    }

    #[test]
    #[ignore = "pomiar, uruchamiać z --release --nocapture"]
    fn resampler_speed() {
        let song = sine(440.0, 44100, 60.0, 0.3);
        for (from, to) in [(44100, 48000), (192_000, 48000)] {
            let mut r = Resampler::new(from, to).unwrap();
            let (mut out, t) = (Vec::new(), std::time::Instant::now());
            r.process(&song, &mut out);
            let secs = song.len() as f64 / 2.0 / from as f64;
            println!(
                "{from} → {to}: {:.3}% rdzenia",
                t.elapsed().as_secs_f64() / secs * 100.0
            );
        }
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
    fn hi_res_files_do_not_fold_back_into_the_audible_band() {
        for (from, to, hz) in [
            (96_000, 48_000, 30_000.0),
            (192_000, 48_000, 30_000.0),
            (96_000, 44_100, 28_000.0),
        ] {
            let mut r = Resampler::new(from, to).unwrap();
            let mut out = Vec::new();
            r.process(&sine(hz, from, 1.0, 0.5), &mut out);
            let mid = &out[out.len() / 4..out.len() / 2];
            assert!(
                db(rms(mid), 0.5) < -60.0,
                "{from} → {to}: {} dB",
                db(rms(mid), 0.5)
            );
            let mut r = Resampler::new(from, to).unwrap();
            let (mut out, tone) = (Vec::new(), sine(15_000.0, from, 1.0, 0.5));
            r.process(&tone, &mut out);
            let kept = db(rms(&out[out.len() / 4..out.len() / 2]), rms(&tone));
            assert!(kept.abs() < 0.2, "{from} → {to}: 15 kHz at {kept} dB");
        }
    }

    // największy skok między sąsiednimi próbkami tonu 100 Hz o amplitudzie 0,4, licząc od włączenia efektu
    fn jump(mut run: impl FnMut(&mut [f32], usize)) -> f32 {
        let mut v = sine(100.0, 48000, 2.0, 0.4);
        for (i, b) in v.chunks_mut(960).enumerate() {
            run(b, i);
        }
        let left: Vec<f32> = v.iter().step_by(2).copied().collect();
        left[9600..]
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn switching_effects_does_not_click() {
        let mut eq = Eq::new(&[0.0; 15], 48000.0);
        let eq_jump = jump(|b, i| {
            match i {
                30 => eq.set(&[6.0; 15], 0.0),
                60 => eq.set(&[0.0; 15], 0.0),
                _ => {}
            }
            eq.process(b);
        });
        let mut peq = Peq::new(48000.0);
        let band = PeqBand {
            kind: PeqKind::LowShelf,
            freq: 105.0,
            gain: 6.0,
            q: 0.7,
        };
        let peq_jump = jump(|b, i| {
            match i {
                30 => peq.set(&[band], -6.0),
                60 => peq.set(&[], 0.0),
                _ => {}
            }
            peq.process(b);
        });
        let mut rev = Reverb::new(48000);
        let rev_jump = jump(|b, i| {
            let wet = if (30..60).contains(&i) { 0.35 } else { 0.0 };
            if wet > 0.0 || rev.sounds() {
                rev.process(b, wet);
            }
        });
        // sam ton zmienia się o 0,0053 na próbkę, a z podbiciem dwa razy tyle
        for (what, j) in [("eq", eq_jump), ("peq", peq_jump), ("reverb", rev_jump)] {
            assert!(j < 0.02, "{what}: {j}");
        }
    }

    #[test]
    fn a_delayed_buffer_is_the_same_to_the_bit() {
        let mut lim = Limiter::new(48000);
        let tone = sine(997.0, 48000, 0.5, 0.99);
        let mut v = tone.clone();
        lim.delay(&mut v);
        let late = 2 * (48000 / 200 - 1);
        assert_eq!(v[late..], tone[..tone.len() - late]);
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
        let mut settle = |amp: f32, on: u8| {
            let mut v: Vec<f32> = (0..96_000)
                .flat_map(|i| [(i as f32 * 0.05).sin() * amp; 2])
                .collect();
            night.process(&mut v, on);
            let tail = &v[v.len() - 9600..];
            let p = tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32;
            10.0 * p.log10()
        };
        // ta sama różnica 34 dB na wejściu
        let (loud, quiet) = (settle(0.7, 2), settle(0.014, 2));
        assert!((-14.0..-8.0).contains(&loud), "{loud}");
        assert!((-33.0..-29.0).contains(&quiet), "{quiet}");
        assert!((settle(0.22, 2) + 16.2).abs() < 1.0);
        let gap = |loud: f32, quiet: f32| loud - quiet;
        let soft = gap(settle(0.7, 1), settle(0.014, 1));
        let hard = gap(settle(0.7, 3), settle(0.014, 3));
        assert!(
            hard < gap(loud, quiet) - 3.0 && soft > gap(loud, quiet) + 3.0,
            "{soft} {hard}"
        );
        // wyłączony po chwili nie rusza dźwięku wcale
        settle(0.5, 0);
        let mut v = [0.3f32, -0.2];
        night.process(&mut v, 0);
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
