#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use slint::ComponentHandle;
use zenith::engine;
use zenith::theme::Tokens;
use zenith::ui::{AppWindow, Theme};

fn apply(window: &AppWindow, t: &Tokens) {
    let g = window.global::<Theme>();
    g.set_dark(t.dark);
    g.set_ink(t.ink.to_slint());
    g.set_shade(t.shade);
    g.set_lift(t.lift);
    g.set_bg(t.bg.to_slint());
    g.set_bg_low(t.bg_low.to_slint());
    g.set_bar(t.bar.to_slint());
    g.set_raised(t.raised.to_slint());
    g.set_raised_2(t.raised_2.to_slint());
    g.set_text_strong(t.text_strong.to_slint());
    g.set_text_primary(t.text_primary.to_slint());
    g.set_text_secondary(t.text_secondary.to_slint());
    g.set_text_muted(t.text_muted.to_slint());
    g.set_danger(t.danger.to_slint());
    g.set_ok(t.ok.to_slint());
    g.set_warn(t.warn.to_slint());
    g.set_primary(t.primary.to_slint());
    g.set_on_primary(t.on_primary.to_slint());
    let edge = zenith::theme::rgb(if t.dark { 0 } else { 0xffffff });
    let back: Vec<slint::Color> = zenith::theme::backdrop(t)
        .iter()
        .map(|c| c.to_slint())
        .collect();
    g.set_back(slint::ModelRc::new(slint::VecModel::from(back)));
    g.set_primary_2(zenith::theme::mix(t.primary, 0.87, edge).to_slint());
    g.set_accent_1(t.accent_1.to_slint());
    g.set_accent_2(t.accent_2.to_slint());
    g.set_accent_fill(t.accent_fill.to_slint());
    g.set_on_accent(t.on_accent.to_slint());
}

#[cfg(windows)]
fn hwnd(w: &slint::Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(windows::Win32::Foundation::HWND(
            h.hwnd.get() as *mut core::ffi::c_void
        )),
        _ => None,
    }
}

/// ZENITH_SHOT=plik.png [ZENITH_SIZE=1280x800] [ZENITH_SHOT_AT=s]: zrzut okna z warstwami i wyjście, do porównań.
fn shot_on_start(window: &AppWindow) {
    if let Some((w, h)) = std::env::var("ZENITH_SIZE").ok().and_then(|s| {
        let (a, b) = s.split_once('x')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    }) {
        window.window().set_size(slint::PhysicalSize::new(w, h));
        // na ekranie wielkości okna inaczej dół wystaje poza pulpit i nikt go nie maluje
        window
            .window()
            .set_position(slint::PhysicalPosition::new(0, 0));
    }
    let Ok(path) = std::env::var("ZENITH_SHOT") else {
        return;
    };
    let at: f64 = std::env::var("ZENITH_SHOT_AT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.5);
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_secs_f64(at), move || {
        let Some(w) = weak.upgrade() else { return };
        #[cfg(windows)]
        if let Some(h) = hwnd(w.window()) {
            if let Err(e) = zenith::shot::window(h, &path) {
                eprintln!("zrzut: {e}");
            }
        }
        let _ = w.hide();
        let _ = slint::quit_event_loop();
    });
}

/// ZENITH_LYRICS_DEMO=1: szyna tekstu na warstwach z wierszami próbnymi, następny wiersz co 2 s.
#[cfg(windows)]
fn lyrics_demo(window: &AppWindow, t: &Tokens) {
    if std::env::var("ZENITH_LYRICS_DEMO").is_err() {
        return;
    }
    let weak = window.as_weak();
    let t = t.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(50), move || {
        let Some(w) = weak.upgrade() else { return };
        let Some(h) = hwnd(w.window()) else { return };
        let scale = w.window().scale_factor();
        let size = w.window().size();
        let (lw, lh) = (size.width as f32 / scale, size.height as f32 / scale);
        let side = (lw * 0.18).clamp(180.0, 280.0);
        let bar = (lh * 0.09).clamp(80.0, 108.0);
        let content = lw - side;
        let rect = [
            (side + content * 0.42) * scale,
            (52.0 + 64.0) * scale,
            content * 0.4 * scale,
            (lh - 52.0 - bar - 90.0) * scale,
        ];
        let style = zenith::lyrics::Style {
            font: (lw * 0.0215).clamp(18.0, 26.0),
            boost: 0.0,
            text: {
                let c = t.text_strong.to_slint();
                [c.red(), c.green(), c.blue()]
            },
            ink: [t.ink.r, t.ink.g, t.ink.b],
            glow: [t.accent_2.r, t.accent_2.g, t.accent_2.b, 0.28],
            shade: t.shade,
            karaoke: false,
        };
        let comp = match zenith::layers::windows::shared(h) {
            Ok(c) => c,
            Err(e) => return eprintln!("kompozytor: {e}"),
        };
        let mut rail = match zenith::lyrics::Rail::new(comp, h, rect, scale, style) {
            Ok(r) => r,
            Err(e) => return eprintln!("szyna: {e}"),
        };
        let lines = (1..=30)
            .map(|n| zenith::lyricsview::Verse {
                text: format!("Wiersz próbny numer {n}"),
                ..Default::default()
            })
            .collect();
        if let Err(e) = rail.set_lines(lines).and_then(|_| rail.set_active(Some(1))) {
            return eprintln!("wiersze: {e}");
        }
        let rail = std::rc::Rc::new(std::cell::RefCell::new(rail));
        let idx = std::cell::Cell::new(1);
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(2),
            move || {
                idx.set((idx.get() + 1) % 30);
                let _ = rail.borrow_mut().set_active(Some(idx.get()));
            },
        );
        std::mem::forget(timer);
    });
}

thread_local! {
    static WINDOW: std::cell::RefCell<slint::Weak<AppWindow>> = Default::default();
}

fn on_event(event: &str, payload: &serde_json::Value) {
    let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) else {
        return;
    };
    if event == engine::SHOW {
        zenith::tray::bring_up(&w);
    } else {
        zenith::shell::on_event(&w, event, payload);
    }
}

/// Kolejka z ostatniego zapisu silnika; ZENITH_PLAY=id[,id…] gra podane utwory przy głośności 0 (pomiary).
fn start_queue() {
    use zenith_player_lib::native_audio::{self as na, headless};
    // ZENITH_MUTE: testy klikające „Odtwórz” startują z głośnością 0, jak przy ZENITH_PLAY
    if std::env::var_os("ZENITH_MUTE").is_some() {
        na::zaudio_cmd(na::Cmd::Volume { v: 0.0 });
    }
    match std::env::var("ZENITH_PLAY") {
        Ok(ids) => {
            na::zaudio_cmd(na::Cmd::Volume { v: 0.0 });
            let queue: Vec<_> = ids
                .split(',')
                .map(|id| serde_json::json!({ "id": id }))
                .collect();
            headless::set_plan(serde_json::json!({ "queue": queue, "index": 0, "playing": true }));
        }
        Err(_) => headless::resume_saved(),
    }
    // okno natywne nie ma JS: przejścia, wtyczki i zapis stanu prowadzi silnik
    na::set_headless(true);
    // ZENITH_PLAY_LOG=plik: pozycja co sekundę, bo okno z windows_subsystem nie ma konsoli
    if let Ok(log) = std::env::var("ZENITH_PLAY_LOG") {
        std::thread::spawn(move || loop {
            let t = na::zaudio_snapshot().t;
            let _ = std::fs::write(&log, format!("{t:.1}"));
            std::thread::sleep(std::time::Duration::from_secs(1));
        });
    }
}

fn quit() {
    zenith_player_lib::stop_engine();
    let _ = slint::quit_event_loop();
}

/// Zamknięcie chowa okno do zasobnika, gdy wtyczka „system-tray” jest włączona (domyślnie tak), jak w Tauri.
fn close(window: &AppWindow, tray: bool) {
    if tray && zenith_player_lib::prefs::plugin_flag("system-tray").unwrap_or(true) {
        let _ = window.hide();
        engine::set_visible(false);
    } else {
        quit();
    }
}

fn main() -> Result<(), slint::PlatformError> {
    if zenith_player_lib::run_child() {
        return Ok(());
    }
    let window = AppWindow::new()?;
    let first = zenith_player_lib::single::claim(
        engine::ID,
        Box::new(|args, cwd| {
            let _ = slint::invoke_from_event_loop(move || {
                if zenith_player_lib::second_launch(&args, &cwd) {
                    on_event(engine::SHOW, &serde_json::Value::Null);
                }
            });
        }),
    );
    if !first {
        return Ok(());
    }
    WINDOW.with(|w| *w.borrow_mut() = window.as_weak());
    let tokens = Tokens::dark(None);
    apply(&window, &tokens);
    let args: Vec<String> = std::env::args().collect();
    engine::start(on_event);
    // ustawienia leżą w bazie, którą otwiera dopiero start silnika
    zenith::shell::install(&window);
    zenith::home::install(&window);
    zenith::playerview::install(&window);
    zenith::favorites::install(&window);
    zenith::results::install(&window);
    zenith::play::install(&window);
    zenith::suggest::install(&window);
    zenith::comments::install(&window);
    zenith::lyricsview::install(&window);
    zenith::menu::install(&window);
    zenith::toast::install(&window);
    // ZENITH_VIEW=player itd.: widok na start, do zrzutów porównawczych
    if let Ok(view) = std::env::var("ZENITH_VIEW") {
        window.global::<zenith::ui::Nav>().invoke_go(view.into());
    }
    zenith::brand::install(&window, &tokens);
    start_queue();
    // po wczytaniu planu, bo set_plan podmienia go w całości razem z ustawieniem radia
    zenith::queue::install(&window);
    zenith_player_lib::first_launch(&args);
    shot_on_start(&window);
    let tray = zenith::tray::install(&window, quit);
    zenith::hotkeys::install(engine::ID);
    zenith::player::install(&window, std::env::var_os("ZENITH_PLAY").is_some());
    zenith::effects::install(&window, std::env::var_os("ZENITH_PLAY").is_some());
    // bez zasobnika nie byłoby jak wrócić do okna, więc wtedy start z autostartu też je pokazuje
    if !(tray && zenith_player_lib::launched_minimized(&args)) {
        window.show()?;
    }
    let weak = window.as_weak();
    window.on_close_window(move || {
        if let Some(w) = weak.upgrade() {
            close(&w, tray);
        }
    });
    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        if let Some(w) = weak.upgrade() {
            close(&w, tray);
        }
        slint::CloseRequestResponse::KeepWindowShown
    });
    #[cfg(windows)]
    {
        zenith::chrome::install(&window);
        lyrics_demo(&window, &Tokens::dark(None));
    }
    slint::run_event_loop_until_quit()
}
