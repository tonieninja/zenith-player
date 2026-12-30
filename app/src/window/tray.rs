use crate::ui::{AppWindow, Tray};
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};
use std::time::Duration;
use zenith_player_lib as zp;

thread_local! {
    static TRAY: RefCell<Option<(Tray, slint::Timer)>> = const { RefCell::new(None) };
    static ICONS: RefCell<[slint::Image; 2]> = RefCell::default();
    static PAUSED: Cell<bool> = const { Cell::new(false) };
}

#[cfg(windows)]
pub fn reachable() -> bool {
    use windows::core::w;
    use windows::Win32::Foundation::{E_ACCESSDENIED, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, RegisterWindowMessageW};
    // SAFETY: literały zakończone zerem
    let sent = unsafe {
        let Ok(bar) = FindWindowW(w!("Shell_TrayWnd"), None) else { return true };
        PostMessageW(Some(bar), RegisterWindowMessageW(w!("ZenithPing")), WPARAM(0), LPARAM(0))
    };
    !sent.is_err_and(|e| e.code() == E_ACCESSDENIED)
}

#[cfg(not(windows))]
pub fn reachable() -> bool {
    true
}

pub fn ready() -> bool {
    TRAY.with(|t| t.borrow().is_some())
}

#[cfg(target_os = "macos")]
pub fn set_shown(on: bool) {
    TRAY.with(|t| {
        if let Some((tray, _)) = t.borrow().as_ref() {
            tray.set_shown(on);
        }
    });
}

pub fn texts_changed() {
    TRAY.with(|t| {
        if let Some((tray, _)) = t.borrow().as_ref() {
            label(tray);
        }
    });
}

pub fn set_icons(icons: [slint::Image; 2]) {
    ICONS.replace(icons);
    TRAY.with(|t| {
        if let Some((tray, _)) = t.borrow().as_ref() {
            show_icon(tray);
        }
    });
}

fn show_icon(tray: &Tray) {
    tray.set_own_icon(ICONS.with(|i| i.borrow()[usize::from(PAUSED.get())].clone()));
}

fn menu_text(s: &str) -> slint::SharedString {
    if cfg!(windows) {
        s.replace('&', "&&").into()
    } else {
        s.into()
    }
}

fn label(tray: &Tray) {
    let t = zp::i18n::current();
    tray.set_play_label(t.get("trayPlayPause").into());
    tray.set_prev_label(t.get("trayPrev").into());
    tray.set_next_label(t.get("trayNext").into());
    tray.set_like_label(t.get("trayLike").into());
    tray.set_private_label(t.get("privateSession").into());
    tray.set_show_label(t.get("trayShow").into());
    tray.set_quit_label(t.get("trayQuit").into());
}

fn refresh(tray: &Tray) {
    let status = zp::tray_status();
    let now = menu_text(&status[0]);
    if tray.get_now_line() != now {
        tray.set_now_line(now);
    }
    let paused = !status[0].is_empty() && zp::native_audio::headless::shown_snapshot().paused;
    if PAUSED.replace(paused) != paused {
        show_icon(tray);
    }
    let sleep = menu_text(&status[1]);
    if tray.get_sleep_line() != sleep {
        tray.set_sleep_line(sleep);
    }
    let tip: slint::SharedString = zp::tray_tooltip(&status).into();
    if tray.get_tip() != tip {
        tray.set_tip(tip);
    }
    let private = zp::native_audio::is_private();
    if tray.get_private_on() != private {
        tray.set_private_on(private);
    }
}

pub fn first_shown(w: &AppWindow) {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        crate::window::secondary_windows::ready(w, |w| {
            crate::appearance::after_show(w);
            crate::window::placement::after_show(w);
        });
    });
}

pub fn bring_up(w: &AppWindow) {
    crate::window::shell::unpark();
    #[cfg(windows)]
    if crate::player::cinema_mode::on() && !w.window().is_visible() {
        crate::window::native_frame::wait_for_frame(w);
    }
    let _ = w.show();
    crate::engine::set_visible(true);
    w.window().set_minimized(false);
    first_shown(w);
    #[cfg(windows)]
    crate::window::native_frame::ensure(w);
    use i_slint_backend_winit::WinitWindowAccessor;
    w.window().with_winit_window(|ww| ww.focus_window());
}

pub fn put_away(w: &AppWindow) {
    let _ = w.hide();
    crate::engine::set_visible(false);
}

pub fn toggle(w: &AppWindow) {
    if !zp::host::main_focused() || !crate::engine::visible() {
        return bring_up(w);
    }
    if ready() && reachable() {
        crate::window::placement::save(w);
        put_away(w);
    } else {
        w.window().set_minimized(true);
    }
}

pub fn install(window: &AppWindow, quit: impl Fn() + 'static) -> bool {
    #[cfg(target_os = "linux")]
    if !zp::sni_host_present() {
        return false;
    }
    let tray = match Tray::new() {
        Ok(t) => t,
        Err(e) => {
            zp::diag::warn(format!("[zenith] tray unavailable: {e}"));
            return false;
        }
    };
    if cfg!(target_os = "macos") {
        tray.set_name("".into());
    }
    label(&tray);
    ICONS.replace(crate::appearance::app_icon::tray());
    show_icon(&tray);
    refresh(&tray);
    let weak = window.as_weak();
    let tray_weak = tray.as_weak();
    tray.on_action(move |a| match a.as_str() {
        "click" => crate::window::popup_window::tray_click(),
        "show" => {
            if let Some(w) = weak.upgrade() {
                bring_up(&w);
            }
        }
        "quit" => quit(),
        "private" => {
            if let Some(t) = tray_weak.upgrade() {
                crate::window::top_bar::set_private(t.get_private_on());
            }
        }
        other => zp::tray_action(other),
    });
    let timer = slint::Timer::default();
    let tray_weak = tray.as_weak();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_secs(2),
        move || {
            if let Some(t) = tray_weak.upgrade() {
                refresh(&t);
            }
        },
    );
    TRAY.with(|t| *t.borrow_mut() = Some((tray, timer)));
    true
}
