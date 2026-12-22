//! Karaoke: wokal wycinany na tym komputerze sieciami z `net`, które liczy ONNX Runtime na karcie albo procesorze.
// model i ONNX Runtime ważą razem od 60 do 485 MB, więc pobierają się dopiero po włączeniu karaoke

mod job;
mod net;
mod runtime;

pub use job::run_child;
use job::Worker;
use net::{Net, NETS, SR};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

// 10 minut to ~420 MB próbek w szczycie; dłuższe są mixami, a nie piosenkami do śpiewania
// na 32 bitach połowa, bo tyle ciągłych bloków po ~200 MB rzadko mieści się w przestrzeni adresowej
const MAX_SECS: u32 = if cfg!(target_pointer_width = "32") {
    300
} else {
    600
};
/// Ten sam napis oddaje dekoder, gdy długość wyszła dopiero w trakcie czytania.
const TOO_LONG: &str = "too long";
/// Po tylu sekundach bez pracy model znika z pamięci: duży zajmuje jej kilkaset MB.
const IDLE: Duration = Duration::from_secs(30);

/// Ile miejsca mogą zająć przygotowane utwory, w MB; prawdziwą wartość podaje okno.
static LIMIT_MB: AtomicU64 = AtomicU64::new(512);
/// Wybrany model jako numer w `NETS`.
static NET: AtomicUsize = AtomicUsize::new(0);
static USE_GPU: AtomicBool = AtomicBool::new(true);
/// Karta zawiodła w tej sesji, więc reszta utworów liczy się na procesorze.
static GPU_FAILED: AtomicBool = AtomicBool::new(false);

static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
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
    let d = crate::host::local_data_dir().ok()?;
    Some(d.join("karaoke"))
}

fn cache() -> Option<PathBuf> {
    let d = crate::host::cache_dir().ok()?;
    Some(d.join("karaoke"))
}

fn chosen() -> &'static Net {
    &NETS[NET.load(Ordering::Relaxed)]
}

fn net_of(id: &str) -> Result<&'static Net, String> {
    NETS.iter()
        .find(|n| n.id == id)
        .ok_or("unknown model".into())
}

/// Podkład policzony wybranym modelem; lekki był pierwszy i jego pliki nie mają nazwy modelu.
fn song_by(net: &Net, id: &str) -> Option<PathBuf> {
    let name = if std::ptr::eq(net, &NETS[0]) {
        format!("{id}.mp3")
    } else {
        format!("{id}.{}.mp3", net.id)
    };
    Some(cache()?.join(name))
}

fn song(id: &str) -> Option<PathBuf> {
    song_by(chosen(), id)
}

/// Sam wokal tego utworu, do podkładu z `song`; pliki sprzed suwaka wokalu go nie mają.
fn vocals_of(song: &Path) -> PathBuf {
    song.with_extension("voc.mp3")
}

fn ready(id: &str) -> bool {
    song(id).is_some_and(|p| p.is_file() && vocals_of(&p).is_file())
}

fn emit(v: Value) {
    crate::host::emit("zenith-karaoke", v);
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

pub fn init() {
    if STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("karaoke".into())
        .spawn(worker);
}

async fn install(net: Option<&Net>) -> Result<(), String> {
    if INSTALLING.swap(true, Ordering::SeqCst) {
        return Err("busy".into());
    }
    let r = runtime::install(net).await;
    INSTALLING.store(false, Ordering::SeqCst);
    match &r {
        Ok(()) => work().1.notify_all(),
        // total 0 kończy pasek postępu w oknie także po błędzie
        Err(_) => emit(json!({ "kind": "install", "done": 0, "total": 0 })),
    }
    r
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
    let max_min = (e == TOO_LONG).then_some(MAX_SECS / 60);
    json!({ "kind": "failed", "id": id, "error": e, "vc": vc, "maxMin": max_min })
}

fn wanted(id: &str) -> bool {
    ON.load(Ordering::SeqCst) && with_work(|w| still_first(w, id, ready))
}

/// Utwór z dalszej części kolejki ustępuje grającemu, gdy ten nie ma jeszcze podkładu.
fn still_first(w: &Work, id: &str, ready: impl Fn(&str) -> bool) -> bool {
    let waits = |now: &String| now != id && !w.failed.contains(now) && !ready(now);
    w.want.iter().any(|x| x == id) && !w.want.first().is_some_and(waits)
}

fn next_job(w: &Work) -> Option<String> {
    if !ON.load(Ordering::SeqCst)
        || INSTALLING.load(Ordering::SeqCst)
        || !runtime::model_ready(chosen())
    {
        return None;
    }
    w.want
        .iter()
        .find(|id| !w.failed.contains(*id) && !ready(id))
        .cloned()
}

fn on_gpu() -> bool {
    runtime::GPU && USE_GPU.load(Ordering::Relaxed) && !GPU_FAILED.load(Ordering::Relaxed)
}

fn separate(id: &str, engine: &mut Option<Worker>) -> Result<(), String> {
    STARTED
        .load(std::sync::atomic::Ordering::SeqCst)
        .then_some(())
        .ok_or("no app")?;
    let url = crate::rt::block_on(crate::stream::get_stream_url(id.to_string(), None))?
        .ok_or("no stream")?;
    let net = chosen();
    let stop = || !wanted(id) || !std::ptr::eq(net, chosen());
    // adres źródłowy niesie długość, więc za długi utwór odpada bez pobierania
    let secs = crate::stream_proxy::current_upstream(id)
        .and_then(|u| crate::downloads::duration_from_url(&u.url));
    if secs.is_some_and(|d| d > MAX_SECS as f64) {
        return Err(TOO_LONG.into());
    }
    emit(json!({ "kind": "progress", "id": id, "value": 0.0 }));
    let pcm = crate::native_audio::pcm(&url, SR, MAX_SECS, &stop)?;
    let gpu = on_gpu();
    let out = song_by(net, id).ok_or("no cache dir")?;
    let fits = |w: &Worker| std::ptr::eq(w.net, net) && w.gpu == gpu;
    if !engine.as_ref().is_some_and(fits) {
        // stary model najpierw znika, bo dwa naraz nie zmieściłyby się w pamięci słabszej karty
        *engine = None;
        if !runtime::runtime_ready() {
            crate::rt::block_on(install(None))?;
        }
        let opened = match Worker::start(net, gpu, &stop) {
            Err(e) if gpu && !e.starts_with("runtime") && e != "cancelled" => {
                crate::diag::warn(format!("[Zenith] karaoke leaves the graphics card: {e}"));
                Worker::start(net, false, &stop)?
            }
            other => other?,
        };
        // bez tego komputer bez pasującej karty wczytywałby model od nowa przy każdym utworze
        if gpu && !opened.gpu {
            GPU_FAILED.store(true, Ordering::Relaxed);
        }
        *engine = Some(opened);
    }
    let w = engine.as_mut().ok_or("no session")?;
    let dir = out.parent().ok_or("no cache dir")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let (voc, back_tmp) = (vocals_of(&out), out.with_extension("part"));
    let voc_tmp = voc.with_extension("part");
    let progress = |v| emit(json!({ "kind": "progress", "id": id, "value": v }));
    if let Err(e) = w.run(pcm, &back_tmp, &voc_tmp, &progress, &stop) {
        // przerwany proces liczy dalej stary utwór i jego odpowiedzi pomieszałyby się z następnym
        if e == "cancelled" {
            *engine = None;
        }
        return Err(e);
    }
    for (tmp, to) in [(&voc_tmp, &voc), (&back_tmp, &out)] {
        std::fs::rename(tmp, to).map_err(|e| e.to_string())?;
    }
    prune(dir);
    Ok(())
}

/// Kasuje najdawniej słuchane utwory ponad limit i oddaje, ile bajtów zostało.
fn prune(dir: &Path) -> u64 {
    let limit = LIMIT_MB.load(Ordering::Relaxed) << 20;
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
    Ok(set_limit(mb))
}

pub fn set_limit(mb: u64) -> u64 {
    LIMIT_MB.store(mb, Ordering::Relaxed);
    cache().map_or(0, |d| prune(&d))
}

fn worker() {
    if let Some(Ok(rd)) = cache().map(std::fs::read_dir) {
        for e in rd.flatten() {
            if e.path().extension().is_some_and(|x| x == "part") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let mut engine: Option<Worker> = None;
    loop {
        let id = {
            let (m, cv) = work();
            let mut w = m.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(id) = next_job(&w) {
                    break id;
                }
                if engine.is_none() {
                    w = cv.wait(w).unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                let (back, waited) = cv.wait_timeout(w, IDLE).unwrap_or_else(|e| e.into_inner());
                w = back;
                if waited.timed_out() && next_job(&w).is_none() {
                    drop(w);
                    engine = None;
                    w = m.lock().unwrap_or_else(|e| e.into_inner());
                }
            }
        };
        let r = std::panic::catch_unwind(AssertUnwindSafe(|| separate(&id, &mut engine)))
            .unwrap_or_else(|_| Err("crashed".into()));
        match r {
            Ok(()) => emit(json!({ "kind": "ready", "id": id })),
            Err(e) if e == "cancelled" => {}
            // brak pamięci karty albo zawieszony sterownik: utwór zostaje w kolejce i idzie na procesor
            Err(e) if engine.as_ref().is_some_and(|x| x.gpu) && e.starts_with("model") => {
                crate::diag::warn(format!("[Zenith] karaoke leaves the graphics card: {e}"));
                GPU_FAILED.store(true, Ordering::Relaxed);
                engine = None;
            }
            Err(e) => {
                engine = None;
                crate::diag::warn(format!("[Zenith] karaoke {id}: {e}"));
                with_work(|w| w.failed.insert(id.clone()));
                emit(failed_event(&id, &e));
            }
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStatus {
    pub id: &'static str,
    pub installed: bool,
    pub download_mb: u64,
}

#[derive(Serialize)]
pub struct KaraokeStatus {
    pub supported: bool,
    /// Czy na tym systemie umiemy liczyć na karcie graficznej.
    pub gpu: bool,
    pub models: Vec<ModelStatus>,
}

#[tauri::command(async)]
pub fn karaoke_status(webview: tauri::Webview) -> Result<KaraokeStatus, String> {
    crate::auth_store::main_window_only(&webview)?;
    Ok(status())
}

pub fn status() -> KaraokeStatus {
    let models = NETS.iter().map(|n| ModelStatus {
        id: n.id,
        // sam ONNX Runtime po zmianie wersji dociąga się przy pierwszym utworze, bez pytania od nowa
        installed: runtime::model_ready(n),
        download_mb: runtime::to_download(n).div_ceil(1_000_000),
    });
    KaraokeStatus {
        supported: runtime::SUPPORTED,
        gpu: runtime::GPU,
        models: models.collect(),
    }
}

#[tauri::command]
pub async fn karaoke_install(webview: tauri::Webview, model: String) -> Result<(), String> {
    crate::auth_store::main_window_only(&webview)?;
    install_model(&model).await
}

pub async fn install_model(model: &str) -> Result<(), String> {
    install(Some(net_of(model)?)).await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub on: bool,
    pub vocals: f32,
    pub limit_mb: u64,
    pub model: String,
    pub gpu: bool,
}

/// Okno podaje bieżący utwór i kilka następnych; wraca lista tych, które mają już wersję bez wokalu.
#[tauri::command]
pub fn karaoke_set(
    webview: tauri::Webview,
    ids: Vec<String>,
    choice: Choice,
) -> Result<Vec<String>, String> {
    crate::auth_store::main_window_only(&webview)?;
    set(ids, choice)
}

pub fn set(ids: Vec<String>, choice: Choice) -> Result<Vec<String>, String> {
    let net = net_of(&choice.model)?;
    LIMIT_MB.store(choice.limit_mb, Ordering::Relaxed);
    crate::native_audio::set_vocals(choice.vocals);
    let at = NETS.iter().position(|n| n.id == net.id).unwrap_or(0);
    let other = NET.swap(at, Ordering::Relaxed) != at;
    // ręczna zmiana przełącznika daje karcie drugą szansę
    if USE_GPU.swap(choice.gpu, Ordering::Relaxed) != choice.gpu {
        GPU_FAILED.store(false, Ordering::Relaxed);
    }
    let ids: Vec<String> = ids
        .into_iter()
        .filter(|id| crate::downloads::valid_id(id))
        .take(4)
        .collect();
    let was_on = ON.swap(choice.on, Ordering::SeqCst);
    let done = ids.iter().filter(|id| ready(id)).cloned().collect();
    with_work(|w| set_want(w, ids, (choice.on && !was_on) || other));
    work().1.notify_all();
    Ok(done)
}

// po kolei, bo remove_dir_all staje na bibliotece, którą Windows trzyma do restartu, i zostawia resztę
fn wipe(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            wipe(&p);
        } else {
            let _ = std::fs::remove_file(p);
        }
    }
    let _ = std::fs::remove_dir(dir);
}

#[tauri::command(async)]
pub fn karaoke_remove(webview: tauri::Webview) -> Result<(), String> {
    crate::auth_store::main_window_only(&webview)?;
    remove_all();
    Ok(())
}

pub fn remove_all() {
    ON.store(false, Ordering::SeqCst);
    with_work(|w| {
        w.want.clear();
        w.failed.clear();
    });
    for d in [cache(), home()].into_iter().flatten() {
        wipe(&d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runtime_that_will_not_load_points_to_the_matching_redistributable() {
        let ev = failed_event("a", "runtime: LoadLibraryExW failed");
        let other = failed_event("a", TOO_LONG);
        assert!(other["vc"].is_null() && ev["maxMin"].is_null());
        assert_eq!(other["maxMin"], MAX_SECS / 60);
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
            f.set_modified(SystemTime::now() - Duration::from_secs(age))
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

    #[cfg(windows)]
    #[test]
    fn deleting_goes_on_past_a_file_that_is_in_use() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("zenith-wipe-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("1.32")).unwrap();
        for f in ["1.32/a.dll", "1.32/b.dll", "model.onnx", "song.mp3"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        let mut open = std::fs::File::options();
        let held = open.read(true).share_mode(0).open(dir.join("1.32/a.dll"));
        wipe(&dir);
        let left = |d: &Path| std::fs::read_dir(d).unwrap().count();
        assert_eq!((left(&dir), left(&dir.join("1.32"))), (1, 1));
        drop(held);
        wipe(&dir);
        assert!(!dir.exists());
    }

    #[test]
    fn a_failed_song_is_retried_once_it_leaves_the_list_or_karaoke_is_turned_on_again() {
        let mut w = Work::default();
        set_want(&mut w, vec!["a".into(), "b".into()], true);
        w.failed.insert("a".into());
        set_want(&mut w, vec!["a".into(), "c".into()], false);
        assert!(
            w.failed.contains("a"),
            "no retry loop while it stays queued"
        );
        set_want(&mut w, vec!["c".into()], false);
        assert!(w.failed.is_empty());
        w.failed.insert("c".into());
        set_want(&mut w, vec!["c".into()], true);
        assert!(w.failed.is_empty());
    }

    #[test]
    fn the_playing_song_goes_before_the_ones_prepared_ahead() {
        let mut w = Work::default();
        set_want(&mut w, vec!["now".into(), "next".into()], true);
        assert!(!still_first(&w, "next", |_| false));
        assert!(still_first(&w, "now", |_| false));
        assert!(still_first(&w, "next", |id| id == "now"));
        assert!(!still_first(&w, "gone", |_| true));
        w.failed.insert("now".into());
        assert!(still_first(&w, "next", |_| false));
    }

    #[test]
    fn nothing_is_swapped_while_karaoke_is_off() {
        ON.store(false, Ordering::SeqCst);
        assert_eq!(swap("http://127.0.0.1:1/stream/t/dQw4w9WgXcQ"), None);
        #[cfg(all(windows, target_arch = "x86_64"))]
        const {
            assert!(runtime::SUPPORTED && runtime::GPU)
        };
    }
}
