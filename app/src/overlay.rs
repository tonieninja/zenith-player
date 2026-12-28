// Nakładka z tekstem i tekst na drugim ekranie: jeden widok, dwa okna.
use crate::aside::Screen;
use crate::lyricsview::MiniLines;
use crate::theme::Tokens;
use crate::ui::{AppWindow, LyricsWindow, Now, Theme};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::time::Duration;
use zenith_player_lib::{self as zp, prefs};

const GLIDE_MS: i32 = 380;
const KINDS: [&str; 2] = ["lyrics-overlay", "second-screen-lyrics"];

thread_local! {
    static OPEN: RefCell<Vec<(&'static str, LyricsWindow)>> = const { RefCell::new(Vec::new()) };
    static MAIN: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static SHOWN: RefCell<MiniLines> = RefCell::default();
    static FILL: Timer = Timer::default();
    static GLIDE: Timer = Timer::default();
    static COVER_KEY: RefCell<(String, bool)> = RefCell::default();
}

#[cfg(windows)]
thread_local! {
    static STAGE: crate::sweep::Stage = crate::sweep::Stage::default();
}

/// Linia stoi: okna podają jej miejsce, a odpowiedź unosi ją na warstwę.
#[cfg(windows)]
fn lift() {
    each(|_, w| w.set_measure(!w.get_measure()));
}

#[cfg(windows)]
fn raise(kind: &'static str, w: &LyricsWindow, y: f32, rows: i32) {
    let lines = SHOWN.with(|s| s.borrow().clone());
    let spot = crate::sweep::Spot { x: w.get_line_x(), y, w: w.get_line_w(), row: w.get_line_h(), rows };
    if !w.get_pointed() && STAGE.with(|s| s.raise(kind, w.window(), &spot, &lines, |on| w.set_lit(on))) {
        w.set_fill(0.0);
    }
}

/// Wiersz się rusza, zmienił rozmiar albo kolor: do bezruchu wypełnia go znowu okno.
fn unsettled() {
    #[cfg(windows)]
    STAGE.with(|s| s.land());
    if let Some((t, rate)) = SHOWN.with(|s| crate::lyricsview::clock_of(&s.borrow())) {
        let lines = SHOWN.with(|s| s.borrow().clone());
        fill_step(&lines, t, rate);
    }
    #[cfg(windows)]
    STAGE.with(|s| s.settle(true, lift));
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn second(kind: &str) -> bool {
    kind == "second-screen-lyrics"
}

pub fn shown() -> bool {
    OPEN.with(|o| !o.borrow().is_empty())
}

#[cfg(not(windows))]
pub fn focused() -> bool {
    OPEN.with(|o| o.borrow().iter().any(|(_, w)| crate::notices::has_focus(w.window())))
}

fn each(f: impl Fn(&'static str, &LyricsWindow)) {
    let all: Vec<_> = OPEN.with(|o| o.borrow().iter().map(|(k, w)| (*k, w.clone_strong())).collect());
    for (k, w) in &all {
        f(k, w);
    }
}

fn with_main(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = MAIN.with(|m| m.borrow().upgrade()) {
        f(&w);
    }
}

/// Długa linia dostaje mniejszą czcionkę, zanim zacznie się zawijać.
pub fn line_scale(text: &str) -> f32 {
    match text.encode_utf16().count() {
        n if n > 90 => 0.72,
        n if n > 60 => 0.82,
        n if n > 38 => 0.92,
        _ => 1.0,
    }
}

fn labels() -> ModelRc<SharedString> {
    // napis bez muzyki jest wielkimi literami, podpis pod nim nie
    let v: Vec<SharedString> = vec![
        zp::i18n::upper(&tr("auxLyricsIdle")).into(),
        zp::i18n::upper(&tr("auxLyricsNone")).into(),
        tr("auxLyricsIdleHint").into(),
        tr("winClose").into(),
        tr("auxDrag").into(),
    ];
    ModelRc::new(VecModel::from(v))
}

fn settings(kind: &str, w: &LyricsWindow) {
    let flag = crate::plugin_opts::flag;
    w.set_contrast(flag("zenith_lyrics_high_contrast", true));
    let size = prefs::value("zenith_overlay_font").filter(|v| ["sm", "md", "lg", "xl", "auto"].contains(&v.as_str()));
    w.set_size(size.unwrap_or_else(|| "auto".into()).into());
    let opacity = prefs::value("zenith_overlay_opacity")
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| (0.4..=0.98).contains(v))
        .unwrap_or(0.88);
    w.set_panel_opacity(opacity);
    let meta = if second(kind) { "zenith_second_hide_meta" } else { "zenith_overlay_hide_meta" };
    w.set_hide_meta(flag(meta, false));
}

/// Wtyczka po zmianie w ustawieniach: otwiera, zamyka albo odświeża wygląd okna.
pub fn sync() {
    for kind in KINDS {
        let on = crate::settings::plugin_on(kind);
        let open = OPEN.with(|o| o.borrow().iter().any(|(k, _)| *k == kind));
        match (on, open) {
            (true, false) => self::open(kind),
            (false, true) => close(kind),
            _ => {}
        }
    }
    each(settings);
    unsettled();
    crate::lyricsview::tools_changed();
}

pub fn install(w: &AppWindow) {
    MAIN.with(|m| *m.borrow_mut() = w.as_weak());
    if KINDS.iter().any(|k| crate::settings::plugin_on(k)) {
        slint::Timer::single_shot(Duration::from_millis(400), sync);
    }
}

fn pos_key(kind: &str) -> String {
    format!("zenith_{}_pos", kind.replace('-', "_"))
}

// x, y i wysokość okna przy zapisie; starsze zapisy jej nie mają
fn saved_pos(kind: &str) -> Option<(i32, i32, Option<i32>)> {
    let v = prefs::value(&pos_key(kind))?;
    let mut n = v.split(',').map(|n| n.trim().parse::<i32>().ok());
    Some((n.next()??, n.next()??, n.next().flatten()))
}

/// O ile przesunąć okno w górę, gdy urosło o `grown`, żeby krawędź z ustawień została w miejscu.
fn shift(align: Option<&str>, grown: i32) -> i32 {
    match align {
        Some("top") => 0,
        Some("center") => grown / 2,
        _ => grown,
    }
}

/// Góra okna po przesunięciu o `up` i ile zostało winne, bo wyżej jest już brzeg ekranu.
fn raised(y: i32, owed: i32, up: i32, top: i32) -> (i32, i32) {
    let want = y - owed - up;
    let to = want.max(top);
    (to, to - want)
}

fn hold_edge(w: &slint::Window, grown: i32) {
    use i_slint_backend_winit::WinitWindowAccessor;
    thread_local! {
        // (miejsce po ostatnim przesunięciu, dług): okno ruszone w międzyczasie myszą zaczyna bez długu
        static LAST: std::cell::Cell<(i32, i32)> = const { std::cell::Cell::new((0, 0)) };
    }
    let up = shift(prefs::value("zenith_overlay_align").as_deref(), grown);
    if up == 0 {
        return;
    }
    let p = w.position();
    let top = w.with_winit_window(|ww| ww.current_monitor().map(|m| m.position().y)).flatten();
    let owed = if LAST.get().0 == p.y { LAST.get().1 } else { 0 };
    let (y, owed) = raised(p.y, owed, up, top.unwrap_or(i32::MIN / 2).min(p.y));
    LAST.set((y, owed));
    w.set_position(slint::PhysicalPosition::new(p.x, y));
}

/// Dłuższy wiersz podwyższa nakładkę; bez tego zawsze rosłaby w dół, pod pasek zadań. `from` to wysokość,
/// dla której policzono miejsce.
fn keep_edge(w: &LyricsWindow, from: i32) {
    use i_slint_backend_winit::{EventResult, WinitWindowAccessor};
    let height = std::cell::Cell::new(w.window().size().height as i32);
    hold_edge(w.window(), height.get() - from);
    w.window().on_winit_window_event(move |win, ev| {
        crate::engine::used(ev);
        if let winit::event::WindowEvent::Resized(s) = ev {
            hold_edge(win, s.height as i32 - height.replace(s.height as i32));
        }
        EventResult::Propagate
    });
}

fn open(kind: &'static str) {
    let w = match LyricsWindow::new() {
        Ok(w) => w,
        Err(e) => {
            zp::diag::warn(format!("[app] lyrics window: {e}"));
            return;
        }
    };
    crate::appearance::paint_theme(&w.global::<Theme>(), &crate::appearance::tokens());
    w.set_alpha(cfg!(windows));
    w.set_second(second(kind));
    w.set_labels(labels());
    w.set_glide(GLIDE_MS);
    settings(kind, &w);
    let weak = w.as_weak();
    w.on_drag(move || {
        if let Some(w) = weak.upgrade() {
            use i_slint_backend_winit::WinitWindowAccessor;
            w.window().with_winit_window(|ww| {
                let _ = ww.drag_window();
            });
        }
    });
    w.on_line_moved(unsettled);
    #[cfg(windows)]
    {
        let weak = w.as_weak();
        w.on_placed(move |y, rows| {
            // zdjęcie okna spoza obsługi zmian, które to wywołały, i nie tuż przed klatką, bo z warstwą trwa 4,5 ms
            let weak = weak.clone();
            crate::lyricsview::between_frames(move || {
                if let Some(w) = weak.upgrade().filter(|_| shown()) {
                    raise(kind, &w, y, rows);
                }
            });
        });
    }
    let shut = move || {
        // krzyżyk wyłącza wtyczkę
        crate::settings::set_plugin_on(kind, false);
        close(kind);
        crate::settings::refresh();
    };
    w.on_close_clicked(shut);
    // Alt+F4 i „Zamknij” z paska zadań jak krzyżyk; okno zamyka się po powrocie z tego wywołania
    w.window().on_close_requested(move || {
        slint::Timer::single_shot(std::time::Duration::ZERO, shut);
        slint::CloseRequestResponse::KeepWindowShown
    });
    let mut screens = Vec::new();
    with_main(|m| screens = crate::aside::screens(m.window()));
    let saved = saved_pos(kind);
    let (size, at) = start(second(kind), saved.map(|s| (s.0, s.1)), &screens);
    let (from, many) = (saved.and_then(|s| s.2), screens.len() > 1);
    let tune = move |w: &LyricsWindow| {
        #[cfg(windows)]
        see_through(w);
        if !second(kind) {
            keep_edge(w, from.unwrap_or((size.1 * w.window().scale_factor()).round() as i32));
        } else if many && zp::native_wayland() {
            fill_other(w);
        }
    };
    crate::aside::show(&w, size, at, tune, false);
    OPEN.with(|o| o.borrow_mut().push((kind, w)));
    SHOWN.with(|s| *s.borrow_mut() = MiniLines::default());
    COVER_KEY.with(|k| *k.borrow_mut() = Default::default());
    with_main(refresh);
    lyrics_tick();
}

type Spot = ((f32, f32), Option<(i32, i32)>);

/// Rozmiar i miejsce: nakładka nad dołem ekranu, drugi ekran na monitorze bez okna głównego
/// (open_lyrics_second_screen). Zapis zmienia tylko miejsce, jak reveal_aux_window.
fn start(second: bool, saved: Option<(i32, i32)>, screens: &[Screen]) -> Spot {
    let size = if second { (960.0, 360.0) } else { (640.0, 160.0) };
    let one = screens.len() < 2;
    let Some(s) = screens.get(if second && !one { 1 } else { 0 }) else { return (size, saved) };
    let (m, k) = (s.whole, s.scale);
    let (size, fresh) = if second {
        let (mw, mh) = (m.w as f64, m.h as f64);
        let (w, h) = if one {
            ((mw * 0.7).max(640.0 * k), 340.0 * k)
        } else {
            (mw, (mh * 0.55).max(360.0 * k))
        };
        let x = if one { m.x + ((mw - w) / 2.0) as i32 } else { m.x };
        let y = if one { m.y + (48.0 * k) as i32 } else { m.y + (mh - h).round() as i32 };
        let k = k * i_slint_backend_winit::zoom() as f64;
        (((w / k) as f32, (h / k) as f32), (x, y))
    } else {
        let (w, h) = s.px(size);
        (size, (m.x + (m.w - w) / 2, m.y + (m.h - h - (120.0 * k) as i32).max(0)))
    };
    (size, Some(saved.filter(|&p| crate::mini::seen(p, size, screens)).unwrap_or(fresh)))
}

/// Wayland ignoruje pozycję okna; drugi monitor da się wskazać tylko pełnym ekranem na jego wyjściu.
fn fill_other(w: &LyricsWindow) {
    use i_slint_backend_winit::WinitWindowAccessor;
    let mut home = None;
    with_main(|m| home = m.window().with_winit_window(|ww| ww.current_monitor()).flatten());
    w.window().with_winit_window(|ww| {
        if let Some(other) = ww.available_monitors().find(|m| Some(m) != home.as_ref()) {
            ww.set_fullscreen(Some(winit::window::Fullscreen::Borderless(Some(other))));
        }
    });
}

/// Pusty obszar rozmycia: DWM bierze alfę pikseli okna, więc panel z kryciem z ustawień prześwituje.
#[cfg(windows)]
fn see_through(w: &LyricsWindow) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{DwmEnableBlurBehindWindow, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND};
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject};
    let win = w.window().window_handle();
    let Ok(handle) = win.window_handle() else { return };
    let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
    let hwnd = HWND(h.hwnd.get() as *mut core::ffi::c_void);
    // SAFETY: hwnd to żywe okno tego wątku; region usuwamy po wywołaniu, DWM trzyma własną kopię
    unsafe {
        let region = CreateRectRgn(0, 0, -1, -1);
        let blur = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: true.into(),
            hRgnBlur: region,
            fTransitionOnMaximized: false.into(),
        };
        let _ = DwmEnableBlurBehindWindow(hwnd, &blur);
        let _ = DeleteObject(region.into());
    }
    i_slint_backend_winit::translucent_window(h.hwnd.get(), true);
}

fn remember_pos(kind: &str, w: &LyricsWindow) {
    let p = w.window().position();
    let v = format!("{},{},{}", p.x, p.y, w.window().size().height);
    if prefs::value(&pos_key(kind)).as_deref() != Some(v.as_str()) {
        prefs::put(&pos_key(kind), &v);
    }
}

fn close(kind: &str) {
    let gone = OPEN.with(|o| {
        let mut o = o.borrow_mut();
        let i = o.iter().position(|(k, _)| *k == kind)?;
        Some(o.remove(i).1)
    });
    if let Some(w) = gone {
        remember_pos(kind, &w);
        #[cfg(windows)]
        STAGE.with(|s| s.close(kind, w.window()));
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let win = w.window().window_handle();
            if let Ok(h) = win.window_handle() {
                if let RawWindowHandle::Win32(h) = h.as_raw() {
                    i_slint_backend_winit::translucent_window(h.hwnd.get(), false);
                }
            }
        }
        let _ = w.hide();
    }
    if !shown() {
        FILL.with(Timer::stop);
        GLIDE.with(Timer::stop);
    }
}

/// Rozmyta tapeta pod menu stylu Clear Glass.
pub fn refrost(img: &slint::Image) {
    each(|_, w| w.global::<Theme>().set_frost(img.clone()));
}

pub fn retheme(t: &Tokens) {
    each(|_, w| crate::appearance::paint_theme(&w.global::<Theme>(), t));
    unsettled();
}

pub fn texts_changed() {
    each(|_, w| w.set_labels(labels()));
}

/// Utwór i okładka z paska odtwarzacza; zegar paska budzi to co piksel postępu.
pub fn refresh(main: &AppWindow) {
    if !shown() {
        return;
    }
    let now = main.global::<Now>();
    let key = (now.get_track_id().to_string(), now.get_has_cover());
    let new_cover = COVER_KEY.with(|k| k.replace(key.clone()) != key);
    each(|kind, w| {
        if w.get_has_track() != now.get_has_track() {
            w.set_has_track(now.get_has_track());
        }
        if w.get_title_text() != now.get_title() || w.get_artist() != now.get_artist() {
            w.set_title_text(now.get_title());
            w.set_artist(now.get_artist());
        }
        if new_cover {
            w.set_cover(now.get_cover());
        }
        remember_pos(kind, w);
    });
}

/// Linia tekstu zmieniła się albo przyszedł tekst; woła to zegar widoku tekstu na wejściu linii.
pub fn lyrics_tick() {
    if !shown() {
        return;
    }
    let (lines, t, rate) = crate::lyricsview::mini_lines();
    let before = SHOWN.with(|s| s.borrow().clone());
    let moved = before.id == lines.id && before.idx != lines.idx && lines.state == 1;
    if before != lines {
        #[cfg(windows)]
        STAGE.with(|s| s.land());
        let state = match lines.state {
            0..=2 => lines.state,
            _ => 3,
        };
        each(|_, w| {
            w.set_state(state);
            w.set_prev(lines.prev.as_str().into());
            w.set_cur(lines.cur.as_str().into());
            w.set_next(lines.next.as_str().into());
            w.set_sub(lines.roman.as_str().into());
            w.set_sub_2(lines.trans.as_str().into());
            w.set_plain(lines.plain.as_str().into());
            w.set_scale(line_scale(&lines.cur));
            w.set_fill(0.0);
            // najpierw stan wyjściowy bez animacji, w następnej klatce przejście
            w.set_glide(0);
            w.set_moved(!moved);
        });
        if moved {
            GLIDE.with(|g| {
                g.start(TimerMode::SingleShot, Duration::from_millis(16), || {
                    each(|_, w| {
                        w.set_glide(GLIDE_MS);
                        w.set_moved(true);
                    });
                })
            });
        }
        SHOWN.with(|s| *s.borrow_mut() = lines.clone());
    }
    fill_step(&lines, t, rate);
}

/// Wypełnienie co piksel szerokiej linii (~600 px), najwyżej 60 razy na sekundę.
fn fill_step(lines: &MiniLines, t: f64, rate: f64) {
    let len = lines.cur.encode_utf16().count();
    let f = if lines.idx.is_some() { crate::mini::fill_at(&lines.timing, len, t) } else { 0.0 };
    #[cfg(windows)]
    STAGE.with(|s| s.follow(t, rate));
    let up = |_kind: &str| {
        #[cfg(windows)]
        return STAGE.with(|s| s.has(_kind));
        #[cfg(not(windows))]
        false
    };
    let left = std::cell::Cell::new(false);
    each(|kind, w| {
        if up(kind) {
            return;
        }
        left.set(true);
        if (w.get_fill() * 600.0).round() != (f * 600.0).round() {
            w.set_fill(f);
        }
    });
    let span = (lines.timing.end - lines.timing.start).max(0.0);
    if rate <= 0.0 || f >= 1.0 || lines.idx.is_none() || span <= 0.0 || !left.get() {
        FILL.with(Timer::stop);
        return;
    }
    #[cfg(windows)]
    STAGE.with(|s| s.settle(false, lift));
    let wait = (span / 600.0 / rate).clamp(1.0 / 60.0, 0.5);
    FILL.with(|timer| {
        timer.start(TimerMode::SingleShot, Duration::from_secs_f64(wait), || {
            let lines = SHOWN.with(|s| s.borrow().clone());
            match crate::lyricsview::clock_of(&lines) {
                Some((t, rate)) => fill_step(&lines, t, rate),
                None => lyrics_tick(),
            }
        })
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_second_screen_gets_the_other_monitor_and_the_overlay_the_main_one() {
        use super::start;
        use crate::aside::Screen;
        use crate::mini::Place;
        let at = |x, w, h, scale| {
            let whole = Place { x, y: 0, w, h };
            Screen { whole, work: whole, scale }
        };
        let two = [at(0, 1920, 1080, 1.0), at(1920, 2560, 1440, 1.0)];
        assert_eq!(start(true, None, &two), ((2560.0, 792.0), Some((1920, 648))));
        assert_eq!(start(false, None, &two), ((640.0, 160.0), Some((640, 800))));
        // jeden monitor w skali 150%: piksele inne, rozmiar logiczny 2880 * 0.7 / 1.5
        let one = [at(0, 2880, 1620, 1.5)];
        assert_eq!(start(true, None, &one), ((1344.0, 340.0), Some((432, 72))));
        assert_eq!(start(false, None, &one), ((640.0, 160.0), Some((960, 1200))));
        // zapis ma pierwszeństwo, dopóki leży na którymś ekranie
        assert_eq!(start(false, Some((2000, 40)), &two).1, Some((2000, 40)));
        assert_eq!(start(false, Some((2000, 40)), &two[..1]).1, Some((640, 800)));
    }

    #[test]
    fn a_growing_overlay_keeps_the_chosen_edge() {
        use super::shift;
        assert_eq!((shift(Some("top"), 40), shift(Some("center"), 40)), (0, 20));
        assert_eq!((shift(Some("bottom"), 40), shift(None, -40)), (40, -40));
    }

    #[test]
    fn a_growing_overlay_stops_at_the_screen_top_and_comes_back() {
        let (y, owed) = super::raised(10, 0, 58, 0);
        assert_eq!((y, owed), (0, 48));
        assert_eq!(super::raised(y, owed, -58, 0), (10, 0));
        assert_eq!(super::raised(300, 0, 40, 0), (260, 0));
    }

    #[test]
    fn long_lines_shrink_like_line_scale() {
        assert_eq!(super::line_scale("short"), 1.0);
        assert_eq!(super::line_scale(&"a".repeat(39)), 0.92);
        assert_eq!(super::line_scale(&"a".repeat(61)), 0.82);
        assert_eq!(super::line_scale(&"a".repeat(91)), 0.72);
    }
}
