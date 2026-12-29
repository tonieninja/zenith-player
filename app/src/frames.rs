// Miernik klatek: ZENITH_FRAMES=plik każe oknu samemu przejść scenariusz i zapisać każdą klatkę.
// Tabelę i limity liczy z tego scripts/bench/frames.mjs.
use crate::ui::{AppWindow, Nav, Now, TrackCtx};
use slint::ComponentHandle;
use i_slint_backend_winit::Screen;
use std::cell::RefCell;
use std::sync::atomic::{AtomicI64, AtomicIsize, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread};

/// PROCESS_MEMORY_COUNTERS_EX
#[repr(C)]
#[derive(Default)]
pub(crate) struct Mem {
    cb: u32,
    faults: u32,
    peak: usize,
    pub(crate) set: usize,
    pools: [usize; 4],
    page: usize,
    peak_page: usize,
    pub(crate) private: usize,
}

#[link(name = "kernel32")]
extern "system" {
    fn QueryPerformanceCounter(t: *mut i64) -> i32;
    fn QueryPerformanceFrequency(t: *mut i64) -> i32;
    fn QueryThreadCycleTime(h: HANDLE, c: *mut u64) -> i32;
    fn QueryProcessCycleTime(h: HANDLE, c: *mut u64) -> i32;
    fn K32GetProcessMemoryInfo(h: HANDLE, m: *mut Mem, cb: u32) -> i32;
}

thread_local! {
    static LOG: RefCell<String> = const { RefCell::new(String::new()) };
    static MAIN: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static WAS: RefCell<(Vec<serde_json::Value>, usize)> = const { RefCell::new((Vec::new(), 0)) };
}

fn ticks() -> i64 {
    let mut t = 0;
    // SAFETY: wskaźnik na zmienną lokalną
    unsafe { QueryPerformanceCounter(&mut t) };
    t
}

/// Cykle wątku okna i całego procesu.
fn cycles() -> (u64, u64) {
    let (mut t, mut p) = (0, 0);
    // SAFETY: pseudouchwyty bieżącego wątku i procesu, wskaźniki na zmienne lokalne
    unsafe {
        QueryThreadCycleTime(GetCurrentThread(), &mut t);
        QueryProcessCycleTime(GetCurrentProcess(), &mut p);
    }
    (t, p)
}

fn log(line: std::fmt::Arguments) {
    use std::fmt::Write;
    LOG.with_borrow_mut(|l| {
        let _ = writeln!(l, "{line}");
    });
}

/// Pamięć tego procesu; same zera, gdy system odmówi.
pub(crate) fn memory() -> Mem {
    let mut m = Mem { cb: size_of::<Mem>() as u32, ..Default::default() };
    // SAFETY: struktura ma rozmiar podany w `cb`, uchwyt bieżącego procesu
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.cb) };
    m
}

/// Początek etapu `name`; pusty kończy poprzedni.
fn mark(name: &str) {
    // etapy zastępują rękę użytkownika
    crate::engine::touched();
    let m = memory();
    let (t, p) = cycles();
    log(format_args!("mark,{name},{},{t},{p},{}", ticks(), m.private));
}

static WATCHED: AtomicIsize = AtomicIsize::new(0);
/// Początek malowania każdej klatki, chwila, w której jej piksele były w oknie, i ostatnie odświeżenie przed nią.
static SHOWN: Mutex<Vec<(i64, i64, i64)>> = Mutex::new(Vec::new());
static PAINTING: AtomicI64 = AtomicI64::new(0);
static BEGUN: AtomicI64 = AtomicI64::new(0);

/// Zegar ekranu okna i takt licznika; DWM po bezruchu myli się o milisekundę i zgubione klatki byłyby zmyślone.
static SCREEN: Mutex<Option<(Screen, i64)>> = Mutex::new(None);

/// Ostatnie odświeżenie ekranu z oknem.
fn vblank() -> i64 {
    let screen = SCREEN.lock().unwrap_or_else(|p| p.into_inner());
    let own = screen.as_ref().and_then(|(s, hz)| {
        let ago = s.vblank()?.elapsed().as_nanos() as i128;
        Some(ticks() - (ago * i128::from(*hz) / 1_000_000_000) as i64)
    });
    own.unwrap_or_else(|| timing().qpcVBlank as i64)
}

fn timing() -> DWM_TIMING_INFO {
    let mut t = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    // SAFETY: wskaźnik na zmienną lokalną z ustawionym rozmiarem
    let _ = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut t) };
    t
}

/// Każda klatka obu okien: cykle wątku i czy animacja poprosi o następną; chwilę dopisuje `finish`, bo maluje inny wątek.
fn watch(w: &AppWindow, hwnd: isize) {
    i_slint_backend_winit::finish_frame();
    WATCHED.store(hwnd, Relaxed);
    MAIN.set(w.as_weak());
    use i_slint_backend_winit::Stage;
    i_slint_backend_winit::each_frame(|hwnd, stage| match stage {
        Stage::Begun => BEGUN.store(ticks(), Relaxed),
        Stage::Painting => PAINTING.store(ticks(), Relaxed),
        Stage::Shown => {
            let at = (PAINTING.load(Relaxed), ticks(), vblank());
            SHOWN.lock().unwrap_or_else(|p| p.into_inner()).push(at);
        }
        Stage::Done => {
            let mini = hwnd != WATCHED.load(Relaxed);
            // ten sam warunek, po którym pętla zdarzeń prosi o następną klatkę; sam sterownik nie widzi animacji okna
            let more = match mini {
                true => crate::mini::animating(),
                false => MAIN.with_borrow(|w| w.upgrade().is_some_and(|w| w.window().has_active_animations())),
            };
            log(format_args!("frame,{},{},{},{}", BEGUN.load(Relaxed), cycles().0, u8::from(more), u8::from(mini)));
        }
    });
}

/// Dziennik z chwilami klatek.
fn finish() -> String {
    i_slint_backend_winit::finish_frame();
    let shown = SHOWN.lock().unwrap_or_else(|p| p.into_inner());
    let mut shown = shown.iter();
    let line = |l: &str| match l.strip_prefix("frame,").and_then(|l| l.split_once(',')) {
        Some((begun, rest)) => shown.next().map_or(String::new(), |(painting, t, vblank)| {
            let (rest, window) = rest.rsplit_once(',').unwrap_or((rest, "0"));
            format!("frame,{t},{rest},{vblank},{begun},{painting},{window}\n")
        }),
        None => format!("{l}\n"),
    };
    LOG.with_borrow(|l| l.lines().map(line).collect())
}

fn middle(w: &AppWindow) -> (f32, f32) {
    let size = w.window().size().to_logical(w.window().scale_factor());
    ((w.get_sidebar_w() + size.width) / 2.0, size.height / 2.0)
}

/// Ząbek kółka na środku treści, tą samą drogą co zdarzenie z systemu.
fn wheel(w: &AppWindow, dy: f32) {
    use i_slint_core::input::{BackendMouseEvent, TouchPhase};
    let (x, y) = middle(w);
    let position = i_slint_core::lengths::LogicalPoint::new(x, y);
    let ev = BackendMouseEvent::Wheel { position, delta_x: 0.0, delta_y: dy, phase: TouchPhase::Moved };
    let _ = w.window().dispatch_event_with_result(slint::platform::WindowEvent::internal(ev));
}

fn point(w: &AppWindow, x: f32, y: f32) {
    let position = slint::LogicalPosition::new(x, y);
    let _ = w.window().dispatch_event_with_result(slint::platform::WindowEvent::PointerMoved { position });
}

fn go(w: &AppWindow, to: &str) {
    w.global::<Nav>().invoke_go(to.into());
}

/// Uruchamia scenariusz, jeśli test o to prosi; na końcu zapisuje wynik i zamyka aplikację.
pub fn start(w: &AppWindow) {
    let Some(path) = std::env::var_os("ZENITH_FRAMES") else { return };
    if std::env::var_os("ZENITH_SCREEN2").is_some() {
        w.window().set_position(slint::PhysicalPosition::new(1920, 0));
    }
    let weak = w.as_weak();
    let ui = move |f: Box<dyn FnOnce(&AppWindow) + Send>| {
        let weak = weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(w) = weak.upgrade() {
                // praca następnej klatki liczy się od wejścia, które ją wywołało, a nie od poprzedniej klatki
                log(format_args!("act,{},{}", ticks(), cycles().0));
                f(&w);
            }
        });
    };
    let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
    std::thread::spawn(move || {
        wait(7000);
        ui(Box::new(|w| {
            let Some(h) = crate::chrome::hwnd_of(w) else { return };
            let mut hz = 0;
            // SAFETY: wskaźnik na zmienną lokalną
            unsafe { QueryPerformanceFrequency(&mut hz) };
            use i_slint_backend_winit::WinitWindowAccessor;
            let screen = w.window().with_winit_window(|ww| ww.current_monitor()?.refresh_rate_millihertz()).flatten();
            let monitor = w.window().with_winit_window(|ww| ww.current_monitor()).flatten();
            let clock = monitor.zip(screen.filter(|s| *s > 0)).and_then(|(m, s)| {
                Some((Screen::open(&m, Duration::from_nanos(1_000_000_000_000 / u64::from(s)))?, hz))
            });
            *SCREEN.lock().unwrap_or_else(|p| p.into_inner()) = clock;
            let (vblank, period, size) = (vblank(), timing().qpcRefreshPeriod, w.window().size());
            log(format_args!("info,{hz},{vblank},{period},{},{}x{}", screen.unwrap_or(0), size.width, size.height));
            watch(w, h.0 as isize);
        }));
        // etap: ruch, potem `ms` na jego dokończenie
        let step = |name: &'static str, ms: u64, f: fn(&AppWindow)| {
            ui(Box::new(move |w| {
                mark(name);
                f(w);
            }));
            wait(ms);
            ui(Box::new(|_| mark("")));
            wait(400);
        };
        // sesja wraca z tym, co grało, a pierwsza połowa ma mierzyć ciszę
        ui(Box::new(|w| {
            if w.global::<Now>().get_playing() {
                zenith_player_lib::native_audio::headless::action("toggle-play");
            }
        }));
        wait(2000);
        let rest = |name, ms| step(name, ms, |_| {});
        let roll = |name: &'static str, dy: f32, times: u32| {
            ui(Box::new(move |_| mark(name)));
            for k in 0..times * 2 {
                ui(Box::new(move |w| wheel(w, if k < times { dy } else { -dy })));
                wait(35);
            }
            wait(700);
            ui(Box::new(|_| mark("")));
            wait(400);
        };
        let write = move |w: &AppWindow| {
            log(format_args!("now,{}", w.global::<Now>().get_has_track()));
            if let Err(e) = std::fs::write(&path, finish()) {
                zenith_player_lib::diag::warn(format!("[app] frames: {e}"));
            }
            let _ = slint::quit_event_loop();
        };
        // pierwszy klik po przerwie, w której okno oddało nieużywaną pamięć
        if std::env::var_os("ZENITH_FRAMES_AWAY").is_some() {
            let away = || {
                ui(Box::new(|_| crate::engine::touched()));
                wait(33_000);
            };
            away();
            step("away-page", 900, |w| go(w, "explore"));
            away();
            step("away-back", 900, |w| go(w, "back"));
            away();
            step("away-queue", 800, crate::queue::toggle);
            away();
            step("away-list", 1800, |w| go(w, "library:collections:lib:9000"));
            away();
            step("away-player", 1500, |w| go(w, "player"));
            return ui(Box::new(write));
        }
        rest("home-idle", 5000);
        roll("home-scroll", -100.0, 30);
        ui(Box::new(|_| mark("home-hover")));
        for k in 0..240 {
            ui(Box::new(move |w| {
                // rząd kart pod wizytówką: tam najechanie coś animuje
                let (x, y) = middle(w);
                point(w, x + (k as f32 / 30.0).sin() * 380.0, y * 1.65);
            }));
            wait(5);
        }
        wait(500);
        ui(Box::new(|_| mark("")));
        step("page-open", 900, |w| go(w, "explore"));
        step("page-back", 900, |w| go(w, "back"));
        step("sidebar", 800, |w| go(w, "toggle-sidebar"));
        step("sidebar", 800, |w| go(w, "toggle-sidebar"));
        step("queue-open", 800, crate::queue::toggle);
        step("queue-close", 800, crate::queue::toggle);
        step("list-open", 1800, |w| go(w, "library:collections:lib:9000"));
        roll("list-scroll", -100.0, 40);
        for _ in 0..std::env::var("ZENITH_FRAMES_ENDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1) {
            step("list-end", 1200, |w| wheel(w, -1e8));
            step("list-home", 1200, |w| wheel(w, 1e8));
        }
        // samo przewijanie i strony, żeby w kwadrans zmieścić kilkanaście par
        if std::env::var_os("ZENITH_FRAMES_SHORT").is_some() {
            return ui(Box::new(write));
        }
        step("player-open", 1500, |w| go(w, "player"));
        step("player-menu", 700, |w| {
            let (x, y) = middle(w);
            w.global::<TrackCtx>().invoke_open("now".into(), 0, 0, x, y);
        });
        step("menu-close", 500, crate::menu::close);
        step("play", 8000, |_| zenith_player_lib::native_audio::headless::action("toggle-play"));
        rest("player-playing", 10_000);
        step("next-track", 3000, |_| zenith_player_lib::native_audio::headless::action("next"));
        // utwór z tekstem jest tylko w profilu przygotowanym przez --db; potem wraca kolejka, od której zacznie następny pomiar
        // sekundy z tekstem na ekranie: powyżej 30 okno w bezruchu oddaje też nieużywaną pamięć
        if let Some(secs) = std::env::var("ZENITH_FRAMES_SONG").ok().map(|v| v.parse().unwrap_or(0u64).clamp(15, 80)) {
            step("lyrics-open", 3000, |_| {
                WAS.set(zenith_player_lib::native_audio::headless::with_queue(|q, i| (q.to_vec(), i)));
                let t = serde_json::json!({
                    "type": "track", "id": "benchlyrics", "title": "Lyrics", "artist": "Bench", "durationSec": 90,
                });
                crate::play::tracks(&t, std::slice::from_ref(&t), None);
            });
            rest("lyrics-playing", secs * 1000);
            ui(Box::new(|_| {
                let (queue, at) = WAS.take();
                if let Some(t) = queue.get(at) {
                    crate::play::tracks_of(t, &queue, None, None, at);
                }
            }));
            wait(2000);
        }
        step("player-close", 1500, |w| go(w, "back"));
        rest("list-playing", 5000);
        step("minimized", 6000, |w| w.window().set_minimized(true));
        step("restored", 1500, crate::tray::bring_up);
        step("mini", 6000, |_| crate::settings::toggle_entry("mini-player"));
        step("mini-close", 1000, |_| crate::settings::toggle_entry("mini-player"));
        // strona schodzi z pamięci 10 s po schowaniu, a pamięć kroku liczy się na jego końcu
        step("tray", 14_000, |w| {
            let _ = w.hide();
            crate::engine::set_visible(false);
        });
        ui(Box::new(write));
    });
}
