use rquickjs::function::Opt;
use rquickjs::{Context, Function, Runtime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const MEM_LIMIT: usize = 16 << 20;
const STACK: usize = 256 << 10;
// obsługa zdarzenia blokuje wątek wszystkich wtyczek, więc dostaje ułamek sekundy
const CALL_BUDGET_MS: u64 = 100;
const LOAD_BUDGET_MS: u64 = 1000;
const MAX_SOURCE: u64 = 512 << 10;
const MAX_STORAGE: usize = 64 << 10;
// po trzech przekroczeniach czasu albo pamięci wtyczka zostaje zatrzymana do następnego włączenia
const STRIKES: u32 = 3;
pub const PERMISSIONS: [&str; 2] = ["player", "storage"];
const PLAYER_CMDS: [&str; 8] = [
    "toggle", "play", "pause", "next", "prev", "seek", "volume", "mute",
];

static APP: OnceLock<AppHandle> = OnceLock::new();
static TX: Mutex<Option<Sender<Option<String>>>> = Mutex::new(None);
static ERRORS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
// instalacja, przełączenie i usunięcie czytają i zapisują enabled.json; dwa naraz gubiłyby zmianę
static OPS: Mutex<()> = Mutex::new(());
// wysłane i obsłużone przeładowania: instalacja i usunięcie czekają, aż stara wersja naprawdę zgaśnie
static SENT: AtomicU64 = AtomicU64::new(0);
static SERVED: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// zegar monotoniczny: przestawienie czasu systemu nie może przerwać wtyczki ani przedłużyć jej pętli
fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

// Windows nie utworzy folderu ani pliku o nazwie urządzenia
fn reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.as_bytes()[3].is_ascii_digit())
}

/// Tylko zwykły plik, nie dowiązanie, i nie więcej niż `max`: link do /dev/zero albo cudzego pliku nie trafi do wtyczki.
fn read_capped(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let meta = std::fs::symlink_metadata(path).map_err(|_| "not found".to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".into());
    }
    let mut buf = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(max + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() as u64 > max {
        return Err(format!("over {} KB", max >> 10));
    }
    Ok(buf)
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default = "default_main")]
    pub main: String,
}

fn default_main() -> String {
    "main.js".into()
}

/// Manifest decyduje o ścieżkach na dysku i o tym, co pokażemy użytkownikowi przed włączeniem.
pub fn validate(m: &Manifest) -> Result<(), String> {
    let id_ok = (1..=40).contains(&m.id.len())
        && m.id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !m.id.starts_with('-')
        && !reserved(&m.id);
    if !id_ok {
        return Err("id: 1-40 characters a-z, 0-9 and -".into());
    }
    if m.name.trim().is_empty() || m.name.len() > 60 || m.version.len() > 20 {
        return Err("name or version".into());
    }
    if m.author.len() > 60 || m.description.len() > 300 {
        return Err("author or description too long".into());
    }
    if let Some(p) = m
        .permissions
        .iter()
        .find(|p| !PERMISSIONS.contains(&p.as_str()))
    {
        return Err(format!("unknown permission: {p}"));
    }
    let main_ok = m.main.ends_with(".js")
        && m.main.len() <= 60
        && m.main
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        && !m.main.starts_with('.')
        && !reserved(&m.main);
    if !main_ok {
        return Err("main must be a .js file next to manifest.json".into());
    }
    Ok(())
}

fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let raw = read_capped(&dir.join("manifest.json"), 16 << 10)
        .map_err(|e| format!("manifest.json: {e}"))?;
    let m: Manifest = serde_json::from_slice(&raw).map_err(|e| format!("manifest.json: {e}"))?;
    validate(&m)?;
    Ok(m)
}

fn read_source(dir: &Path, m: &Manifest) -> Result<String, String> {
    let raw =
        read_capped(&dir.join(&m.main), MAX_SOURCE).map_err(|e| format!("{}: {e}", m.main))?;
    String::from_utf8(raw).map_err(|_| format!("{} is not UTF-8", m.main))
}

fn root() -> Option<PathBuf> {
    APP.get()?
        .path()
        .app_data_dir()
        .ok()
        .map(|d| d.join("plugins"))
}

fn enabled(root: &Path) -> Vec<String> {
    std::fs::read(root.join("enabled.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_enabled(root: &Path, ids: &[String]) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    crate::fsx::write_atomic(&root.join("enabled.json"), json!(ids).to_string())
        .map_err(|e| e.to_string())
}

fn installed(root: &Path) -> Vec<Manifest> {
    let mut out: Vec<Manifest> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            read_manifest(&e.path())
                .ok()
                .filter(|m| e.file_name() == m.id.as_str())
        })
        .collect();
    out.sort_by_key(|m| m.name.to_lowercase());
    out
}

fn set_error(id: &str, e: Option<String>) {
    let mut g = lock(&ERRORS);
    let map = g.get_or_insert_with(HashMap::new);
    match e {
        Some(e) => {
            crate::diag::warn(format!("[plugin {id}] {e}"));
            map.insert(id.to_string(), e.chars().take(300).collect());
        }
        None => {
            map.remove(id);
        }
    }
}

/// Co wtyczka może zrobić poza swoją piaskownicą; każde wywołanie sprawdza uprawnienie tutaj, a nie tylko w JS.
struct Host {
    id: String,
    player: bool,
    storage: Option<Storage>,
    // okno 1 s dla komend i 1 min dla logów, żeby pętla w wtyczce nie zalała odtwarzacza ani dziennika
    budget: Mutex<(Instant, u32, Instant, u32)>,
}

// zapis na dysk raz po zdarzeniu, a nie przy każdym set: pętla w obsłudze tick mieliłaby dysk co sekundę
struct Storage {
    path: PathBuf,
    map: Mutex<Map<String, Value>>,
    dirty: std::sync::atomic::AtomicBool,
}

impl Host {
    fn flush(&self) {
        let Some(st) = &self.storage else { return };
        if st.path.as_os_str().is_empty() || !st.dirty.swap(false, Ordering::Relaxed) {
            return;
        }
        let text = Value::Object(lock(&st.map).clone()).to_string();
        if let Err(e) = crate::fsx::write_atomic(&st.path, text) {
            st.dirty.store(true, Ordering::Relaxed);
            set_error(&self.id, Some(format!("storage: {e}")));
        }
    }

    fn call(
        &self,
        op: &str,
        a: Option<String>,
        b: Option<String>,
    ) -> Result<Option<String>, String> {
        match op {
            "log" => {
                let mut g = lock(&self.budget);
                if g.2.elapsed() > Duration::from_secs(60) {
                    (g.2, g.3) = (Instant::now(), 0);
                }
                g.3 = g.3.saturating_add(1);
                if g.3 <= 30 {
                    // znak nowej linii pozwoliłby wtyczce dopisać do dziennika fałszywy wpis aplikacji
                    let line: String = a
                        .unwrap_or_default()
                        .chars()
                        .take(500)
                        .map(|c| if c.is_control() { ' ' } else { c })
                        .collect();
                    crate::diag::log(format!("[plugin {}] {line}", self.id));
                }
                Ok(None)
            }
            "cmd" if self.player => {
                {
                    let mut g = lock(&self.budget);
                    if g.0.elapsed() > Duration::from_secs(1) {
                        (g.0, g.1) = (Instant::now(), 0);
                    }
                    g.1 = g.1.saturating_add(1);
                    if g.1 > 10 {
                        return Err("too many player commands".into());
                    }
                }
                let raw: Value =
                    serde_json::from_str(&a.unwrap_or_default()).map_err(|_| "bad command")?;
                let clean = crate::remote::sanitize(&raw)
                    .filter(|c| PLAYER_CMDS.contains(&c["cmd"].as_str().unwrap_or("")))
                    .ok_or("unknown command")?;
                let app = APP.get().ok_or("not ready")?;
                crate::local_api::run(app, &clean).map_err(str::to_string)?;
                Ok(None)
            }
            "get" | "set" => {
                let st = self.storage.as_ref().ok_or("no storage permission")?;
                let key: String = a.unwrap_or_default().chars().take(100).collect();
                let mut m = lock(&st.map);
                if op == "get" {
                    return Ok(m.get(&key).map(Value::to_string));
                }
                let v: Value =
                    serde_json::from_str(&b.unwrap_or_default()).map_err(|_| "bad value")?;
                let old = m.insert(key.clone(), v);
                if Value::Object(m.clone()).to_string().len() > MAX_STORAGE {
                    match old {
                        Some(o) => m.insert(key, o),
                        None => m.remove(&key),
                    };
                    return Err("storage is full (64 KB)".into());
                }
                st.dirty.store(true, Ordering::Relaxed);
                Ok(None)
            }
            _ => Err(format!("no permission for {op}")),
        }
    }
}

// natywny most znika z globalnego zakresu, zanim ruszy kod wtyczki; uprawnienia i tak sprawdza Host
const PRELUDE: &str = r#"
(() => {
  const native = globalThis.__native;
  delete globalThis.__native;
  const perms = JSON.parse(globalThis.__perms);
  delete globalThis.__perms;
  const handlers = {};
  const z = {
    on(event, fn) {
      if (typeof fn === 'function') (handlers[event] ||= []).push(fn);
    },
    log(...args) {
      native('log', args.map((a) => (typeof a === 'string' ? a : JSON.stringify(a))).join(' '));
    },
  };
  if (perms.includes('player')) {
    const cmd = (c) => native('cmd', JSON.stringify(c));
    z.player = {
      play: () => cmd({ cmd: 'play' }),
      pause: () => cmd({ cmd: 'pause' }),
      toggle: () => cmd({ cmd: 'toggle' }),
      next: () => cmd({ cmd: 'next' }),
      previous: () => cmd({ cmd: 'prev' }),
      seek: (seconds) => cmd({ cmd: 'seek', value: Number(seconds) }),
      setVolume: (v) => cmd({ cmd: 'volume', value: Number(v) }),
      toggleMute: () => cmd({ cmd: 'mute' }),
    };
  }
  if (perms.includes('storage')) {
    z.storage = {
      get(key) {
        const v = native('get', String(key));
        return v == null ? null : JSON.parse(v);
      },
      set(key, value) {
        native('set', String(key), JSON.stringify(value === undefined ? null : value));
      },
    };
  }
  globalThis.zenith = Object.freeze(z);
  globalThis.__zenithEmit = (event, json) => {
    const payload = JSON.parse(json);
    for (const fn of handlers[event] || []) {
      try {
        fn(payload);
      } catch (e) {
        z.log('error in ' + event + ' handler: ' + e);
      }
    }
  };
})();
"#;

struct Loaded {
    id: String,
    ctx: Context,
    // termin osobny dla każdej wtyczki: wspólny zerowałby się w trakcie cudzego wywołania
    deadline: Arc<AtomicU64>,
    host: Arc<Host>,
    strikes: u32,
}

fn thrown(v: &rquickjs::Value<'_>) -> Option<String> {
    match v.as_exception() {
        Some(ex) => Some(ex.message().unwrap_or_default()),
        None => v.as_string().and_then(|s| s.to_string().ok()),
    }
}

fn js_err(ctx: &rquickjs::Ctx<'_>, e: rquickjs::Error) -> String {
    if matches!(e, rquickjs::Error::Exception) {
        if let Some(s) = thrown(&ctx.catch()) {
            return s;
        }
    }
    e.to_string()
}

// interpreter dzieli proces z sesją Google, więc bez Proxy, tablic typowanych, WeakRef i reszty, z której wtyczki nie korzystają
type Builtins = (
    rquickjs::context::intrinsic::Eval,
    rquickjs::context::intrinsic::Json,
    rquickjs::context::intrinsic::Promise,
    rquickjs::context::intrinsic::Date,
    rquickjs::context::intrinsic::RegExpCompiler,
    rquickjs::context::intrinsic::RegExp,
    rquickjs::context::intrinsic::MapSet,
);

/// Osobny runtime na wtyczkę: limit pamięci jednej nie zabiera jej innym, a błąd nie psuje cudzego stanu.
fn load(m: &Manifest, code: &str, storage_path: Option<PathBuf>) -> Result<Loaded, String> {
    let rt = Runtime::new().map_err(|e| e.to_string())?;
    rt.set_memory_limit(MEM_LIMIT);
    rt.set_max_stack_size(STACK);
    let deadline = Arc::new(AtomicU64::new(now_ms() + LOAD_BUDGET_MS));
    let d = deadline.clone();
    rt.set_interrupt_handler(Some(Box::new(move || now_ms() > d.load(Ordering::Relaxed))));
    let ctx = Context::custom::<Builtins>(&rt).map_err(|e| e.to_string())?;
    let storage = m.permissions.iter().any(|p| p == "storage").then(|| {
        let path = storage_path.unwrap_or_default();
        let map = read_capped(&path, MAX_STORAGE as u64)
            .ok()
            .and_then(|b| serde_json::from_slice::<Map<String, Value>>(&b).ok())
            .unwrap_or_default();
        Storage {
            path,
            map: Mutex::new(map),
            dirty: Default::default(),
        }
    });
    let host = Arc::new(Host {
        id: m.id.clone(),
        player: m.permissions.iter().any(|p| p == "player"),
        storage,
        budget: Mutex::new((Instant::now(), 0, Instant::now(), 0)),
    });
    let bridge = host.clone();
    let r = ctx.with(|ctx| -> Result<(), String> {
        let g = ctx.globals();
        let native = Function::new(
            ctx.clone(),
            move |ctx: rquickjs::Ctx<'_>, op: String, a: Opt<String>, b: Opt<String>| {
                bridge
                    .call(&op, a.0, b.0)
                    .map_err(|e| rquickjs::Exception::throw_message(&ctx, &e))
            },
        )
        .map_err(|e| e.to_string())?;
        g.set("__native", native).map_err(|e| e.to_string())?;
        g.set("__perms", json!(m.permissions).to_string())
            .map_err(|e| e.to_string())?;
        ctx.eval::<(), _>(PRELUDE).map_err(|e| js_err(&ctx, e))?;
        ctx.eval::<(), _>(code).map_err(|e| js_err(&ctx, e))?;
        Ok(())
    });
    deadline.store(u64::MAX, Ordering::Relaxed);
    r?;
    host.flush();
    Ok(Loaded {
        id: m.id.clone(),
        ctx,
        deadline,
        host,
        strikes: 0,
    })
}

fn emit(p: &mut Loaded, event: &str, payload: &Value) {
    p.deadline
        .store(now_ms() + CALL_BUDGET_MS, Ordering::Relaxed);
    let r = p.ctx.with(|ctx| -> Result<(), String> {
        let f: Function = ctx
            .globals()
            .get("__zenithEmit")
            .map_err(|e| e.to_string())?;
        f.call::<_, ()>((event, payload.to_string()))
            .map_err(|e| js_err(&ctx, e))?;
        // async w obsłudze zdarzenia dokańcza się tutaj, w tym samym limicie czasu
        ctx.drain_jobs().map_err(|e| {
            let v = e.into_value(&ctx).ok();
            v.as_ref().and_then(thrown).unwrap_or_else(|| e.to_string())
        })
    });
    p.deadline.store(u64::MAX, Ordering::Relaxed);
    p.host.flush();
    if let Err(e) = r {
        p.strikes += 1;
        set_error(&p.id, Some(e));
    }
}

fn load_from(root: &Path, m: &Manifest) -> Option<Loaded> {
    let dir = root.join(&m.id);
    let r = read_source(&dir, m).and_then(|code| load(m, &code, Some(dir.join("storage.json"))));
    set_error(&m.id, r.as_ref().err().cloned());
    r.ok()
}

/// `only` przeładowuje jedną wtyczkę, żeby przełączenie innej nie zerowało stanu i ostrzeżeń pozostałych.
fn load_enabled(loaded: &mut Vec<Loaded>, only: Option<&str>) -> Vec<String> {
    let Some(root) = root() else {
        return Vec::new();
    };
    let on = enabled(&root);
    loaded.retain(|p| only.is_some_and(|id| id != p.id));
    let mut fresh = Vec::new();
    for m in installed(&root) {
        if on.contains(&m.id) && only.is_none_or(|id| id == m.id) {
            if let Some(p) = load_from(&root, &m) {
                fresh.push(p.id.clone());
                loaded.push(p);
            }
        }
    }
    fresh
}

fn tick(loaded: &mut Vec<Loaded>, last: &mut (Option<String>, bool), fresh: &[String]) {
    let st = crate::native_audio::headless::api_state();
    let id = st["track"]["id"].as_str().map(str::to_string);
    let playing = st["playing"].as_bool().unwrap_or(false);
    let time = json!({ "position": st["position"], "duration": st["duration"] });
    for p in loaded.iter_mut() {
        // świeżo włączona wtyczka dostaje bieżący utwór i stan, nawet gdy nic się nie zmieniło
        let new = fresh.contains(&p.id);
        if id.is_some() && (new || id != last.0) {
            emit(p, "track", &st["track"]);
        }
        if new || playing != last.1 {
            emit(
                p,
                "state",
                &json!({ "playing": playing, "position": st["position"], "duration": st["duration"] }),
            );
        }
        if playing {
            emit(p, "tick", &time);
        }
    }
    *last = (id, playing);
    loaded.retain(|p| {
        if p.strikes >= STRIKES {
            set_error(
                &p.id,
                Some("stopped: it ran too long or used too much memory".into()),
            );
        }
        p.strikes < STRIKES
    });
}

fn worker(rx: std::sync::mpsc::Receiver<Option<String>>) {
    let mut loaded: Vec<Loaded> = Vec::new();
    let mut last: (Option<String>, bool) = (None, false);
    loop {
        let wait = if loaded.is_empty() {
            Duration::from_secs(3600)
        } else {
            Duration::from_secs(1)
        };
        let fresh = match rx.recv_timeout(wait) {
            Ok(only) => {
                let fresh = load_enabled(&mut loaded, only.as_deref());
                *lock(&SERVED.0) += 1;
                SERVED.1.notify_all();
                fresh
            }
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if loaded.is_empty() {
            continue;
        }
        let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tick(&mut loaded, &mut last, &fresh)
        }));
        if run.is_err() {
            for p in loaded.drain(..) {
                set_error(&p.id, Some("stopped after an internal error".into()));
            }
        }
    }
}

/// Wątek wtyczek startuje dopiero, gdy jest coś włączone; `only` to wtyczka do przeładowania, None to wszystkie.
fn reload(only: Option<&str>) -> u64 {
    if crate::safe_mode::on() {
        return 0;
    }
    let msg = only.map(str::to_string);
    let mut g = lock(&TX);
    let n = SENT.fetch_add(1, Ordering::SeqCst) + 1;
    if g.as_ref().is_none_or(|tx| tx.send(msg).is_err()) {
        let (tx, rx) = channel();
        let _ = tx.send(None);
        let _ = std::thread::Builder::new()
            .name("user-plugins".into())
            .spawn(move || worker(rx));
        *g = Some(tx);
    }
    n
}

/// Limit czasu na wypadek martwego wątku; zwykle czeka najwyżej na koniec bieżącego zdarzenia wtyczki.
fn wait_reloaded(n: u64) -> bool {
    let g = lock(&SERVED.0);
    let (g, _) = SERVED
        .1
        .wait_timeout_while(g, Duration::from_secs(3), |served| *served < n)
        .unwrap_or_else(|e| e.into_inner());
    *g >= n
}

/// Nowa wersja wchodzi przez zamianę folderów, a stara z ustawieniami wraca, gdy zamiana się nie uda.
fn swap_in(root: &Path, id: &str, tmp: &Path) -> Result<(), String> {
    let dest = root.join(id);
    let old = root.join(format!("{id}.old"));
    let io = |e: std::io::Error| e.to_string();
    let storage = dest.join("storage.json");
    match std::fs::metadata(&storage) {
        Ok(_) => {
            std::fs::copy(&storage, tmp.join("storage.json")).map_err(io)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    let _ = std::fs::remove_dir_all(&old);
    if dest.exists() {
        std::fs::rename(&dest, &old).map_err(io)?;
    }
    if let Err(e) = std::fs::rename(tmp, &dest) {
        if old.exists() {
            let _ = std::fs::rename(&old, &dest);
        }
        return Err(e.to_string());
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

pub fn init(app: &AppHandle) {
    let _ = APP.set(app.clone());
    if root().is_some_and(|r| !enabled(&r).is_empty()) {
        reload(None);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    #[serde(flatten)]
    manifest: Manifest,
    enabled: bool,
    error: Option<String>,
}

fn infos(root: &Path) -> Vec<PluginInfo> {
    let on = enabled(root);
    let errors = lock(&ERRORS).clone().unwrap_or_default();
    installed(root)
        .into_iter()
        .map(|m| PluginInfo {
            enabled: on.contains(&m.id),
            error: errors.get(&m.id).cloned(),
            manifest: m,
        })
        .collect()
}

// pliki i krótkie czekanie na wczytanie nie mogą blokować głównego wątku okna
#[tauri::command(async)]
pub fn user_plugins_list(webview: tauri::Webview) -> Result<Vec<PluginInfo>, String> {
    crate::auth_store::main_window_only(&webview)?;
    Ok(root().map(|r| infos(&r)).unwrap_or_default())
}

/// Kopiuje tylko manifest i plik główny; nowa albo zaktualizowana wtyczka startuje wyłączona,
/// żeby użytkownik zobaczył uprawnienia, zanim jej kod ruszy.
#[tauri::command(async)]
pub fn user_plugins_install(
    webview: tauri::Webview,
    path: String,
) -> Result<Vec<PluginInfo>, String> {
    crate::auth_store::main_window_only(&webview)?;
    let src = PathBuf::from(path);
    let m = read_manifest(&src)?;
    let code = read_source(&src, &m)?;
    let root = root().ok_or("not ready")?;
    let _ops = lock(&OPS);
    // stara wersja gaśnie przed zapisem, żeby nowy manifest nie ruszył z uprawnieniami, których nikt nie widział
    let mut on = enabled(&root);
    if on.contains(&m.id) {
        on.retain(|x| x != &m.id);
        save_enabled(&root, &on)?;
        wait_reloaded(reload(Some(&m.id)));
    }
    let tmp = root.join(format!("{}.new", m.id));
    let _ = std::fs::remove_dir_all(&tmp);
    let io = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(&tmp).map_err(io)?;
    let pretty = serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?;
    std::fs::write(tmp.join("manifest.json"), pretty).map_err(io)?;
    std::fs::write(tmp.join(&m.main), code).map_err(io)?;
    if let Err(e) = swap_in(&root, &m.id, &tmp) {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    set_error(&m.id, None);
    Ok(infos(&root))
}

#[tauri::command(async)]
pub fn user_plugins_set_enabled(
    webview: tauri::Webview,
    id: String,
    on: bool,
) -> Result<Vec<PluginInfo>, String> {
    crate::auth_store::main_window_only(&webview)?;
    let root = root().ok_or("not ready")?;
    let _ops = lock(&OPS);
    if !installed(&root).iter().any(|m| m.id == id) {
        return Err("not installed".into());
    }
    let mut ids = enabled(&root);
    ids.retain(|x| x != &id);
    if on {
        ids.push(id.clone());
    }
    save_enabled(&root, &ids)?;
    set_error(&id, None);
    reload(Some(&id));
    // błąd ładowania pojawia się dopiero po wczytaniu, więc lista chwilę na niego czeka
    std::thread::sleep(Duration::from_millis(if on { 300 } else { 0 }));
    Ok(infos(&root))
}

#[tauri::command(async)]
pub fn user_plugins_remove(webview: tauri::Webview, id: String) -> Result<Vec<PluginInfo>, String> {
    crate::auth_store::main_window_only(&webview)?;
    let root = root().ok_or("not ready")?;
    let _ops = lock(&OPS);
    let m = installed(&root)
        .into_iter()
        .find(|m| m.id == id)
        .ok_or("not installed")?;
    let mut ids = enabled(&root);
    ids.retain(|x| x != &m.id);
    save_enabled(&root, &ids)?;
    wait_reloaded(reload(Some(&m.id)));
    std::fs::remove_dir_all(root.join(&m.id)).map_err(|e| e.to_string())?;
    set_error(&m.id, None);
    Ok(infos(&root))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(perms: &[&str]) -> Manifest {
        Manifest {
            id: "test-plugin".into(),
            name: "Test".into(),
            version: "1.0.0".into(),
            author: String::new(),
            description: String::new(),
            permissions: perms.iter().map(|p| p.to_string()).collect(),
            main: "main.js".into(),
        }
    }

    fn storage(p: &Loaded, key: &str) -> Option<String> {
        p.ctx
            .with(|ctx| {
                ctx.eval::<Option<String>, _>(format!(
                    "JSON.stringify(zenith.storage.get('{key}'))"
                ))
            })
            .unwrap()
    }

    #[test]
    fn manifests_cannot_reach_outside_their_folder() {
        assert!(validate(&manifest(&["player", "storage"])).is_ok());
        let bad = |f: &dyn Fn(&mut Manifest)| {
            let mut m = manifest(&[]);
            f(&mut m);
            validate(&m).is_err()
        };
        assert!(bad(&|m| m.id = "../x".into()));
        assert!(bad(&|m| m.id = "Upper".into()));
        assert!(bad(&|m| m.main = "../evil.js".into()));
        assert!(bad(&|m| m.main = "sub/main.js".into()));
        assert!(bad(&|m| m.permissions = vec!["fs".into()]));
    }

    #[test]
    fn plugins_get_only_the_api_they_asked_for() {
        let code = "zenith.on('track', (t) => zenith.storage.set('last', t.title));";
        let mut p = load(&manifest(&["storage"]), code, None).unwrap();
        emit(&mut p, "track", &json!({ "title": "Song" }));
        assert_eq!(storage(&p, "last").as_deref(), Some("\"Song\""));
        assert_eq!(p.strikes, 0);
        let bare = load(&manifest(&[]), "", None).unwrap();
        let seen = bare.ctx.with(|ctx| {
            ctx.eval::<String, _>(
                "[typeof zenith.player, typeof zenith.storage, typeof __native].join()",
            )
            .unwrap()
        });
        assert_eq!(seen, "undefined,undefined,undefined");
    }

    #[test]
    fn plugins_get_everyday_javascript_but_not_the_risky_builtins() {
        let code = r#"
            for (const name of ['Proxy', 'ArrayBuffer', 'Uint8Array', 'DataView', 'SharedArrayBuffer',
                                'Atomics', 'WeakRef', 'FinalizationRegistry', 'performance']) {
              if (typeof globalThis[name] !== 'undefined') throw new Error(name + ' is available');
            }
            JSON.parse('{"a":1}');
            if (typeof Promise.resolve(1).then !== 'function') throw new Error('promise');
            new Date(0).toISOString();
            if (!/a+/.test('aa') || new Map([[1, 2]]).get(1) !== 2 || !new Set([1]).has(1)) throw new Error('basics');
            zenith.on('tick', async () => { await Promise.resolve(1); zenith.log('async ok'); });
        "#;
        let mut p = load(&manifest(&[]), code, None).unwrap();
        emit(&mut p, "tick", &json!({}));
        assert_eq!(p.strikes, 0);
    }

    #[test]
    fn a_runaway_handler_is_interrupted_and_counted() {
        let mut p = load(
            &manifest(&[]),
            "zenith.on('tick', () => { for (;;) {} });",
            None,
        )
        .unwrap();
        let t = Instant::now();
        emit(&mut p, "tick", &json!({}));
        assert!(t.elapsed() < Duration::from_secs(2));
        assert_eq!(p.strikes, 1);
        // pętla po await biegnie już w kolejce zadań, a limit ma ją przerwać tak samo
        let mut later = load(
            &manifest(&[]),
            "zenith.on('tick', async () => { await 0; for (;;) {} });",
            None,
        )
        .unwrap();
        emit(&mut later, "tick", &json!({}));
        assert!(t.elapsed() < Duration::from_secs(4));
        assert_eq!(later.strikes, 1);
        // zwykły wyjątek w obsłudze to błąd wtyczki, nie przekroczenie limitu
        let mut q = load(
            &manifest(&[]),
            "zenith.on('tick', () => { throw new Error('x'); });",
            None,
        )
        .unwrap();
        emit(&mut q, "tick", &json!({}));
        assert_eq!(q.strikes, 0);
        assert!(load(&manifest(&[]), "for (;;) {}", None).is_err());
    }

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("zenith-plugins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_plugin_log_line_cannot_forge_another_entry() {
        let host = Host {
            id: "forge".into(),
            player: false,
            storage: None,
            budget: Mutex::new((Instant::now(), 0, Instant::now(), 0)),
        };
        host.call("log", Some("ok\n[12:00:00] ERROR fake\r".into()), None)
            .unwrap();
        let mine: Vec<String> = crate::diag::diag_logs(None)
            .into_iter()
            .map(|e| json!(e)["msg"].as_str().unwrap_or_default().to_string())
            .filter(|m| m.starts_with("[plugin forge]"))
            .collect();
        assert_eq!(mine, ["[plugin forge] ok [12:00:00] ERROR fake "]);
    }

    #[test]
    fn update_keeps_settings_and_a_failed_swap_keeps_the_old_version() {
        let root = temp("swap");
        let (dest, tmp) = (root.join("p"), root.join("p.new"));
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("main.js"), "old").unwrap();
        let read = |f: &str| std::fs::read_to_string(dest.join(f)).unwrap();
        // bez storage nic nie zatrzyma zamiany wcześniej: odsunięta stara wersja musi wrócić na miejsce
        assert!(swap_in(&root, "p", &root.join("missing.new")).is_err());
        assert_eq!(read("main.js"), "old");
        std::fs::write(dest.join("storage.json"), r#"{"a":1}"#).unwrap();
        assert!(swap_in(&root, "p", &root.join("missing.new")).is_err());
        assert_eq!(
            (read("main.js"), read("storage.json")),
            ("old".into(), r#"{"a":1}"#.into())
        );
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("main.js"), "new").unwrap();
        swap_in(&root, "p", &tmp).unwrap();
        assert_eq!(
            (read("main.js"), read("storage.json")),
            ("new".into(), r#"{"a":1}"#.into())
        );
        assert!(!tmp.exists() && !root.join("p.old").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn install_waits_until_the_worker_took_the_reload() {
        assert!(wait_reloaded(reload(Some("not-installed"))));
    }

    #[test]
    fn device_names_oversized_files_and_folders_are_refused() {
        for (id, main) in [
            ("con", "main.js"),
            ("test-plugin", "nul.js"),
            ("lpt1", "main.js"),
        ] {
            let mut m = manifest(&[]);
            (m.id, m.main) = (id.into(), main.into());
            assert!(validate(&m).is_err(), "{id} {main}");
        }
        let dir = temp("caps");
        let big = dir.join("big.js");
        std::fs::write(&big, vec![b' '; 2048]).unwrap();
        assert!(read_capped(&big, 1024).is_err());
        assert_eq!(read_capped(&big, 4096).unwrap().len(), 2048);
        assert!(read_capped(&dir, 4096).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_reaches_the_disk_after_the_event_not_on_every_set() {
        let dir = temp("store");
        let path = dir.join("storage.json");
        let code = "zenith.on('tick', () => { for (let i = 0; i < 500; i++) zenith.storage.set('n', i); });";
        let mut p = load(&manifest(&["storage"]), code, Some(path.clone())).unwrap();
        assert!(!path.exists());
        emit(&mut p, "tick", &json!({}));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"n":499}"#);
        let again = load(&manifest(&["storage"]), "", Some(path)).unwrap();
        assert_eq!(storage(&again, "n").as_deref(), Some("499"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn storage_is_capped() {
        let p = load(&manifest(&["storage"]), "", None).unwrap();
        let r = p.ctx.with(|ctx| {
            ctx.eval::<String, _>(
                "try { zenith.storage.set('a', 'x'.repeat(70000)); 'saved' } catch (e) { String(e) }",
            )
            .unwrap()
        });
        assert!(r.contains("storage is full"), "{r}");
    }
}
