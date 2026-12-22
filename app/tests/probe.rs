//! Sonda MSAA z wątku okna nie może włączyć drzewa dostępności, a pytania czytników mają dojść do AccessKit.
#![cfg(windows)]
// skrzynka z łatkami nie ma własnych testów, bo jej zależności testowe są wycięte
#[path = "../vendor/i-slint-backend-winit/probe.rs"]
mod probe;

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

const UIA_ROOT: isize = -25;

/// Procedura w miejscu AccessKit: 7 na każde pytanie o obiekt.
unsafe extern "system" fn answers(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_GETOBJECT {
        return LRESULT(7);
    }
    // SAFETY: argumenty wprost od systemu
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

#[test]
fn only_a_probe_from_the_window_thread_is_skipped() {
    // SAFETY: okno tylko na komunikaty, utworzone i zniszczone w tym wątku
    unsafe {
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("Static"),
            None,
            WS_POPUP,
            0,
            0,
            1,
            1,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
        .unwrap();
        SetWindowLongPtrW(h, GWLP_WNDPROC, answers as *const () as isize);
        let ask = |id: isize| SendMessageW(h, WM_GETOBJECT, Some(WPARAM(0)), Some(LPARAM(id))).0;
        assert_eq!(ask(OBJID_CLIENT.0 as isize), 7);
        probe::skip(h);
        assert_eq!(ask(UIA_ROOT), 7);
        let mut reader = windows::core::BOOL::default();
        SystemParametersInfoW(
            SPI_GETSCREENREADER,
            0,
            Some((&raw mut reader).cast()),
            Default::default(),
        )
        .unwrap();
        assert_eq!(
            ask(OBJID_CLIENT.0 as isize),
            if reader.as_bool() { 7 } else { 0 }
        );

        // czytnik ekranu pyta z innego procesu, więc komunikat przychodzi spoza wątku okna
        let at = h.0 as isize;
        let other = std::thread::spawn(move || {
            SendMessageW(
                HWND(at as _),
                WM_GETOBJECT,
                Some(WPARAM(0)),
                Some(LPARAM(OBJID_CLIENT.0 as isize)),
            )
            .0
        });
        let mut msg = MSG::default();
        while !other.is_finished() {
            let _ = PeekMessageW(&mut msg, Some(h), 0, 0, PM_REMOVE);
        }
        assert_eq!(other.join().unwrap(), 7);
        DestroyWindow(h).unwrap();
    }
}
