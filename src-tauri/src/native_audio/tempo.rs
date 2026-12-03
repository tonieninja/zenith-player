use serde::Serialize;

const FPS: f64 = 200.0;
const MIN_BPM: f64 = 60.0;
const MAX_BPM: f64 = 200.0;

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tempo {
    pub bpm: f64,
    pub beat: f64,
}

impl Tempo {
    pub fn period(&self) -> f64 {
        60.0 / self.bpm
    }
}

pub struct Onsets {
    hop: usize,
    fps: f64,
    start: Option<f64>,
    n: usize,
    full: f64,
    low: f64,
    lp: f64,
    a: f64,
    prev: Option<(f64, f64)>,
    nov: Vec<f32>,
}

impl Onsets {
    pub fn new(sr: u32) -> Self {
        let sr = sr.max(8000) as f64;
        let hop = (sr / FPS).round() as usize;
        Self {
            hop,
            fps: sr / hop as f64,
            start: None,
            n: 0,
            full: 0.0,
            low: 0.0,
            lp: 0.0,
            a: 1.0 - (-2.0 * std::f64::consts::PI * 150.0 / sr).exp(),
            prev: None,
            nov: Vec::new(),
        }
    }

    pub fn feed(&mut self, stereo: &[f32], at: f64) {
        self.start.get_or_insert(at);
        for fr in stereo.as_chunks::<2>().0 {
            let m = (fr[0] as f64 + fr[1] as f64) * 0.5;
            self.lp += self.a * (m - self.lp);
            self.full += m * m;
            self.low += self.lp * self.lp;
            self.n += 1;
            if self.n == self.hop {
                let h = self.hop as f64;
                let cur = (
                    (1.0 + 1000.0 * self.full / h).ln(),
                    (1.0 + 1000.0 * self.low / h).ln(),
                );
                let (pf, pl) = self.prev.unwrap_or(cur);
                self.nov
                    .push(((cur.0 - pf).max(0.0) + (cur.1 - pl).max(0.0)) as f32);
                self.prev = Some(cur);
                (self.n, self.full, self.low) = (0, 0.0, 0.0);
            }
        }
    }

    pub fn finish(self) -> Option<Tempo> {
        let fps = self.fps;
        let x = detrend(&self.nov, (fps * 0.5) as usize);
        if x.len() < (fps * 8.0) as usize {
            return None;
        }
        let lmin = (fps * 60.0 / MAX_BPM).floor() as usize;
        let lmax = ((fps * 60.0 / MIN_BPM).ceil() as usize).min(x.len() / 2);
        let acf: Vec<f64> = (0..=lmax + 1)
            .map(|l| {
                let n = x.len() - l;
                x[..n].iter().zip(&x[l..]).map(|(a, b)| a * b).sum::<f64>() / n as f64
            })
            .collect();
        let score = |l: usize| {
            let bpm = 60.0 * fps / l as f64;
            acf[l] * (-0.5 * (bpm / 120.0).log2().powi(2)).exp()
        };
        let best = (lmin.max(1)..=lmax).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
        let mean = acf[lmin..=lmax].iter().sum::<f64>() / (lmax - lmin + 1) as f64;
        if !(mean > 0.0 && acf[best] > 1.25 * mean) {
            return None;
        }
        let (y0, y1, y2) = (score(best - 1), score(best), score(best + 1));
        let den = y0 - 2.0 * y1 + y2;
        let shift = if den < 0.0 {
            (0.5 * (y0 - y2) / den).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        let period = best as f64 + shift;
        let at = |i: f64| x.get(i.round() as usize).copied().unwrap_or(0.0);
        let phase = (0..period.ceil() as usize).max_by(|a, b| {
            let sum = |p: usize| {
                (0..)
                    .map(|k| p as f64 + k as f64 * period)
                    .take_while(|i| *i < x.len() as f64)
                    .map(|i| at(i - 1.0) * 0.5 + at(i) + at(i + 1.0) * 0.5)
                    .sum::<f64>()
            };
            sum(*a).total_cmp(&sum(*b))
        })?;
        Some(Tempo {
            bpm: (60.0 * fps / period * 10.0).round() / 10.0,
            beat: self.start.unwrap_or(0.0)
                + (phase as f64
                    + ((x.len() as f64 / 2.0 - phase as f64) / period).floor() * period)
                    / fps,
        })
    }
}

fn detrend(nov: &[f32], w: usize) -> Vec<f64> {
    let w = w.max(1);
    let mut pre = vec![0.0f64; nov.len() + 1];
    for (i, v) in nov.iter().enumerate() {
        pre[i + 1] = pre[i] + *v as f64;
    }
    (0..nov.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(w / 2), (i + w / 2 + 1).min(nov.len()));
            (nov[i] as f64 - (pre[b] - pre[a]) / (b - a) as f64).max(0.0)
        })
        .collect()
}

pub fn automix_fade(cf: f64, end: f64, cur: Tempo, next_bpm: Option<f64>) -> Option<f64> {
    let p = cur.period();
    if !(p > 0.0 && cf > 0.0 && end > cur.beat) {
        return None;
    }
    let matched = next_bpm.is_some_and(|n| {
        [0.5, 1.0, 2.0]
            .iter()
            .any(|k| ((n * k) / cur.bpm - 1.0).abs() <= 0.04)
    });
    let bar = 4.0 * p;
    let beats = if matched {
        4.0 * (cf / bar).round().max(1.0)
    } else {
        (cf.min(bar) / p).floor().max(1.0)
    };
    let last = cur.beat + ((end - cur.beat) / p).floor() * p;
    let fade = end - (last - beats * p);
    (fade > 0.35).then_some(fade)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clicks(bpm: f64, first: f64, secs: f64, off: f32) -> Vec<f32> {
        let sr = 48000.0;
        let mut seed = 12345u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let p = 60.0 / bpm;
        let n = (secs * sr) as usize;
        let mut out = Vec::with_capacity(n * 2);
        for i in 0..n {
            let t = i as f64 / sr;
            let k = ((t - first) / (p / 2.0)).floor();
            let since = t - first - k * p / 2.0;
            let amp = if k < 0.0 {
                0.0
            } else if k as i64 % 2 == 0 {
                (-since * 40.0).exp() as f32 * 0.8
            } else {
                (-since * 80.0).exp() as f32 * off
            };
            let v = noise() * (amp + 0.01);
            out.extend([v, v]);
        }
        out
    }

    fn detect(pcm: &[f32], at: f64) -> Option<Tempo> {
        let mut o = Onsets::new(48000);
        for (i, c) in pcm.chunks(2048).enumerate() {
            o.feed(c, at + i as f64 * 1024.0 / 48000.0);
        }
        o.finish()
    }

    fn phase_err(t: Tempo, first: f64, bpm: f64) -> f64 {
        let p = 60.0 / bpm;
        let d = (t.beat - first).rem_euclid(p);
        d.min(p - d)
    }

    #[test]
    fn finds_tempo_and_beat_phase() {
        let t = detect(&clicks(128.0, 0.25, 30.0, 0.0), 0.0).unwrap();
        assert!((t.bpm - 128.0).abs() < 0.6, "{t:?}");
        assert!(phase_err(t, 0.25, 128.0) < 0.015, "{t:?}");
        let t = detect(&clicks(95.0, 0.4, 30.0, 0.3), 60.0).unwrap();
        assert!((t.bpm - 95.0).abs() < 0.6, "{t:?}");
        assert!(phase_err(t, 60.4, 95.0) < 0.015, "{t:?}");
    }

    #[test]
    fn no_tempo_for_silence_or_short_clips() {
        assert_eq!(detect(&vec![0.0; 48000 * 20], 0.0), None);
        assert_eq!(detect(&clicks(120.0, 0.0, 5.0, 0.0), 0.0), None);
    }

    #[test]
    fn automix_fades_whole_bars_ending_with_the_music() {
        let cur = Tempo {
            bpm: 120.0,
            beat: 0.1,
        };
        let f = automix_fade(6.0, 180.0, cur, Some(121.0)).unwrap();
        let start = 180.0 - f;
        assert!(
            ((start - 0.1) / 0.5 - ((start - 0.1) / 0.5).round()).abs() < 1e-9,
            "{f}"
        );
        assert!((f - 6.0).abs() <= 0.5, "{f}");
        assert!((automix_fade(6.0, 180.0, cur, Some(240.0)).unwrap() - f).abs() < 1e-9);
        let short = automix_fade(6.0, 180.0, cur, Some(100.0)).unwrap();
        assert!(short <= 2.5 && short > 0.35, "{short}");
        assert_eq!(automix_fade(6.0, 180.0, cur, None), Some(short));
    }
}
