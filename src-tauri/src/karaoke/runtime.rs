use futures_util::StreamExt;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use super::net::Net;

// pakiet NuGet jest niezmienny po publikacji, więc położenie pliku w nim też; pobieramy tylko jego bajty
struct Part {
    pkg: &'static str,
    at: u64,
    packed: u64,
    size: usize,
    sha: &'static str,
    file: &'static str,
}

struct Runtime {
    /// Podkatalog na wersję: załadowanej biblioteki Windows nie pozwala podmienić.
    dir: &'static str,
    /// Najpierw sam ONNX Runtime, dalej WebGPU z tym, czego potrzebuje.
    parts: &'static [Part],
}

#[cfg(any(all(windows, not(target_arch = "x86")), target_os = "linux"))]
mod pkg {
    pub const ORT: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.32.0/microsoft.ml.onnxruntime.1.32.0.nupkg";
    pub const GPU: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime.ep.webgpu/0.6.0/microsoft.ml.onnxruntime.ep.webgpu.0.6.0.nupkg";
}
// wersja 1.32 nie ma Windowsa 32-bit ani Intela na Macu, a na Apple Silicon wymaga macOS 14
#[cfg(any(all(windows, target_arch = "x86"), target_os = "macos"))]
mod pkg {
    pub const ORT: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.22.1/microsoft.ml.onnxruntime.1.22.1.nupkg";
}

#[cfg(all(windows, target_arch = "x86_64"))]
const RUNTIME: Option<Runtime> = Some(Runtime {
    dir: "1.32",
    parts: &[
        Part {
            pkg: pkg::ORT,
            at: 171_375_657,
            packed: 7_192_376,
            size: 20_602_168,
            sha: "348c3d29d6995eee37e3451825eaddb7ea7400be3afda6ca2286b12bc775f042",
            file: "onnxruntime.dll",
        },
        Part {
            pkg: pkg::GPU,
            at: 12_331_916,
            packed: 5_867_938,
            size: 14_026_040,
            sha: "6bf102c322d6bad5b1b5a04b0b0c3d43191f70f428ad1d6b4c43719674fc57d9",
            file: "onnxruntime_providers_webgpu.dll",
        },
        Part {
            pkg: pkg::GPU,
            at: 4_362_588,
            packed: 7_969_242,
            size: 17_986_360,
            sha: "d833eb71611ae86bcfe73092f8daf5d89c1c084f3b31719b53f9884da64842ba",
            file: "dxcompiler.dll",
        },
    ],
});
#[cfg(all(windows, target_arch = "aarch64"))]
const RUNTIME: Option<Runtime> = Some(Runtime {
    dir: "1.32",
    parts: &[
        Part {
            pkg: pkg::ORT,
            at: 159_012_461,
            packed: 6_884_614,
            size: 19_053_920,
            sha: "d9db6113549a3bd1eae55dbcb96bd95ee1f35c2823f39a42972664abab6517d2",
            file: "onnxruntime.dll",
        },
        Part {
            pkg: pkg::GPU,
            at: 31_189_017,
            packed: 5_812_657,
            size: 14_544_224,
            sha: "1a8d55c7141c6588472ccd073c27fb238ce9934954da4238979c1542adf6a94d",
            file: "onnxruntime_providers_webgpu.dll",
        },
        Part {
            pkg: pkg::GPU,
            at: 22_240_741,
            packed: 8_948_188,
            size: 22_285_624,
            sha: "a4336c4ff2fa4990f262a055df76ca1b7d13912dced60134565aa94d75b585b3",
            file: "dxcompiler.dll",
        },
    ],
});
#[cfg(all(windows, target_arch = "x86"))]
const RUNTIME: Option<Runtime> = Some(Runtime {
    dir: "",
    parts: &[Part {
        pkg: pkg::ORT,
        at: 117_005_319,
        packed: 4_149_132,
        size: 10_881_584,
        sha: "9bca9f2fa4204438e2d7105a9b13ff4edfb9293bde3066867001ba3b27b73491",
        file: "onnxruntime.dll",
    }],
});
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const RUNTIME: Option<Runtime> = Some(Runtime {
    dir: "1.32",
    parts: &[
        Part {
            pkg: pkg::ORT,
            at: 132_385_594,
            packed: 13_161_265,
            size: 34_824_680,
            sha: "4213d6d8c42ac4754865849cb139d31fc39127db6a326babf90bbc81a6eb52fc",
            file: "libonnxruntime.so",
        },
        Part {
            pkg: pkg::GPU,
            at: 37_001_764,
            packed: 7_221_991,
            size: 17_387_560,
            sha: "5b711b9dcececc2d08ffb33d3847df4c7d24804c2d1ff93aa26d2d11891c9916",
            file: "libonnxruntime_providers_webgpu.so",
        },
    ],
});
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const RUNTIME: Option<Runtime> = Some(Runtime {
    dir: "1.32",
    parts: &[
        Part {
            pkg: pkg::ORT,
            at: 121_475_244,
            packed: 10_908_162,
            size: 27_165_936,
            sha: "fd1db07c49cb1ad11370ef4393a405eef959fa9622fb5b2880f85d025757e719",
            file: "libonnxruntime.so",
        },
        Part {
            pkg: pkg::GPU,
            at: 44_223_847,
            packed: 6_349_488,
            size: 14_778_272,
            sha: "f883094e682f385177cc1ff536005166d18dea8647daeb3d4ae0d030f0fce659",
            file: "libonnxruntime_providers_webgpu.so",
        },
    ],
});
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const RUNTIME: Option<Runtime> = Some(Runtime {
    dir: "",
    parts: &[Part {
        pkg: pkg::ORT,
        at: 87_390_275,
        packed: 9_360_348,
        size: 33_548_864,
        sha: "36a46aeb65eee6618daded125577192514d058d0cce6adc4892bc1bcc77cb9be",
        file: "libonnxruntime.dylib",
    }],
});
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const RUNTIME: Option<Runtime> = Some(Runtime {
    dir: "",
    parts: &[Part {
        pkg: pkg::ORT,
        at: 96_750_697,
        packed: 10_895_856,
        size: 37_740_976,
        sha: "9f2f73ddae8cfb7b5d9be7b84f0bfc3db07e5883d5baa78c4b658ec022b46275",
        file: "libonnxruntime.dylib",
    }],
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
const RUNTIME: Option<Runtime> = None;

pub const SUPPORTED: bool = RUNTIME.is_some();
pub const GPU: bool = matches!(
    RUNTIME,
    Some(Runtime {
        parts: [_, _, ..],
        ..
    })
);

fn dir() -> Option<PathBuf> {
    Some(super::home()?.join(RUNTIME.as_ref()?.dir))
}

fn parts() -> &'static [Part] {
    const PARTS: &[Part] = match RUNTIME {
        Some(r) => r.parts,
        None => &[],
    };
    PARTS
}

fn missing() -> impl Iterator<Item = &'static Part> {
    let dir = dir();
    parts()
        .iter()
        .filter(move |p| !dir.as_ref().is_some_and(|d| d.join(p.file).is_file()))
}

pub fn runtime_ready() -> bool {
    SUPPORTED && missing().next().is_none()
}

/// Biblioteka ONNX Runtime, którą wczytuje proces liczący.
pub fn lib() -> Option<PathBuf> {
    Some(dir()?.join(parts().first()?.file))
}

pub fn model_path(net: &Net) -> Option<PathBuf> {
    Some(super::home()?.join(net.file))
}

pub fn model_ready(net: &Net) -> bool {
    model_path(net).is_some_and(|p| p.is_file())
}

/// Ile bajtów brakuje, żeby policzyć utwór tym modelem.
pub fn to_download(net: &Net) -> u64 {
    let model = if model_ready(net) { 0 } else { net.size };
    model + missing().map(|p| p.packed).sum::<u64>()
}

fn http() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        crate::win_proxy::wait();
        // bez gzip i brotli, bo przy Range liczą się surowe bajty pliku
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(20))
            .no_gzip()
            .no_brotli()
            .build()
            .unwrap_or_default()
    })
}

struct Progress {
    kind: &'static str,
    total: u64,
    shown: AtomicU64,
}

impl Progress {
    fn tick(&self, done: u64) {
        let step = (self.total / 100).max(1);
        if done >= self.shown.load(Ordering::Relaxed) + step || done == self.total {
            self.shown.store(done, Ordering::Relaxed);
            super::emit(json!({ "kind": self.kind, "done": done, "total": self.total }));
        }
    }
}

async fn fetch(part: &Part, before: u64, p: &Progress) -> Result<Vec<u8>, String> {
    let r = http()
        .get(part.pkg)
        .header(
            "Range",
            format!("bytes={}-{}", part.at, part.at + part.packed - 1),
        )
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if r.status().as_u16() != 206 {
        return Err(format!("http {}", r.status()));
    }
    let mut out = Vec::with_capacity(part.packed as usize);
    let mut body = r.bytes_stream();
    while let Some(c) = body.next().await {
        out.extend_from_slice(&c.map_err(|e| e.to_string())?);
        if out.len() as u64 > part.packed {
            return Err("unexpected size".into());
        }
        p.tick(before + out.len() as u64);
    }
    if out.len() as u64 != part.packed {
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

/// Dociąga brakujące pliki: ONNX Runtime i podane modele, ze wspólnym postępem.
pub async fn install(nets: &[&Net], kind: &'static str) -> Result<(), String> {
    let dir = dir().ok_or("unsupported")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let nets = || nets.iter().filter(|n| !model_ready(n));
    let p = Progress {
        kind,
        total: missing().map(|p| p.packed).sum::<u64>() + nets().map(|n| n.size).sum::<u64>(),
        shown: AtomicU64::new(0),
    };
    let mut done = 0;
    for part in missing() {
        let mut got = fetch(part, done, &p).await;
        // kilka MB, więc po zerwaniu taniej zacząć ten plik od nowa niż przerwać całą instalację
        for wait in [2, 8] {
            if got.is_err() {
                tokio::time::sleep(Duration::from_secs(wait)).await;
                got = fetch(part, done, &p).await;
            }
        }
        let raw = inflate(&got?, part.size)?;
        if !sha_ok(&raw, part.sha) {
            return Err("runtime checksum mismatch".into());
        }
        save(&dir.join(part.file), &raw)?;
        done += part.packed;
    }
    forget_old_runtime(&dir);
    for net in nets() {
        fetch_model(net, |got| p.tick(done + got)).await?;
        done += net.size;
    }
    Ok(())
}

async fn fetch_model(net: &Net, mut progress: impl FnMut(u64)) -> Result<(), String> {
    let mp = model_path(net).ok_or("no data dir")?;
    // prosto na dysk i z Range: po zerwaniu część zostaje i następna próba, też po restarcie, idzie dalej
    let part = mp.with_extension("part");
    let have = std::fs::metadata(&part).map_or(0, |m| m.len());
    let size = if have == net.size {
        have
    } else {
        let from = if have < net.size { have } else { 0 };
        let got = |got, _| progress(got);
        crate::downloads::fetch_part_with(http(), net.url, &part, from, got).await?
    };
    if size != net.size || !file_sha_ok(&part, net.sha) {
        let _ = std::fs::remove_file(&part);
        return Err("model checksum mismatch".into());
    }
    std::fs::rename(&part, &mp).map_err(|e| e.to_string())
}

// wersja sprzed podkatalogów leżała obok modelu i nikt już jej nie wczyta
fn forget_old_runtime(dir: &Path) {
    if let Some(home) = super::home().filter(|h| h != dir) {
        for p in parts() {
            let _ = std::fs::remove_file(home.join(p.file));
        }
    }
}

pub struct Engine {
    run: Session,
    pub net: &'static Net,
    pub gpu: bool,
}

impl Engine {
    pub fn open_at(
        lib: &Path,
        model: &Path,
        net: &'static Net,
        gpu: bool,
    ) -> Result<Engine, String> {
        Engine::with(&start(lib)?, model, net, gpu)
    }

    fn with(
        env: &Environment,
        model: &Path,
        net: &'static Net,
        gpu: bool,
    ) -> Result<Engine, String> {
        // połowa rdzeni zostawia zapas na odtwarzanie i okno
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2));
        let b = Session::builder(env)
            .map_err(|e| e.to_string())?
            .with_intra_threads(threads)
            .map_err(|e| e.to_string())?
            // bez tego wątki kręcą się w pustej pętli, czekając na kartę albo następny kawałek
            .with_intra_op_spinning(false)
            .map_err(|e| e.to_string())?
            // pamięć wraca do systemu po każdym kawałku; na procesorze szczyt spada z 2,2 do 0,8 GB
            .with_memory_pattern(false)
            .map_err(|e| e.to_string())?
            .with_config_entry("session.enable_cpu_mem_arena", "0")
            .map_err(|e| e.to_string())?;
        let (mut b, gpu) = if gpu { on_gpu(b, env)? } else { (b, false) };
        let run = b.commit_from_file(model).map_err(|e| e.to_string())?;
        Ok(Engine { run, net, gpu })
    }

    pub fn infer(&mut self, x: Vec<f32>) -> Result<Vec<f32>, String> {
        let (f, t) = (self.net.dim_f, self.net.dim_t);
        let x = Tensor::from_array(([1usize, 4, f, t], x)).map_err(|e| e.to_string())?;
        let out = self.run.run(ort::inputs![x]).map_err(|e| e.to_string())?;
        let (_, y) = out[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        (y.len() == 4 * f * t)
            .then(|| y.to_vec())
            .ok_or_else(|| "model output".into())
    }
}

type Builder = ort::session::builder::SessionBuilder;

/// Pierwsza karta, którą widzi WebGPU; bez niej zostaje procesor.
#[cfg(any(all(windows, not(target_arch = "x86")), target_os = "linux"))]
fn on_gpu(b: Builder, env: &Environment) -> Result<(Builder, bool), String> {
    let card: Vec<_> = env
        .devices()
        .filter(|d| d.ep().is_ok_and(|n| n.to_lowercase().contains("webgpu")))
        .take(1)
        .collect();
    if card.is_empty() {
        return Ok((b, false));
    }
    // domyślne „bucket” zaokrągla bufory w górę; ta sama prędkość i wynik, a pamięci karty 230 MB mniej
    let b = b
        .with_devices(card, None)
        .map_err(|e| e.to_string())?
        .with_config_entry(
            "ep.webgpuexecutionprovider.storageBufferCacheMode",
            "simple",
        );
    Ok((b.map_err(|e| e.to_string())?, true))
}
#[cfg(not(any(all(windows, not(target_arch = "x86")), target_os = "linux")))]
fn on_gpu(b: Builder, _env: &Environment) -> Result<(Builder, bool), String> {
    Ok((b, false))
}

fn start(lib: &Path) -> Result<Environment, String> {
    let env = ort::init_from(lib)
        .map_err(|e| format!("runtime: {e}"))?
        .build()
        .map_err(|e| format!("runtime: {e}"))?;
    #[cfg(any(all(windows, not(target_arch = "x86")), target_os = "linux"))]
    {
        let plugin = lib.with_file_name(parts()[1].file);
        if let Err(e) = env.register_ep_library("webgpu", plugin) {
            crate::diag::warn(format!("[Zenith] karaoke stays on the processor: {e}"));
        }
    }
    Ok(env)
}

#[cfg(test)]
mod tests {
    use super::super::net::{
        tests::{both, sine},
        NETS,
    };
    use super::*;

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

    // KARAOKE_ORT=ścieżka do onnxruntime.dll, KARAOKE_MODELS=katalog z modelami; prawdziwy przebieg na tonie testowym
    #[test]
    #[ignore]
    fn the_real_models_run_through_onnx_runtime() {
        let lib = std::env::var("KARAOKE_ORT").unwrap();
        let models = PathBuf::from(std::env::var("KARAOKE_MODELS").unwrap());
        let env = start(Path::new(&lib)).unwrap();
        let rms = |v: &[f32]| (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
        for net in &NETS {
            for gpu in [true, false] {
                let mut e = Engine::with(&env, &models.join(net.file), net, gpu).unwrap();
                let pcm = sine(8.0, 220.0);
                let t = std::time::Instant::now();
                let [out, _] = both(net, &pcm, &mut |x| e.infer(x), false).unwrap();
                let (a, b) = (rms(&pcm), rms(&out));
                eprintln!(
                    "{} gpu {}: 8 s in {:?}, {a} -> {b}",
                    net.id,
                    e.gpu,
                    t.elapsed()
                );
                assert_eq!(out.len(), pcm.len());
                assert!(out.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
                assert!(
                    b > 0.05,
                    "a plain tone is not a voice, so most of it must stay"
                );
            }
        }
    }
}
