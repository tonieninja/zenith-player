// shortcut: bloki unsafe bez SAFETY, bo plik znika z WebView w 5.0.0 (#76); przy przenoszeniu do Slinta opisać
#![allow(clippy::undocumented_unsafe_blocks)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

pub const AUX_WINDOW_LABELS: [&str; 4] = [
    "lyrics-overlay",
    "lyrics-second",
    "mini-player",
    "google-login",
];

const REMEMBERED_LABELS: [&str; 3] = ["lyrics-overlay", "lyrics-second", "mini-player"];

static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);

// zawieszone okno nie odpowie, a Windows daje programowi 5 s na zamknięcie razem z systemem
const SAVE_LIMIT: Duration = Duration::from_secs(2);
static SAVE_ASKED: Mutex<Option<Instant>> = Mutex::new(None);
static SAVED: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
struct SavedPos {
    x: i32,
    y: i32,
}

static POSITIONS: Mutex<Option<HashMap<String, SavedPos>>> = Mutex::new(None);

// --in-process-gpu oszczędza ~100 MB przy oknie na ekranie; muzyka gra w Ruście, więc awaria GPU jej nie przerwie
// NetworkServiceInProcess2: sieć w procesie przeglądarki, o jeden proces i kilka MB mniej
// bez IntensiveWakeUpThrottling: zasłonięte okno z muzyką budzi JS 25 razy/min (pozycja co 12 s, obecność co 3 s)
pub const WEBVIEW2_ARGS: &str = "--disable-features=BlockInsecurePrivateNetworkRequests,PrivateNetworkAccessSendPreflights,PrivateNetworkAccessRespectPreflightResults,IntensiveWakeUpThrottling,msWebOOUI,msPdfOOUI,msSmartScreenProtection,SpareRendererForSitePerProcess,BackForwardCache,Translate,OptimizationHints,MediaRouter,AutofillServerCommunication --disable-background-networking --disable-component-update --disable-domain-reliability --disable-sync --no-pings --renderer-process-limit=1 --in-process-gpu --enable-features=NetworkServiceInProcess2";
// sterownik graficzny, który wywraca --in-process-gpu, w osobnym procesie kończy się rysowaniem na CPU
const SAVING_ARGS: &str =
    " --renderer-process-limit=1 --in-process-gpu --enable-features=NetworkServiceInProcess2";

pub fn merged_webview_args() -> String {
    let mut base = if crate::safe_mode::on() {
        WEBVIEW2_ARGS.replace(SAVING_ARGS, "")
    } else {
        WEBVIEW2_ARGS.to_string()
    };
    if let Some(u) = crate::proxy::url() {
        base += &format!(" --proxy-server=127.0.0.1:{}", u.port().unwrap_or_default());
    }
    match std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS") {
        Ok(extra) if !extra.trim().is_empty() => format!("{base} {}", extra.trim()),
        _ => base,
    }
}

pub fn with_user_webview_args<R: tauri::Runtime>(mut ctx: tauri::Context<R>) -> tauri::Context<R> {
    let args = merged_webview_args();
    for w in ctx.config_mut().app.windows.iter_mut() {
        w.additional_browser_args = Some(args.clone());
        // WebView2 z własnymi argumentami to pole pomija i bierze adres z nich
        w.proxy_url = crate::proxy::url().filter(|_| cfg!(target_os = "linux"));
    }
    ctx
}

/// macOS dostaje własne przyciski okna po lewej i pełny ekran pod zielonym; pasek Zenith zostaje pod nimi.
pub fn native_mac_buttons<R: tauri::Runtime>(ctx: &mut tauri::Context<R>) {
    use tauri::utils::{config::LogicalPosition, TitleBarStyle};
    for w in ctx.config_mut().app.windows.iter_mut() {
        w.decorations = true;
        w.title_bar_style = TitleBarStyle::Overlay;
        w.hidden_title = true;
        // środek paska o wysokości --titlebar-h (52 px)
        w.traffic_light_position = Some(LogicalPosition { x: 18.0, y: 26.0 });
    }
}

fn positions_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    let dir = app.path().app_config_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("aux_windows.json"))
}

fn aux_closed_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    let dir = app.path().app_config_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("aux_closed.txt"))
}

/// Okno wtyczki zamknięte, gdy nie ma okna głównego; zapis na dysku przetrwa też wyjście z zasobnika.
// zamknięcie okna i odczyt przy starcie mogą przyjść naraz; bez blokady jedna z etykiet ginęła
static AUX_CLOSED: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn note_aux_closed(app: &AppHandle, label: &str) {
    let Some(path) = aux_closed_file(app) else {
        return;
    };
    let _g = AUX_CLOSED.lock().unwrap_or_else(|e| e.into_inner());
    let mut list = std::fs::read_to_string(&path).unwrap_or_default();
    if !list.lines().any(|l| l == label) {
        list.push_str(label);
        list.push('\n');
        let _ = crate::fsx::write_atomic(&path, list);
    }
}

#[tauri::command(async)]
pub fn aux_closed_take(app: AppHandle) -> Vec<String> {
    let Some(path) = aux_closed_file(&app) else {
        return Vec::new();
    };
    let list = {
        let _g = AUX_CLOSED.lock().unwrap_or_else(|e| e.into_inner());
        let list = std::fs::read_to_string(&path).unwrap_or_default();
        let _ = std::fs::remove_file(&path);
        list
    };
    list.lines()
        .filter(|l| REMEMBERED_LABELS.contains(l))
        .map(String::from)
        .collect()
}

fn with_positions<T>(app: &AppHandle, f: impl FnOnce(&mut HashMap<String, SavedPos>) -> T) -> T {
    let mut guard = POSITIONS.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let loaded = positions_file(app)
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<HashMap<String, SavedPos>>(&s).ok())
            .unwrap_or_default();
        *guard = Some(loaded);
    }
    f(guard.as_mut().expect("positions map initialised above"))
}

pub fn remember_position(app: &AppHandle, label: &str, pos: PhysicalPosition<i32>) {
    if !REMEMBERED_LABELS.contains(&label) {
        return;
    }
    with_positions(app, |map| {
        map.insert(label.to_string(), SavedPos { x: pos.x, y: pos.y });
    });
    // przeciąganie to dziesiątki zdarzeń na sekundę; na dysk idzie stan po chwili ciszy
    static PENDING: AtomicBool = AtomicBool::new(false);
    if PENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        PENDING.store(false, Ordering::SeqCst);
        let snapshot = with_positions(&app, |map| map.clone());
        if let (Some(path), Ok(json)) = (positions_file(&app), serde_json::to_string(&snapshot)) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        }
    });
}

/// Zapamiętane miejsce w pikselach ekranu, o ile monitor, na którym leży, jest nadal podłączony.
fn saved_pixels(app: &AppHandle, label: &str) -> Option<PhysicalPosition<i32>> {
    let pos = with_positions(app, |map| map.get(label).copied())?;
    let monitors = app.available_monitors().ok()?;
    let visible = monitors.iter().any(|m| {
        let mp = m.position();
        let ms = m.size();
        let cx = pos.x + 40;
        let cy = pos.y + 20;
        cx >= mp.x && cy >= mp.y && cx < mp.x + ms.width as i32 && cy < mp.y + ms.height as i32
    });
    visible.then(|| PhysicalPosition::new(pos.x, pos.y))
}

fn saved_position(app: &AppHandle, label: &str) -> Option<(f64, f64)> {
    let pos = saved_pixels(app, label)?;
    let monitors = app.available_monitors().ok()?;
    let scale = monitors
        .iter()
        .find(|m| {
            let mp = m.position();
            let ms = m.size();
            pos.x >= mp.x
                && pos.x < mp.x + ms.width as i32
                && pos.y >= mp.y
                && pos.y < mp.y + ms.height as i32
        })
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);
    Some((pos.x as f64 / scale, pos.y as f64 / scale))
}

fn main_monitor_rect(app: &AppHandle) -> Option<(f64, f64, f64, f64)> {
    let monitor = app
        .get_webview_window("main")
        .and_then(|w| w.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten())
        .or_else(|| app.available_monitors().ok()?.into_iter().next())?;
    let scale = monitor.scale_factor();
    let pos = monitor.position();
    let size = monitor.size();
    Some((
        pos.x as f64 / scale,
        pos.y as f64 / scale,
        size.width as f64 / scale,
        size.height as f64 / scale,
    ))
}

pub fn close_auxiliary_windows(app: &AppHandle) {
    for label in AUX_WINDOW_LABELS {
        if let Some(win) = app.get_webview_window(label) {
            let _ = win.hide();
            let _ = win.destroy();
        }
    }
}

fn unregister_shortcuts(app: &AppHandle) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let _ = app.global_shortcut().unregister_all();
}

/// Pozycję, odtworzenie i ustawienia zapisuje okno, a gdy go nie ma, sam Rust.
fn ask_to_save(app: &AppHandle) {
    {
        let mut asked = SAVE_ASKED.lock().unwrap_or_else(|e| e.into_inner());
        if asked.is_some() {
            return;
        }
        *asked = Some(Instant::now());
    }
    if crate::native_audio::is_headless() {
        crate::native_audio::headless::save_on_quit();
    }
    if !UI_READY.load(Ordering::SeqCst) || app.emit_to("main", "zenith-app-quitting", ()).is_err() {
        SAVED.store(true, Ordering::SeqCst);
    }
}

fn saving() -> bool {
    !SAVED.load(Ordering::SeqCst)
        && SAVE_ASKED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some_and(|t| t.elapsed() < SAVE_LIMIT)
}

#[tauri::command]
pub fn app_saved() {
    SAVED.store(true, Ordering::SeqCst);
}

/// Cmd+Q, Dock i zamknięcie systemu kończą pętlę zdarzeń bez graceful_shutdown; zapis okna potrzebuje jej do końca.
pub fn save_at_exit(app: &AppHandle) {
    ask_to_save(app);
    #[cfg(any(windows, target_os = "macos"))]
    while saving() {
        pump_one_event();
    }
}

// po jednym komunikacie, bo tao w tym stanie wystawia WM_PAINT bez końca, a limit czasu ma dalej działać
#[cfg(windows)]
fn pump_one_event() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };
    // SAFETY: wątek główny, MSG wypełnia PeekMessageW zanim trafi dalej
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        if PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        } else {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[cfg(target_os = "macos")]
fn pump_one_event() {
    use std::ffi::c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopDefaultMode: *const c_void;
        fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, after_source: u8) -> i32;
    }
    // SAFETY: wątek główny; tao pomija własne zdarzenia, póki trwa obsługa wyjścia
    unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.02, 1) };
}

pub fn graceful_shutdown(app: &AppHandle) {
    if SHUTTING_DOWN.swap(true, Ordering::SeqCst) {
        return;
    }

    ask_to_save(app);
    unregister_shortcuts(app);
    if UI_READY.load(Ordering::SeqCst) {
        crate::webview_tuning::clear_gpu_probe();
    }

    let app = app.clone();
    if app
        .run_on_main_thread({
            let app = app.clone();
            move || {
                close_auxiliary_windows(&app);

                let app2 = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(180));
                    while saving() {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    let app3 = app2.clone();
                    if app2
                        .run_on_main_thread(move || {
                            // podmiana dużego pliku trwa kilka sekund i przez ten czas okno stałoby zamrożone
                            if crate::auto_update::is_staged() {
                                if let Some(main) = app3.get_webview_window("main") {
                                    let _ = main.hide();
                                }
                            }
                            app3.exit(0);
                        })
                        .is_err()
                    {
                        std::process::exit(0);
                    }
                    std::thread::sleep(Duration::from_millis(400));
                    crate::auto_update::wait_applied();
                    std::process::exit(0);
                });
            }
        })
        .is_err()
    {
        std::process::exit(0);
    }
}

pub fn is_shutting_down() -> bool {
    SHUTTING_DOWN.load(Ordering::SeqCst)
}

static HIDE_GEN: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct MainGeo {
    pos: tauri::PhysicalPosition<i32>,
    size: tauri::PhysicalSize<u32>,
    maximized: bool,
}
static MAIN_GEO: Mutex<Option<MainGeo>> = Mutex::new(None);
static KEEP_UI: AtomicBool = AtomicBool::new(false);
static REBUILDING: AtomicBool = AtomicBool::new(false);
// okno zbudowane w ukryciu dla akcji, której nie umie Rust; po ui_ready JS dostaje sygnał, że może zniknąć znowu
static WAKING: AtomicBool = AtomicBool::new(false);
// ukryte okno nie zostało zmaksymalizowane, bo maximize je pokazuje; robi to dopiero pierwsze pokazanie
static WOKE_HIDDEN: AtomicBool = AtomicBool::new(false);
// uśpiona strona schowanego okna: gra i liczy sam Rust, a powrót przeładowuje ją zamiast budować okno od nowa
static PARKED: AtomicBool = AtomicBool::new(false);
pub(crate) const RESTORED_JS: &str =
    "window.__ZENITH_RESTORED__ = true; window.close = function () {};";
// zanim JS okna głównego podepnie nasłuchy, akcje z zasobnika, skrótów i mini czekają tutaj zamiast przepaść
static UI_READY: AtomicBool = AtomicBool::new(false);
static NOT_READY_AT: AtomicU64 = AtomicU64::new(0);
static PENDING_UI: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());

// po 15 s bez sygnału z JS wysyłamy normalnie, żeby zasobnik nie utknął z martwą kolejką
pub fn ui_is_ready() -> bool {
    let now = now_ms();
    UI_READY.load(Ordering::SeqCst)
        || now.saturating_sub(NOT_READY_AT.load(Ordering::SeqCst)) > 15_000
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn mark_not_ready() {
    NOT_READY_AT.store(now_ms(), Ordering::SeqCst);
    UI_READY.store(false, Ordering::SeqCst);
}

/// Tło widoczne, zanim strona się narysuje, i przy rozciąganiu okna; te same kolory ma index.html.
fn start_background(light: bool) -> tauri::window::Color {
    if glass().is_some() {
        tauri::window::Color(0, 0, 0, 0)
    } else if light {
        tauri::window::Color(246, 247, 251, 255)
    } else {
        tauri::window::Color(23, 26, 34, 255)
    }
}

pub fn light_theme() -> bool {
    crate::prefs::value("zenith_theme_light").is_some_and(|v| v == "1")
}

/// Mica i Acrylic w tej postaci są od Windows 11 22H2; wcześniej okno zostaje przy zwykłym tle.
#[tauri::command(async)]
pub fn glass_supported() -> bool {
    #[cfg(windows)]
    return snap::build() >= 22621;
    #[cfg(not(windows))]
    false
}

/// Wybrany materiał jako wartość DWM_SYSTEMBACKDROP_TYPE.
pub fn glass() -> Option<u32> {
    let kind = match crate::prefs::value("zenith_glass")?.as_str() {
        "mica" => 2,
        "acrylic" => 3,
        _ => return None,
    };
    glass_supported().then_some(kind)
}

pub fn apply_background(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        #[cfg(windows)]
        backdrop(&main);
        let _ = main.set_background_color(Some(start_background(light_theme())));
    }
}

/// Powiększenie interfejsu; najmniejsze okno rośnie razem z nim, żeby układ miał tyle samo miejsca.
pub fn apply_zoom(app: &AppHandle) {
    let Some(main) = app.get_webview_window("main") else {
        return;
    };
    let zoom = crate::prefs::value("zenith_zoom")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|z| (0.5..=2.0).contains(z))
        .unwrap_or(1.0);
    let _ = main.set_zoom(zoom);
    if let Some(cfg) = app.config().app.windows.first() {
        let side = |v: Option<f64>| v.unwrap_or_default() * zoom.max(1.0);
        let min = tauri::LogicalSize::new(side(cfg.min_width), side(cfg.min_height));
        let _ = main.set_min_size(Some(min));
    }
}

/// Kładzie za oknem materiał systemu albo go zdejmuje.
#[cfg(windows)]
fn backdrop(win: &tauri::WebviewWindow) {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::{
        DwmEnableBlurBehindWindow, DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND,
    };
    use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject};
    if !glass_supported() {
        return;
    }
    let Ok(h) = win.hwnd() else { return };
    let h = h.0 as HWND;
    let kind = glass();
    unsafe {
        for (what, value) in [
            (DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(!light_theme())),
            (DWMWA_SYSTEMBACKDROP_TYPE, kind.unwrap_or(1)),
        ] {
            let _ = DwmSetWindowAttribute(h, what as u32, (&raw const value).cast(), 4);
        }
        // pusty obszar rozmycia: od tej chwili DWM bierze pod uwagę przezroczystość tego, co rysuje okno
        let region = CreateRectRgn(0, 0, -1, -1);
        let blur = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: i32::from(kind.is_some()),
            hRgnBlur: region,
            fTransitionOnMaximized: 0,
        };
        let _ = DwmEnableBlurBehindWindow(h, &blur);
        DeleteObject(region);
    }
}

/// Okno istnieje i jego JS działa; uśpione dostałoby zdarzenie, którego nikt już nie odbierze.
pub fn main_alive(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some() && !PARKED.load(Ordering::SeqCst)
}

/// Zwraca false, gdy okno jest gotowe i zdarzenie trzeba wysłać od razu.
pub fn defer_ui_event(event: &'static str, payload: &str) -> bool {
    if ui_is_ready() {
        return false;
    }
    let mut q = PENDING_UI.lock().unwrap_or_else(|p| p.into_inner());
    if q.len() < 32 {
        q.push((event, payload.to_string()));
    }
    true
}

#[tauri::command]
pub fn ui_ready(app: AppHandle) {
    // test dymny AppImage czeka na tę linię, bo żywy proces WebKit to jeszcze nie działający interfejs
    crate::diag::log("ui ready".into());
    crate::mark("ui ready");
    UI_READY.store(true, Ordering::SeqCst);
    crate::webview_tuning::gpu_render_ok();
    crate::safe_mode::ui_ready();
    let q = std::mem::take(&mut *PENDING_UI.lock().unwrap_or_else(|p| p.into_inner()));
    for (event, payload) in q {
        let _ = app.emit_to("main", event, payload);
    }
    let hidden = app
        .get_webview_window("main")
        .is_some_and(|w| !w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false));
    if WAKING.swap(false, Ordering::SeqCst) && hidden {
        hold_ui();
        let _ = app.emit_to("main", "zenith-hidden-to-tray", ());
    }
}

/// Akcja, której Rust nie obsłuży bez okna (polubienie z kontem, tasowanie): ukryte okno wstaje i dostaje ją po starcie JS.
pub fn wake_for(app: &AppHandle, event: &'static str, payload: &str) {
    if main_alive(app) {
        if !defer_ui_event(event, payload) {
            let _ = app.emit_to("main", event, payload);
        }
        return;
    }
    WAKING.store(true, Ordering::SeqCst);
    if !unpark(app) {
        rebuild_main(app, false);
    }
    defer_ui_event(event, payload);
}

/// Pierwsze pokazanie okna zbudowanego w ukryciu: maksymalizacja, której wtedy nie dało się zrobić.
pub fn reveal_woken(w: &tauri::WebviewWindow) {
    if WOKE_HIDDEN.swap(false, Ordering::SeqCst)
        && MAIN_GEO
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some_and(|g| g.maximized)
    {
        let _ = w.maximize();
    }
}

/// JS po schowaniu okna mówi, czy musi żyć dalej: wtyczki bez odpowiednika w Ruście albo dociąganie radia.
#[tauri::command]
pub fn ui_keep(app: AppHandle, keep: bool) {
    KEEP_UI.store(keep, Ordering::SeqCst);
    let hidden = app
        .get_webview_window("main")
        .is_some_and(|w| !w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false));
    if !keep && hidden {
        main_hidden(&app);
    }
}

// do odpowiedzi JS okno zostaje; zgubione zdarzenie (zasobnik tuż po starcie) nie może go zwolnić z wtyczkami
pub fn hold_ui() {
    KEEP_UI.store(true, Ordering::SeqCst);
}

pub fn ui_drop_enabled() -> bool {
    // po powrocie okno odtwarza widok z migawki, więc w zasobniku może zostać sam Rust zamiast całego WebView
    let default_on = cfg!(any(target_os = "linux", windows));
    crate::native_audio::available()
        && match std::env::var("ZENITH_UI_DROP").as_deref() {
            Ok("0") => false,
            Ok("1") => true,
            _ => default_on,
        }
}

fn ui_drop_delay_ms() -> u64 {
    std::env::var("ZENITH_UI_DROP_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        // na Windows okno często chowa się i wraca co chwilę, a powrót uśpionego to przeładowanie strony
        .unwrap_or(if cfg!(windows) { 30_000 } else { 3000 })
}

/// Uśpione okno wraca w ułamku sekundy i zajmuje kilka MB więcej niż żadne, więc znika dopiero po tym czasie.
#[cfg(windows)]
fn park_ms() -> u64 {
    std::env::var("ZENITH_UI_PARK_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(600_000)
}

fn min_drop_delay_ms() -> u64 {
    std::env::var("ZENITH_MIN_DROP_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(90_000)
}

// po dłuższej minimalizacji JS zapisuje widok i decyduje o zwolnieniu, tak samo jak przy zasobniku
pub fn main_minimized(app: &AppHandle) {
    let delay = min_drop_delay_ms();
    if !cfg!(windows) || delay == 0 || !ui_drop_enabled() {
        return;
    }
    let gen = HIDE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(delay));
        let still = app
            .get_webview_window("main")
            .is_some_and(|w| w.is_minimized().unwrap_or(false));
        if HIDE_GEN.load(Ordering::SeqCst) != gen || is_shutting_down() || !still {
            return;
        }
        hold_ui();
        let _ = app.emit_to("main", "zenith-hidden-to-tray", ());
    });
}

pub fn main_hidden(app: &AppHandle) {
    if !ui_drop_enabled() {
        return;
    }
    let gen = HIDE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        type Step = (u64, fn(&AppHandle));
        #[cfg(windows)]
        let steps: [Step; 2] = [(ui_drop_delay_ms(), park_main), (park_ms(), drop_main)];
        #[cfg(not(windows))]
        let steps: [Step; 1] = [(ui_drop_delay_ms(), drop_main)];
        for (wait, step) in steps {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            if HIDE_GEN.load(Ordering::SeqCst) != gen || is_shutting_down() {
                return;
            }
            let a = app.clone();
            let _ = app.run_on_main_thread(move || step(&a));
        }
    });
}

/// Okno główne, o ile wolno zabrać mu WebView; druga wartość mówi, czy jest zminimalizowane.
fn idle_main(app: &AppHandle) -> Option<(tauri::WebviewWindow, bool)> {
    // okna wtyczek i telefon z pilotem nie trzymają okna: stan, tekst i wyszukiwarkę daje im wtedy Rust
    if KEEP_UI.load(Ordering::SeqCst) {
        return None;
    }
    let w = app.get_webview_window("main")?;
    let minimized = cfg!(windows) && w.is_minimized().unwrap_or(false);
    (minimized || !w.is_visible().unwrap_or(true)).then_some((w, minimized))
}

#[cfg(windows)]
fn park_main(app: &AppHandle) {
    let Some((w, minimized)) = idle_main(app) else {
        return;
    };
    if PARKED.swap(true, Ordering::SeqCst) {
        return;
    }
    mark_not_ready();
    if let (true, Ok(h)) = (minimized, w.hwnd()) {
        crate::thumbbar::iconic(app, h.0 as isize, true);
    }
    crate::native_audio::set_headless(true);
    crate::mark("window parked");
    let a = app.clone();
    crate::wv2_mem::suspend(&w, move || {
        // stary WebView2 nie umie usypiać; z wątku obok, bo okno nie może zniknąć we własnym wywołaniu zwrotnym
        let a = a.clone();
        std::thread::spawn(move || {
            let b = a.clone();
            let _ = a.run_on_main_thread(move || {
                if PARKED.load(Ordering::SeqCst) {
                    drop_main(&b);
                }
            });
        });
    });
    crate::wv2_mem::aux_low(app, true);
}

/// Budzi uśpione okno; false, gdy nie spało.
#[cfg(windows)]
fn unpark(app: &AppHandle) -> bool {
    if !PARKED.swap(false, Ordering::SeqCst) {
        return false;
    }
    if let Some(w) = app.get_webview_window("main") {
        mark_not_ready();
        if let Ok(h) = w.hwnd() {
            crate::thumbbar::iconic(app, h.0 as isize, false);
        }
        crate::wv2_mem::aux_low(app, false);
        crate::wv2_mem::wake(&w);
    }
    true
}

#[cfg(not(windows))]
fn unpark(_app: &AppHandle) -> bool {
    false
}

pub fn drop_main(app: &AppHandle) {
    if let Some((w, minimized)) = idle_main(app) {
        let geo_now = (!minimized && !WOKE_HIDDEN.load(Ordering::SeqCst))
            .then(|| w.outer_position().ok().zip(w.inner_size().ok()))
            .flatten();
        if let Some((pos, size)) = geo_now {
            let maximized = w.is_maximized().unwrap_or(false);
            let mut geo = MAIN_GEO.lock().unwrap_or_else(|p| p.into_inner());
            // rozmiar zmaksymalizowanego okna to obszar roboczy; po przywróceniu zostaje ostatni zwykły
            match (maximized, geo.as_mut()) {
                (true, Some(g)) => g.maximized = true,
                _ => {
                    *geo = Some(MainGeo {
                        pos,
                        size,
                        maximized,
                    })
                }
            }
        }
        crate::mark("window dropped");
        mark_not_ready();
        #[cfg(windows)]
        if let (true, Ok(h)) = (minimized, w.hwnd()) {
            crate::thumbbar::iconic(app, h.0 as isize, true);
        }
        // uśpione okno oddało już kolejkę, a drugie przejęcie skasowałoby to, co Rust od tej pory zagrał
        if !PARKED.swap(false, Ordering::SeqCst) {
            crate::native_audio::set_headless(true);
        }
        #[cfg(target_os = "linux")]
        let _ = w.with_webview(|wv| {
            use webkit2gtk::WebViewExt;
            wv.inner().terminate_web_process();
        });
        let _ = if minimized {
            w.as_ref().close()
        } else {
            w.destroy()
        };
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            #[cfg(target_os = "linux")]
            unsafe {
                libc::malloc_trim(0);
            }
            // szybki powrót okna w tych 1,5 s nie może zostawić mini i nakładki na niskim limicie pamięci
            if !main_alive(&app) {
                crate::wv2_mem::aux_low(&app, true);
            }
        });
    }
}

pub fn ensure_main(app: &AppHandle) -> bool {
    HIDE_GEN.fetch_add(1, Ordering::SeqCst);
    if app.get_webview_window("main").is_some() {
        unpark(app);
        return false;
    }
    rebuild_main(app, true)
}

fn rebuild_main(app: &AppHandle, show: bool) -> bool {
    // budowa WebView2 pompuje komunikaty, więc zdarzenie okna w tym czasie zbudowałoby drugi
    if REBUILDING.swap(true, Ordering::SeqCst) {
        return true;
    }
    mark_not_ready();
    let Some(mut cfg) = app.config().app.windows.first().cloned() else {
        REBUILDING.store(false, Ordering::SeqCst);
        return false;
    };
    cfg.background_color = Some(start_background(light_theme()));
    let h = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(win) = h.get_window("main") {
            #[cfg(windows)]
            if let Ok(hwnd) = win.hwnd() {
                crate::thumbbar::iconic(&h, hwnd.0 as isize, false);
            }
            let size = win.inner_size().unwrap_or_default();
            let b = tauri::webview::WebviewBuilder::from_config(&cfg)
                .auto_resize()
                .enable_clipboard_access()
                .initialization_script(RESTORED_JS);
            match win.add_child(b, PhysicalPosition::new(0, 0), size) {
                Ok(_) if !show => apply_zoom(&h),
                Ok(_) => {
                    apply_zoom(&h);
                    crate::wv2_mem::aux_low(&h, false);
                    // okno przywrócone z paska ma już fokus; zasobnik przywraca też schowane po zminimalizowaniu
                    if win.is_minimized().unwrap_or(false) {
                        let _ = win.unminimize();
                    }
                    if !win.is_visible().unwrap_or(true) {
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                }
                Err(e) => crate::diag::error(format!("[zenith] main webview rebuild failed: {e}")),
            }
            REBUILDING.store(false, Ordering::SeqCst);
            return;
        }
        // budowane niewidoczne: inaczej mignie w domyślnym miejscu, zanim trafi na zapamiętaną pozycję
        let built = WebviewWindowBuilder::from_config(&h, &cfg).map(|b| {
            b.visible(false)
                .enable_clipboard_access()
                .initialization_script(RESTORED_JS)
        });
        match built.and_then(|b| b.build()) {
            Ok(w) => {
                crate::webview_tuning::tune(&w);
                #[cfg(target_os = "linux")]
                crate::app_icon::window(&w);
                #[cfg(windows)]
                if glass().is_some() {
                    backdrop(&w);
                }
                apply_zoom(&h);
                if show {
                    crate::wv2_mem::aux_low(&h, false);
                }
                if let Some(g) = *MAIN_GEO.lock().unwrap_or_else(|p| p.into_inner()) {
                    let _ = w.set_size(g.size);
                    let _ = w.set_position(g.pos);
                    // monitor odłączony, gdy okno siedziało w zasobniku: bez tego wróciłoby poza ekran
                    keep_on_screen(&w);
                    if g.maximized && show {
                        let _ = w.maximize();
                    }
                }
                WOKE_HIDDEN.store(!show, Ordering::SeqCst);
                if show {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            Err(e) => crate::diag::error(format!("[zenith] main window rebuild failed: {e}")),
        }
        REBUILDING.store(false, Ordering::SeqCst);
    });
    true
}

pub fn aux_windows_use_transparency() -> bool {
    !cfg!(target_os = "linux")
}

// GTK3 na Waylandzie ignoruje keep_above i skip_taskbar; w KWin ustawia je tylko jego własny skrypt
#[cfg(target_os = "linux")]
pub(crate) static KWIN_PINS: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
pub(crate) fn kwin_pin_aux_windows() {
    std::thread::spawn(|| {
        let run = || -> Result<(), Box<dyn std::error::Error>> {
            const KWIN: Option<&str> = Some("org.kde.KWin");
            const SCRIPTING: Option<&str> = Some("org.kde.kwin.Scripting");
            let conn = zbus::blocking::Connection::session()?;
            let mut dir = std::env::var_os("XDG_RUNTIME_DIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            // z piaskownicy Flatpaka KWin widzi tylko ten jeden katalog, pod tą samą ścieżką
            if let Some(id) = std::env::var_os("FLATPAK_ID") {
                dir = dir.join("app").join(id);
            }
            let file = dir.join(format!("zenith-kwin-pin-{}.js", std::process::id()));
            // KWin 6 ma stackingOrder i windowAdded, KWin 5 clientList() i clientAdded
            const PIN_JS: &str = r#"function pin(w) {
  if (w && w.pid == ZENITH_PID && /^Zenith (Lyrics|Mini)/.test(w.caption)) {
    w.keepAbove = true;
    w.skipTaskbar = true;
    w.onAllDesktops = true;
  }
}
(workspace.stackingOrder || workspace.clientList()).forEach(pin);
(workspace.windowAdded || workspace.clientAdded).connect(pin);
"#;
            let js = PIN_JS.replace("ZENITH_PID", &std::process::id().to_string());
            let _ = std::fs::remove_file(&file);
            // create_new nie pójdzie za dowiązaniem podłożonym we wspólnym /tmp ani nie nadpisze cudzego pliku
            std::io::Write::write_all(
                &mut std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&file)?,
                js.as_bytes(),
            )?;
            let path = file.to_string_lossy().to_string();
            let _ = conn.call_method(
                KWIN,
                "/Scripting",
                SCRIPTING,
                "unloadScript",
                &("zenith-pin",),
            );
            conn.call_method(
                KWIN,
                "/Scripting",
                SCRIPTING,
                "loadScript",
                &(path.as_str(), "zenith-pin"),
            )?;
            conn.call_method(KWIN, "/Scripting", SCRIPTING, "start", &())?;
            Ok(())
        };
        match run() {
            Ok(()) => KWIN_PINS.store(true, Ordering::SeqCst),
            Err(e) => crate::diag::debug(format!("[zenith] kwin pin unavailable: {e}")),
        }
    });
}

fn style_aux_window<'a, R: tauri::Runtime, M: tauri::Manager<R>>(
    mut b: WebviewWindowBuilder<'a, R, M>,
) -> WebviewWindowBuilder<'a, R, M> {
    b = b
        .always_on_top(true)
        .decorations(false)
        .shadow(false)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .focused(false);
    if aux_windows_use_transparency() {
        b.transparent(true)
    } else {
        b.transparent(false)
            .background_color(tauri::window::Color(10, 11, 16, 255))
    }
}

fn reveal_aux_window(win: &tauri::WebviewWindow) {
    let _ = win.show();
    // tao dobiera ekran z pozycji logicznej, a ta przy monitorach o różnej skali pasuje też do niewłaściwego
    if let Some(at) = saved_pixels(win.app_handle(), win.label()) {
        if win.outer_position().is_ok_and(|now| now != at) {
            let _ = win.set_position(at);
        }
    }
    keep_on_screen(win);
}

/// Okno schowane, gdy odłączano monitor, zostaje poza ekranem, bo system przenosi tylko widoczne.
pub(crate) fn bring_back_if_lost(win: &tauri::WebviewWindow) {
    if win.is_maximized().unwrap_or(false) || win.is_minimized().unwrap_or(false) {
        return;
    }
    let (Ok(pos), Ok(size), Ok(monitors)) = (
        win.outer_position(),
        win.outer_size(),
        win.available_monitors(),
    ) else {
        return;
    };
    let bar = (pos.x, pos.y, size.width as i32, 40);
    let screens = monitors.iter().map(|m| {
        let (p, s) = (m.position(), m.size());
        (p.x, p.y, s.width as i32, s.height as i32)
    });
    if out_of_reach(bar, screens) {
        keep_on_screen(win);
    }
}

// 40 px paska tytułu na którymkolwiek ekranie wystarczy, żeby okno złapać; reszta to wybór użytkownika
fn out_of_reach(
    (x, y, w, h): (i32, i32, i32, i32),
    mut screens: impl Iterator<Item = (i32, i32, i32, i32)>,
) -> bool {
    !screens.any(|(sx, sy, sw, sh)| {
        (x + w).min(sx + sw) - x.max(sx) >= 40 && (y + h).min(sy + sh) - y.max(sy) >= h / 2
    })
}

fn refocus_main(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.set_focus();
    }
}

fn show_without_focus(win: &tauri::WebviewWindow) -> Result<(), String> {
    if !win.is_visible().unwrap_or(false) {
        win.show().map_err(|e| e.to_string())?;
    }
    bring_back_if_lost(win);
    refocus_main(win.app_handle());
    Ok(())
}

#[tauri::command]
pub async fn open_lyrics_overlay(app: AppHandle) -> Result<(), String> {
    if is_shutting_down() {
        return Ok(());
    }
    if let Some(existing) = app.get_webview_window("lyrics-overlay") {
        return show_without_focus(&existing);
    }

    let (w, h) = (640.0, 160.0);
    let (x, y) = saved_position(&app, "lyrics-overlay").unwrap_or_else(|| {
        main_monitor_rect(&app)
            .map(|(mx, my, mw, mh)| (mx + (mw - w) / 2.0, my + (mh - h - 120.0).max(0.0)))
            .unwrap_or((100.0, 100.0))
    });

    let builder = crate::proxy::through(WebviewWindowBuilder::new(
        &app,
        "lyrics-overlay",
        WebviewUrl::App("overlay.html".into()),
    ))
    .additional_browser_args(&merged_webview_args())
    .enable_clipboard_access()
    .title("Zenith Lyrics")
    .inner_size(w, h)
    .min_inner_size(420.0, 96.0)
    .position(x, y)
    .resizable(true);
    let win = style_aux_window(builder)
        .build()
        .map_err(|e| e.to_string())?;
    let _ = win.set_ignore_cursor_events(true);
    reveal_aux_window(&win);
    crate::webview_tuning::tune(&win);
    refocus_main(&app);
    Ok(())
}

// stałe 1280x800 na 1440p czy 4K przy skali 2 to okienko na pół ekranu, w którym treść się nie mieści
pub fn first_open_size((w, h): (u32, u32), (aw, ah): (u32, u32)) -> (u32, u32) {
    let fit = |cur: u32, area: u32| (area / 5 * 4).max(cur).min(area);
    if aw == 0 || ah == 0 {
        return (w, h);
    }
    (fit(w, aw), fit(h, ah))
}

pub(crate) fn fit_first_open(win: &tauri::WebviewWindow) {
    let Ok(size) = win.inner_size() else {
        return;
    };
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten())
        .or_else(|| win.available_monitors().ok()?.into_iter().next());
    let Some(m) = monitor else { return };
    let area = m.work_area().size;
    let want = first_open_size((size.width, size.height), (area.width, area.height));
    if want != (size.width, size.height) {
        let _ = win.set_size(tauri::PhysicalSize::new(want.0, want.1));
        let _ = win.center();
    }
}

pub fn clamp_rect(
    (x, y, w, h): (i32, i32, i32, i32),
    (ax, ay, aw, ah): (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    // niektóre serwery wyświetlania podają obszar roboczy 0×0, a clamp z odwróconymi granicami przerywa program
    if aw < 1 || ah < 1 {
        return (x, y, w, h);
    }
    let w = w.min(aw).max(1);
    let h = h.min(ah).max(1);
    let x = x.clamp(ax, ax + aw - w);
    let y = y.clamp(ay, ay + ah - h);
    (x, y, w, h)
}

pub(crate) fn keep_on_screen(win: &tauri::WebviewWindow) {
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else {
        return;
    };
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());
    let Some(m) = monitor else { return };
    let wa = m.work_area();
    let area = (
        wa.position.x,
        wa.position.y,
        wa.size.width as i32,
        wa.size.height as i32,
    );
    let cur = (pos.x, pos.y, size.width as i32, size.height as i32);
    let fixed = clamp_rect(cur, area);
    if fixed.2 != cur.2 || fixed.3 != cur.3 {
        let _ = win.set_size(tauri::PhysicalSize::new(fixed.2 as u32, fixed.3 as u32));
    }
    if fixed.0 != cur.0 || fixed.1 != cur.1 {
        let _ = win.set_position(PhysicalPosition::new(fixed.0, fixed.1));
    }
}

#[cfg(test)]
mod clamp_tests {
    use super::{clamp_rect, first_open_size, out_of_reach};

    #[test]
    fn first_open_takes_most_of_a_big_screen() {
        assert_eq!(first_open_size((2560, 1600), (3840, 2080)), (3072, 1664));
        assert_eq!(first_open_size((1280, 800), (1920, 1040)), (1536, 832));
        assert_eq!(first_open_size((1280, 800), (1366, 728)), (1280, 728));
    }

    #[test]
    fn an_empty_work_area_leaves_the_window_alone() {
        assert_eq!(
            clamp_rect((10, 20, 800, 300), (0, 0, 0, 0)),
            (10, 20, 800, 300)
        );
        assert_eq!(first_open_size((1280, 800), (0, 0)), (1280, 800));
    }

    #[test]
    fn only_a_window_nobody_can_grab_is_brought_back() {
        let left = (0, 0, 1920, 1080);
        let right = (1920, 0, 2560, 1440);
        let lost = |x, y, screens: &[_]| out_of_reach((x, y, 800, 40), screens.iter().copied());
        assert!(!lost(2000, 100, &[left, right]));
        assert!(lost(2000, 100, &[left]));
        // wysunięte przez użytkownika w dół i w bok, ale z widocznym paskiem
        assert!(!lost(-700, 1050, &[left]));
        assert!(lost(-790, 1050, &[left]));
        assert!(lost(100, -60, &[left]));
    }

    #[test]
    fn pulls_a_window_back_from_the_top_left() {
        assert_eq!(
            clamp_rect((-50, -30, 800, 300), (0, 0, 1920, 1040)),
            (0, 0, 800, 300)
        );
    }

    #[test]
    fn shrinks_a_window_bigger_than_the_screen() {
        assert_eq!(
            clamp_rect((100, 900, 1600, 400), (0, 0, 1280, 680)),
            (0, 280, 1280, 400)
        );
    }

    #[test]
    fn respects_a_second_monitor_on_the_left() {
        assert_eq!(
            clamp_rect((-2000, 10, 860, 330), (-1920, 0, 1920, 1080)),
            (-1920, 10, 860, 330)
        );
    }
}

#[tauri::command]
pub async fn open_lyrics_second_screen(app: AppHandle) -> Result<(), String> {
    if is_shutting_down() {
        return Ok(());
    }
    if let Some(existing) = app.get_webview_window("lyrics-second") {
        return show_without_focus(&existing);
    }

    let monitors = app.available_monitors().map_err(|e| e.to_string())?;
    let main_mon = app
        .get_webview_window("main")
        .and_then(|w| w.current_monitor().ok().flatten());
    let target = monitors
        .iter()
        .find(|m| match &main_mon {
            Some(mm) => m.position() != mm.position(),
            None => false,
        })
        .cloned()
        .or_else(|| main_mon.clone())
        .or_else(|| monitors.first().cloned())
        .ok_or("No monitor found")?;
    let single_screen = monitors.len() < 2;
    let scale = target.scale_factor();
    let pos = target.position();
    let size = target.size();
    let mon_x = pos.x as f64 / scale;
    let mon_y = pos.y as f64 / scale;
    let mon_w = size.width as f64 / scale;
    let mon_h = size.height as f64 / scale;
    let (w, h) = if single_screen {
        ((mon_w * 0.7).max(640.0), 340.0)
    } else {
        (mon_w, (mon_h * 0.55).max(360.0))
    };
    let default_pos = if single_screen {
        (mon_x + (mon_w - w) / 2.0, mon_y + 48.0)
    } else {
        (mon_x, mon_y + mon_h - h)
    };
    // Wayland ignoruje pozycję okna; drugi monitor da się wskazać tylko pełnym ekranem na jego wyjściu
    let wl_full = crate::native_wayland() && !single_screen;
    let (x, y) = if wl_full {
        default_pos
    } else {
        saved_position(&app, "lyrics-second").unwrap_or(default_pos)
    };

    let builder = crate::proxy::through(WebviewWindowBuilder::new(
        &app,
        "lyrics-second",
        WebviewUrl::App("overlay.html".into()),
    ))
    .additional_browser_args(&merged_webview_args())
    .enable_clipboard_access()
    .title("Zenith Lyrics")
    .resizable(true)
    .min_inner_size(560.0, 260.0)
    .inner_size(w, h)
    .position(x, y)
    .fullscreen(wl_full);
    let win = style_aux_window(builder)
        .build()
        .map_err(|e| e.to_string())?;
    // samo fullscreen(true) kompozytor stawia na bieżącym ekranie, zwykle tym z oknem głównym
    #[cfg(target_os = "linux")]
    if let Some(i) = monitors
        .iter()
        .position(|m| m.position() == target.position())
        .filter(|_| wl_full)
    {
        let w2 = win.clone();
        let _ = win.run_on_main_thread(move || {
            use gtk::prelude::GtkWindowExt;
            if let Ok(gw) = w2.gtk_window() {
                if let Some(s) = gw.screen() {
                    gw.fullscreen_on_monitor(&s, i as i32);
                }
            }
        });
    }
    reveal_aux_window(&win);
    crate::webview_tuning::tune(&win);
    refocus_main(&app);
    Ok(())
}

#[tauri::command]
pub async fn open_mini_player(app: AppHandle) -> Result<(), String> {
    if is_shutting_down() {
        return Ok(());
    }
    if let Some(existing) = app.get_webview_window("mini-player") {
        return show_without_focus(&existing);
    }

    // pełny zestaw przycisków; okno samo dopasuje się do części włączonych w ustawieniach
    let (w, h) = (418.0, 104.0);
    let (x, y) = saved_position(&app, "mini-player").unwrap_or_else(|| {
        main_monitor_rect(&app)
            .map(|(mx, my, mw, mh)| (mx + mw - w - 24.0, my + mh - h - 140.0))
            .unwrap_or((100.0, 100.0))
    });

    let builder = crate::proxy::through(WebviewWindowBuilder::new(
        &app,
        "mini-player",
        WebviewUrl::App("mini.html".into()),
    ))
    .additional_browser_args(&merged_webview_args())
    .enable_clipboard_access()
    .title("Zenith Mini")
    .inner_size(w, h)
    .min_inner_size(272.0, 82.0)
    .position(x, y)
    // rozmiar wylicza miniSize z widocznych części; układ się nie skaluje, a każda zmiana i tak go nadpisywała
    .resizable(false);
    let win = style_aux_window(builder)
        .build()
        .map_err(|e| e.to_string())?;
    reveal_aux_window(&win);
    crate::webview_tuning::tune(&win);
    refocus_main(&app);
    Ok(())
}

#[tauri::command]
pub fn aux_emit(app: AppHandle, event: String, payload: Option<String>) -> Result<(), String> {
    const EVENTS: [&str; 3] = [
        "zenith-mini-action",
        "zenith-mini-ready",
        "zenith-overlay-ready",
    ];
    if !EVENTS.contains(&event.as_str()) {
        return Err("unknown event".into());
    }
    app.emit(&event, payload).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn close_window(app: AppHandle, label: String) -> Result<(), String> {
    if label == "main" || !AUX_WINDOW_LABELS.contains(&label.as_str()) {
        return Err("refusing to close this window".into());
    }
    if let Some(win) = app.get_webview_window(&label) {
        let _ = win.hide();
        win.destroy().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod aux_style_tests {
    #[test]
    fn linux_aux_windows_skip_transparency() {
        assert_eq!(
            super::aux_windows_use_transparency(),
            !cfg!(target_os = "linux")
        );
    }
}

#[cfg(test)]
mod args_tests {
    #[test]
    fn safe_mode_drops_the_memory_saving_flags() {
        let args = super::WEBVIEW2_ARGS.replace(super::SAVING_ARGS, "");
        assert!(!args.contains("in-process-gpu") && !args.contains("NetworkServiceInProcess"));
        assert!(args.contains("PrivateNetworkAccess"));
    }

    #[test]
    fn webview2_args_match_main_window() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(
            conf["app"]["windows"][0]["additionalBrowserArgs"]
                .as_str()
                .unwrap(),
            super::WEBVIEW2_ARGS
        );
    }
}

/// Własny przycisk maksymalizacji nie dostaje od Windows 11 menu Snap Layouts, a Win+Z otwiera dokładnie to menu.
#[tauri::command]
pub fn snap_layouts(window: tauri::WebviewWindow) {
    #[cfg(windows)]
    snap::show(&window);
    #[cfg(not(windows))]
    let _ = window;
}

// skróty z instalatorów mają AUMID równy identyfikatorowi, a start wprost z exe (autostart, zenith://, aktualizacja)
// dostałby ID ze ścieżki i drugi przycisk na pasku zadań obok przypiętej ikony
#[cfg(windows)]
pub fn set_app_id(id: &str) -> bool {
    let id = windows_core::HSTRING::from(id);
    unsafe { ::windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&id) }.is_ok()
}

#[cfg(all(windows, test))]
mod app_id_tests {
    #[test]
    fn the_process_gets_the_app_id_its_shortcuts_carry() {
        use ::windows::Win32::System::Com::CoTaskMemFree;
        use ::windows::Win32::UI::Shell::GetCurrentProcessExplicitAppUserModelID;
        assert!(super::set_app_id("com.zenithplayer.test"));
        let got = unsafe { GetCurrentProcessExplicitAppUserModelID() }.unwrap();
        let id = unsafe { got.to_string() }.unwrap();
        unsafe { CoTaskMemFree(Some(got.0 as *const _)) };
        assert_eq!(id, "com.zenithplayer.test");
    }
}

#[cfg(windows)]
pub mod snap {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        VIRTUAL_KEY, VK_LWIN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    const FIRST_WIN11_BUILD: u32 = 22000;

    pub fn build() -> u32 {
        let key: Vec<u16> = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\0"
            .encode_utf16()
            .collect();
        let name: Vec<u16> = "CurrentBuildNumber\0".encode_utf16().collect();
        let mut buf = [0u16; 16];
        let mut len = std::mem::size_of_val(&buf) as u32;
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        if rc != 0 {
            return 0;
        }
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..n])
            .trim()
            .parse()
            .unwrap_or(0)
    }

    pub fn show(win: &tauri::WebviewWindow) {
        let Ok(h) = win.hwnd() else { return };
        // skrót działa na oknie z fokusem, więc nad nieaktywnym Zenithem otworzyłby układy innej aplikacji
        if build() < FIRST_WIN11_BUILD || unsafe { GetForegroundWindow() } as isize != h.0 as isize
        {
            return;
        }
        let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let z = b'Z' as VIRTUAL_KEY;
        let keys = [
            key(VK_LWIN, 0),
            key(z, 0),
            key(z, KEYEVENTF_KEYUP),
            key(VK_LWIN, KEYEVENTF_KEYUP),
        ];
        unsafe {
            SendInput(
                keys.len() as u32,
                keys.as_ptr(),
                std::mem::size_of::<INPUT>() as i32,
            )
        };
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn this_machine_reports_a_windows_build_number() {
            assert!(super::build() > 7600);
        }
    }
}
