//! Zenith: usługa tekstowa Windows (MSCTF.dll) pyta każde okno z fokusem o obiekt MSAA, w jego własnym wątku.
//! Taka sonda włączała AccessKit na stałe, a drzewo dostępności przebudowywało się potem przy każdej zmianie w oknie.

use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, InSendMessage, SetWindowLongPtrW, SystemParametersInfoW, GWLP_WNDPROC,
    OBJID_CLIENT, SPI_GETSCREENREADER, WM_GETOBJECT, WNDPROC,
};

// procedura AccessKit, ta sama w każdym oknie; gdy AccessKit ją zdejmuje, znika i nasza
static NEXT: AtomicIsize = AtomicIsize::new(0);

/// Zatrzymuje sondę przed AccessKit, który założył już swoją procedurę na `hwnd` tego wątku.
pub fn skip(hwnd: HWND) {
    // SAFETY: `proc` ma podpis WNDPROC, a komunikaty przyjdą dopiero po powrocie do pętli zdarzeń
    // `as _`: na 32-bitowym Windowsie to samo wywołanie bierze i oddaje i32
    let next = unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc as *const () as _) };
    NEXT.store(next as _, Ordering::Relaxed);
}

fn screen_reader() -> bool {
    let mut on = windows::core::BOOL::default();
    // SAFETY: SPI_GETSCREENREADER zapisuje jeden BOOL
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETSCREENREADER,
            0,
            Some((&raw mut on).cast()),
            Default::default(),
        )
    };
    read.is_ok() && on.as_bool()
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: bez warunków; czytniki pytają z innego procesu albo zgłaszają się w systemie
    let own = msg == WM_GETOBJECT
        && lp.0 as i32 == OBJID_CLIENT.0
        && !unsafe { InSendMessage() }.as_bool();
    if own && !screen_reader() {
        // zero: pytający dostaje zwykły obiekt okna od systemu
        return LRESULT(0);
    }
    // SAFETY: NEXT to procedura okna oddana przez SetWindowLongPtrW
    unsafe {
        let next = std::mem::transmute::<isize, WNDPROC>(NEXT.load(Ordering::Relaxed));
        CallWindowProcW(next, hwnd, msg, wp, lp)
    }
}
