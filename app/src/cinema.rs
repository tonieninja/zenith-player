// Tryb kinowy jak useCinema.ts: odtwarzacz na pełnym ekranie; po 3 s bez ruchu znikają pasek i kursor.
use crate::ui::{AppWindow, Nav, Now, Playing, Theme};
use slint::{ComponentHandle, Timer, TimerMode};
use std::cell::Cell;
use std::time::Duration;

const IDLE: Duration = Duration::from_secs(3);

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    // pełny ekran potrafi zamknąć system; wyjście liczy się dopiero, gdy okno raz już było pełne
    static SEEN: Cell<bool> = const { Cell::new(false) };
    static CURSOR_Y: Cell<f32> = const { Cell::new(0.0) };
    static AWAKE: Cell<bool> = const { Cell::new(false) };
    static REST: Timer = Timer::default();
    static CLOCK: Timer = Timer::default();
}

pub fn on() -> bool {
    ON.get()
}

/// Przycisk w widoku, F11 i Escape; z innego widoku najpierw otwiera odtwarzacz.
pub fn toggle(w: &AppWindow) {
    if on() {
        return set(w, false);
    }
    if !w.global::<Now>().get_has_track() {
        return;
    }
    if w.global::<Nav>().get_tab() != "player" {
        crate::playerview::toggle(w);
    }
    set(w, true);
}

fn set(w: &AppWindow, on: bool) {
    if ON.replace(on) == on {
        return;
    }
    SEEN.set(false);
    w.global::<Theme>().set_cinema(on);
    // cień okna bez ramki to 1 px ramki DWM, który na pełnym ekranie zostaje jasną kreską u góry
    #[cfg(windows)]
    {
        use i_slint_backend_winit::WinitWindowAccessor;
        use winit::platform::windows::WindowExtWindows;
        w.window().with_winit_window(|ww| ww.set_undecorated_shadow(!on));
    }
    w.window().set_fullscreen(on);
    if on {
        clock(w);
        wake(w);
    } else {
        REST.with(Timer::stop);
        CLOCK.with(Timer::stop);
        idle(w, false);
    }
    crate::lyricsview::restyle(w);
    crate::video::sync();
    tick(w);
}

fn idle(w: &AppWindow, on: bool) {
    use i_slint_backend_winit::WinitWindowAccessor;
    w.global::<Theme>().set_idle(on);
    w.window().with_winit_window(|ww| ww.set_cursor_visible(!on));
    #[cfg(windows)]
    strip::sync(w);
}

/// Po klatce okna: nowe piksele paska, opisu i zegara nad teledyskiem.
pub fn frame() {
    #[cfg(windows)]
    strip::frame();
}

/// Ruch myszy albo klawisz: pasek wraca i 3 s liczą się od nowa.
pub fn wake(w: &AppWindow) {
    if !on() {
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

/// Kursor w px logicznych okna.
pub fn moved(w: &AppWindow, y: f32) {
    CURSOR_Y.set(y);
    wake(w);
}

// pasek pod kursorem i otwarte menu muszą zostać na ekranie
fn rest(w: &AppWindow) {
    if !on() {
        return;
    }
    let h = w.window().size().to_logical(w.window().scale_factor()).height;
    if CURSOR_Y.get() >= h - w.get_player_h() || crate::menu::any_open() {
        return wake(w);
    }
    idle(w, true);
}

/// Okno wyszło z pełnego ekranu bez przycisku (skrót menedżera okien, zielony przycisk na Macu).
pub fn resized(w: &AppWindow) {
    if !on() {
        return;
    }
    if w.window().is_fullscreen() {
        SEEN.set(true);
    } else if SEEN.get() {
        set(w, false);
    }
}

/// Z zegara paska: tryb znika razem z odtwarzaczem, a blokada uśpienia idzie za odtwarzaniem.
pub fn tick(w: &AppWindow) {
    if on() && (w.global::<Nav>().get_tab() != "player" || !w.global::<Now>().get_has_track()) {
        set(w, false);
    }
    #[cfg(windows)]
    strip::sync(w);
    // schowane do zasobnika okno w trybie kinowym nie ma czego pokazywać na ekranie
    let want = crate::plugin_opts::flag("zenith_keep_awake", false) || (on() && crate::engine::visible());
    awake(want && w.global::<Now>().get_playing());
}

/// keepAwake: ekran nie gaśnie, gdy gra muzyka, a użytkownik o to prosi albo ogląda w trybie kinowym.
fn awake(want: bool) {
    let changed = AWAKE.replace(want) != want;
    #[cfg(windows)]
    if changed {
        // SAFETY: tylko flagi stanu wątku okna; samo ES_CONTINUOUS zdejmuje blokadę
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

/// CinemaClock: godzina odświeżana na początku każdej minuty.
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

/// Godzina bez sekund w zapisie systemu (12 albo 24 h).
#[cfg(windows)]
fn now_text() -> String {
    use windows::core::PCWSTR;
    use windows::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
    let mut buf = [0u16; 32];
    // SAFETY: bufor na stosie z podaną długością; null to bieżący czas i domyślny język użytkownika
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut buf)) };
    String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize])
}

// shortcut: zawsze 24 h, bez zapisu 12-godzinnego z ustawień systemu; dodać, gdy ktoś o to poprosi
#[cfg(not(windows))]
fn now_text() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let mins = (now + crate::ago::local_offset()).rem_euclid(86_400) / 60;
    format!("{}:{:02}", mins / 60, mins % 60)
}

// Warstwa teledysku leży nad oknem, więc pasek, opis i zegar wracają nad nią jako kopia pikseli okna.
// Czarne tło pod nimi dostaje alfę gradientu z cinema.css, a treść alfę ze swojej jasności.
#[cfg(windows)]
mod strip {
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{existing, shared, Node};
    use crate::ui::{AppWindow, Playing, Theme};
    use slint::ComponentHandle;
    use std::cell::RefCell;

    // 1 to menu, 2 toasty
    const IDS: [u32; 2] = [3, 4];

    struct Layers {
        owner: windows::Win32::Foundation::HWND,
        group: Node,
        // pasek z opisem i zegar: prostokąt okna w px, warstwa i jej rozmiar
        rects: [[usize; 4]; 2],
        nodes: [Option<(Node, usize, usize)>; 2],
        // gradient od y0 (0) przez 40% (0,6) do y1 (0,85), w px okna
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
        let bar = [0, ((top * k) as usize).min(ph), pw, ph];
        // .cinema-clock: prawa krawędź 5vw, góra 2,4vh, czcionka do 34 px; szerokość z zapasem na „12:45 PM”
        let fs = (vh * 0.026).clamp(18.0, 34.0);
        let right = ((vw * 0.95 + 4.0) * k) as usize;
        let clock = [right.saturating_sub((fs * 6.0 * k) as usize), 0, right.min(pw), ((vh * 0.024 + fs * 1.6) * k) as usize];
        (
            [bar, crate::layers::flip_rect(w.window(), clock)],
            ((top * k), (vh - w.get_player_h()) * k),
        )
    }

    pub fn sync(w: &AppWindow) {
        let live = super::on() && w.global::<Playing>().get_video_shown();
        let shown = live && !w.global::<Theme>().get_idle();
        let Some(owner) = crate::chrome::hwnd_of(w).filter(|_| live) else {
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
            // ukryty pasek nie potrzebuje kopii; wraca razem z ruchem myszy
            for (i, id) in IDS.iter().enumerate() {
                i_slint_backend_winit::mirror(*id, owner.0 as isize, shown.then_some(rects[i]));
            }
            x.rects = rects;
            if x.shown != shown {
                x.shown = shown;
                // .cinema.idle: 0,35 s jak pasek i opis w oknie pod spodem
                let (from, to) = if shown { (0.0, 1.0) } else { (1.0, 0.0) };
                let ease = Ease::Css(0.25, 1.0, 0.5, 1.0);
                x.group.fade(&comp.motion(&[Step { at: 0.0, secs: 0.35, from, to, ease }])?)?;
            }
            w.window().request_redraw();
            comp.commit()
        });
        if let Err(e) = res {
            zenith_player_lib::diag::warn(format!("[native] pasek nad teledyskiem: {e}"));
        }
    }

    /// Alfa piksela nad czarnym tłem: co najmniej gradient, a jasna treść kryje tyle, ile świeci.
    pub(super) fn lift(p: u32, floor: f32) -> u32 {
        let m = (p >> 16 & 0xff).max(p >> 8 & 0xff).max(p & 0xff);
        let a = m.max((floor * 255.0).round() as u32).min(255);
        a << 24 | (p & 0x00ff_ffff)
    }

    pub(super) fn gradient(y: f32, (y0, y1): (f32, f32)) -> f32 {
        let t = ((y - y0) / (y1 - y0).max(1.0)).clamp(0.0, 1.0);
        if t < 0.4 { 0.6 * t / 0.4 } else { 0.6 + 0.25 * (t - 0.4) / 0.6 }
    }

    pub fn frame() {
        L.with(|l| {
            let mut l = l.borrow_mut();
            let Some(x) = l.as_mut() else { return };
            let Ok(comp) = shared(x.owner) else { return };
            let mut changed = false;
            for (i, id) in IDS.iter().enumerate() {
                let y0 = x.rects[i][1];
                // `lift` daje ten sam wynik drugi raz, więc wiersze bez zmian mogą zostać w buforze lustra
                changed |= i_slint_backend_winit::mirror_with(*id, |px, rw, rh| {
                    for (n, p) in px.iter_mut().enumerate() {
                        let floor = if i == 0 { gradient((y0 + n / rw) as f32, x.grad) } else { 0.0 };
                        *p = lift(*p, floor);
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
                        zenith_player_lib::diag::warn(format!("[native] pasek nad teledyskiem: {e}"));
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
    use super::strip::{gradient, lift};

    #[test]
    fn controls_over_the_video_keep_the_cinema_gradient() {
        // linear-gradient(transparent, .6 w 40%, .85): góra przezroczysta, dół ciemny
        assert_eq!(gradient(0.0, (0.0, 100.0)), 0.0);
        assert!((gradient(40.0, (0.0, 100.0)) - 0.6).abs() < 1e-6);
        assert!((gradient(250.0, (0.0, 100.0)) - 0.85).abs() < 1e-6);
        // czarne tło bierze alfę gradientu, biały tekst kryje w pełni
        assert_eq!(lift(0xff00_0000, 0.6) >> 24, 153);
        assert_eq!(lift(0xffff_ffff, 0.0), 0xffff_ffff);
        // kolor nigdy nie przekracza alfy (premultiplied)
        let p = lift(0xff20_4080, 0.1);
        assert!(p >> 24 >= 0x80);
    }
}
