use crate::audio_export::MP3_BLOCK;
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use std::io::{Read, Write};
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

/// Do `n` liczb z surowego pliku; mniej znaczy, że plik się skończył.
pub fn floats(r: &mut impl Read, n: usize) -> Result<Vec<f32>, String> {
    let mut b = Vec::with_capacity(4 * n);
    let got = r.take(4 * n as u64).read_to_end(&mut b);
    got.map_err(|e| e.to_string())?;
    let all = b.as_chunks::<4>().0.iter();
    Ok(all.map(|c| f32::from_le_bytes(*c)).collect())
}

pub fn write_floats(f: &mut impl Write, v: &[f32]) -> Result<(), String> {
    v.iter()
        .try_for_each(|x| f.write_all(&x.to_le_bytes()))
        .map_err(|e| e.to_string())
}

/// Utwór (`n` próbek) idzie przez sieć kawałkami z zakładką, a do `given` ich środek bez zniekształconych brzegów.
/// Zwraca najgłośniejszą próbkę podkładu; w pamięci leży jeden kawałek, bo cały utwór zajmował ponad 140 MB.
pub fn split(
    net: &Net,
    song: &mut impl Read,
    n: usize,
    given: &mut impl Write,
    model: &mut Model<'_>,
    progress: &dyn Fn(f32),
    stop: &dyn Fn() -> bool,
) -> Result<f32, String> {
    if n == 0 {
        return Err("empty".into());
    }
    let (chunk, step, lead) = (net.chunk(), net.step(), net.margin + net.fade);
    let count = (n + net.fade).div_ceil(step);
    let stft = Stft::new(net);
    let mut ch = [vec![0f32; chunk], vec![0f32; chunk]];
    let mut out = vec![0f32; 2 * chunk];
    let mut peak = 1f32;
    // próbki kawałka, które już są na miejscu: na początku cisza, potem koniec poprzedniego
    let mut have = lead;
    for k in 0..count {
        if stop() {
            return Err("cancelled".into());
        }
        let fresh = floats(song, 2 * (chunk - have))?;
        for (c, v) in ch.iter_mut().enumerate() {
            for (i, x) in v[have..].iter_mut().enumerate() {
                *x = fresh.get(2 * i + c).copied().unwrap_or(0.0);
            }
        }
        let w = stft.wave(&model(stft.spec([&ch[0], &ch[1]]))?);
        for i in net.margin..chunk - net.margin {
            let g = net.gain * net.weight(i);
            out[2 * i] += g * w[0][i];
            out[2 * i + 1] += g * w[1][i];
        }
        // dalej jest już tylko przenikanie, do którego dołoży się następny kawałek
        let end = net.margin + step;
        let ready = if k == 0 { lead } else { net.margin }..end.min(n + lead - k * step);
        for i in ready.clone() {
            for (c, v) in ch.iter().enumerate() {
                let g = out[2 * i + c];
                let back = if net.gives_vocals { v[i] - g } else { g };
                peak = peak.max(back.abs());
            }
        }
        write_floats(given, &out[2 * ready.start..2 * ready.end])?;
        out.copy_within(2 * end..2 * (end + net.fade), 2 * net.margin);
        out[2 * lead..].fill(0.0);
        ch.iter_mut().for_each(|v| v.copy_within(step.., 0));
        have = chunk - step;
        progress((k + 1) as f32 / count as f32);
    }
    Ok(peak)
}

/// Sam wokal albo sam podkład, blokami dla kodera MP3; razem dają oryginał.
pub fn half(
    net: &Net,
    mut song: impl Read,
    mut given: impl Read,
    vocals: bool,
    peak: f32,
) -> impl Iterator<Item = Result<Vec<f32>, String>> {
    let whole = net.gives_vocals == vocals;
    std::iter::from_fn(move || {
        let block = floats(&mut given, 2 * MP3_BLOCK).and_then(|mut v| {
            if !whole {
                let x = floats(&mut song, v.len())?;
                v.iter_mut().zip(x).for_each(|(g, x)| *g = x - *g);
            }
            v.iter_mut().for_each(|g| *g /= peak);
            Ok(v)
        });
        Some(block).filter(|b| b.as_ref().map_or(true, |v| !v.is_empty()))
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

    /// Podkład i wokal z utworu w pamięci, oba przeplatane.
    pub fn both(
        net: &Net,
        pcm: &[f32],
        model: &mut Model<'_>,
        stop: bool,
    ) -> Result<[Vec<f32>; 2], String> {
        let (mut song, mut given) = (Vec::new(), Vec::new());
        write_floats(&mut song, pcm)?;
        let n = pcm.len() / 2;
        let peak = split(net, &mut &song[..], n, &mut given, model, &|_| {}, &|| stop)?;
        let side = |vocals| {
            let blocks = half(net, &song[..], &given[..], vocals, peak);
            blocks
                .collect::<Result<Vec<_>, _>>()
                .map(|b: Vec<_>| b.concat())
        };
        Ok([side(false)?, side(true)?])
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
            let [backing, vocals] = both(net, &pcm, &mut same, false).unwrap();
            let out = if net.gives_vocals { vocals } else { backing };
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
            let [backing, vocals] = both(net, &pcm, &mut model, false).unwrap();
            let loudest = backing.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!(loudest <= 1.0, "{loudest}");
            for i in (4 * net.n_fft..pcm.len() - 4 * net.n_fft).step_by(97) {
                let (sum, want) = (backing[i] + vocals[i], pcm[i] / peak);
                assert!((sum - want).abs() < 0.02, "{share}: {sum} {want}");
            }
        }
    }

    #[test]
    fn stopping_and_model_errors_end_the_job() {
        let net = &NETS[0];
        let pcm = sine(1.0, 440.0);
        let stopped = both(net, &pcm, &mut |x| Ok(x), true);
        assert_eq!(stopped, Err("cancelled".into()));
        let failed = both(net, &pcm, &mut |_| Err("boom".into()), false);
        assert_eq!(failed, Err("boom".into()));
        assert!(both(net, &[], &mut |x| Ok(x), false).is_err());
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
