// Nakładka z tekstem (lyricsOverlay.ts) i tekst na drugim ekranie (secondScreenLyrics.ts): jeden widok, dwa okna.
use crate::lyricsview::MiniLines;
use crate::theme::Tokens;
use crate::ui::{AppWindow, LyricsWindow, Now, Theme};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::time::Duration;
use zenith_player_lib::{self as zp, prefs};

const GLIDE_MS: i32 = 520;
const KINDS: [&str; 2] = ["lyrics-overlay", "second-screen-lyrics"];

thread_local! {
    static OPEN: RefCell<Vec<(&'static str, LyricsWindow)>> = const { RefCell::new(Vec::new()) };
    static MAIN: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static SHOWN: RefCell<MiniLines> = RefCell::default();
    static FILL: Timer = Timer::default();
    static GLIDE: Timer = Timer::default();
    static COVER_KEY: RefCell<(String, bool)> = RefCell::default();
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

/// lineScale: długa linia dostaje mniejszą czcionkę, zanim zacznie się zawijać.
pub fn line_scale(text: &str) -> f32 {
    match text.encode_utf16().count() {
        n if n > 90 => 0.72,
        n if n > 60 => 0.82,
        n if n > 38 => 0.92,
        _ => 1.0,
    }
}

fn labels() -> ModelRc<SharedString> {
    // .overlay-idle ma text-transform: uppercase, podpis pod nim nie
    let v: Vec<SharedString> = vec![
        tr("auxLyricsIdle").to_uppercase().into(),
        tr("auxLyricsNone").to_uppercase().into(),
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

fn hold_edge(w: &slint::Window, grown: i32) {
    let up = shift(prefs::value("zenith_overlay_align").as_deref(), grown);
    if up != 0 {
        let p = w.position();
        w.set_position(slint::PhysicalPosition::new(p.x, p.y - up));
    }
}

/// Dłuższy wiersz podwyższa nakładkę; bez tego zawsze rosłaby w dół, pod pasek zadań.
fn keep_edge(w: &LyricsWindow, saved: Option<i32>) {
    use i_slint_backend_winit::{EventResult, WinitWindowAccessor};
    let height = std::cell::Cell::new(w.window().size().height as i32);
    if let Some(h) = saved {
        hold_edge(w.window(), height.get() - h);
    }
    w.window().on_winit_window_event(move |win, ev| {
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
            zp::diag::warn(format!("[native] lyrics window: {e}"));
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
    let shut = move || {
        // krzyżyk wyłącza wtyczkę jak markWindowClosed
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
    let (dw, dh) = if second(kind) { (960.0, 360.0) } else { (640.0, 160.0) };
    w.window().set_size(slint::LogicalSize::new(dw, dh));
    let saved = saved_pos(kind);
    if let Some((x, y, _)) = saved {
        w.window().set_position(slint::PhysicalPosition::new(x, y));
    }
    if let Err(e) = w.show() {
        zp::diag::warn(format!("[native] lyrics window: {e}"));
        return;
    }
    place(kind, &w);
    if !second(kind) {
        keep_edge(&w, saved.and_then(|s| s.2));
    }
    #[cfg(windows)]
    see_through(&w);
    OPEN.with(|o| o.borrow_mut().push((kind, w)));
    SHOWN.with(|s| *s.borrow_mut() = MiniLines::default());
    COVER_KEY.with(|k| *k.borrow_mut() = Default::default());
    with_main(refresh);
    lyrics_tick();
}

/// Pierwsze otwarcie: nakładka nad dołem ekranu, drugi ekran na monitorze bez okna głównego (open_lyrics_second_screen).
fn place(kind: &str, w: &LyricsWindow) {
    use i_slint_backend_winit::WinitWindowAccessor;
    let fresh = saved_pos(kind).is_none();
    let main_mon = MAIN.with(|m| m.borrow().upgrade()).and_then(|m| {
        m.window()
            .with_winit_window(|ww| ww.current_monitor().map(|c| c.position()))
            .flatten()
    });
    let spot = w.window().with_winit_window(|ww| {
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowExtWindows;
            ww.set_skip_taskbar(true);
        }
        let fresh = fresh || !crate::mini::on_screen(ww);
        let scale = ww.scale_factor();
        if second(kind) {
            let all: Vec<_> = ww.available_monitors().collect();
            let target = all
                .iter()
                .find(|m| main_mon.is_some_and(|p| m.position() != p))
                .or(all.first())?;
            let (p, s) = (target.position(), target.size());
            let one = all.len() < 2;
            // Wayland ignoruje pozycję okna; drugi monitor da się wskazać tylko pełnym ekranem na jego wyjściu
            if zp::native_wayland() && !one {
                ww.set_fullscreen(Some(winit::window::Fullscreen::Borderless(Some(target.clone()))));
                return None;
            }
            let (mw, mh) = (s.width as f64, s.height as f64);
            let (ww_, wh) = if one {
                ((mw * 0.7).max(640.0 * scale), 340.0 * scale)
            } else {
                (mw, (mh * 0.55).max(360.0 * scale))
            };
            let (x, y) = if one {
                (p.x as f64 + (mw - ww_) / 2.0, p.y as f64 + 48.0 * scale)
            } else {
                (p.x as f64, p.y as f64 + mh - wh)
            };
            return Some((x as i32, y as i32, Some((ww_ / scale, wh / scale)), fresh));
        }
        let mon = ww.current_monitor().or_else(|| ww.primary_monitor())?;
        let (p, s) = (mon.position(), mon.size());
        let out = ww.outer_size();
        let x = p.x + (s.width as i32 - out.width as i32) / 2;
        let y = p.y + (s.height as i32 - out.height as i32 - (120.0 * scale) as i32).max(0);
        Some((x, y, None, fresh))
    });
    let Some(Some((x, y, size, fresh))) = spot else { return };
    // pas monitora zawsze, a z zapisu tylko miejsce, jak reveal_aux_window
    if let Some((sw, sh)) = size {
        w.window().set_size(slint::LogicalSize::new(sw as f32, sh as f32));
    }
    if fresh {
        w.window().set_position(slint::PhysicalPosition::new(x, y));
    }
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

pub fn retheme(t: &Tokens) {
    each(|_, w| crate::appearance::paint_theme(&w.global::<Theme>(), t));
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
        if w.get_title_text() != now.get_title() {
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
            // ovStackUp i ovActiveIn: najpierw stan wyjściowy bez animacji, w następnej klatce przejście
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
    each(|_, w| {
        if (w.get_fill() * 600.0).round() != (f * 600.0).round() {
            w.set_fill(f);
        }
    });
    let span = (lines.timing.end - lines.timing.start).max(0.0);
    if rate <= 0.0 || f >= 1.0 || lines.idx.is_none() || span <= 0.0 {
        FILL.with(Timer::stop);
        return;
    }
    let wait = (span / 600.0 / rate).clamp(1.0 / 60.0, 0.5);
    FILL.with(|timer| {
        timer.start(TimerMode::SingleShot, Duration::from_secs_f64(wait), || {
            let (lines, t, rate) = crate::lyricsview::mini_lines();
            let same = SHOWN.with(|s| s.borrow().idx == lines.idx && s.borrow().id == lines.id);
            if same {
                fill_step(&lines, t, rate);
            } else {
                lyrics_tick();
            }
        })
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_growing_overlay_keeps_the_chosen_edge() {
        use super::shift;
        assert_eq!((shift(Some("top"), 40), shift(Some("center"), 40)), (0, 20));
        assert_eq!((shift(Some("bottom"), 40), shift(None, -40)), (40, -40));
    }

    #[test]
    fn long_lines_shrink_like_line_scale() {
        assert_eq!(super::line_scale("short"), 1.0);
        assert_eq!(super::line_scale(&"a".repeat(39)), 0.92);
        assert_eq!(super::line_scale(&"a".repeat(61)), 0.82);
        assert_eq!(super::line_scale(&"a".repeat(91)), 0.72);
    }
}
