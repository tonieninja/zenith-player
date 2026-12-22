//! Miejsce okna głównego: pierwsze otwarcie na środku ekranu, następne tam, gdzie okno zostało.
use crate::ui::AppWindow;
use slint::{ComponentHandle, PhysicalPosition, PhysicalSize};
use std::cell::Cell;
use zenith_player_lib::prefs;

const KEY: &str = "zenith_window";
// preferred-width i preferred-height z app.slint
const SIZE: (u32, u32) = (1280, 800);

/// Rozmiar sprzed zmaksymalizowania, żeby przywrócenie okna miało do czego wrócić.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    max: bool,
}

thread_local! {
    static LAST: Cell<Option<Place>> = const { Cell::new(None) };
    static SAVED: Cell<Option<Place>> = const { Cell::new(None) };
}

impl Place {
    fn parse(v: &str) -> Option<Place> {
        let mut n = v.split(',').map(|p| p.trim().parse::<i32>().ok());
        let mut next = || n.next().flatten();
        let (x, y, w, h, max) = (next()?, next()?, next()?, next()?, next()? == 1);
        // zerowy albo ujemny rozmiar z uszkodzonego zapisu schowałby okno na dobre
        (w >= 200 && h >= 200).then_some(Place { x, y, w: w as u32, h: h as u32, max })
    }

    fn text(self) -> String {
        format!("{},{},{},{},{}", self.x, self.y, self.w, self.h, u8::from(self.max))
    }
}

// stałe 1280x800 na 1440p czy 4K przy skali 2 to okienko na pół ekranu, w którym treść się nie mieści
fn first_size((w, h): (u32, u32), (aw, ah): (u32, u32)) -> (u32, u32) {
    let fit = |cur: u32, area: u32| (area / 5 * 4).max(cur).min(area);
    if aw == 0 || ah == 0 {
        return (w, h);
    }
    (fit(w, aw), fit(h, ah))
}

/// Środek obszaru roboczego `(x, y, szerokość, wysokość)` przy skali ekranu.
fn centered((x, y, aw, ah): (i32, i32, u32, u32), scale: f64) -> Place {
    let px = |v: u32| (f64::from(v) * scale) as u32;
    let (w, h) = first_size((px(SIZE.0), px(SIZE.1)), (aw, ah));
    Place {
        x: x + (aw.saturating_sub(w) / 2) as i32,
        y: y + (ah.saturating_sub(h) / 2) as i32,
        w,
        h,
        max: false,
    }
}

// rozmiar musi być znany przed show(), inaczej okno mignie w domyślnym i przeskoczy
#[cfg(windows)]
fn primary() -> Option<Place> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };
    let mut r = RECT::default();
    // SAFETY: SPI_GETWORKAREA zapisuje jeden RECT, a wskaźnik żyje przez całe wywołanie
    let dpi = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut r as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
        GetDpiForSystem()
    };
    let area = (r.left, r.top, (r.right - r.left) as u32, (r.bottom - r.top) as u32);
    Some(centered(area, f64::from(dpi) / 96.0))
}

#[cfg(not(windows))]
fn primary() -> Option<Place> {
    None
}

// ZENITH_SIZE ustawia rozmiar do zrzutów, a pomiar nie może zależeć od poprzedniego uruchomienia
fn off() -> bool {
    std::env::var_os("ZENITH_SIZE").is_some()
}

fn put(w: &AppWindow, p: Place) {
    w.window().set_size(PhysicalSize::new(p.w, p.h));
    w.window().set_position(PhysicalPosition::new(p.x, p.y));
}

/// Przed pierwszym show().
pub fn restore(w: &AppWindow) {
    if off() {
        return;
    }
    let saved = prefs::value(KEY).and_then(|v| Place::parse(&v));
    SAVED.set(saved);
    LAST.set(saved);
    if let Some(p) = saved.or_else(primary) {
        put(w, p);
        w.window().set_maximized(p.max);
    }
}

/// Po pierwszym show(): okno zapisane na odłączonym monitorze wraca na środek obecnego.
pub fn after_show(w: &AppWindow) {
    use i_slint_backend_winit::WinitWindowAccessor;
    if off() {
        return;
    }
    let fresh = SAVED.get().is_none();
    let to = w.window().with_winit_window(|ww| {
        if ww.is_maximized() || (cfg!(windows) || !fresh) && crate::mini::on_screen(ww) {
            return None;
        }
        let m = ww.current_monitor().or_else(|| ww.primary_monitor())?;
        let (p, s) = (m.position(), m.size());
        Some(centered((p.x, p.y, s.width, s.height), m.scale_factor()))
    });
    if let Some(Some(p)) = to {
        put(w, p);
    }
}

// zminimalizowane okno Windows trzyma na -32000, a przed pierwszym pokazaniem nie ma pozycji
fn shown(w: &AppWindow) -> bool {
    !off() && crate::engine::visible() && w.window().is_visible() && !w.window().is_minimized()
}

/// Z zegara odtwarzacza; zapis dopiero, gdy okno stoi w miejscu od poprzedniego razu.
pub fn tick(w: &AppWindow) {
    if shown(w) {
        note(w, false);
    }
}

/// Przed zamknięciem, bez czekania na następny takt.
pub fn save(w: &AppWindow) {
    if shown(w) {
        note(w, true);
    }
}

fn note(w: &AppWindow, now: bool) {
    let win = w.window();
    let last = LAST.get();
    let p = if win.is_maximized() || win.is_fullscreen() {
        let Some(p) = last.or_else(primary) else { return };
        Place { max: win.is_maximized(), ..p }
    } else {
        let (p, s) = (win.position(), win.size());
        Place { x: p.x, y: p.y, w: s.width, h: s.height, max: false }
    };
    LAST.set(Some(p));
    if (now || last == Some(p)) && SAVED.get() != Some(p) {
        SAVED.set(Some(p));
        prefs::put(KEY, &p.text());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_open_takes_most_of_a_big_screen_and_fits_a_small_one() {
        assert_eq!(first_size((2560, 1600), (3840, 2080)), (3072, 1664));
        assert_eq!(first_size((1280, 800), (1920, 1040)), (1536, 832));
        assert_eq!(first_size((1280, 800), (1366, 728)), (1280, 728));
        assert_eq!(first_size((1280, 800), (0, 0)), (1280, 800));
        let p = centered((1920, 40, 1920, 1040), 1.0);
        assert_eq!((p.x, p.y, p.w, p.h), (1920 + 192, 40 + 104, 1536, 832));
    }

    #[test]
    fn a_saved_place_survives_and_a_broken_one_is_ignored() {
        let p = Place { x: -1900, y: 12, w: 1536, h: 832, max: true };
        assert_eq!(Place::parse(&p.text()), Some(p));
        for bad in ["", "1,2,3", "0,0,0,0,0", "1,2,-5,800,0", "a,b,c,d,e"] {
            assert_eq!(Place::parse(bad), None, "{bad}");
        }
    }
}
