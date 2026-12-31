use crate::ui::{AppWindow, Nav, Now, Playing, Theme};
use slint::{ComponentHandle, Timer, TimerMode};
use std::cell::Cell;
use std::time::Duration;

const IDLE: Duration = Duration::from_secs(3);

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static SEEN: Cell<bool> = const { Cell::new(false) };
    static CURSOR_Y: Cell<f32> = const { Cell::new(0.0) };
    static AWAKE: Cell<bool> = const { Cell::new(false) };
    static REST: Timer = Timer::default();
    static CLOCK: Timer = Timer::default();
    static STAGE: Cell<bool> = const { Cell::new(false) };
    static RESTING: Cell<bool> = const { Cell::new(false) };
}

const TOOLS_H: f32 = 130.0;

pub fn on() -> bool {
    ON.get()
}

pub fn stage() -> bool {
    STAGE.get()
}

pub fn resting() -> bool {
    RESTING.get()
}

pub fn restage(w: &AppWindow) {
    let layout = crate::player::now_playing::layout() == crate::player::now_playing::CINEMA;
    let now = on() || layout && w.global::<Nav>().get_tab() == "player";
    if STAGE.replace(now) != now {
        w.global::<Theme>().set_stage(now);
        if crate::appearance::is_light() {
            crate::appearance::repaint();
        }
        if !now {
            REST.with(Timer::stop);
            idle(w, false);
        }
    }
    crate::player::now_playing::backdrop(w);
    wake(w);
}

pub fn toggle(w: &AppWindow) {
    if on() {
        return set(w, false);
    }
    if !w.global::<Now>().get_has_track() {
        return;
    }
    if w.global::<Nav>().get_tab() != "player" {
        w.global::<crate::ui::Playing>().set_art_w(0.0);
        crate::player::now_playing::toggle(w);
        return set(w, true);
    }
    crate::player::now_playing::scene(|w| {
        if w.global::<Nav>().get_tab() == "player" {
            set(w, true);
        }
    });
}

fn set(w: &AppWindow, on: bool) {
    if ON.replace(on) == on {
        return;
    }
    SEEN.set(false);
    match on {
        true => crate::window::mini_player::sync(),
        false => Timer::single_shot(Duration::from_millis(700), crate::window::mini_player::sync),
    }
    #[cfg(windows)]
    let from = morph::begin(w, on);
    crate::player::queue::cinema(w, on);
    w.global::<Theme>().set_cinema(on);
    #[cfg(windows)]
    {
        use i_slint_backend_winit::WinitWindowAccessor;
        use winit::platform::windows::{CornerPreference, WindowExtWindows};
        w.window().with_winit_window(|ww| {
            ww.set_undecorated_shadow(!on);
            // zaokrąglone okno ma w Windows 11 ramkę i puste rogi także na pełnym ekranie
            ww.set_corner_preference(if on { CornerPreference::DoNotRound } else { CornerPreference::Round });
        });
    }
    w.window().set_fullscreen(on);
    #[cfg(windows)]
    if let Some(from) = from {
        morph::settle(w, from);
    }
    if on {
        clock(w);
    } else {
        CLOCK.with(Timer::stop);
        idle(w, false);
    }
    restage(w);
    crate::lyrics::view::restyle(w);
    crate::video::sync();
    tick(w);
}

fn idle(w: &AppWindow, on: bool) {
    use i_slint_backend_winit::WinitWindowAccessor;
    RESTING.set(on);
    w.global::<Theme>().set_idle(on);
    let hide = on && ON.get();
    w.window().with_winit_window(|ww| ww.set_cursor_visible(!hide));
    crate::lyrics::view::rested(w);
    #[cfg(windows)]
    strip::sync(w);
}

pub fn frame() {
    #[cfg(windows)]
    strip::frame();
}

pub fn wake(w: &AppWindow) {
    if !stage() {
        return;
    }
    if w.global::<Theme>().get_idle() {
        idle(w, false);
    }
    let weak = w.as_weak();
    REST.with(|t| {
        t.start(TimerMode::SingleShot, IDLE, move || {
            if let Some(w) = weak.upgrade() {
                rest(&w);
            }
        })
    });
}

pub fn moved(w: &AppWindow, y: f32) {
    CURSOR_Y.set(y);
    wake(w);
}

pub fn left() {
    CURSOR_Y.set(-1.0);
}

fn rest(w: &AppWindow) {
    if !stage() {
        return;
    }
    let h = w.window().size().to_logical(w.window().scale_factor()).height;
    let used = if on() { h - w.get_player_h()..h } else { 0.0..TOOLS_H };
    if used.contains(&CURSOR_Y.get()) || crate::menus::popup_menu::any_open() {
        return wake(w);
    }
    idle(w, true);
}

pub fn resized(w: &AppWindow) {
    if !on() {
        return;
    }
    if w.window().is_fullscreen() {
        SEEN.set(true);
        #[cfg(windows)]
        {
            let weak = w.as_weak();
            slint::Timer::single_shot(Duration::ZERO, move || {
                if let Some(w) = weak.upgrade() {
                    strip::sync(&w);
                }
            });
        }
    } else if SEEN.get() {
        set(w, false);
    }
}

pub fn tick(w: &AppWindow) {
    if on() && !crate::window::shell::parked() && (w.global::<Nav>().get_tab() != "player" || !w.global::<Now>().get_has_track()) {
        set(w, false);
    }
    #[cfg(windows)]
    strip::sync(w);
    let want = crate::settings::plugin_options::flag("zenith_keep_awake", false) || (on() && crate::engine::visible());
    awake(want && w.global::<Now>().get_playing());
}

const NEXT_SECS: f64 = 20.0;

pub fn announce(w: &AppWindow, t: f64, d: f64) {
    let (now, p) = (w.global::<Now>(), w.global::<Playing>());
    let due = on() && !now.get_episode() && now.get_loop_mode() != "one" && d > 60.0 && (0.5..NEXT_SECS).contains(&(d - t));
    if due && !p.get_next_on() {
        let next = zenith_player_lib::native_audio::headless::upcoming(1).1;
        let of = |k: &str| next.first().and_then(|t| t[k].as_str()).unwrap_or("").into();
        p.set_next_title(of("title"));
        p.set_next_artist(of("artist"));
    }
    if p.get_next_on() != due {
        p.set_next_on(due);
    }
}

fn awake(want: bool) {
    let changed = AWAKE.replace(want) != want;
    #[cfg(windows)]
    if changed {
        // SAFETY: tylko flagi stanu wątku okna
        unsafe {
            use windows::Win32::System::Power::*;
            let _ = SetThreadExecutionState(if want {
                ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
            } else {
                ES_CONTINUOUS
            });
        }
    }
    #[cfg(not(windows))]
    if changed {
        zenith_player_lib::sleep_inhibit::hold_screen(want);
    }
}

fn clock(w: &AppWindow) {
    w.global::<Playing>().set_clock(now_text().into());
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let weak = w.as_weak();
    CLOCK.with(|t| {
        t.start(TimerMode::SingleShot, Duration::from_millis(60_000 - ms % 60_000), move || {
            if let Some(w) = weak.upgrade().filter(|_| on()) {
                clock(&w);
            }
        })
    });
}

#[cfg(windows)]
fn now_text() -> String {
    use windows::core::PCWSTR;
    use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
    let mut buf = [0u16; 32];
    // SAFETY: bufor na stosie z podaną długością
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut buf)) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

#[cfg(target_os = "linux")]
fn twelve_hours() -> bool {
    // SAFETY: napis z nl_langinfo_l jest czytany przed freelocale
    unsafe {
        let loc = libc::newlocale(libc::LC_TIME_MASK, c"".as_ptr(), std::ptr::null_mut());
        if loc.is_null() {
            return false;
        }
        let format = std::ffi::CStr::from_ptr(libc::nl_langinfo_l(libc::T_FMT, loc)).to_string_lossy();
        let twelve = ["%r", "%I", "%l", "%p"].iter().any(|f| format.contains(f));
        libc::freelocale(loc);
        twelve
    }
}

#[cfg(target_os = "macos")]
fn twelve_hours() -> bool {
    crate::platform::macos::twelve_hours()
}

#[cfg(not(windows))]
fn now_text() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let mins = (now + crate::locale::relative_time::local_offset()).rem_euclid(86_400) / 60;
    let (hour, min) = (mins / 60, mins % 60);
    if twelve_hours() {
        return format!("{}:{min:02} {}", (hour + 11) % 12 + 1, if hour < 12 { "AM" } else { "PM" });
    }
    format!("{hour}:{min:02}")
}

#[cfg(windows)]
mod morph {
    use crate::graphics::cover_animation::{self, Spot};
    use crate::graphics::layers::motion::{Ease, Step};
    use crate::graphics::layers::windows::{for_veil, Compositor, Node};
    use crate::ui::{AppWindow, Nav, Playing};
    use i_slint_backend_winit::WinitWindowAccessor;
    use slint::ComponentHandle;
    use std::cell::{Cell, RefCell};
    use std::time::Duration;
    use windows::Win32::Foundation::HWND;

    const LIFT: f64 = 0.3;

    struct Curtain {
        owner: HWND,
        picture: Node,
        size: (f32, f32),
        group: Node,
    }

    fn cover(comp: &Compositor, picture: &mut Node, (pw, ph): (f32, f32), width: f32, height: f32) -> windows::core::Result<()> {
        let k = (width / pw).max(height / ph);
        comp.scale_fixed(picture, k)?;
        picture.place((width - pw * k) / 2.0, (height - ph * k) / 2.0)
    }

    thread_local! {
        static C: RefCell<Option<Curtain>> = const { RefCell::new(None) };
        static SEQ: Cell<u32> = const { Cell::new(0) };
    }

    #[derive(Clone, Copy)]
    pub struct From {
        cover: Option<(Spot, f32)>,
        origin: (i32, i32),
    }

    impl From {
        fn cover(&self, w: &AppWindow) -> Option<(Spot, f32)> {
            let k = w.window().scale_factor();
            let (old, new) = (self.origin, origin(w));
            let dx = (old.0 - new.0) as f32 / k;
            let dx = if i_slint_core::mirrored() { -dx } else { dx };
            self.cover.map(|([x, y, wd, h], radius)| ([x + dx, y + (old.1 - new.1) as f32 / k, wd, h], radius))
        }
    }

    fn origin(w: &AppWindow) -> (i32, i32) {
        let (x, y) = w.window().with_winit_window(|ww| ww.inner_position().map_or((0, 0), |p| (p.x, p.y))).unwrap_or_default();
        let edge = if i_slint_core::mirrored() { w.window().size().width as i32 } else { 0 };
        (x + edge, y)
    }

    pub fn begin(w: &AppWindow, on: bool) -> Option<From> {
        let p = w.global::<Playing>();
        let late = w.window().is_fullscreen() == on;
        if late || !crate::graphics::page_transition::allowed(w) || p.get_video_shown() || w.global::<Nav>().get_tab() != "player" {
            return None;
        }
        if let Err(e) = curtain(w, on) {
            zenith_player_lib::diag::warn(format!("[app] cinema: {e}"));
            return None;
        }
        crate::lyrics::view::hold(w, true);
        let from = From { cover: cover_animation::spot(w), origin: origin(w) };
        if let Some((at, radius)) = from.cover {
            cover_animation::hold(w, at, radius);
        }
        Some(from)
    }

    fn curtain(w: &AppWindow, on: bool) -> windows::core::Result<()> {
        let p = w.global::<Playing>();
        let stage = p.get_stage().to_rgba8_premultiplied().filter(|_| p.get_has_stage());
        let (Some(owner), Some(px)) = (crate::window::native_frame::hwnd_of(w), stage) else { return Ok(()) };
        let screen = w.window().with_winit_window(|ww| ww.current_monitor().map(|m| m.size())).flatten();
        let now = w.window().size();
        let (width, height) = match screen.filter(|_| on) {
            Some(s) => (s.width as f32, s.height as f32),
            None => (now.width as f32, now.height as f32),
        };
        let argb = |p: &slint::Rgba8Pixel| u32::from_be_bytes([p.a, p.r, p.g, p.b]);
        let pixels: Vec<u32> = px.as_slice().iter().map(argb).collect();
        let size = (px.width() as f32, px.height() as f32);
        let comp = for_veil(owner)?;
        let group = comp.veil()?;
        let mut picture = comp.layer(owner, Some(&group), &pixels, px.width() as i32, px.height() as i32)?;
        cover(&comp, &mut picture, size, width, height)?;
        clear();
        comp.commit()?;
        C.set(Some(Curtain { owner, picture, size, group }));
        Ok(())
    }

    pub fn settle(w: &AppWindow, from: From) {
        if let Some(now) = w.window().with_winit_window(|ww| ww.inner_size()) {
            let _ = C.with_borrow_mut(|c| {
                c.as_mut().map(|c| cover(&*for_veil(c.owner)?, &mut c.picture, c.size, now.width as f32, now.height as f32))
            });
        }
        if let Some((at, radius)) = from.cover(w) {
            cover_animation::hold(w, at, radius);
        }
        let seq = SEQ.get().wrapping_add(1);
        SEQ.set(seq);
        after(w, seq, from, 3);
        let weak = w.as_weak();
        slint::Timer::single_shot(Duration::from_millis(600), move || {
            if let Some(w) = weak.upgrade().filter(|_| SEQ.get() == seq) {
                reveal(&w, seq, None);
            }
        });
    }

    fn after(w: &AppWindow, seq: u32, from: From, tries: u32) {
        let Some(owner) = crate::window::native_frame::hwnd_of(w) else { return };
        let weak = w.as_weak();
        i_slint_backend_winit::after_frame(owner.0 as isize, move || {
            slint::Timer::single_shot(Duration::ZERO, move || {
                let Some(w) = weak.upgrade().filter(|_| SEQ.get() == seq) else { return };
                let real = w.window().with_winit_window(|ww| ww.inner_size());
                let drawn = w.window().size();
                if tries > 0 && real.is_some_and(|r| (r.width, r.height) != (drawn.width, drawn.height)) {
                    return after(&w, seq, from, tries - 1);
                }
                reveal(&w, seq, from.cover(&w).map(|c| c.0));
            });
        });
        w.window().request_redraw();
    }

    fn reveal(w: &AppWindow, seq: u32, from: Option<Spot>) {
        SEQ.set(seq.wrapping_add(1));
        let seq = SEQ.get();
        match from {
            Some(from) => cover_animation::glide(w, from),
            None => cover_animation::stop(w),
        }
        let fade = |c: &Curtain| -> windows::core::Result<()> {
            let comp = for_veil(c.owner)?;
            let step = Step { at: 0.0, secs: LIFT, from: 1.0, to: 0.0, ease: Ease::Css(0.25, 0.1, 0.25, 1.0) };
            c.group.fade(&comp.motion(&[step])?)?;
            comp.commit()
        };
        let _ = C.with_borrow(|c| c.as_ref().map(fade));
        crate::lyrics::view::hold(w, false);
        slint::Timer::single_shot(Duration::from_secs_f64(LIFT + 0.02), move || {
            if SEQ.get() == seq {
                if let Some(owner) = clear() {
                    let _ = for_veil(owner).and_then(|c| c.commit());
                }
            }
        });
    }

    fn clear() -> Option<HWND> {
        let Curtain { owner, picture, group, .. } = C.take()?;
        drop((picture, group));
        Some(owner)
    }
}

#[cfg(windows)]
mod strip {
    use crate::graphics::layers::motion::{Ease, Step};
    use crate::graphics::layers::windows::{existing, shared, Node};
    use crate::ui::{AppWindow, Playing, Theme};
    use i_slint_backend_winit::WinitWindowAccessor;
    use slint::ComponentHandle;
    use std::cell::RefCell;

    const IDS: [u32; 2] = [3, 4];

    struct Layers {
        owner: windows::Win32::Foundation::HWND,
        group: Node,
        rects: [[usize; 4]; 2],
        nodes: [Option<(Node, usize, usize)>; 2],
        grad: (f32, f32),
        shown: bool,
    }

    thread_local! {
        static L: RefCell<Option<Layers>> = const { RefCell::new(None) };
    }

    fn rects(w: &AppWindow) -> ([[usize; 4]; 2], (f32, f32)) {
        let k = w.window().scale_factor();
        let size = w.window().size();
        let (pw, ph) = (size.width as usize, size.height as usize);
        let (vw, vh) = (pw as f32 / k, ph as f32 / k);
        let top = w.global::<Playing>().get_strip_top();
        let room = crate::player::queue::layers::edge().map_or(pw, |x| (x * k) as usize);
        let bar = [0, ((top * k) as usize).min(ph), room, ph];
        let fs = (vh * 0.026).clamp(18.0, 52.0);
        let right = ((vw * 0.95 + fs * 2.0) * k) as usize;
        let clock = [right.saturating_sub((fs * 8.0 * k) as usize), 2, right.min(pw), ((vh * 0.024 + fs * 2.0) * k) as usize];
        let clock = if right > room { [0; 4] } else { clock };
        (
            [bar, clock].map(|r| crate::graphics::layers::flip_rect(w.window(), r)),
            ((top * k), (vh - w.get_player_h()) * k),
        )
    }

    fn grown(w: &AppWindow) -> bool {
        let screen = w.window().with_winit_window(|ww| ww.current_monitor().map(|m| m.size())).flatten();
        let size = w.window().size();
        screen.is_none_or(|s| (s.width, s.height) == (size.width, size.height))
    }

    pub fn sync(w: &AppWindow) {
        let live = super::on() && w.global::<Playing>().get_video_shown() && grown(w);
        let shown = live && !w.global::<Theme>().get_idle();
        let Some(owner) = crate::window::native_frame::hwnd_of(w).filter(|_| live) else {
            if L.with(|l| l.borrow_mut().take()).is_some() {
                IDS.iter().for_each(|id| i_slint_backend_winit::mirror(*id, 0, None));
                existing().map(|c| c.commit());
            }
            return;
        };
        let (rects, grad) = rects(w);
        let res = L.with(|l| -> windows::core::Result<()> {
            let mut l = l.borrow_mut();
            let comp = shared(owner)?;
            if l.is_none() {
                let group = comp.overlay()?;
                group.set_opacity(0.0)?;
                *l = Some(Layers { owner, group, rects: [[0; 4]; 2], nodes: [None, None], grad, shown: false });
            }
            let Some(x) = l.as_mut() else { return Ok(()) };
            x.grad = grad;
            if x.shown == shown && (x.rects == rects || !shown) {
                return Ok(());
            }
            for (i, id) in IDS.iter().enumerate() {
                i_slint_backend_winit::mirror(*id, owner.0 as isize, shown.then_some(rects[i]));
                if rects[i][0] == rects[i][2] {
                    x.nodes[i] = None;
                }
            }
            x.rects = rects;
            if x.shown != shown {
                x.shown = shown;
                let (from, to) = if shown { (0.0, 1.0) } else { (1.0, 0.0) };
                let ease = Ease::Css(0.25, 1.0, 0.5, 1.0);
                x.group.fade(&comp.motion(&[Step { at: 0.0, secs: 0.35, from, to, ease }])?)?;
            }
            w.window().request_redraw();
            comp.commit()
        });
        if let Err(e) = res {
            zenith_player_lib::diag::warn(format!("[app] bar over video: {e}"));
        }
    }

    pub(super) fn lift(p: u32, floor: u32) -> u32 {
        let a = (p >> 16 & 0xff).max(p >> 8 & 0xff).max(p & 0xff).max(floor);
        a << 24 | (p & 0x00ff_ffff)
    }

    fn alpha(v: f32) -> u32 {
        (v * 255.0).round() as u32
    }

    pub(super) fn gradient(y: f32, (y0, y1): (f32, f32)) -> f32 {
        let t = ((y - y0) / (y1 - y0).max(1.0)).clamp(0.0, 1.0);
        if t < 0.4 { 0.6 * t / 0.4 } else { 0.6 + 0.25 * (t - 0.4) / 0.6 }
    }

    pub(super) fn shadow(at: usize, len: usize) -> f32 {
        let d = (at as f32 + 0.5) / len as f32 * 2.0 - 1.0;
        (1.0 - d * d).powi(2)
    }

    pub fn frame() {
        L.with(|l| {
            let mut l = l.borrow_mut();
            let Some(x) = l.as_mut() else { return };
            let Ok(comp) = shared(x.owner) else { return };
            let mut changed = false;
            for (i, id) in IDS.iter().enumerate() {
                let y0 = x.rects[i][1];
                changed |= i_slint_backend_winit::mirror_with(*id, |px, rw, rh| {
                    for (y, line) in px.chunks_mut(rw.max(1)).enumerate() {
                        if i == 0 {
                            let floor = alpha(gradient((y0 + y) as f32, x.grad));
                            line.iter_mut().for_each(|p| *p = lift(*p, floor));
                            continue;
                        }
                        let down = 0.6 * shadow(y, rh);
                        line.iter_mut().enumerate().for_each(|(n, p)| *p = lift(*p, alpha(down * shadow(n, rw))));
                    }
                    let res = match &x.nodes[i] {
                        Some((node, w, h)) if (*w, *h) == (rw, rh) => node
                            .update(px, rw as i32, rh as i32)
                            .and_then(|_| node.place(x.rects[i][0] as f32, y0 as f32)),
                        _ => comp.layer(x.owner, Some(&x.group), px, rw as i32, rh as i32).and_then(|node| {
                            node.place(x.rects[i][0] as f32, y0 as f32)?;
                            x.nodes[i] = Some((node, rw, rh));
                            Ok(())
                        }),
                    };
                    if let Err(e) = res {
                        zenith_player_lib::diag::warn(format!("[app] bar over video: {e}"));
                    }
                });
            }
            if changed {
                let _ = comp.commit();
            }
        });
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::strip::{gradient, lift, shadow};

    #[test]
    fn control_gradient() {
        assert_eq!(gradient(0.0, (0.0, 100.0)), 0.0);
        assert!((gradient(40.0, (0.0, 100.0)) - 0.6).abs() < 1e-6);
        assert!((gradient(250.0, (0.0, 100.0)) - 0.85).abs() < 1e-6);
        assert_eq!(lift(0xff00_0000, 153) >> 24, 153);
        assert_eq!(lift(0xffff_ffff, 0), 0xffff_ffff);
        assert!(shadow(0, 200) < 0.001 && shadow(199, 200) < 0.001 && shadow(100, 200) > 0.99);
        let p = lift(0xff20_4080, 26);
        assert!(p >> 24 >= 0x80);
    }
}
