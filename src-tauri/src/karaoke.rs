//! Karaoke: wokal wycinany na tym komputerze modelem UVR-MDX-NET Karaoke 2 zespołu Ultimate Vocal Remover (MIT).
// model i ONNX Runtime ważą razem ~57 MB, więc pobierają się dopiero po włączeniu karaoke, a nie z instalatorem

use futures_util::StreamExt;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::Read;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter, Manager};

// parametry KARA 2 z model_data.json UVR; inne wartości dają szum zamiast muzyki
const SR: u32 = 44_100;
const N_FFT: usize = 5120;
const HOP: usize = 1024;
const DIM_F: usize = 2048;
const DIM_T: usize = 256;
const CHUNK: usize = HOP * (DIM_T - 1);
const TRIM: usize = N_FFT / 2;
const GEN: usize = CHUNK - 2 * TRIM;
// 10 minut to ~420 MB próbek w szczycie; dłuższe są mixami, a nie piosenkami do śpiewania
// na 32 bitach połowa, bo tyle ciągłych bloków po ~200 MB rzadko mieści się w przestrzeni adresowej
const MAX_SECS: u32 = if cfg!(target_pointer_width = "32") {
    300
} else {
    600
};
/// Ile miejsca mogą zająć przygotowane utwory, w MB; prawdziwą wartość podaje okno.
static LIMIT_MB: AtomicU64 = AtomicU64::new(500);

const MODEL_FILE: &str = "UVR_MDXNET_KARA_2.onnx";
const MODEL_URL: &str =
    "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/UVR_MDXNET_KARA_2.onnx";
const MODEL_SHA: &str = "bf32e15105a09c0f7dddd2b67346146334d6f3ecb399ed7638eba2ab07cbf5f4";
const MODEL_SIZE: u64 = 52_786_726;
// pakiet NuGet jest niezmienny po publikacji, więc położenie biblioteki w nim też; pobieramy tylko jej bajty
const NUGET: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.22.1/microsoft.ml.onnxruntime.1.22.1.nupkg";

struct Lib {
    at: u64,
    packed: u64,
    size: usize,
    sha: &'static str,
    file: &'static str,
}

#[cfg(all(windows, target_arch = "x86_64"))]
const LIB: Option<Lib> = Some(Lib {
    at: 112_277_179,
    packed: 4_714_119,
    size: 12_416_032,
    sha: "7788f3f38e9a339003f7d7e1bf47f928287cf409bb5273273149e1282fbf503f",
    file: "onnxruntime.dll",
});
#[cfg(all(windows, target_arch = "aarch64"))]
const LIB: Option<Lib> = Some(Lib {
    at: 107_646_624,
    packed: 4_617_813,
    size: 12_678_208,
    sha: "6aae7f99e716701bf7bafba629e921fc4fcd325d6b7a99e8125307ce162216a9",
    file: "onnxruntime.dll",
});
#[cfg(all(windows, target_arch = "x86"))]
const LIB: Option<Lib> = Some(Lib {
    at: 117_005_319,
    packed: 4_149_132,
    size: 10_881_584,
    sha: "9bca9f2fa4204438e2d7105a9b13ff4edfb9293bde3066867001ba3b27b73491",
    file: "onnxruntime.dll",
});
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const LIB: Option<Lib> = Some(Lib {
    at: 79_727_060,
    packed: 7_661_369,
    size: 21_087_472,
    sha: "3907398e408dae083deb3439e8f643d9e26180ed614b29cc7d5ec342ce5ce06f",
    file: "libonnxruntime.so",
});
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const LIB: Option<Lib> = Some(Lib {
    at: 73_023_982,
    packed: 6_700_891,
    size: 17_708_792,
    sha: "010f1bd202a823b9eb67c89d8e493931d6f20f29a54a43ccb07076d66b444fe7",
    file: "libonnxruntime.so",
});
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const LIB: Option<Lib> = Some(Lib {
    at: 87_390_275,
    packed: 9_360_348,
    size: 33_548_864,
    sha: "36a46aeb65eee6618daded125577192514d058d0cce6adc4892bc1bcc77cb9be",
    file: "libonnxruntime.dylib",
});
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const LIB: Option<Lib> = Some(Lib {
    at: 96_750_697,
    packed: 10_895_856,
    size: 37_740_976,
    sha: "9f2f73ddae8cfb7b5d9be7b84f0bfc3db07e5883d5baa78c4b658ec022b46275",
    file: "libonnxruntime.dylib",
});
#[cfg(not(any(
    all(
        windows,
        any(target_arch = "x86_64", target_arch = "aarch64", target_arch = "x86")
    ),
    all(
        any(target_os = "linux", target_os = "macos"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
)))]
const LIB: Option<Lib> = None;

static APP: OnceLock<AppHandle> = OnceLock::new();
static ON: AtomicBool = AtomicBool::new(false);
static INSTALLING: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Work {
    want: Vec<String>,
    failed: HashSet<String>,
}

fn work() -> &'static (Mutex<Work>, Condvar) {
    static W: OnceLock<(Mutex<Work>, Condvar)> = OnceLock::new();
    W.get_or_init(Default::default)
}

fn with_work<R>(f: impl FnOnce(&mut Work) -> R) -> R {
    f(&mut work().0.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Nieudany utwór czeka, póki jest na liście; wraca do kolejki po zejściu z niej albo po ponownym włączeniu.
fn set_want(w: &mut Work, ids: Vec<String>, turned_on: bool) {
    if turned_on {
        w.failed.clear();
    } else {
        w.failed.retain(|id| ids.contains(id));
    }
    w.want = ids;
}

fn home() -> Option<PathBuf> {
    let d = APP.get()?.path().app_local_data_dir().ok()?;
    Some(d.join("karaoke"))
}

fn cache() -> Option<PathBuf> {
    let d = APP.get()?.path().app_cache_dir().ok()?;
    Some(d.join("karaoke"))
}

fn lib_path() -> Option<PathBuf> {
    Some(home()?.join(LIB.as_ref()?.file))
}

fn model_path() -> Option<PathBuf> {
    Some(home()?.join(MODEL_FILE))
}

fn song(id: &str) -> Option<PathBuf> {
    Some(cache()?.join(format!("{id}.mp3")))
}

/// Sam wokal tego utworu, do podkładu z `song`; pliki sprzed suwaka wokalu go nie mają.
fn vocals_of(song: &Path) -> PathBuf {
    song.with_extension("voc.mp3")
}

fn ready(id: &str) -> bool {
    song(id).is_some_and(|p| p.is_file() && vocals_of(&p).is_file())
}

fn installed() -> bool {
    [lib_path(), model_path()]
        .iter()
        .all(|p| p.as_ref().is_some_and(|p| p.is_file()))
}

fn emit(v: Value) {
    if let Some(app) = APP.get() {
        let _ = app.emit("zenith-karaoke", v);
    }
}

/// Silnik pyta o każdy otwierany adres; przy włączonym karaoke wraca gotowy podkład i osobno wokal.
pub(crate) fn swap(url: &str) -> Option<(String, Option<String>)> {
    if !ON.load(Ordering::SeqCst) {
        return None;
    }
    let id = url
        .rsplit('/')
        .next()
        .filter(|id| crate::downloads::valid_id(id))?;
    let p = song(id).filter(|p| p.is_file())?;
    // świeża data chroni słuchany utwór przed sprzątaniem najstarszych
    let _ = std::fs::File::options()
        .append(true)
        .open(&p)
        .and_then(|f| f.set_modified(SystemTime::now()));
    let address = |p: &Path| format!("file://{}", p.display());
    let vocals = Some(vocals_of(&p)).filter(|v| v.is_file());
    Some((address(&p), vocals.as_deref().map(address)))
}

pub fn init(app: &AppHandle) {
    if APP.set(app.clone()).is_err() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("karaoke".into())
        .spawn(worker);
}

fn http() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        crate::win_proxy::wait();
        // bez gzip i brotli, bo przy Range liczą się surowe bajty pliku
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60))
            .no_gzip()
            .no_brotli()
            .build()
            .unwrap_or_default()
    })
}

struct Progress {
    total: u64,
    shown: AtomicU64,
}

impl Progress {
    fn tick(&self, done: u64) {
        let step = (self.total / 100).max(1);
        if done >= self.shown.load(Ordering::Relaxed) + step || done == self.total {
            self.shown.store(done, Ordering::Relaxed);
            emit(json!({ "kind": "install", "done": done, "total": self.total }));
        }
    }
}

async fn fetch(url: &str, at: u64, want: u64, p: &Progress) -> Result<Vec<u8>, String> {
    let r = http()
        .get(url)
        .header("Range", format!("bytes={at}-{}", at + want - 1))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if r.status().as_u16() != 206 {
        return Err(format!("http {}", r.status()));
    }
    let mut out = Vec::with_capacity(want as usize);
    let mut body = r.bytes_stream();
    while let Some(c) = body.next().await {
        out.extend_from_slice(&c.map_err(|e| e.to_string())?);
        if out.len() as u64 > want {
            return Err("unexpected size".into());
        }
        p.tick(out.len() as u64);
    }
    if out.len() as u64 != want {
        return Err("download cut short".into());
    }
    Ok(out)
}

fn sha_ok(b: &[u8], want: &str) -> bool {
    format!("{:x}", Sha256::digest(b)) == want
}

fn file_sha_ok(p: &Path, want: &str) -> bool {
    let mut h = Sha256::new();
    let read = std::fs::File::open(p).and_then(|mut f| std::io::copy(&mut f, &mut h));
    read.is_ok() && format!("{:x}", h.finalize()) == want
}

fn inflate(packed: &[u8], size: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(size);
    flate2::read::DeflateDecoder::new(packed)
        .take(size as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| e.to_string())?;
    (out.len() == size)
        .then_some(out)
        .ok_or_else(|| "bad runtime archive".into())
}

fn save(p: &Path, b: &[u8]) -> Result<(), String> {
    let tmp = p.with_extension("part");
    std::fs::write(&tmp, b).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, p).map_err(|e| e.to_string())
}

async fn install() -> Result<(), String> {
    let lib = LIB.as_ref().ok_or("unsupported")?;
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return Err("busy".into());
    }
    let r = install_from(lib).await;
    INSTALLING.store(false, Ordering::SeqCst);
    match &r {
        Ok(()) => work().1.notify_all(),
        // total 0 kończy pasek postępu w oknie także po błędzie
        Err(_) => emit(json!({ "kind": "install", "done": 0, "total": 0 })),
    }
    r
}

async fn install_from(lib: &Lib) -> Result<(), String> {
    let (lp, mp) = lib_path().zip(model_path()).ok_or("no data dir")?;
    if let Some(dir) = lp.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let p = Progress {
        total: lib.packed + MODEL_SIZE,
        shown: AtomicU64::new(0),
    };
    if !lp.is_file() {
        let packed = fetch(NUGET, lib.at, lib.packed, &p).await?;
        let raw = inflate(&packed, lib.size)?;
        if !sha_ok(&raw, lib.sha) {
            return Err("runtime checksum mismatch".into());
        }
        save(&lp, &raw)?;
    }
    if !mp.is_file() {
        // prosto na dysk i z Range: zerwanie przy 50 MB wznawia od miejsca przerwania, a nie od zera
        let part = mp.with_extension("part");
        let got = crate::downloads::fetch_part_with(http(), MODEL_URL, &part, |done, _| {
            p.tick(lib.packed + done)
        })
        .await;
        let checked = match got {
            Ok(MODEL_SIZE) if file_sha_ok(&part, MODEL_SHA) => Ok(()),
            Ok(_) => Err("model checksum mismatch".to_string()),
            Err(e) => Err(e),
        };
        if let Err(e) = checked {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
        std::fs::rename(&part, &mp).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn session() -> Result<Session, String> {
    let lib = lib_path().ok_or("no runtime")?;
    // pamiętamy tylko udany start: po doinstalowaniu Visual C++ kolejna próba ma szansę bez restartu
    static ENV: Mutex<Option<Environment>> = Mutex::new(None);
    let env = {
        let mut env = ENV.lock().unwrap_or_else(|e| e.into_inner());
        match &*env {
            Some(ready) => ready.clone(),
            None => env.insert(start(&lib)?).clone(),
        }
    };
    // połowa rdzeni zostawia zapas na odtwarzanie i okno
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2));
    Session::builder(&env)
        .map_err(|e| e.to_string())?
        .with_intra_threads(threads)
        .map_err(|e| e.to_string())?
        .commit_from_file(model_path().ok_or("no model")?)
        .map_err(|e| e.to_string())
}

fn start(lib: &Path) -> Result<Environment, String> {
    ort::init_from(lib)
        .map_err(|e| format!("runtime: {e}"))?
        .build()
        .map_err(|e| format!("runtime: {e}"))
}

fn infer(s: &mut Session, x: Vec<f32>) -> Result<Vec<f32>, String> {
    let t = Tensor::from_array(([1usize, 4, DIM_F, DIM_T], x)).map_err(|e| e.to_string())?;
    let out = s.run(ort::inputs![t]).map_err(|e| e.to_string())?;
    let (_, y) = out[0]
        .try_extract_tensor::<f32>()
        .map_err(|e| e.to_string())?;
    (y.len() == 4 * DIM_F * DIM_T)
        .then(|| y.to_vec())
        .ok_or_else(|| "model output".into())
}

/// STFT i odwrotna jak `torch.stft(center=True)` w UVR: okno Hanna, odbicie na brzegach, bez normalizacji.
struct Stft {
    fwd: Arc<dyn RealToComplex<f32>>,
    inv: Arc<dyn ComplexToReal<f32>>,
    win: Vec<f32>,
}

// indeks w sygnale dopełnionym odbiciem o N_FFT/2 z obu stron, bez powtarzania próbki brzegowej
fn reflect(i: usize, len: usize) -> usize {
    let j = i as isize - TRIM as isize;
    let j = if j < 0 { -j } else { j };
    let last = len as isize - 1;
    (if j > last { 2 * last - j } else { j }) as usize
}

impl Stft {
    fn new() -> Self {
        let mut p = RealFftPlanner::<f32>::new();
        let win = (0..N_FFT)
            .map(|n| (0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / N_FFT as f64).cos()) as f32)
            .collect();
        Stft {
            fwd: p.plan_fft_forward(N_FFT),
            inv: p.plan_fft_inverse(N_FFT),
            win,
        }
    }

    /// Kawałek CHUNK próbek obu kanałów jako wejście modelu [4, DIM_F, DIM_T]: re i im lewego, potem prawego.
    fn spec(&self, ch: [&[f32]; 2]) -> Vec<f32> {
        let mut x = vec![0f32; 4 * DIM_F * DIM_T];
        let mut frame = self.fwd.make_input_vec();
        let mut bins = self.fwd.make_output_vec();
        let mut scratch = self.fwd.make_scratch_vec();
        for (c, sig) in ch.iter().enumerate() {
            for t in 0..DIM_T {
                for (n, v) in frame.iter_mut().enumerate() {
                    *v = sig[reflect(t * HOP + n, sig.len())] * self.win[n];
                }
                let _ = self
                    .fwd
                    .process_with_scratch(&mut frame, &mut bins, &mut scratch);
                // UVR zeruje trzy najniższe pasma, bo poniżej ~25 Hz model widział tylko szum
                for (f, b) in bins.iter().enumerate().take(DIM_F).skip(3) {
                    x[(2 * c * DIM_F + f) * DIM_T + t] = b.re;
                    x[((2 * c + 1) * DIM_F + f) * DIM_T + t] = b.im;
                }
            }
        }
        x
    }

    fn wave(&self, y: &[f32]) -> [Vec<f32>; 2] {
        let mut bins = self.inv.make_input_vec();
        let mut frame = self.inv.make_output_vec();
        let mut scratch = self.inv.make_scratch_vec();
        let scale = 1.0 / N_FFT as f32;
        let mut out = [vec![0f32; CHUNK], vec![0f32; CHUNK]];
        for (c, o) in out.iter_mut().enumerate() {
            let mut acc = vec![0f32; CHUNK + N_FFT];
            let mut env = vec![0f32; CHUNK + N_FFT];
            for t in 0..DIM_T {
                bins.iter_mut().for_each(|b| *b = Complex32::default());
                for (f, b) in bins.iter_mut().enumerate().take(DIM_F) {
                    *b = Complex32::new(
                        y[(2 * c * DIM_F + f) * DIM_T + t],
                        y[((2 * c + 1) * DIM_F + f) * DIM_T + t],
                    );
                }
                bins[0].im = 0.0;
                let _ = self
                    .inv
                    .process_with_scratch(&mut bins, &mut frame, &mut scratch);
                for (n, v) in frame.iter().enumerate() {
                    acc[t * HOP + n] += v * scale * self.win[n];
                    env[t * HOP + n] += self.win[n] * self.win[n];
                }
            }
            for (i, v) in o.iter_mut().enumerate() {
                let e = env[i + TRIM];
                *v = if e > 1e-8 { acc[i + TRIM] / e } else { 0.0 };
            }
        }
        out
    }
}

type Model<'a> = dyn FnMut(Vec<f32>) -> Result<Vec<f32>, String> + 'a;

// nieudana zwykła alokacja to abort całej aplikacji, którego catch_unwind w worker() nie złapie
fn zeros(len: usize) -> Result<Vec<f32>, String> {
    let mut v = Vec::new();
    v.try_reserve_exact(len)
        .map_err(|_| "out of memory".to_string())?;
    v.resize(len, 0.0);
    Ok(v)
}

/// Podkład przeplatany i wokal jako osobne kanały: to, co zostało z oryginału po odjęciu podkładu.
#[derive(Debug, PartialEq)]
struct Split {
    backing: Vec<f32>,
    vocals: [Vec<f32>; 2],
}

/// Kawałki po 5,9 s z zakładką N_FFT/2, jak w UVR; z każdego zostaje środek bez zniekształconych brzegów.
fn mdx(
    pcm: Vec<f32>,
    model: &mut Model<'_>,
    progress: &dyn Fn(f32),
    stop: &dyn Fn() -> bool,
) -> Result<Split, String> {
    let n = pcm.len() / 2;
    if n == 0 {
        return Err("empty".into());
    }
    let pad = GEN - n % GEN;
    let len = TRIM + n + pad + TRIM;
    let mut ch = [zeros(len)?, zeros(len)?];
    for (i, [l, r]) in pcm.as_chunks::<2>().0.iter().enumerate() {
        ch[0][TRIM + i] = *l;
        ch[1][TRIM + i] = *r;
    }
    drop(pcm);
    let stft = Stft::new();
    let count = (n + pad) / GEN;
    let mut out = zeros(2 * (n + pad))?;
    for k in 0..count {
        if stop() {
            return Err("cancelled".into());
        }
        let at = k * GEN;
        let y = model(stft.spec([&ch[0][at..at + CHUNK], &ch[1][at..at + CHUNK]]))?;
        let w = stft.wave(&y);
        for i in 0..GEN {
            out[2 * (at + i)] = w[0][TRIM + i];
            out[2 * (at + i) + 1] = w[1][TRIM + i];
        }
        progress((k + 1) as f32 / count as f32);
    }
    out.truncate(2 * n);
    let peak = out.iter().fold(1f32, |m, v| m.max(v.abs()));
    out.iter_mut().for_each(|v| *v /= peak);
    // w miejscu, bo trzeci bufor na cały utwór przekroczyłby szczyt pamięci z MAX_SECS
    for (c, v) in ch.iter_mut().enumerate() {
        v.drain(..TRIM);
        v.truncate(n);
        for (i, x) in v.iter_mut().enumerate() {
            *x = *x / peak - out[2 * i + c];
        }
    }
    Ok(Split {
        backing: out,
        vocals: ch,
    })
}

// pakiet musi pasować do architektury tej kopii Zenitha, nie systemu: wersja x86 na Windows x64 potrzebuje x86
fn vc_redist() -> Option<(&'static str, &'static str)> {
    if !cfg!(windows) {
        return None;
    }
    match std::env::consts::ARCH {
        "x86_64" => Some(("x64", "https://aka.ms/vc14/vc_redist.x64.exe")),
        "aarch64" => Some(("ARM64", "https://aka.ms/vc14/vc_redist.arm64.exe")),
        "x86" => Some(("x86", "https://aka.ms/vc14/vc_redist.x86.exe")),
        _ => None,
    }
}

fn failed_event(id: &str, e: &str) -> serde_json::Value {
    let vc = e
        .starts_with("runtime")
        .then(vc_redist)
        .flatten()
        .map(|(arch, url)| json!({ "arch": arch, "url": url }));
    json!({ "kind": "failed", "id": id, "error": e, "vc": vc })
}

fn wanted(id: &str) -> bool {
    ON.load(Ordering::SeqCst) && with_work(|w| w.want.iter().any(|x| x == id))
}

fn next_job(w: &Work) -> Option<String> {
    if !ON.load(Ordering::SeqCst) || INSTALLING.load(Ordering::SeqCst) || !installed() {
        return None;
    }
    w.want
        .iter()
        .find(|id| !w.failed.contains(*id) && !ready(id))
        .cloned()
}

fn separate(id: &str, sess: &mut Option<Session>) -> Result<(), String> {
    let app = APP.get().ok_or("no app")?.clone();
    let url =
        tauri::async_runtime::block_on(crate::stream::get_stream_url(app, id.to_string(), None))?
            .ok_or("no stream")?;
    let stop = || !wanted(id);
    emit(json!({ "kind": "progress", "id": id, "value": 0.0 }));
    let pcm = crate::native_audio::pcm(&url, SR, MAX_SECS, &stop)?;
    if sess.is_none() {
        *sess = Some(session()?);
    }
    let s = sess.as_mut().ok_or("no session")?;
    let Split { backing, vocals } = mdx(
        pcm,
        &mut |x| infer(s, x),
        &|v| emit(json!({ "kind": "progress", "id": id, "value": v })),
        &stop,
    )?;
    let out = song(id).ok_or("no cache dir")?;
    let dir = out.parent().ok_or("no cache dir")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = out.with_extension("part");
    let write = |pcm: &[f32], to: &Path| {
        crate::audio_export::mp3_from_pcm(pcm, SR, &tmp)?;
        std::fs::rename(&tmp, to).map_err(|e| e.to_string())
    };
    write(&backing, &out)?;
    let mut pcm = backing;
    for (i, [l, r]) in pcm.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        (*l, *r) = (vocals[0][i], vocals[1][i]);
    }
    write(&pcm, &vocals_of(&out))?;
    prune(dir);
    Ok(())
}

/// Kasuje najdawniej słuchane utwory ponad limit i oddaje, ile bajtów zostało.
fn prune(dir: &Path) -> u64 {
    let limit = LIMIT_MB.load(Ordering::Relaxed) * 1_000_000;
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = rd
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.ends_with(".mp3") && !name.ends_with(".voc.mp3")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut kept = 0;
    for (_, p) in files {
        let voice = vocals_of(&p);
        let size = |p: &Path| p.metadata().map_or(0, |m| m.len());
        let both = size(&p) + size(&voice);
        if kept + both <= limit {
            kept += both;
            continue;
        }
        let _ = std::fs::remove_file(voice);
        let _ = std::fs::remove_file(p);
    }
    kept
}

/// Nowy limit działa od razu; wraca miejsce zajęte przez przygotowane utwory, w bajtach.
#[tauri::command(async)]
pub fn karaoke_limit(webview: tauri::Webview, mb: u64) -> Result<u64, String> {
    crate::auth_store::main_window_only(&webview)?;
    LIMIT_MB.store(mb, Ordering::Relaxed);
    Ok(cache().map_or(0, |d| prune(&d)))
}

fn worker() {
    if let Some(Ok(rd)) = cache().map(std::fs::read_dir) {
        for e in rd.flatten() {
            if e.path().extension().is_some_and(|x| x == "part") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let mut sess: Option<Session> = None;
    loop {
        let id = {
            let (m, cv) = work();
            let mut w = m.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(id) = next_job(&w) {
                    break id;
                }
                w = cv.wait(w).unwrap_or_else(|e| e.into_inner());
            }
        };
        let r = std::panic::catch_unwind(AssertUnwindSafe(|| separate(&id, &mut sess)))
            .unwrap_or_else(|_| Err("crashed".into()));
        match r {
            Ok(()) => emit(json!({ "kind": "ready", "id": id })),
            Err(e) if e == "cancelled" => {}
            Err(e) => {
                if e == "crashed" || e.starts_with("runtime") {
                    sess = None;
                }
                crate::diag::warn(format!("[Zenith] karaoke {id}: {e}"));
                with_work(|w| w.failed.insert(id.clone()));
                emit(failed_event(&id, &e));
            }
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KaraokeStatus {
    supported: bool,
    installed: bool,
    download_mb: u64,
}

#[tauri::command(async)]
pub fn karaoke_status(webview: tauri::Webview) -> Result<KaraokeStatus, String> {
    crate::auth_store::main_window_only(&webview)?;
    Ok(KaraokeStatus {
        supported: LIB.is_some(),
        installed: installed(),
        download_mb: LIB
            .as_ref()
            .map_or(0, |l| (l.packed + MODEL_SIZE).div_ceil(1_000_000)),
    })
}

#[tauri::command]
pub async fn karaoke_install(webview: tauri::Webview) -> Result<(), String> {
    crate::auth_store::main_window_only(&webview)?;
    install().await
}

/// Okno podaje bieżący utwór i kilka następnych; wraca lista tych, które mają już wersję bez wokalu.
#[tauri::command]
pub fn karaoke_set(
    webview: tauri::Webview,
    on: bool,
    ids: Vec<String>,
    vocals: f32,
    limit_mb: u64,
) -> Result<Vec<String>, String> {
    crate::auth_store::main_window_only(&webview)?;
    LIMIT_MB.store(limit_mb, Ordering::Relaxed);
    crate::native_audio::set_vocals(vocals);
    let ids: Vec<String> = ids
        .into_iter()
        .filter(|id| crate::downloads::valid_id(id))
        .take(4)
        .collect();
    let was_on = ON.swap(on, Ordering::SeqCst);
    let done = ids.iter().filter(|id| ready(id)).cloned().collect();
    with_work(|w| set_want(w, ids, on && !was_on));
    work().1.notify_all();
    Ok(done)
}

#[tauri::command(async)]
pub fn karaoke_remove(webview: tauri::Webview) -> Result<(), String> {
    crate::auth_store::main_window_only(&webview)?;
    ON.store(false, Ordering::SeqCst);
    with_work(|w| {
        w.want.clear();
        w.failed.clear();
    });
    // załadowanej biblioteki Windows nie usunie; zostanie do restartu, a model i utwory znikną od razu
    for d in [cache(), home()].into_iter().flatten() {
        let _ = std::fs::remove_dir_all(d);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_runtime_that_will_not_load_points_to_the_matching_redistributable() {
        let ev = super::failed_event("a", "runtime: LoadLibraryExW failed");
        let other = super::failed_event("a", "too long");
        assert!(other["vc"].is_null());
        if cfg!(all(windows, target_arch = "x86_64")) {
            assert_eq!(ev["vc"]["arch"], "x64");
            assert_eq!(ev["vc"]["url"], "https://aka.ms/vc14/vc_redist.x64.exe");
        }
        if !cfg!(windows) {
            assert!(ev["vc"].is_null());
        }
    }

    #[test]
    fn songs_heard_long_ago_go_first_when_space_runs_out() {
        let dir = std::env::temp_dir().join(format!("zenith-karaoke-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (age, id) in [(30, "stary"), (20, "sredni"), (10, "nowy")] {
            let p = dir.join(format!("{id}.mp3"));
            std::fs::write(vocals_of(&p), vec![0; 400_000]).unwrap();
            let f = std::fs::File::create(&p).unwrap();
            f.set_len(400_000).unwrap();
            f.set_modified(SystemTime::now() - std::time::Duration::from_secs(age))
                .unwrap();
        }
        let before = LIMIT_MB.swap(2, Ordering::Relaxed);
        let left = prune(&dir);
        LIMIT_MB.store(before, Ordering::Relaxed);
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        names.sort();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(left, 1_600_000);
        assert_eq!(
            names,
            ["nowy.mp3", "nowy.voc.mp3", "sredni.mp3", "sredni.voc.mp3"]
        );
    }

    #[test]
    fn a_buffer_too_big_for_memory_is_an_error_not_a_crash() {
        assert_eq!(super::zeros(4), Ok(vec![0.0; 4]));
        assert_eq!(super::zeros(usize::MAX / 2), Err("out of memory".into()));
    }

    #[test]
    fn a_failed_song_is_retried_once_it_leaves_the_list_or_karaoke_is_turned_on_again() {
        let mut w = super::Work::default();
        super::set_want(&mut w, vec!["a".into(), "b".into()], true);
        w.failed.insert("a".into());
        super::set_want(&mut w, vec!["a".into(), "c".into()], false);
        assert!(
            w.failed.contains("a"),
            "no retry loop while it stays queued"
        );
        super::set_want(&mut w, vec!["c".into()], false);
        assert!(w.failed.is_empty());
        w.failed.insert("c".into());
        super::set_want(&mut w, vec!["c".into()], true);
        assert!(w.failed.is_empty());
    }

    use super::*;

    fn sine(secs: f32, hz: f32) -> Vec<f32> {
        (0..(secs * SR as f32) as usize)
            .flat_map(|i| {
                let v = 0.5 * (std::f32::consts::TAU * hz * i as f32 / SR as f32).sin();
                [v, -v]
            })
            .collect()
    }

    #[test]
    fn a_model_that_changes_nothing_gives_the_song_back() {
        let pcm = sine(7.5, 1000.0);
        let mut calls = 0;
        let out = mdx(
            pcm.clone(),
            &mut |x| {
                calls += 1;
                Ok(x)
            },
            &|_| {},
            &|| false,
        )
        .unwrap()
        .backing;
        assert_eq!(out.len(), pcm.len());
        assert_eq!(calls, (pcm.len() / 2).div_ceil(GEN));
        let errs: Vec<f32> = out.iter().zip(&pcm).map(|(a, b)| (a - b).abs()).collect();
        let max = |e: &[f32]| e.iter().fold(0f32, |m, v| m.max(*v));
        // ostry początek i koniec tracą pasma spoza modelu, a w środku zgodność jest pełna, także na stykach kawałków
        let inner = max(&errs[2 * N_FFT..errs.len() - 2 * N_FFT]);
        assert!(inner < 1e-3, "inner error {inner}");
        assert!(max(&errs) < 0.02);
    }

    #[test]
    fn backing_and_vocals_add_up_to_the_song() {
        let pcm = sine(3.0, 1000.0);
        // model, który uznaje jedną trzecią dźwięku za podkład, a trzykrotny wynik przekracza pełną skalę
        for (share, peak) in [(1.0 / 3.0, 1.0), (3.0, 1.5)] {
            let mut model = |x: Vec<f32>| Ok(x.iter().map(|v| v * share).collect());
            let s = mdx(pcm.clone(), &mut model, &|_| {}, &|| false).unwrap();
            let loudest = s.backing.iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!(loudest <= 1.0, "{loudest}");
            for i in (2 * N_FFT..pcm.len() / 2 - 2 * N_FFT).step_by(97) {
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
        let pcm = sine(1.0, 440.0);
        let stopped = mdx(pcm.clone(), &mut |x| Ok(x), &|_| {}, &|| true);
        assert_eq!(stopped, Err("cancelled".into()));
        let failed = mdx(pcm, &mut |_| Err("boom".into()), &|_| {}, &|| false);
        assert_eq!(failed, Err("boom".into()));
        assert!(mdx(Vec::new(), &mut |x| Ok(x), &|_| {}, &|| false).is_err());
    }

    #[test]
    fn edges_mirror_without_repeating_the_first_sample() {
        assert_eq!(reflect(TRIM, 10_000), 0);
        assert_eq!(reflect(TRIM - 1, 10_000), 1);
        assert_eq!(reflect(0, 10_000), TRIM);
        assert_eq!(reflect(TRIM + 9_999, 10_000), 9_999);
        assert_eq!(reflect(TRIM + 10_000, 10_000), 9_998);
    }

    #[test]
    fn the_runtime_must_inflate_to_the_pinned_size() {
        use std::io::Write;
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&[7u8; 1000]).unwrap();
        let packed = z.finish().unwrap();
        assert_eq!(inflate(&packed, 1000).unwrap().len(), 1000);
        assert!(inflate(&packed, 999).is_err());
        assert!(inflate(&packed, 1001).is_err());
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(sha_ok(b"abc", abc));
        let f = std::env::temp_dir().join(format!("zenith-sha-{}.part", std::process::id()));
        std::fs::write(&f, b"abc").unwrap();
        assert!(file_sha_ok(&f, abc) && !file_sha_ok(&f, &abc.replace('b', "c")));
        let _ = std::fs::remove_file(&f);
        assert!(!file_sha_ok(&f, abc));
    }

    #[test]
    fn nothing_is_swapped_while_karaoke_is_off() {
        ON.store(false, Ordering::SeqCst);
        assert_eq!(swap("http://127.0.0.1:1/stream/t/dQw4w9WgXcQ"), None);
        #[cfg(all(windows, target_arch = "x86_64"))]
        assert!(LIB.is_some());
    }

    // KARAOKE_ORT=ścieżka do onnxruntime.dll, KARAOKE_MODEL=ścieżka do modelu; prawdziwy przebieg na tonie testowym
    #[test]
    #[ignore]
    fn the_real_model_runs_through_onnx_runtime() {
        let lib = std::env::var("KARAOKE_ORT").unwrap();
        let model = std::env::var("KARAOKE_MODEL").unwrap();
        let env = start(Path::new(&lib)).unwrap();
        let mut s = Session::builder(&env)
            .unwrap()
            .commit_from_file(model)
            .unwrap();
        let pcm = sine(8.0, 220.0);
        let t = std::time::Instant::now();
        let out = mdx(pcm.clone(), &mut |x| infer(&mut s, x), &|_| {}, &|| false)
            .unwrap()
            .backing;
        eprintln!("8 s in {:?}", t.elapsed());
        assert_eq!(out.len(), pcm.len());
        assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
        let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
        eprintln!("rms in {} out {}", rms(&pcm), rms(&out));
        assert!(
            rms(&out) > 0.05,
            "a plain tone is not a voice, so most of it must stay"
        );
    }
}
