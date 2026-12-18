#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use slint::ComponentHandle;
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
    g.set_accent_1(t.accent_1.to_slint());
    g.set_accent_2(t.accent_2.to_slint());
    g.set_accent_fill(t.accent_fill.to_slint());
    g.set_on_accent(t.on_accent.to_slint());
}

/// ZENITH_SHOT=plik.png [ZENITH_SIZE=1280x800]: zrzut okna po pierwszych klatkach i wyjście, do porównań ze wzorcem.
fn shot_on_start(window: &AppWindow) {
    let Ok(path) = std::env::var("ZENITH_SHOT") else {
        return;
    };
    if let Some((w, h)) = std::env::var("ZENITH_SIZE").ok().and_then(|s| {
        let (a, b) = s.split_once('x')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    }) {
        window.window().set_size(slint::PhysicalSize::new(w, h));
    }
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(1500), move || {
        let Some(w) = weak.upgrade() else { return };
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = w.window().window_handle().window_handle() {
                if let RawWindowHandle::Win32(h) = h.as_raw() {
                    let hwnd =
                        windows::Win32::Foundation::HWND(h.hwnd.get() as *mut core::ffi::c_void);
                    if let Err(e) = zenith::shot::window(hwnd, &path) {
                        eprintln!("zrzut: {e}");
                    }
                }
            }
        }
        let _ = w.hide();
        let _ = slint::quit_event_loop();
    });
}

fn main() -> Result<(), slint::PlatformError> {
    let window = AppWindow::new()?;
    apply(&window, &Tokens::dark(None));
    shot_on_start(&window);
    window.run()
}
