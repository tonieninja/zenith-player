// Zasobnik; akcje idą do silnika przez tray_action.
use crate::ui::{AppWindow, Tray};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::time::Duration;
use zenith_player_lib as zp;

thread_local! {
    static TRAY: RefCell<Option<(Tray, slint::Timer)>> = const { RefCell::new(None) };
}

/// Pasek zadań uruchomiony jako administrator odrzuca ikonę zwykłego programu, więc schowane okno nie miałoby jak wrócić.
#[cfg(windows)]
pub fn reachable() -> bool {
    use windows::core::w;
    use windows::Win32::Foundation::{E_ACCESSDENIED, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, RegisterWindowMessageW};
    // SAFETY: literały zakończone zerem; pusty komunikat o własnej nazwie nie znaczy dla paska nic
    let sent = unsafe {
        // bez paska (restart Eksploratora) ikona wróci razem z nim
        let Ok(bar) = FindWindowW(w!("Shell_TrayWnd"), None) else { return true };
        PostMessageW(Some(bar), RegisterWindowMessageW(w!("ZenithPing")), WPARAM(0), LPARAM(0))
    };
    !sent.is_err_and(|e| e.code() == E_ACCESSDENIED)
}

#[cfg(not(windows))]
pub fn reachable() -> bool {
    true
}

/// Jest dokąd schować okno (tray_available).
pub fn ready() -> bool {
    TRAY.with(|t| t.borrow().is_some())
}

pub fn texts_changed() {
    TRAY.with(|t| {
        if let Some((tray, _)) = t.borrow().as_ref() {
            label(tray);
        }
    });
}

/// Własna ikona z ustawień albo pusty obraz, czyli logo Zenitha.
pub fn set_icon(img: slint::Image) {
    TRAY.with(|t| {
        if let Some((tray, _)) = t.borrow().as_ref() {
            tray.set_own_icon(img);
        }
    });
}

/// Pojedynczy „&” w menu Windows to skrót klawiszowy i znika z tytułu.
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

/// Raz po pierwszym pokazaniu, także wtedy, gdy start z systemem schował okno do zasobnika.
pub fn first_shown(w: &AppWindow) {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        crate::aside::ready(w, |w| {
            crate::appearance::after_show(w);
            crate::place::after_show(w);
        });
    });
}

/// Okno z zasobnika: przywrócone, widoczne i na wierzchu.
pub fn bring_up(w: &AppWindow) {
    crate::shell::unpark();
    #[cfg(windows)]
    if crate::cinema::on() && !w.window().is_visible() {
        crate::chrome::wait_for_frame(w);
    }
    let _ = w.show();
    crate::engine::set_visible(true);
    w.window().set_minimized(false);
    first_shown(w);
    #[cfg(windows)]
    crate::chrome::ensure(w);
    use i_slint_backend_winit::WinitWindowAccessor;
    w.window().with_winit_window(|ww| ww.focus_window());
}

/// `quit` kończy aplikację; bez zasobnika w systemie (np. GNOME bez rozszerzenia) zwraca false.
pub fn install(window: &AppWindow, quit: impl Fn() + 'static) -> bool {
    // zwykły GNOME nie ma zasobnika, a zamknięcie schowałoby okno w nicość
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
    label(&tray);
    refresh(&tray);
    if let Some(icon) = crate::app_icon::custom(Some(32)) {
        tray.set_own_icon(icon);
    }
    let weak = window.as_weak();
    let tray_weak = tray.as_weak();
    tray.on_action(move |a| match a.as_str() {
        "click" => crate::quick::tray_click(),
        "show" => {
            if let Some(w) = weak.upgrade() {
                bring_up(&w);
            }
        }
        "quit" => quit(),
        "private" => {
            if let Some(t) = tray_weak.upgrade() {
                crate::topbar::set_private(t.get_private_on());
            }
        }
        other => zp::tray_action(other),
    });
    let timer = slint::Timer::default();
    let tray_weak = tray.as_weak();
    // tytuł utworu i odliczanie wyłącznika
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
