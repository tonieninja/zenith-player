use crate::appearance::theme::Tokens;
use crate::lyrics::view::MiniLines;
use crate::ui::{AppWindow, MiniWindow, Now, Playing, Theme};
use crate::window::secondary_windows::Screen;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};
use std::cell::{Cell, RefCell};
use std::time::Duration;
use zenith_player_lib::{self as zp, prefs};

const POS_KEY: &str = "zenith_mini_pos";
const GLIDE_MS: u64 = 320;

thread_local! {
    static MINI: RefCell<Option<MiniWindow>> = const { RefCell::new(None) };
    static MAIN: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static SHOWN: RefCell<MiniLines> = RefCell::default();
    static FILL: Timer = Timer::default();
    static GLIDE: Timer = Timer::default();
    static PARKED: Cell<Option<(Place, (i32, i32))>> = const { Cell::new(None) };
    static SAVED: Cell<(i32, i32)> = const { Cell::new((i32::MIN, i32::MIN)) };
    static COVER_KEY: RefCell<(String, bool)> = RefCell::default();
    static LARGE_URL: RefCell<String> = RefCell::default();
}

#[cfg(windows)]
thread_local! {
    static STAGE: crate::lyrics::line_fill::Stage = crate::lyrics::line_fill::Stage::default();
}

#[cfg(windows)]
fn lift() {
    with_mini(|m| m.set_measure(!m.get_measure()));
}

#[cfg(windows)]
fn raise(m: &MiniWindow, y: f32, w: f32, row: f32) {
    let lines = SHOWN.with(|s| s.borrow().clone());
    let spot = crate::lyrics::line_fill::Spot { x: m.get_line_x(), y, w, row, rows: 1 };
    if !m.get_hover() && STAGE.with(|s| s.raise("mini", m.window(), &spot, &lines, |on| m.set_lit(on))) {
        m.set_fill(0.0);
    }
}

fn unsettled() {
    #[cfg(windows)]
    STAGE.with(|s| s.land());
    if let Some((t, rate)) = SHOWN.with(|s| crate::lyrics::view::clock_of(&s.borrow())).filter(|_| layout().lyrics) {
        let lines = SHOWN.with(|s| s.borrow().clone());
        fill_step(&lines, t, rate);
    }
    #[cfg(windows)]
    STAGE.with(|s| s.settle(true, lift));
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy, Default)]
pub struct Layout {
    pub play: bool,
    pub seek: bool,
    pub prev: bool,
    pub next: bool,
    pub volume: bool,
    pub lyrics: bool,
    pub card: bool,
}

pub fn size(show: Layout) -> (f32, f32) {
    if show.card {
        return (288.0, if show.lyrics { 354.0 } else { 288.0 });
    }
    let btns: Vec<f32> = [(show.prev, 32.0), (show.play, 36.0), (show.next, 32.0)]
        .iter()
        .filter(|b| b.0)
        .map(|b| b.1)
        .collect();
    let controls = if btns.is_empty() {
        0.0
    } else {
        btns.iter().sum::<f32>() + (btns.len() - 1) as f32 * 6.0 + 12.0
    };
    let rail = show.seek || show.volume;
    (
        28.0 + 68.0 + 198.0 + controls,
        if rail { 104.0 } else { 82.0 } + if show.lyrics { 66.0 } else { 0.0 },
    )
}

pub fn spot(pos: (i32, i32), old: (i32, i32), size: (i32, i32), area: Place) -> (i32, i32) {
    let right = pos.0 + old.0 / 2 > area.x + area.w / 2;
    let x = if right { pos.0 + old.0 - size.0 } else { pos.0 };
    (
        x.min(area.x + area.w - size.0).max(area.x),
        pos.1.min(area.y + area.h - size.1).max(area.y),
    )
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn flag(key: &str, default: bool) -> bool {
    crate::settings::plugin_options::flag(key, default)
}

fn layout() -> Layout {
    let shown = |p: &str| !flag(&format!("zenith_mini_hide_{p}"), false);
    Layout {
        play: shown("play"),
        seek: shown("seek"),
        prev: shown("prev"),
        next: shown("next"),
        volume: shown("volume"),
        lyrics: flag("zenith_mini_lyrics", false),
        card: flag("zenith_mini_card", false),
    }
}

pub fn shown() -> bool {
    MINI.with(|m| m.borrow().is_some())
}

#[cfg(not(windows))]
pub fn focused() -> bool {
    MINI.with(|m| m.borrow().as_ref().is_some_and(|m| crate::notifications::engine_notices::has_focus(m.window())))
}

#[cfg(windows)]
pub(crate) fn animating() -> bool {
    MINI.with(|m| m.borrow().as_ref().is_some_and(|m| m.window().has_active_animations()))
}

fn with_mini(f: impl FnOnce(&MiniWindow)) {
    if let Some(m) = MINI.with(|m| m.borrow().as_ref().map(|m| m.clone_strong())) {
        f(&m);
    }
}

fn labels() -> ModelRc<SharedString> {
    let keys = [
        "nothingPlaying",
        "previousTrack",
        "nextTrack",
        "pause",
        "play",
        "favs",
        "seekLabel",
        "volume",
        "unmute",
        "mute",
        "auxLyricsHide",
        "auxLyricsShow",
        "miniCard",
        "trayShow",
        "winClose",
        "auxLyricsLoading",
        "auxLyricsUnsynced",
        "auxLyricsNone",
        "auxDrag",
    ];
    let upper = ["nothingPlaying", "auxLyricsLoading", "auxLyricsUnsynced", "auxLyricsNone"];
    let v: Vec<SharedString> = keys
        .iter()
        .map(|k| if upper.contains(k) { zp::i18n::upper(&tr(k)) } else { tr(k) }.into())
        .collect();
    ModelRc::new(VecModel::from(v))
}

pub fn sync() {
    let on = crate::settings::plugin_on("mini-player");
    match (on && !covered(), shown()) {
        (true, false) => open(),
        (false, true) => close(),
        (true, true) => relayout(),
        _ => {}
    }
    with_main(|w| w.global::<Now>().set_mini_on(on));
}

fn covered() -> bool {
    if !crate::player::cinema_mode::on() {
        return false;
    }
    let mut first = None;
    with_main(|w| first = crate::window::secondary_windows::screens(w.window()).into_iter().next());
    first.is_some_and(|s| saved_pos().is_none_or(|p| peeks(p, s.px(size(layout())), s.whole)))
}

fn with_main(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = MAIN.with(|m| m.borrow().upgrade()) {
        f(&w);
    }
}

pub fn install(w: &AppWindow) {
    MAIN.with(|m| *m.borrow_mut() = w.as_weak());
    if crate::settings::plugin_on("mini-player") {
        slint::Timer::single_shot(Duration::from_millis(300), sync);
    } else {
        w.global::<Now>().set_mini_on(false);
    }
}

fn open() {
    let m = match MiniWindow::new() {
        Ok(m) => m,
        Err(e) => {
            zp::diag::warn(format!("[app] mini window: {e}"));
            return;
        }
    };
    crate::appearance::paint_theme(&m.global::<Theme>(), &crate::appearance::tokens());
    m.set_labels(labels());
    m.set_glide(GLIDE_MS as i64);
    m.on_act(|a| act(&a));
    m.on_seek(|t| {
        zp::native_audio::headless::api_command(&serde_json::json!({ "cmd": "seek", "value": t as f64 }));
        crate::player::player_bar::poke();
    });
    m.on_set_volume(|v| crate::player::player_bar::set_volume(v as f64, true));
    m.on_wheel(|dy| {
        let cur = crate::player::player_bar::shown_volume().0;
        let next = crate::player::player_bar::wheel_volume(cur, dy as f64, false, crate::settings::plugin_options::level("volume-step:wheel"));
        crate::player::player_bar::set_volume(next, true);
    });
    m.on_clock(|t| crate::player::player_bar::clock(t as f64).into());
    m.window().on_close_requested(|| {
        slint::Timer::single_shot(Duration::ZERO, || act("close"));
        slint::CloseRequestResponse::KeepWindowShown
    });
    m.on_line_moved(unsettled);
    #[cfg(windows)]
    m.on_placed(|y, w, row| {
        crate::lyrics::view::between_frames(move || with_mini(|m| raise(m, y, w, row)));
    });
    let weak = m.as_weak();
    m.on_drag(move || {
        if let Some(m) = weak.upgrade() {
            use i_slint_backend_winit::WinitWindowAccessor;
            m.window().with_winit_window(|ww| {
                let _ = ww.drag_window();
            });
        }
    });
    apply_layout(&m);
    let size = size(layout());
    let mut screens = Vec::new();
    with_main(|w| screens = crate::window::secondary_windows::screens(w.window()));
    crate::window::secondary_windows::show(&m, size, start(saved_pos(), size, &screens), |_| {}, false);
    MINI.with(|s| *s.borrow_mut() = Some(m));
    SHOWN.with(|s| *s.borrow_mut() = MiniLines::default());
    COVER_KEY.with(|k| *k.borrow_mut() = Default::default());
    LARGE_URL.with(|u| u.borrow_mut().clear());
    with_main(refresh);
    lyrics_tick();
}

fn start(saved: Option<(i32, i32)>, size: (f32, f32), screens: &[Screen]) -> Option<(i32, i32)> {
    let Some(s) = screens.first() else { return saved };
    let on = |p| Some((p, screens.iter().find(|s| peeks(p, s.px(size), s.whole))?));
    if let Some((p, s)) = saved.and_then(on) {
        return Some(spot(p, s.px(size), s.px(size), s.whole));
    }
    let (w, h) = s.px(size);
    Some((
        s.whole.x + s.whole.w - w - (24.0 * s.scale) as i32,
        s.whole.y + s.whole.h - h - (140.0 * s.scale) as i32,
    ))
}

pub(crate) fn seen(p: (i32, i32), size: (f32, f32), screens: &[Screen]) -> bool {
    screens.iter().any(|s| peeks(p, s.px(size), s.whole))
}

fn peeks(p: (i32, i32), (w, h): (i32, i32), m: Place) -> bool {
    (p.0 + w).min(m.x + m.w) - p.0.max(m.x) >= 40 && (p.1 + h).min(m.y + m.h) - p.1.max(m.y) >= h / 2
}

pub(crate) fn on_screen(ww: &winit::window::Window) -> bool {
    let Ok(p) = ww.outer_position() else { return true };
    let s = ww.outer_size();
    ww.available_monitors().any(|m| {
        let (mp, ms) = (m.position(), m.size());
        let whole = Place { x: mp.x, y: mp.y, w: ms.width as i32, h: ms.height as i32 };
        peeks((p.x, p.y), (s.width as i32, s.height as i32), whole)
    })
}

fn saved_pos() -> Option<(i32, i32)> {
    let v = prefs::value(POS_KEY)?;
    let (x, y) = v.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

fn remember_pos(m: &MiniWindow) {
    let p = m.window().position();
    if SAVED.get() != (p.x, p.y) {
        SAVED.set((p.x, p.y));
        prefs::put(POS_KEY, &format!("{},{}", p.x, p.y));
    }
}

fn close() {
    FILL.with(Timer::stop);
    GLIDE.with(Timer::stop);
    if let Some(m) = MINI.with(|m| m.borrow_mut().take()) {
        remember_pos(&m);
        #[cfg(windows)]
        STAGE.with(|s| s.close("mini", m.window()));
        let _ = m.hide();
    }
    PARKED.set(None);
}

fn act(a: &str) {
    match a {
        "toggle-play" | "next" | "prev" | "mute" => crate::player::player_bar::on_action(a),
        "like" => crate::library::favorites::toggle(),
        "lyrics" | "card" => {
            let key = if a == "lyrics" { "zenith_mini_lyrics" } else { "zenith_mini_card" };
            prefs::put(key, if flag(key, false) { "0" } else { "1" });
            relayout();
            crate::settings::refresh();
        }
        "open-main" => with_main(crate::window::tray::bring_up),
        "close" => {
            crate::settings::set_plugin_on("mini-player", false);
            close();
            with_main(|w| w.global::<Now>().set_mini_on(false));
            crate::settings::refresh();
        }
        _ => {}
    }
}

fn large_cover(m: &MiniWindow) {
    let track = zp::native_audio::headless::current_track();
    let url = crate::graphics::covers::url(&track, crate::graphics::covers::Size::Big);
    if !m.get_card() || url.is_empty() || LARGE_URL.with(|u| *u.borrow() == url) {
        return;
    }
    LARGE_URL.with(|u| *u.borrow_mut() = url.clone());
    m.set_has_large(false);
    let px = ((288.0 * m.window().scale_factor()).round() as u32).min(544);
    zp::rt::spawn(async move {
        let (bytes, lost) = crate::graphics::covers::get(crate::graphics::covers::cache_px(px), url.clone()).await;
        let img = bytes
            .and_then(|b| Some(image::load_from_memory(&b).ok()?.into_rgb8()))
            .and_then(|i| crate::graphics::covers::fit_img(&i, px, px, 1.0))
            .map(|i| slint::SharedPixelBuffer::<slint::Rgb8Pixel>::clone_from_slice(i.as_raw(), px, px));
        let _ = slint::invoke_from_event_loop(move || {
            if LARGE_URL.with(|u| *u.borrow() != url) {
                return;
            }
            with_mini(|m| {
                if let Some(b) = img {
                    m.set_cover_large(slint::Image::from_rgb8(b));
                    m.set_has_large(true);
                }
            });
            if lost {
                crate::graphics::covers::later(move || {
                    if LARGE_URL.with_borrow_mut(|u| *u == url && !std::mem::take(u).is_empty()) {
                        with_mini(large_cover);
                    }
                });
            }
        });
    });
}

fn apply_layout(m: &MiniWindow) {
    let l = layout();
    m.set_card(l.card);
    m.set_lyrics(l.lyrics);
    m.set_show_play(l.play);
    m.set_show_seek(l.seek);
    m.set_show_prev(l.prev);
    m.set_show_next(l.next);
    m.set_show_volume(l.volume);
    m.set_show_like(!flag("zenith_mini_hide_like", false));
}

pub(crate) fn area_of(mon: &winit::monitor::MonitorHandle) -> Place {
    #[cfg(windows)]
    if let Some(work) = work_area(mon) {
        return work;
    }
    let (p, s) = (mon.position(), mon.size());
    Place { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 }
}

#[cfg(windows)]
fn work_area(mon: &winit::monitor::MonitorHandle) -> Option<Place> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
    use winit::platform::windows::MonitorHandleExtWindows;
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: uchwyt pochodzi z winita, a bufor ma podany rozmiar
    unsafe { GetMonitorInfoW(HMONITOR(mon.hmonitor() as _), &mut info) }.as_bool().then(|| {
        let r = info.rcWork;
        Place { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
    })
}

fn relayout() {
    with_mini(|m| {
        apply_layout(m);
        large_cover(m);
        let (w, h) = size(layout());
        let scale = m.window().scale_factor();
        let new = ((w * scale).round() as i32, (h * scale).round() as i32);
        let old = m.window().size();
        let pos = m.window().position();
        if (old.width as i32, old.height as i32) == new {
            return;
        }
        m.window().set_size(slint::LogicalSize::new(w, h));
        use i_slint_backend_winit::WinitWindowAccessor;
        let area = m.window().with_winit_window(|ww| ww.current_monitor().map(|mon| area_of(&mon)));
        let Some(Some(area)) = area else { return };
        let here = Place { x: pos.x, y: pos.y, w: old.width as i32, h: old.height as i32 };
        let from = match PARKED.get() {
            Some((from, at)) if at == (pos.x, pos.y) => from,
            _ => here,
        };
        let at = spot((from.x, from.y), (from.w, from.h), new, area);
        PARKED.set(Some((from, at)));
        if at != (pos.x, pos.y) {
            m.window().set_position(slint::PhysicalPosition::new(at.0, at.1));
        }
        lyrics_tick();
    });
}

pub fn retheme(t: &Tokens) {
    with_mini(|m| crate::appearance::paint_theme(&m.global::<Theme>(), t));
    unsettled();
}

pub fn refrost(img: &slint::Image) {
    with_mini(|m| m.global::<Theme>().set_frost(img.clone()));
}

pub fn texts_changed() {
    with_mini(|m| m.set_labels(labels()));
}

pub fn refresh(w: &AppWindow) {
    with_mini(|m| {
        let now = w.global::<Now>();
        let has = now.get_has_track();
        if m.get_has_track() != has {
            m.set_has_track(has);
        }
        if m.get_title_text() != now.get_title() || m.get_artist() != now.get_artist() {
            m.set_title_text(now.get_title());
            m.set_artist(now.get_artist());
            let id = now.get_track_id();
            m.set_can_like(id.len() == 11);
        }
        let key = (now.get_track_id().to_string(), now.get_has_cover());
        if COVER_KEY.with(|k| k.replace(key.clone()) != key) {
            m.set_cover(now.get_cover());
            large_cover(m);
        }
        m.set_playing(now.get_playing());
        m.set_duration(now.get_duration());
        let p = now.get_progress();
        if (m.get_progress() * 300.0).round() != (p * 300.0).round() {
            m.set_progress(p);
        }
        let v = if now.get_muted() { 0.0 } else { now.get_volume() };
        if m.get_volume() != v {
            m.set_volume(v);
        }
        let liked = w.global::<Playing>().get_saved();
        if m.get_liked() != liked {
            m.set_liked(liked);
        }
        let (c1, c2) = match crate::appearance::cover_rgb() {
            Some(c) => {
                let lift = |v: u8| (v as f32 + (255.0 - v as f32) * 0.6).round() as u8;
                (
                    slint::Color::from_rgb_u8(c[0], c[1], c[2]),
                    slint::Color::from_rgb_u8(lift(c[0]), lift(c[1]), lift(c[2])),
                )
            }
            None => (
                slint::Color::from_rgb_u8(0xa7, 0x8b, 0xfa),
                slint::Color::from_rgb_u8(0xff, 0xff, 0xff),
            ),
        };
        if m.get_cover_1() != c1 {
            m.set_cover_1(c1);
            m.set_cover_2(c2);
        }
        remember_pos(m);
    });
}

pub fn fill_at(t: &crate::lyrics::karaoke::Timing, len: usize, now: f64) -> f32 {
    let span = (t.end - t.start).max(0.001);
    let el = now - t.start;
    if el <= 0.0 {
        return 0.0;
    }
    if t.words.is_empty() || len == 0 {
        return (el / span).clamp(0.0, 1.0) as f32;
    }
    let i = t.words.iter().rposition(|w| w.0 <= el);
    let Some(i) = i else { return 0.0 };
    let (at, sung) = t.words[i];
    let (next_at, next_sung) = t.words.get(i + 1).map_or((span, len), |w| (w.0, w.1));
    let k = ((el - at) / (next_at - at).max(0.001)).clamp(0.0, 1.0);
    ((sung as f64 + (next_sung as f64 - sung as f64) * k) / len as f64).clamp(0.0, 1.0) as f32
}

pub fn lyrics_tick() {
    if !shown() || !layout().lyrics {
        FILL.with(Timer::stop);
        #[cfg(windows)]
        STAGE.with(|s| s.land());
        return;
    }
    let (lines, t, rate) = crate::lyrics::view::mini_lines();
    let before = SHOWN.with(|s| s.borrow().clone());
    let same_track = before.id == lines.id;
    let line_moved = same_track && before.idx != lines.idx && before.state == 1 && lines.state == 1;
    if before != lines {
        #[cfg(windows)]
        STAGE.with(|s| s.land());
        with_mini(|m| {
            m.set_lyr_state(match lines.state {
                0 => 0,
                1 => 1,
                2 => 2,
                _ => 3,
            });
            let both = !lines.roman.is_empty() && !lines.trans.is_empty();
            m.set_lyr_cur(lines.cur.as_str().into());
            m.set_lyr_next(if both { String::new() } else { lines.next.clone() }.into());
            m.set_lyr_sub(lines.roman.as_str().into());
            m.set_lyr_sub_2(lines.trans.as_str().into());
            if line_moved {
                m.set_lyr_gone(before.cur.as_str().into());
                m.set_glide(0);
                m.set_moved(false);
                GLIDE.with(|g| {
                    g.start(TimerMode::SingleShot, Duration::from_millis(16), || {
                        with_mini(|m| {
                            m.set_glide(GLIDE_MS as i64);
                            m.set_moved(true);
                        });
                    })
                });
            } else {
                m.set_lyr_gone("".into());
                m.set_glide(0);
                m.set_moved(true);
            }
        });
        SHOWN.with(|s| *s.borrow_mut() = lines.clone());
    }
    fill_step(&lines, t, rate);
}

fn fill_step(lines: &MiniLines, t: f64, rate: f64) {
    let len = lines.cur.encode_utf16().count();
    let f = if lines.idx.is_some() { fill_at(&lines.timing, len, t) } else { 0.0 };
    #[cfg(windows)]
    if STAGE.with(|s| s.has("mini")) {
        STAGE.with(|s| s.follow(t, rate));
        FILL.with(Timer::stop);
        return;
    }
    with_mini(|m| {
        if (m.get_fill() * 300.0).round() != (f * 300.0).round() {
            m.set_fill(f);
        }
    });
    let span = (lines.timing.end - lines.timing.start).max(0.0);
    if rate <= 0.0 || f >= 1.0 || lines.idx.is_none() || span <= 0.0 {
        FILL.with(Timer::stop);
        return;
    }
    #[cfg(windows)]
    STAGE.with(|s| s.settle(false, lift));
    let wait = (span / 300.0 / rate).clamp(1.0 / 60.0, 0.5);
    FILL.with(|timer| {
        timer.start(TimerMode::SingleShot, Duration::from_secs_f64(wait), || {
            let lines = SHOWN.with(|s| s.borrow().clone());
            match crate::lyrics::view::clock_of(&lines) {
                Some((t, rate)) => fill_step(&lines, t, rate),
                None => lyrics_tick(),
            }
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_matches_mini_size() {
        let all = Layout { play: true, seek: true, prev: true, next: true, volume: true, lyrics: false, card: false };
        assert_eq!(size(all), (418.0, 104.0));
        assert_eq!(size(Layout { lyrics: true, ..all }), (418.0, 170.0));
        let bare = Layout::default();
        assert_eq!(size(bare), (294.0, 82.0));
        assert_eq!(size(Layout { card: true, lyrics: true, ..bare }), (288.0, 354.0));
    }

    #[test]
    fn a_saved_place_wins_unless_its_monitor_is_gone() {
        let screen = |scale| {
            let whole = Place { x: 0, y: 0, w: 1920, h: 1080 };
            Screen { whole, work: whole, scale }
        };
        let size = (418.0, 104.0);
        assert_eq!(start(Some((60, 40)), size, &[screen(1.0)]), Some((60, 40)));
        assert_eq!(start(Some((2400, 40)), size, &[screen(1.0)]), Some((1478, 836)));
        assert_eq!(start(Some((1478, 836)), size, &[screen(1.5)]), Some((1920 - 627, 836)));
        assert_eq!(start(Some((60, 40)), size, &[]), Some((60, 40)));
        assert_eq!(start(None, size, &[screen(1.5)]), Some((1920 - 627 - 36, 1080 - 156 - 210)));
    }

    #[test]
    fn spot_keeps_the_nearer_edge_and_stays_on_screen() {
        let area = Place { x: 0, y: 0, w: 1920, h: 1040 };
        assert_eq!(spot((1500, 900), (418, 104), (418, 170), area), (1500, 870));
        assert_eq!(spot((1600, 100), (300, 104), (418, 104), area), (1482, 100));
        assert_eq!(spot((10, 10), (418, 104), (288, 288), area), (10, 10));
    }

    #[test]
    fn fill_follows_words_or_the_whole_line() {
        let line = crate::lyrics::karaoke::Timing { start: 10.0, end: 14.0, words: vec![] };
        assert_eq!(fill_at(&line, 10, 12.0), 0.5);
        assert_eq!(fill_at(&line, 10, 9.0), 0.0);
        let words = crate::lyrics::karaoke::Timing { start: 10.0, end: 14.0, words: vec![(0.0, 0), (2.0, 5)] };
        assert_eq!(fill_at(&words, 10, 11.0), 0.25);
        assert_eq!(fill_at(&words, 10, 13.0), 0.75);
    }
}
