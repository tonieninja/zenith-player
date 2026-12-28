// Ramka okna bez systemowego paska: trafienia myszy zwraca Windows, więc przeciąganie, dwuklik, przyciąganie do
// krawędzi i menu Snap Layouts nad maksymalizacją działają jak w natywnych oknach.
use crate::ui::AppWindow;
use slint::ComponentHandle;
use std::cell::Cell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmEnableBlurBehindWindow, DwmSetWindowAttribute, DWMWA_CLOAK, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND,
};
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, DeleteObject, GetMonitorInfoW, MonitorFromRect, ScreenToClient, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, SHAppBarMessage, SetWindowSubclass, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX,
    APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Default)]
struct Areas {
    search_x: f32,
    search_w: f32,
    actions_x: f32,
    max_x: f32,
    // wysokość paska tytułu i wyszukiwarki oraz szerokość przycisków okna zależą od skórki
    bar_h: f32,
    search_h: f32,
    button_w: f32,
}

thread_local! {
    static AREAS: Cell<Areas> = Cell::default();
    static HOVER: Cell<bool> = const { Cell::new(false) };
    static PRESSED: Cell<bool> = const { Cell::new(false) };
    static ATTACHED: Cell<bool> = const { Cell::new(false) };
    static WINDOW: Cell<Option<slint::Weak<AppWindow>>> = const { Cell::new(None) };
}

pub fn hwnd_of(w: &AppWindow) -> Option<HWND> {
    hwnd(w.window())
}

pub fn hwnd(w: &slint::Window) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut core::ffi::c_void)),
        _ => None,
    }
}

fn read_areas(w: &AppWindow) {
    let t = w.global::<crate::ui::Theme>();
    AREAS.set(Areas {
        search_x: w.get_search_x(),
        search_w: w.get_search_w(),
        actions_x: w.get_actions_x(),
        max_x: w.get_max_x(),
        bar_h: t.get_head_h(),
        search_h: w.get_search_h(),
        button_w: t.get_winbtn_w(),
    });
}

/// Mica albo Acrylic za oknem (zenith_glass) i jasny lub ciemny materiał jak motyw, tak jak windows.rs silnika.
fn backdrop(h: HWND) {
    let dark = u32::from(!crate::appearance::is_light());
    // SAFETY: h to żywe okno tego wątku, wartości to u32 o rozmiarze 4
    unsafe {
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            4,
        );
    }
    let Some(kind) = zenith_player_lib::window_glass() else {
        // DWMSBT_NONE: szkło wyłączone w ustawieniach, okno znów nieprzezroczyste
        let none = 1u32;
        // SAFETY: jak wyżej
        unsafe {
            let _ =
                DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, (&raw const none).cast(), 4);
        }
        i_slint_backend_winit::translucent(false);
        return;
    };
    // SAFETY: jak wyżej; region usuwamy po wywołaniu, DWM trzyma własną kopię
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, (&raw const kind).cast(), 4);
        // pusty obszar rozmycia: od tej chwili DWM bierze alfę pikseli okna, a materiał prześwituje
        let region = CreateRectRgn(0, 0, -1, -1);
        let blur = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: true.into(),
            hRgnBlur: region,
            fTransitionOnMaximized: false.into(),
        };
        let _ = DwmEnableBlurBehindWindow(h, &blur);
        let _ = DeleteObject(region.into());
    }
    i_slint_backend_winit::translucent(true);
}

/// Zmiana szkła lub motywu w ustawieniach: materiał i ciemny pasek tytułu DWM od razu, bez restartu.
pub fn refresh(w: &AppWindow) {
    if let Some(h) = hwnd_of(w) {
        backdrop(h);
    }
}

/// Po `show()`: okno winit już istnieje.
pub fn install(w: &AppWindow) {
    let weak = w.as_weak();
    w.on_chrome_moved({
        let weak = weak.clone();
        move || {
            if let Some(w) = weak.upgrade() {
                read_areas(&w);
            }
        }
    });
    read_areas(w);
    WINDOW.set(Some(weak.clone()));
    attach(weak, 0);
}

/// Po każdym pokazaniu okna: start schowany w zasobniku nie ma jeszcze okna winit.
pub fn ensure(w: &AppWindow) {
    if !ATTACHED.get() {
        attach(w.as_weak(), 0);
    }
}

/// Przed pokazaniem schowanego okna: DWM odsłoni je z pierwszą klatką, bo pełny ekran bez niej jest 25 ms czarny.
pub fn wait_for_frame(w: &AppWindow) {
    let Some(h) = hwnd_of(w) else { return };
    let cloak = move |on: i32| {
        // SAFETY: tylko atrybut własnego okna; uchwyt już zamkniętego Windows odrzuca
        let _ = unsafe { DwmSetWindowAttribute(h, DWMWA_CLOAK, (&raw const on).cast(), 4) };
    };
    cloak(1);
    i_slint_backend_winit::after_frame(h.0 as isize, move || cloak(0));
    // bez klatki okno nie może zostać niewidoczne
    slint::Timer::single_shot(std::time::Duration::from_millis(300), move || cloak(0));
}

/// Okno winit powstaje dopiero w pętli zdarzeń, więc podklasę zakładamy, gdy ma już uchwyt.
fn attach(weak: slint::Weak<AppWindow>, tries: u32) {
    let Some(w) = weak.upgrade() else { return };
    if ATTACHED.get() {
        return;
    }
    let Some(h) = hwnd_of(&w).filter(|h| !h.is_invalid()) else {
        if tries < 100 {
            slint::Timer::single_shot(std::time::Duration::from_millis(10), move || {
                attach(weak, tries + 1)
            });
        }
        return;
    };
    use i_slint_backend_winit::WinitWindowAccessor;
    w.window().with_winit_window(|ww| {
        use winit::platform::windows::WindowExtWindows;
        // cień i obramowanie DWM mimo okna bez dekoracji
        ww.set_undecorated_shadow(true);
    });
    let round: u32 = 2; // DWMWCP_ROUND
    backdrop(h);
    // SAFETY: h to żywe okno tego wątku; procedura podklasy żyje do końca procesu
    unsafe {
        let _ = DwmSetWindowAttribute(
            h,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const round).cast(),
            4,
        );
        let _ = SetWindowSubclass(h, Some(proc), 1, 0);
        ATTACHED.set(true);
        // zmaksymalizowane przy starcie policzyło ramkę bez tej procedury
        if IsZoomed(h).as_bool() {
            let same = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, same);
        }
    }
    crate::dropped::target::install(h);
    w.set_is_max(w.window().is_maximized());
    // obrazy z Rusta powstały dla skali 1, a ekran poznaje się dopiero tu; bez tego warunku okładki szły dwa razy
    if w.window().scale_factor() != 1.0 {
        crate::rescale(&w);
    }
    // okno pokazane przed założeniem podklasy nie dostanie już WM_SHOWWINDOW
    // SAFETY: h to żywe okno tego wątku
    unsafe {
        crate::engine::set_visible(IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool());
        crate::engine::set_focused(
            windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() == h,
        );
    }
}

fn later(f: impl FnOnce(&AppWindow) + Send + 'static) {
    let weak = WINDOW.take();
    if let Some(weak) = weak.clone() {
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(w) = weak.upgrade() {
                f(&w);
            }
        });
    }
    WINDOW.set(weak);
}

fn set_hover(on: bool) {
    if HOVER.replace(on) != on {
        later(move |w| w.set_max_hover(on));
    }
}

/// Kod trafienia dla punktu w px fizycznych obszaru klienta.
fn hit(
    [x, y]: [f32; 2],
    [width, height]: [f32; 2],
    scale: f32,
    frame: f32,
    zoomed: bool,
    a: Areas,
) -> u32 {
    if !zoomed {
        let (l, r) = (x < frame, x >= width - frame);
        let (t, b) = (y < frame, y >= height - frame);
        match (t, b, l, r) {
            (true, _, true, _) => return HTTOPLEFT,
            (true, _, _, true) => return HTTOPRIGHT,
            (_, true, true, _) => return HTBOTTOMLEFT,
            (_, true, _, true) => return HTBOTTOMRIGHT,
            (true, ..) => return HTTOP,
            (_, true, ..) => return HTBOTTOM,
            (_, _, true, _) => return HTLEFT,
            (_, _, _, true) => return HTRIGHT,
            _ => {}
        }
    }
    let x = if i_slint_core::mirrored() { width - 1.0 - x } else { x };
    let (lx, ly) = (x / scale, y / scale);
    if ly >= a.bar_h {
        return HTCLIENT;
    }
    if lx >= a.max_x && lx < a.max_x + a.button_w {
        return HTMAXBUTTON;
    }
    // wyszukiwarka stoi na środku paska; nad nią i pod nią da się przeciągać okno
    let search_y = ((a.bar_h - a.search_h) / 2.0, (a.bar_h + a.search_h) / 2.0);
    let in_search =
        lx >= a.search_x && lx < a.search_x + a.search_w && ly >= search_y.0 && ly < search_y.1;
    if lx >= a.actions_x || in_search {
        return HTCLIENT;
    }
    HTCAPTION
}

/// Krawędzie ekranu z tym prostokątem (lewa, górna, prawa, dolna), za którymi czeka ukryty pasek zadań.
fn hidden_bars(r: &RECT) -> [bool; 4] {
    let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: struktury z wypełnionym rozmiarem żyją do końca wywołań
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), &mut m);
        [ABE_LEFT, ABE_TOP, ABE_RIGHT, ABE_BOTTOM].map(|edge| {
            let mut bar = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                uEdge: edge,
                rc: m.rcMonitor,
                ..Default::default()
            };
            SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) != 0
        })
    }
}

/// Ukryty pasek wysuwa się tylko tam, gdzie okno nie dochodzi do krawędzi, a obszar roboczy go nie odlicza.
fn make_room(r: &mut RECT, bars: [bool; 4]) {
    let [left, top, right, bottom] = bars.map(|b| 2 * i32::from(b));
    *r = RECT { left: r.left + left, top: r.top + top, right: r.right - right, bottom: r.bottom - bottom };
}

unsafe extern "system" fn proc(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        // SAFETY: przy niezerowym wp system podaje tu NCCALCSIZE_PARAMS, a winit wpisał w nie już obszar okna
        WM_NCCALCSIZE if wp.0 != 0 && !crate::cinema::on() && unsafe { IsZoomed(h) }.as_bool() => unsafe {
            let done = DefSubclassProc(h, msg, wp, lp);
            let r = &mut (*(lp.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
            make_room(r, hidden_bars(r));
            done
        },
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: (lp.0 & 0xffff) as i16 as i32,
                y: ((lp.0 >> 16) & 0xffff) as i16 as i32,
            };
            let mut rc = RECT::default();
            // SAFETY: h to okno, dla którego system woła tę procedurę
            unsafe {
                let _ = ScreenToClient(h, &mut pt);
                let _ = GetClientRect(h, &mut rc);
                let dpi = GetDpiForWindow(h);
                let frame = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                    + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                let code = hit(
                    [pt.x as f32, pt.y as f32],
                    [rc.right as f32, rc.bottom as f32],
                    // obszary są w px okna, a te rosną też z powiększeniem interfejsu
                    dpi as f32 / 96.0 * i_slint_backend_winit::zoom(),
                    frame as f32,
                    IsZoomed(h).as_bool(),
                    AREAS.get(),
                );
                LRESULT(code as isize)
            }
        }
        WM_NCMOUSEMOVE => {
            let on = wp.0 == HTMAXBUTTON as usize;
            set_hover(on);
            if on {
                let mut t = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: h,
                    dwHoverTime: 0,
                };
                // SAFETY: struktura wypełniona dla żywego okna
                let _ = unsafe { TrackMouseEvent(&mut t) };
            }
            // SAFETY: dalej łańcuch podklas i procedura winit
            unsafe { DefSubclassProc(h, msg, wp, lp) }
        }
        WM_NCMOUSELEAVE => {
            set_hover(false);
            PRESSED.set(false);
            // SAFETY: jak wyżej
            unsafe { DefSubclassProc(h, msg, wp, lp) }
        }
        // bez DefWindowProc, które rysowałoby stary przycisk i weszło w modalną pętlę
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wp.0 == HTMAXBUTTON as usize => {
            PRESSED.set(true);
            LRESULT(0)
        }
        WM_NCLBUTTONUP if wp.0 == HTMAXBUTTON as usize => {
            if PRESSED.replace(false) {
                later(|w| w.invoke_toggle_maximize());
            }
            LRESULT(0)
        }
        // wylogowanie albo wyłączenie systemu: proces zginie bez zamknięcia okna, więc pozycja idzie na dysk teraz
        WM_ENDSESSION if wp.0 != 0 => {
            zenith_player_lib::stop_engine();
            LRESULT(0)
        }
        WM_SIZE => {
            let max = wp.0 == SIZE_MAXIMIZED as usize;
            let min = wp.0 == SIZE_MINIMIZED as usize;
            if !min {
                later(move |w| w.set_is_max(max));
            }
            // silnik pyta o to przed powiadomieniem i przy pilocie; zminimalizowane okno jest niewidoczne
            crate::engine::set_visible(!min);
            // SAFETY: jak wyżej
            unsafe { DefSubclassProc(h, msg, wp, lp) }
        }
        // samo puszczenie Alt (bez litery) po podglądzie refrenu; Alt+Spacja i F10 działają jak zawsze
        WM_SYSCOMMAND if wp.0 & 0xfff0 == SC_KEYMENU as usize && lp.0 == 0 && crate::preview::swallow_menu() => {
            LRESULT(0)
        }
        WM_DPICHANGED => {
            later(crate::rescale);
            // SAFETY: jak wyżej
            unsafe { DefSubclassProc(h, msg, wp, lp) }
        }
        WM_SHOWWINDOW => {
            crate::engine::set_visible(wp.0 != 0);
            // SAFETY: jak wyżej
            unsafe { DefSubclassProc(h, msg, wp, lp) }
        }
        WM_ACTIVATE => {
            crate::engine::set_focused((wp.0 & 0xffff) as u32 != WA_INACTIVE);
            // SAFETY: jak wyżej
            unsafe { DefSubclassProc(h, msg, wp, lp) }
        }
        // SAFETY: jak wyżej
        _ => unsafe { DefSubclassProc(h, msg, wp, lp) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Areas = Areas {
        search_x: 320.0,
        search_w: 520.0,
        actions_x: 980.0,
        max_x: 1188.0,
        bar_h: 52.0,
        search_h: 39.0,
        button_w: 46.0,
    };

    fn at(x: f32, y: f32, zoomed: bool) -> u32 {
        hit(
            [x * 1.5, y * 1.5],
            [1280.0 * 1.5, 800.0 * 1.5],
            1.5,
            12.0,
            zoomed,
            A,
        )
    }

    #[test]
    fn a_hidden_taskbar_keeps_two_pixels_of_its_edge() {
        let mut r = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        make_room(&mut r, [false; 4]);
        assert_eq!((r.right, r.bottom), (1920, 1080));
        make_room(&mut r, [false, false, false, true]);
        assert_eq!((r.left, r.top, r.right, r.bottom), (0, 0, 1920, 1078));
        make_room(&mut r, [true, true, true, false]);
        assert_eq!((r.left, r.top, r.right, r.bottom), (2, 2, 1918, 1078));
    }

    #[test]
    fn title_bar_areas() {
        assert_eq!(at(200.0, 26.0, false), HTCAPTION);
        assert_eq!(at(400.0, 26.0, false), HTCLIENT);
        assert_eq!(at(400.0, 47.0, false), HTCAPTION, "pod wyszukiwarką");
        assert_eq!(at(1000.0, 26.0, false), HTCLIENT);
        assert_eq!(at(1200.0, 26.0, false), HTMAXBUTTON);
        assert_eq!(at(1250.0, 26.0, false), HTCLIENT);
        assert_eq!(at(200.0, 60.0, false), HTCLIENT);
    }

    #[test]
    fn edges_resize_only_when_not_maximized() {
        assert_eq!(at(1.0, 1.0, false), HTTOPLEFT);
        assert_eq!(at(1279.0, 400.0, false), HTRIGHT);
        assert_eq!(at(600.0, 799.0, false), HTBOTTOM);
        assert_eq!(at(1.0, 400.0, true), HTCLIENT);
        assert_eq!(at(1200.0, 2.0, true), HTMAXBUTTON);
    }
}
