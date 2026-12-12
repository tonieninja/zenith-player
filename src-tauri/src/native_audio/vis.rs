//! Widmo grającego dźwięku dla wizualizera. Mikser odkłada próbki tylko wtedy, gdy okno niedawno o nie pytało.
use realfft::{RealFftPlanner, RealToComplex};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

const N: usize = 2048;
pub const BANDS: usize = 48;
const LOW_HZ: f32 = 40.0;
const HIGH_HZ: f32 = 16_000.0;
// ta sama skala co w AnalyserNode z webFx.ts, żeby oba silniki dawały oknu to samo
const MIN_DB: f32 = -90.0;
const MAX_DB: f32 = -10.0;

pub struct Tap {
    ring: [AtomicU32; N],
    head: AtomicUsize,
    rate: AtomicU32,
    /// Ile ramek jeszcze zebrać, zanim mikser uzna, że nikt już nie patrzy.
    left: AtomicU32,
}

pub static TAP: Tap = Tap::new();

impl Tap {
    const fn new() -> Self {
        Self {
            ring: [const { AtomicU32::new(0) }; N],
            head: AtomicUsize::new(0),
            rate: AtomicU32::new(48_000),
            left: AtomicU32::new(0),
        }
    }

    pub fn set_rate(&self, sr: u32) {
        self.rate.store(sr, Ordering::Relaxed);
    }

    /// Próbki sprzed głośności, bo wyciszona muzyka też ma się ruszać. Woła to wątek dźwięku: bez blokad i alokacji.
    pub fn push(&self, stereo: &[f32]) {
        let left = self.left.load(Ordering::Relaxed);
        if left == 0 {
            return;
        }
        let frames = stereo.len() / 2;
        let left = left.saturating_sub(frames as u32);
        self.left.store(left, Ordering::Relaxed);
        let head = self.head.load(Ordering::Relaxed);
        for (i, f) in stereo.as_chunks::<2>().0.iter().enumerate() {
            let mono = (f[0] + f[1]) * 0.5;
            self.ring[(head + i) % N].store(mono.to_bits(), Ordering::Relaxed);
        }
        self.head.store((head + frames) % N, Ordering::Release);
    }

    fn samples(&self) -> [f32; N] {
        let rate = self.rate.load(Ordering::Relaxed);
        self.left.store(rate * 2, Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        std::array::from_fn(|i| f32::from_bits(self.ring[(head + i) % N].load(Ordering::Relaxed)))
    }
}

fn bands(samples: &[f32; N], sr: f32) -> [u8; BANDS] {
    static FFT: OnceLock<Arc<dyn RealToComplex<f32>>> = OnceLock::new();
    let fft = FFT.get_or_init(|| RealFftPlanner::new().plan_fft_forward(N));
    let mut input: Vec<f32> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| s * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()))
        .collect();
    let mut out = fft.make_output_vec();
    let mut bands = [0u8; BANDS];
    if fft.process(&mut input, &mut out).is_err() {
        return bands;
    }
    let bin = |hz: f32| ((hz * N as f32 / sr) as usize).min(out.len() - 1);
    let edge = |i: usize| LOW_HZ * (HIGH_HZ / LOW_HZ).powf(i as f32 / BANDS as f32);
    for (i, b) in bands.iter_mut().enumerate() {
        let (from, to) = (bin(edge(i)), bin(edge(i + 1)));
        let top = out[from..=to.max(from)]
            .iter()
            .map(|c| c.norm() / N as f32)
            .fold(0.0, f32::max);
        let db = 20.0 * top.max(1e-9).log10();
        *b = ((db - MIN_DB) / (MAX_DB - MIN_DB) * 255.0).clamp(0.0, 255.0) as u8;
    }
    bands
}

/// Bieżące widmo jako bajty; samo pytanie włącza zbieranie próbek na następne dwie sekundy.
#[tauri::command(async)]
pub fn zaudio_spectrum() -> tauri::ipc::Response {
    let sr = TAP.rate.load(Ordering::Relaxed) as f32;
    tauri::ipc::Response::new(bands(&TAP.samples(), sr).to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_lights_up_its_own_band() {
        for hz in [100.0f32, 1000.0, 8000.0] {
            let tone = std::array::from_fn(|i| {
                (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin() * 0.5
            });
            let got = bands(&tone, 48_000.0);
            let loudest = (0..BANDS).max_by_key(|i| got[*i]).unwrap();
            let want =
                ((hz / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln() * BANDS as f32).floor() as usize;
            assert!(loudest.abs_diff(want) <= 1, "{hz} Hz: {loudest} vs {want}");
        }
        assert_eq!(bands(&[0.0; N], 48_000.0), [0; BANDS]);
    }

    #[test]
    fn samples_are_kept_only_after_someone_asks() {
        let tap = Tap::new();
        tap.push(&[0.5; 64]);
        assert!(tap.samples().iter().all(|s| *s == 0.0));
        tap.push(&[0.5; 64]);
        assert_eq!(tap.samples().iter().filter(|s| **s == 0.5).count(), 32);
        tap.left.store(40, Ordering::Relaxed);
        tap.push(&[0.25; 128]);
        tap.push(&[1.0; 64]);
        assert!(tap.samples().iter().all(|s| *s != 1.0), "stops by itself");
    }
}
