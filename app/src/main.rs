#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use slint::ComponentHandle;
use zenith::engine;
use zenith::ui::AppWindow;

#[cfg(windows)]
fn hwnd(w: &slint::Window) -> Option<windows::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match w.window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(windows::Win32::Foundation::HWND(
            h.hwnd.get() as *mut core::ffi::c_void
        )),
        _ => None,
    }
}

fn shot_on_start(window: &AppWindow) {
    if let Some((w, h)) = std::env::var("ZENITH_SIZE").ok().and_then(|s| {
        let (a, b) = s.split_once('x')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    }) {
        window.window().set_size(slint::PhysicalSize::new(w, h));
        window
            .window()
            .set_position(slint::PhysicalPosition::new(0, 0));
    }
    #[cfg_attr(not(windows), allow(unused_variables))]
    let Ok(path) = std::env::var("ZENITH_SHOT") else {
        return;
    };
    let at: f64 = std::env::var("ZENITH_SHOT_AT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.5);
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_secs_f64(at), move || {
        let Some(w) = weak.upgrade() else { return };
        #[cfg(windows)]
        if let Some(h) = hwnd(w.window()) {
            if let Err(e) = zenith::diagnostics::screenshot::window(h, &path) {
                eprintln!("zrzut: {e}");
            }
        }
        let _ = w.hide();
        let _ = slint::quit_event_loop();
    });
}

#[cfg(all(windows, not(feature = "soft-rail")))]
fn lyrics_demo(window: &AppWindow, t: &zenith::appearance::theme::Tokens) {
    if std::env::var("ZENITH_LYRICS_DEMO").is_err() {
        return;
    }
    let weak = window.as_weak();
    let t = t.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(50), move || {
        let Some(w) = weak.upgrade() else { return };
        let Some(h) = hwnd(w.window()) else { return };
        let scale = w.window().scale_factor();
        let size = w.window().size();
        let (lw, lh) = (size.width as f32 / scale, size.height as f32 / scale);
        let side = (lw * 0.18).clamp(180.0, 280.0);
        let bar = (lh * 0.09).clamp(80.0, 108.0);
        let content = lw - side;
        let rect = [
            (side + content * 0.42) * scale,
            (52.0 + 64.0) * scale,
            content * 0.4 * scale,
            (lh - 52.0 - bar - 90.0) * scale,
        ];
        let style = zenith::lyrics::line_layout::Style {
            family: "Outfit".into(),
            font: (lw * 0.0215).clamp(18.0, 26.0),
            boost: 0.0,
            text: {
                let c = t.text_strong.to_slint();
                [c.red(), c.green(), c.blue()]
            },
            ink: [t.ink.r, t.ink.g, t.ink.b],
            glow: [t.accent_2.r, t.accent_2.g, t.accent_2.b, 0.28],
            shade: t.shade,
            karaoke: true,
            haze: false,
            glows: true,
            dim: None,
        };
        let comp = match zenith::graphics::layers::windows::shared(h) {
            Ok(c) => c,
            Err(e) => return eprintln!("kompozytor: {e}"),
        };
        let mut rail = match zenith::lyrics::scroller_windows::Rail::new(comp, h, rect, scale, style) {
            Ok(r) => r,
            Err(e) => return eprintln!("szyna: {e}"),
        };
        let lines = (1..=30)
            .map(|n| zenith::lyrics::view::Verse {
                text: if n % 3 == 0 { zenith::lyrics::karaoke::DOTS.into() } else { format!("Wiersz próbny numer {n}") },
                ..Default::default()
            })
            .collect();
        let timing = (0..30)
            .map(|n| zenith::lyrics::karaoke::Timing {
                start: f64::from(n) * 4.0,
                end: f64::from(n + 1) * 4.0,
                words: match n % 3 {
                    2 => vec![(0.0, 0), (1.3, 2), (2.6, 4), (4.0, 5)],
                    _ => vec![(0.0, 0), (0.6, 7), (1.0, 14), (3.4, 19)],
                },
            })
            .collect();
        let made = rail.set_clock(4.0, 1.0).and_then(|_| rail.set_lines(lines, timing, Some(1)));
        if let Err(e) = made {
            return eprintln!("wiersze: {e}");
        }
        let rail = std::rc::Rc::new(std::cell::RefCell::new(rail));
        let idx = std::cell::Cell::new(1);
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(4),
            move || {
                idx.set((idx.get() + 1) % 30);
                let mut rail = rail.borrow_mut();
                let _ = rail.set_clock(idx.get() as f64 * 4.0, 1.0);
                let _ = rail.set_active(Some(idx.get())).and_then(|_| rail.finish());
            },
        );
        std::mem::forget(timer);
    });
}

thread_local! {
    static WINDOW: std::cell::RefCell<slint::Weak<AppWindow>> = Default::default();
}

fn on_event(event: &str, payload: &serde_json::Value) {
    let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) else {
        return;
    };
    if event == engine::SHOW {
        zenith::window::tray::bring_up(&w);
    } else {
        zenith::window::shell::on_event(&w, event, payload);
    }
}

fn start_queue() {
    use zenith_player_lib::native_audio::{self as na, headless};
    if std::env::var_os("ZENITH_MUTE").is_some() {
        na::zaudio_cmd(na::Cmd::Volume { v: 0.0 });
    }
    match std::env::var("ZENITH_PLAY") {
        Ok(ids) => {
            na::zaudio_cmd(na::Cmd::Volume { v: 0.0 });
            let queue: Vec<_> = ids
                .split(',')
                .map(|id| serde_json::json!({ "id": id }))
                .collect();
            headless::set_plan(serde_json::json!({ "queue": queue, "index": 0, "playing": true }));
        }
        Err(_) => resume(),
    }
    na::set_headless(true);
    if let Ok(log) = std::env::var("ZENITH_PLAY_LOG") {
        std::thread::spawn(move || loop {
            let t = na::zaudio_snapshot().t;
            let _ = std::fs::write(&log, format!("{t:.1}"));
            std::thread::sleep(std::time::Duration::from_secs(1));
        });
    }
}

fn resume() {
    use zenith_player_lib::native_audio::headless;
    let keeps = |key: &str| zenith::settings::plugin_options::flag(key, true);
    if keeps("zenith_remember_queue") {
        if let Some(was) = headless::resume_saved() {
            if !keeps("zenith_remember_shuffle") {
                zenith::player::play_actions::forget_shuffle();
            }
            let play = match zenith_player_lib::prefs::value("zenith_queue_start").as_deref() {
                Some("play") => true,
                Some("pause") => false,
                _ => was,
            };
            if play {
                headless::action("toggle-play");
            }
        }
    }
    if !keeps("zenith_remember_loop") {
        headless::set_plan_value("loopMode", "off".into());
    } else if let Some(mode) = zenith_player_lib::prefs::value("zenith_loop_mode") {
        headless::set_plan_value("loopMode", mode.into());
    }
}

fn has_queue() -> bool {
    std::env::var_os("ZENITH_PLAY").is_none()
        && zenith_player_lib::native_audio::headless::with_queue(|q, _| !q.is_empty())
}

fn close(window: &AppWindow, tray: bool) {
    use zenith::settings::{plugin_on, set_plugin_on};
    const ASKED: &str = "zenith_tray_close_asked";
    static FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
    zenith::window::placement::save(window);
    if !tray || !plugin_on("system-tray") {
        return zenith::window::shell::quit();
    }
    if !zenith::window::tray::reachable() {
        if window.window().is_minimized() {
            return zenith::window::shell::quit();
        }
        zenith_player_lib::diag::warn("[zenith] the taskbar runs as administrator and refused the tray icon".into());
        return window.window().set_minimized(true);
    }
    let first = FIRST.swap(false, std::sync::atomic::Ordering::Relaxed);
    if first && zenith_player_lib::prefs::value(ASKED).as_deref() != Some("1") {
        let t = zenith_player_lib::i18n::current();
        let ask = zenith::library::Ask {
            title: t.get("trayCloseTitle").into(),
            text: t.get("trayCloseDesc").into(),
            cancel: t.get("trayCloseQuit").into(),
            ok: t.get("trayCloseKeep").into(),
            ..Default::default()
        };
        zenith::window::tray::bring_up(window);
        let shown = zenith::library::ask_free(ask, move |w, which| {
            zenith_player_lib::prefs::put(ASKED, "1");
            if which == 0 {
                set_plugin_on("system-tray", false);
            }
            close(w, tray);
        });
        if shown {
            return;
        }
    }
    zenith::window::tray::put_away(window);
}

fn main() -> Result<(), slint::PlatformError> {
    zenith::platform::process_startup::start();
    if zenith_player_lib::run_child() || zenith::account::po_token::run_child() || zenith::account::sign_in::run_child() {
        return Ok(());
    }
    #[cfg(windows)]
    if zenith::video::gpu_player::run_child() {
        return Ok(());
    }
    #[cfg(windows)]
    zenith::platform::process_startup::read_ahead();
    if let Some(pid) = std::env::var("ZENITH_WAIT_PID")
        .ok()
        .and_then(|p| p.parse().ok())
    {
        zenith_player_lib::single_instance::wait_exit(pid);
    }
    zenith_player_lib::prepare(engine::ID);
    zenith_player_lib::safe_mode_begin(engine::ID);
    let window = AppWindow::new()?;
    let first = zenith_player_lib::single_instance::claim(
        engine::ID,
        Box::new(|args, cwd| {
            let _ = slint::invoke_from_event_loop(move || {
                if zenith_player_lib::second_launch(&args, &cwd) {
                    on_event(engine::SHOW, &serde_json::Value::Null);
                }
            });
        }),
    );
    if !first {
        return Ok(());
    }
    zenith_player_lib::safe_mode_started();
    let _ = slint::set_xdg_app_id(std::env::var("FLATPAK_ID").unwrap_or_else(|_| "Zenith".into()));
    WINDOW.with(|w| *w.borrow_mut() = window.as_weak());
    #[cfg(target_os = "macos")]
    zenith::platform::macos::install(|| on_event(engine::SHOW, &serde_json::Value::Null));
    let args: Vec<String> = std::env::args().collect();
    engine::start(on_event);
    zenith_player_lib::potoken::start();
    zenith_player_lib::ytdlp::start();
    zenith_player_lib::backup_start(zenith::settings::daily_backup_failed);
    zenith::account::boot();
    zenith::dialogs::app_update::boot();
    zenith::settings::from_system();
    i_slint_backend_winit::set_zoom(zenith::settings::saved_zoom());
    zenith::settings::apply_side();
    zenith::appearance::window_style::warm_fonts();
    let tokens = zenith::appearance::install(&window);
    zenith::appearance::app_icon::install(&window);
    zenith::window::shell::install(&window);
    zenith::graphics::cover_animation::install(&window);
    zenith::input::shortcuts::install(&window);
    zenith::settings::apply_panel_gap(&window);
    zenith::settings::keep_on_top(&window);
    zenith::views::home::install(&window);
    zenith::views::recently_played::install(&window);
    zenith::notifications::bell_panel::install(&window);
    zenith::views::explore::install(&window);
    zenith::views::recap::install(&window);
    zenith::views::listening_calendar::install(&window);
    zenith::player::artist_radio::install(&window);
    zenith::appearance::font_color_picker::install(&window);
    zenith::lyrics::editor::install(&window);
    zenith::player::now_playing::install(&window);
    zenith::library::favorites::install(&window);
    zenith::views::search_results::install(&window);
    zenith::views::browse::install(&window);
    zenith::views::collection::install(&window);
    zenith::views::collection_shelves::install(&window);
    zenith::player::episode::install(&window);
    zenith::player::play_actions::install(&window);
    zenith::views::search_suggestions::install(&window);
    zenith::graphics::page_transition::install(&window);
    zenith::player::comments::install(&window);
    zenith::lyrics::view::install(&window);
    zenith::audio::vocal_separation::install(&window);
    zenith::menus::popup_menu::install(&window);
    zenith::notifications::toast::install(&window);
    zenith::notifications::engine_notices::database(zenith_player_lib::db_notice());
    zenith::settings::install(&window);
    zenith::settings::licenses::install(&window);
    zenith::dialogs::app_update::install(&window);
    zenith::window::top_bar::install(&window);
    zenith::dialogs::onboarding::install(&window);
    zenith::library::playlist_manager::install(&window);
    zenith::window::mini_player::install(&window);
    zenith::window::popup_window::install(&window);
    zenith::player::playback_stats::install(&window);
    zenith::player::chapter_marks::install(&window);
    zenith::menus::track_menu::install(&window);
    zenith::dialogs::form_dialog::install(&window);
    zenith::lyrics::desktop_overlay::install(&window);
    zenith::integrations::cast::install(&window);
    zenith::video::install(&window);
    zenith::library::music_transfer::install(&window);
    zenith::library::music_transfer::remind();
    zenith::settings::start_local_api();
    zenith::settings::rescan();
    zenith::integrations::phone_remote::boot();
    zenith::integrations::cast_from_phone::applied();
    zenith::library::install(&window);
    zenith::window::sidebar::install(&window);
    let start = std::env::var("ZENITH_VIEW").ok().or_else(|| zenith_player_lib::prefs::value("zenith_start_page"));
    let auto = start.as_deref().is_none_or(|v| v == "auto");
    if let Some(view) = start.filter(|v| v != "auto" && v != "home") {
        match view.strip_prefix("playlists") {
            Some(id) => zenith::library::playlist_manager::open_at(id.trim_start_matches(':')),
            None if view == "move" => zenith::library::music_transfer::open_move(None),
            None if view == "onboarding" => zenith::dialogs::onboarding::replay(),
            None if view == "update" => zenith::dialogs::app_update::preview(),
            None if view.starts_with("quick") => {
                let search = view == "quick-search";
                slint::Timer::single_shot(std::time::Duration::from_millis(300), move || zenith::window::popup_window::open(search));
            }
            None => window.global::<zenith::ui::Nav>().invoke_go(view.into()),
        }
    }
    start_queue();
    zenith::player::queue::install(&window);
    zenith::input::list_navigation::install(&window);
    zenith::player::radio_tuning::install(&window);
    zenith::library::auto_download::start();
    if auto && !window.global::<zenith::ui::Onb>().get_open() && has_queue() {
        zenith::player::now_playing::open(&window);
    }
    zenith_player_lib::first_launch(&args);
    shot_on_start(&window);
    let tray = zenith::window::tray::install(&window, zenith::window::shell::quit);
    #[cfg(target_os = "macos")]
    slint::Timer::single_shot(std::time::Duration::ZERO, zenith::platform::macos::places);
    zenith::input::global_hotkeys::install(engine::ID);
    zenith::player::player_bar::install(&window, std::env::var_os("ZENITH_PLAY").is_some());
    zenith::audio::effects::install(&window, std::env::var_os("ZENITH_PLAY").is_some());
    if std::env::var_os("ZENITH_PLAY").is_none() {
        zenith::audio::sound_settings::output();
        zenith::audio::sound_settings::apply();
    }
    zenith::window::placement::restore(&window);
    zenith::appearance::logo::install(&window, &tokens);
    zenith::appearance::glass::install(&window);
    if !(tray && zenith_player_lib::launched_minimized(&args) && zenith::window::tray::reachable()) {
        window.show()?;
        zenith::window::tray::first_shown(&window);
    } else {
        engine::set_visible(false);
        zenith::window::shell::park();
    }
    let weak = window.as_weak();
    window.on_close_window(move || {
        if let Some(w) = weak.upgrade() {
            close(&w, tray);
        }
    });
    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        if let Some(w) = weak.upgrade() {
            close(&w, tray);
        }
        slint::CloseRequestResponse::KeepWindowShown
    });
    #[cfg(windows)]
    {
        zenith::window::native_frame::install(&window);
        zenith::diagnostics::frame_meter::start(&window);
        #[cfg(not(feature = "soft-rail"))]
        lyrics_demo(&window, &zenith::appearance::theme::Tokens::dark(None));
    }
    zenith_player_lib::safe_mode_ready();
    zenith::notifications::engine_notices::after_upgrade();
    std::thread::spawn(zenith_player_lib::migrate_v4::retire_webview);
    let out = slint::run_event_loop_until_quit();
    zenith_player_lib::safe_mode_closed();
    #[cfg(windows)]
    zenith::platform::taskbar::forget();
    let updating = zenith_player_lib::updater::waiting().is_some();
    if updating && zenith::window::shell::restarting() {
        zenith_player_lib::updater::relaunch();
    }
    zenith_player_lib::updater::apply_on_exit();
    if zenith::window::shell::restarting() && !updating {
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe)
                .env("ZENITH_WAIT_PID", std::process::id().to_string())
                .spawn();
        }
    }
    out
}
