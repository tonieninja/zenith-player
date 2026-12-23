use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::sync::Arc;

pub const SR: u32 = 44_100;

/// Sieć rozdzielająca wokal i jej wymiary; z innymi wartościami zamiast muzyki wychodzi szum.
pub struct Net {
    pub id: &'static str,
    pub file: &'static str,
    pub url: &'static str,
    pub sha: &'static str,
    pub size: u64,
    n_fft: usize,
    hop: usize,
    pub dim_f: usize,
    pub dim_t: usize,
    /// Najniższe pasma zerowane na wejściu, bo przy uczeniu sieć widziała w nich tylko szum.
    low: usize,
    /// Próbki odrzucane z obu brzegów kawałka i próbki, na których sąsiednie kawałki się przenikają.
    margin: usize,
    fade: usize,
    /// Poprawka głośności wyniku podana przez autorów sieci.
    gain: f32,
    gives_vocals: bool,
}

pub static NETS: [Net; 3] = [
    Net {
        id: "light",
        file: "UVR_MDXNET_KARA_2.onnx",
        url: "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/UVR_MDXNET_KARA_2.onnx",
        sha: "bf32e15105a09c0f7dddd2b67346146334d6f3ecb399ed7638eba2ab07cbf5f4",
        size: 52_786_726,
        n_fft: 5120,
        hop: 1024,
        dim_f: 2048,
        dim_t: 256,
        low: 3,
        margin: 2560,
        fade: 0,
        gain: 1.0,
        gives_vocals: false,
    },
    Net {
        id: "balanced",
        file: "UVR-MDX-NET-Voc_FT.onnx",
        url: "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/UVR-MDX-NET-Voc_FT.onnx",
        sha: "534b2070fcc7df514b13ef660dc8cbb328679c2374d04354a5c42bb14ecce111",
        size: 66_762_490,
        n_fft: 7680,
        hop: 1024,
        dim_f: 3072,
        dim_t: 256,
        low: 3,
        margin: 3840,
        fade: 0,
        gain: 1.021,
        gives_vocals: true,
    },
    Net {
        id: "best",
        file: "mel-roformer.fp16.onnx",
        url: "https://huggingface.co/audiojs/mel-roformer/resolve/c1aba02c00a0bee852d6754fe6ede8164f90a4b3/mel-roformer.fp16.onnx",
        sha: "adcbbb826f12453fbb86652b503242d565a9c81cdef1bca2fe0e54752eba91ef",
        size: 464_050_097,
        n_fft: 2048,
        hop: 441,
        dim_f: 1025,
        dim_t: 801,
        low: 0,
        margin: 11_025,
        fade: 22_050,
        gain: 1.0,
        gives_vocals: true,
    },
];

/// Tryb ćwiczeń: każda sieć wycina jedną ścieżkę z tego, co zostawiła poprzednia, a reszta to pozostałe instrumenty.
pub static PARTS: [Net; 3] = [
    Net {
        id: "vocals",
        file: "kuielab_b_vocals.onnx",
        url: "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/kuielab_b_vocals.onnx",
        sha: "9b7dcb9d878acb0f3e64ff3fd27750faae96577013f6d50f5996875bf4250713",
        size: 29_703_204,
        n_fft: 6144,
        hop: 1024,
        dim_f: 2048,
        dim_t: 256,
        low: 0,
        margin: 3072,
        fade: 4096,
        gain: 1.0,
        gives_vocals: true,
    },
    Net {
        id: "drums",
        file: "kuielab_b_drums.onnx",
        url: "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/kuielab_b_drums.onnx",
        sha: "a6fecee758059b33ed99f6dabba297439b3e7cacfac4b1097bd324aff8052208",
        size: 21_930_313,
        n_fft: 4096,
        hop: 1024,
        dim_f: 2048,
        dim_t: 128,
        low: 0,
        margin: 2048,
        fade: 4096,
        gain: 1.0,
        gives_vocals: true,
    },
    Net {
        id: "bass",
        file: "kuielab_b_bass.onnx",
        url: "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/kuielab_b_bass.onnx",
        sha: "b4b7080fe501d0bece62076c5d4eda4d6590c5207ed78ec84a57bac0740a061d",
        size: 29_703_204,
        n_fft: 16384,
        hop: 1024,
        dim_f: 2048,
        dim_t: 256,
        low: 0,
        margin: 8192,
        fade: 4096,
        gain: 1.0,
        gives_vocals: true,
    },
];

pub fn by_id(id: &str) -> Option<&'static Net> {
    NETS.iter().chain(&PARTS).find(|n| n.id == id)
}

impl Net {
    fn chunk(&self) -> usize {
        self.hop * (self.dim_t - 1)
    }

    fn step(&self) -> usize {
        self.chunk() - 2 * self.margin - self.fade
    }

    // wagi sąsiednich kawałków sumują się na przenikaniu do jedynki
    fn weight(&self, i: usize) -> f32 {
        let edge = i.min(self.chunk() - 1 - i);
        if edge < self.margin {
            0.0
        } else {
            ((edge - self.margin + 1) as f32 / (self.fade + 1) as f32).min(1.0)
        }
    }
}

/// STFT i odwrotna jak `torch.stft(center=True)`: okno Hanna, odbicie na brzegach, bez normalizacji.
struct Stft<'a> {
    net: &'a Net,
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    win: Vec<f32>,
}

// indeks w sygnale dopełnionym odbiciem o `pad` z obu stron, bez powtarzania próbki brzegowej
fn reflect(i: usize, pad: usize, len: usize) -> usize {
    let j = (i as isize - pad as isize).unsigned_abs();
    let last = len - 1;
    if j > last {
        2 * last - j
    } else {
        j
    }
}

impl<'a> Stft<'a> {
    fn new(net: &'a Net) -> Self {
        let mut p = RealFftPlanner::<f32>::new();
        let n = net.n_fft;
        let win = (0..n)
            .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()) as f32)
            .collect();
        Stft {
            net,
            fwd: p.plan_fft_forward(n),
            inv: p.plan_fft_inverse(n),
            win,
        }
    }

    /// Kawałek obu kanałów jako wejście sieci [4, dim_f, dim_t]: re i im lewego, potem prawego.
    fn spec(&self, ch: [&[f32]; 2]) -> Vec<f32> {
        let &Net {
            n_fft,
            hop,
            dim_f,
            dim_t,
            low,
            ..
        } = self.net;
        let mut x = vec![0f32; 4 * dim_f * dim_t];
        let mut frame = self.fwd.make_input_vec();
        let mut bins = self.fwd.make_output_vec();
        let mut scratch = self.fwd.make_scratch_vec();
        for (c, sig) in ch.iter().enumerate() {
            for t in 0..dim_t {
                for (n, v) in frame.iter_mut().enumerate() {
                    *v = sig[reflect(t * hop + n, n_fft / 2, sig.len())] * self.win[n];
                }
                let _ = self
                    .fwd
                    .process_with_scratch(&mut frame, &mut bins, &mut scratch);
                for (f, b) in bins.iter().enumerate().take(dim_f).skip(low) {
                    x[(2 * c * dim_f + f) * dim_t + t] = b.re;
                    x[((2 * c + 1) * dim_f + f) * dim_t + t] = b.im;
                }
            }
        }
        x
    }

    fn wave(&self, y: &[f32]) -> [Vec<f32>; 2] {
        let &Net {
            n_fft,
            hop,
            dim_f,
            dim_t,
            ..
        } = self.net;
        let chunk = self.net.chunk();
        let mut bins = self.inv.make_input_vec();
        let mut frame = self.inv.make_output_vec();
        let mut scratch = self.inv.make_scratch_vec();
        let scale = 1.0 / n_fft as f32;
        let mut out = [vec![0f32; chunk], vec![0f32; chunk]];
        for (c, o) in out.iter_mut().enumerate() {
            let mut acc = vec![0f32; chunk + n_fft];
            let mut env = vec![0f32; chunk + n_fft];
            for t in 0..dim_t {
                bins.iter_mut().for_each(|b| *b = Complex32::default());
                for (f, b) in bins.iter_mut().enumerate().take(dim_f) {
                    *b = Complex32::new(
                        y[(2 * c * dim_f + f) * dim_t + t],
                        y[((2 * c + 1) * dim_f + f) * dim_t + t],
                    );
                }
                // najniższe i najwyższe pasmo transformaty rzeczywistej nie ma części urojonej
                bins[0].im = 0.0;
                bins[n_fft / 2].im = 0.0;
                let _ = self
                    .inv
                    .process_with_scratch(&mut bins, &mut frame, &mut scratch);
                for (n, v) in frame.iter().enumerate() {
                    acc[t * hop + n] += v * scale * self.win[n];
                    env[t * hop + n] += self.win[n] * self.win[n];
                }
            }
            for (i, v) in o.iter_mut().enumerate() {
                let e = env[i + n_fft / 2];
                *v = if e > 1e-8 {
                    acc[i + n_fft / 2] / e
                } else {
                    0.0
                };
            }
        }
        out
    }
}

pub type Model<'a> = dyn FnMut(Vec<f32>) -> Result<Vec<f32>, String> + 'a;

// nieudana zwykła alokacja to abort całej aplikacji, którego catch_unwind w worker() nie złapie
fn zeros(len: usize) -> Result<Vec<f32>, String> {
    let mut v = Vec::new();
    v.try_reserve_exact(len)
        .map_err(|_| "out of memory".to_string())?;
    v.resize(len, 0.0);
    Ok(v)
}

/// Podkład przeplatany i wokal jako osobne kanały; razem dają oryginał.
#[derive(Debug, PartialEq)]
pub struct Split {
    pub backing: Vec<f32>,
    pub vocals: [Vec<f32>; 2],
}

/// Utwór przechodzi przez sieć kawałkami z zakładką; z każdego zostaje środek bez zniekształconych brzegów.
pub fn split(
    net: &Net,
    pcm: Vec<f32>,
    model: &mut Model<'_>,
    progress: &dyn Fn(f32),
    stop: &dyn Fn() -> bool,
) -> Result<Split, String> {
    let n = pcm.len() / 2;
    if n == 0 {
        return Err("empty".into());
    }
    let (chunk, step, lead) = (net.chunk(), net.step(), net.margin + net.fade);
    let count = (n + net.fade).div_ceil(step);
    let len = (count - 1) * step + chunk;
    let mut ch = [zeros(len)?, zeros(len)?];
    for (i, [l, r]) in pcm.as_chunks::<2>().0.iter().enumerate() {
        ch[0][lead + i] = *l;
        ch[1][lead + i] = *r;
    }
    drop(pcm);
    let stft = Stft::new(net);
    let mut out = zeros(2 * n)?;
    for k in 0..count {
        if stop() {
            return Err("cancelled".into());
        }
        let at = k * step;
        let y = model(stft.spec([&ch[0][at..at + chunk], &ch[1][at..at + chunk]]))?;
        let w = stft.wave(&y);
        for i in net.margin..chunk - net.margin {
            let Some(to) = (at + i).checked_sub(lead).filter(|to| *to < n) else {
                continue;
            };
            let g = net.gain * net.weight(i);
            out[2 * to] += g * w[0][i];
            out[2 * to + 1] += g * w[1][i];
        }
        progress((k + 1) as f32 / count as f32);
    }
    // w miejscu, bo trzeci bufor na cały utwór przekroczyłby szczyt pamięci z MAX_SECS
    for (c, v) in ch.iter_mut().enumerate() {
        v.drain(..lead);
        v.truncate(n);
        for (i, x) in v.iter_mut().enumerate() {
            let given = out[2 * i + c];
            if net.gives_vocals {
                out[2 * i + c] = *x - given;
                *x = given;
            } else {
                *x -= given;
            }
        }
    }
    let peak = out.iter().fold(1f32, |m, v| m.max(v.abs()));
    out.iter_mut()
        .chain(ch.iter_mut().flatten())
        .for_each(|v| *v /= peak);
    Ok(Split {
        backing: out,
        vocals: ch,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn sine(secs: f32, hz: f32) -> Vec<f32> {
        (0..(secs * SR as f32) as usize)
            .flat_map(|i| {
                let v = 0.5 * (std::f32::consts::TAU * hz * i as f32 / SR as f32).sin();
                [v, -v]
            })
            .collect()
    }

    #[test]
    fn a_buffer_too_big_for_memory_is_an_error_not_a_crash() {
        assert_eq!(zeros(4), Ok(vec![0.0; 4]));
        assert_eq!(zeros(usize::MAX / 2), Err("out of memory".into()));
    }

    #[test]
    fn a_model_that_changes_nothing_gives_the_song_back() {
        let check = |net: &Net| {
            // dwa kawałki, drugi niepełny; pełne okresy, bo koniec ucięty na szczycie fali traci wysokie pasma
            let secs = (150.0 * net.step() as f32 / SR as f32).round() / 100.0;
            let pcm = sine(secs, 1000.0);
            let mut calls = 0;
            let mut same = |x| {
                calls += 1;
                Ok(x)
            };
            let s = split(net, pcm.clone(), &mut same, &|_| {}, &|| false).unwrap();
            let vocals: Vec<f32> = (0..pcm.len()).map(|i| s.vocals[i % 2][i / 2]).collect();
            let out = if net.gives_vocals { vocals } else { s.backing };
            assert_eq!(out.len(), pcm.len());
            assert!(
                calls > 1,
                "{}: a join between two pieces is checked",
                net.id
            );
            // odbicie na brzegu kawałka i ostry początek tracą pasma spoza modelu; najwięcej bas, który zna tylko 5,5 kHz
            let errs: Vec<f32> = out
                .iter()
                .zip(&pcm)
                .map(|(a, b)| (a / net.gain - b).abs())
                .collect();
            let max = |e: &[f32]| e.iter().fold(0f32, |m, v| m.max(*v));
            let inner = max(&errs[2 * net.n_fft..errs.len() - 2 * net.n_fft]);
            assert!(inner < 5e-3, "{}: inner error {inner}", net.id);
            assert!(max(&errs) < 0.03, "{}", net.id);
        };
        std::thread::scope(|s| {
            for net in NETS.iter().chain(&PARTS) {
                s.spawn(move || check(net));
            }
        });
    }

    #[test]
    fn backing_and_vocals_add_up_to_the_song() {
        let net = &NETS[0];
        let pcm = sine(3.0, 1000.0);
        // model, który uznaje jedną trzecią dźwięku za podkład, a trzykrotny wynik przekracza pełną skalę
        for (share, peak) in [(1.0 / 3.0, 1.0), (3.0, 1.5)] {
            let mut model = |x: Vec<f32>| Ok(x.iter().map(|v| v * share).collect());
            let s = split(net, pcm.clone(), &mut model, &|_| {}, &|| false).unwrap();
            let loudest = s.backing.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!(loudest <= 1.0, "{loudest}");
            for i in (2 * net.n_fft..pcm.len() / 2 - 2 * net.n_fft).step_by(97) {
                for c in 0..2 {
                    let sum = s.backing[2 * i + c] + s.vocals[c][i];
                    let want = pcm[2 * i + c] / peak;
                    assert!((sum - want).abs() < 0.02, "{share}: {sum} {want}");
                }
            }
        }
    }

    #[test]
    fn stopping_and_model_errors_end_the_job() {
        let net = &NETS[0];
        let pcm = sine(1.0, 440.0);
        let stopped = split(net, pcm.clone(), &mut |x| Ok(x), &|_| {}, &|| true);
        assert_eq!(stopped, Err("cancelled".into()));
        let failed = split(net, pcm, &mut |_| Err("boom".into()), &|_| {}, &|| false);
        assert_eq!(failed, Err("boom".into()));
        assert!(split(net, Vec::new(), &mut |x| Ok(x), &|_| {}, &|| false).is_err());
    }

    #[test]
    fn edges_mirror_without_repeating_the_first_sample() {
        assert_eq!(reflect(2560, 2560, 10_000), 0);
        assert_eq!(reflect(2559, 2560, 10_000), 1);
        assert_eq!(reflect(0, 2560, 10_000), 2560);
        assert_eq!(reflect(2560 + 9_999, 2560, 10_000), 9_999);
        assert_eq!(reflect(2560 + 10_000, 2560, 10_000), 9_998);
    }
}
