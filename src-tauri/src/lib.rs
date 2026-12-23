mod app_icon;
mod audio_export;
mod auth_store;
mod auto_update;
mod autoeq;
mod autostart;
mod backup;
mod browser_cookies;
mod cast;
pub use cast::{
    cast_discover, connect_native as cast_connect, disconnect as cast_disconnect,
    live as cast_live, Device as CastDevice, Status as CastStatus,
};
pub mod comments;
pub mod cover_cache;
mod crash;
mod crash_send;
pub mod cue;
mod db;
mod deeplink;
mod deps;
mod desktop;
pub mod diag;
mod discord;
pub mod discord_voice;
mod discover;
mod downloads;
mod dualsense;
pub mod dubs;
mod export_file;
mod file_open;
pub mod filters;
mod fonts;
mod friends;
pub mod from4;
mod fsx;
mod harden;
pub mod heard;
mod hls;
pub mod host;
pub mod i18n;
pub mod innertube;
mod js_bodies;
mod js_box;
mod jsc;
mod karaoke;
pub mod kept;
#[cfg(target_os = "linux")]
mod keyring;
mod known;
mod lastfm;
mod library;
mod openrgb;
pub mod release_check;
pub mod votes;
pub use audio_export::{downloads_export, Format as ExportFormat};
pub use auth_store::{
    accounts_native as accounts, forget_native as account_forget,
    forget_ytm_session_file as forget_session_file, import_cookies as login_cookies,
    logout_native as logout, persist_native as session_persist,
    remember_native as account_remember, restore_native as session_restore,
    switch_native as account_switch, use_channel_native as account_use_channel, AccountInfo,
    Identity, LOGIN_PROFILE_DIR,
};
pub use auto_update::auto_update_supported;
pub use autoeq::{autoeq_fetch, autoeq_search, peq_parse, Hit as PeqHit, Profile as PeqProfile};
pub use autostart::{autostart_get, autostart_set};
pub use backup::{
    auto_dir as backup_dir, export_native as backup_export, import_native as backup_import,
    start as backup_start, AUTO as BACKUP_AUTO,
};
pub use browser_cookies::{
    list_profiles as browser_list, read_profile as browser_read, BrowserProfile, ImportError,
    RawCookie,
};
pub use db::{
    db_clear_plays, db_disliked, db_notice, db_own_plays, db_rate, db_recent, db_retry,
    taste_discover, taste_profile, Cand, Health as DbHealth, OwnPlays,
};
pub use deeplink::deeplink_register;
pub use diag::Level as LogLevel;
pub use discord::discord_status;
pub use discover::{discover_ready, discover_section};
pub use downloads::{
    downloads_add, downloads_clear, downloads_delete, downloads_list, downloads_open_native,
    DownloadMeta,
};
pub use dualsense::{dualsense_set_led, dualsense_start, dualsense_stop};
pub use export_file::playlist_file;
pub use fonts::system_fonts;
pub use karaoke::{
    install_model as karaoke_install_native, remove_all as karaoke_remove_all,
    set as karaoke_set_native, set_limit as karaoke_set_limit, status as karaoke_status_native,
    Choice as KaraokeChoice, KaraokeStatus,
};
pub use known::db_known;
pub use lastfm::{
    lastfm_begin_auth, lastfm_finish_auth, lastfm_logout, lastfm_set_keys, lastfm_set_service,
    lastfm_status, LastfmStatus,
};
pub use library::{
    lib_collection_add, lib_collection_delete, lib_collection_remove, lib_collection_save,
    lib_collections, lib_query, lib_set_tags, lib_tags, lib_track_tags, local_midnight,
    local_offset, today_local, Query as LibQuery, TrackIn as LibTrackIn,
};
pub use link_import::{playlist_import_link_native, spotify_link_meta_native};
pub use listenbrainz::{
    listenbrainz_logout, listenbrainz_set_token, listenbrainz_status, ListenbrainzStatus,
};
pub use local_api::{local_api_new_token, local_api_start, local_api_stop, local_api_widget};
pub use local_files::{
    local_list, local_open_dropped, local_scan, local_status, pick_file_blocking,
    pick_folder_blocking,
};
pub use local_tags::{local_tags, local_tags_save, Tags as FileTags};
pub use login_nav::{
    decide_str as login_decide, is_finish_str as login_finished, user_agent as login_user_agent,
    NavDecision as LoginNav,
};
pub use m3u::import as m3u_import;
pub use notify::song_notify_blocked;
pub use other_players::{
    other_players, watch as watch_other_players, Player as OtherPlayer, KEY as SCROBBLE_APPS,
};
pub use proxy::url_text as proxy_url;
pub use proxy::{get_native as proxy_get, set_native as proxy_set, Applied as ProxyApplied};
pub use quality::{network_metered, restore as quality_restore};
pub use recap::listening_recap;
pub use region::{content_regions, set_region};
pub use remote::{
    firewall_allow as remote_firewall_allow_native, liked_changed as remote_liked,
    remote_firewall_status, remote_forget_devices, remote_info, remote_stop,
    saved_port as remote_port, start_native as remote_start_native, FirewallStatus, RemoteInfo,
    DEFAULT_PORT as REMOTE_DEFAULT_PORT, PAIR_KEY as REMOTE_PAIR_KEY, PIN_KEY as REMOTE_PIN_KEY,
    PORT_KEY as REMOTE_PORT_KEY,
};
pub use report::{bug_url, native_logs, native_text as report_text};
pub use romanize::{furigana_lyrics, romanize_lyrics, translate_lyrics};
pub use room::{room_create, room_get_code, room_join, room_leave, room_peer_count};
pub use safe_mode::{
    begin as safe_mode_begin, closed as safe_mode_closed, leave as safe_mode_forget,
    on as safe_mode_on, started as safe_mode_started, ui_ready as safe_mode_ready,
};
pub use scrobble_clean::{scrobble_preview, Listen as ScrobbleListen};
pub use smart::{lib_smart_pending, own_mixes, Rule as SmartRule};
pub use takeout::{import_file as takeout_import_file, Imported as TakeoutImported};
pub use transfer::{file_lists_native, transfer_load, transfer_save};
mod link_import;
mod listenbrainz;
pub mod live;
mod local_api;
mod local_files;
mod local_tags;
mod login_nav;
mod lounge;
mod lounge_dial;
pub mod lyrics;
mod m3u;
#[cfg(test)]
mod mangled;
pub mod marks;
pub mod media_server;
mod minidump;
#[cfg(target_os = "linux")]
mod mpris;
pub mod native_audio;
mod notify;
#[cfg(any(windows, test))]
mod old_storage;
mod opus_tags;
mod other_apps;
mod other_players;
mod pace;
pub mod pcm_file;
mod perf;
mod player;
mod player_js;
mod portable;
#[cfg(target_os = "linux")]
mod portal_hotkeys;
pub mod potoken;
mod power;
pub mod prefs;
mod probe;
mod proxy;
mod quality;
mod recap;
mod recognize;
mod region;
pub mod relay;
mod remote;
mod remote_seal;
mod remux;
mod renderer;
mod report;
mod resolve_plan;
mod rhythm;
mod romanize;
mod room;
pub mod rt;
mod rules;
pub mod sabr;
mod safe_mode;
mod scrobble_clean;
mod secret_store;
pub mod share_card;
pub mod single;
pub mod sleep_inhibit;
mod smart;
#[cfg(not(target_os = "linux"))]
mod smtc;
pub mod spotify_api;
mod spotify_auth;
pub mod spotify_catalog;
pub mod spotify_source;
pub mod store;
pub mod stream;
mod stream_head;
mod stream_proxy;
pub mod sync;
mod system_color;
pub mod together;
pub mod ytdlp;
#[cfg(windows)]
pub use system_color::light_taskbar;
pub use system_color::system_accent;
// okno natywne bierze materiał za oknem i własną ikonę z tych samych ustawień co okno Tauri
pub use app_icon::{custom as custom_app_icon, from_file as app_icon_from_file};
pub use windows::{glass as window_glass, glass_supported};
mod takeout;
mod thumbbar;
mod transfer;
pub mod updater;
pub mod user_plugins;
mod vault;
#[cfg(windows)]
mod webview2_check;
mod webview_tuning;
mod win_proxy;
mod windows;
mod wv2_mem;
mod ytm_api;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, MenuItemKind, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::PageLoadEvent,
    Emitter, Manager, RunEvent, WindowEvent,
};

pub(crate) use perf::mark;

pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[tauri::command]
async fn post_webhook(webview: tauri::Webview, url: String, body: String) -> Result<u16, String> {
    auth_store::main_window_only(&webview)?;
    send_webhook(&url, body).await
}

// Home Assistant i podobne stoją w domu pod zwykłym http; przez internet tytuły szłyby otwartym tekstem
fn in_home_network(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Some(url::Host::Ipv6(ip)) => {
            ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local()
        }
        Some(url::Host::Domain(name)) => {
            !name.contains('.')
                || [".local", ".lan", ".home.arpa", ".internal"]
                    .iter()
                    .any(|end| name.ends_with(end))
        }
        None => false,
    }
}

pub(crate) async fn send_webhook(url: &str, body: String) -> Result<u16, String> {
    let parsed = url::Url::parse(url.trim()).map_err(|_| "invalid url".to_string())?;
    match parsed.scheme() {
        "https" => {}
        "http" if in_home_network(&parsed) => {}
        _ => return Err("plain http is allowed only inside your own network".into()),
    }
    if body.len() > 64 * 1024 {
        return Err("payload too large".into());
    }
    // bez przekierowań: adres sprawdzony wyżej nie może odbić żądania do sieci lokalnej
    let client = crate::player::client("", 8, false).ok_or("http client")?;
    let res = client
        .post(parsed)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    Ok(res.status().as_u16())
}

// pokolenie działającej pętli prób (0 = żadna); reset podbija LOGIN_CAPTURE_GEN, a stara pętla na nim się kończy
static LOGIN_SYNC_GEN: AtomicU64 = AtomicU64::new(0);
static LOGIN_CAPTURE_GEN: AtomicU64 = AtomicU64::new(0);

fn reset_login_sync_state() {
    auth_store::set_login_popup_sync_ready(false);
    LOGIN_CAPTURE_GEN.fetch_add(1, Ordering::SeqCst);
}

fn claim_login_sync(slot: &AtomicU64, gen: u64) -> bool {
    slot.swap(gen, Ordering::SeqCst) != gen
}

// stara pętla, kończąc się, nie może zwolnić miejsca pętli z nowszego pokolenia
fn release_login_sync(slot: &AtomicU64, gen: u64) {
    let _ = slot.compare_exchange(gen, 0, Ordering::SeqCst, Ordering::SeqCst);
}

fn login_popup_exists(app: &tauri::AppHandle) -> bool {
    app.get_webview_window("google-login").is_some()
}

fn emit_login_synced(app: &tauri::AppHandle) {
    let _ = app.emit_to("main", "ytm-login-cookies-synced", ());
}

fn try_capture_login_session(app: &tauri::AppHandle) -> bool {
    auth_store::capture_login_session(app).unwrap_or(false)
}

fn schedule_login_cookie_sync(app: &tauri::AppHandle, gen: u64) {
    if !claim_login_sync(&LOGIN_SYNC_GEN, gen) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        struct WatchGuard(u64);
        impl Drop for WatchGuard {
            fn drop(&mut self) {
                release_login_sync(&LOGIN_SYNC_GEN, self.0);
            }
        }
        let _guard = WatchGuard(gen);
        let stale = || LOGIN_CAPTURE_GEN.load(Ordering::SeqCst) != gen;

        auth_store::set_login_popup_sync_ready(true);

        for attempt in 0..15 {
            let delay_ms = 500 + attempt * 500;
            std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            if stale() || app.get_webview_window("google-login").is_none() {
                return;
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let app_main = app.clone();
            if app
                .run_on_main_thread(move || {
                    let synced = try_capture_login_session(&app_main);
                    let _ = tx.send(synced);
                })
                .is_err()
            {
                continue;
            }
            if rx
                .recv_timeout(std::time::Duration::from_secs(8))
                .unwrap_or(false)
            {
                if !stale() {
                    emit_login_synced(&app);
                }
                return;
            }
        }
    });
}

fn queue_login_capture(app: &tauri::AppHandle) {
    if !login_popup_exists(app) {
        return;
    }
    auth_store::set_login_popup_sync_ready(true);
    let gen = LOGIN_CAPTURE_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(280));
        if LOGIN_CAPTURE_GEN.load(Ordering::SeqCst) != gen {
            return;
        }
        if app.get_webview_window("google-login").is_none() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let app_main = app.clone();
        let captured = app
            .run_on_main_thread(move || {
                let synced = try_capture_login_session(&app_main);
                let _ = tx.send(synced);
            })
            .is_ok()
            && rx
                .recv_timeout(std::time::Duration::from_secs(8))
                .unwrap_or(false);
        if LOGIN_CAPTURE_GEN.load(Ordering::SeqCst) != gen {
            return;
        }
        if captured {
            emit_login_synced(&app);
            return;
        }
        schedule_login_cookie_sync(&app, gen);
    });
}

fn on_login_popup_page_loaded(app: &tauri::AppHandle, url: &url::Url) {
    if !login_nav::is_finish_page(url) {
        return;
    }
    queue_login_capture(app);
}

#[tauri::command]
async fn close_google_login(app: tauri::AppHandle) -> Result<(), String> {
    let Some(win) = app.get_webview_window("google-login") else {
        return Ok(());
    };
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = win.destroy();
        let _ = tx.send(());
    })
    .map_err(|e| e.to_string())?;
    // czekanie bez blokowania wątku tokio, na którym chodzą też inne komendy
    let _ = tokio::time::timeout(std::time::Duration::from_secs(3), rx).await;
    Ok(())
}

#[tauri::command]
async fn open_google_login(app: tauri::AppHandle) -> Result<(), String> {
    use tauri::WebviewWindowBuilder;

    if let Some(existing) = app.get_webview_window("google-login") {
        reset_login_sync_state();
        existing.show().map_err(|e| e.to_string())?;
        existing.set_focus().map_err(|e| e.to_string())?;
        queue_login_capture(&app);
        return Ok(());
    }
    reset_login_sync_state();

    let data_dir = crate::host::data_dir()
        .map_err(|e| e.to_string())?
        .join("webview-google-login");
    std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;

    let url = tauri::WebviewUrl::App(login_nav::LOADING_PAGE.into());

    let app_nav = app.clone();
    let app_page = app.clone();
    let login = proxy::through(WebviewWindowBuilder::new(&app, "google-login", url));
    let win = login
        .title(i18n::current().get("loginWindowTitle"))
        .inner_size(500.0, 700.0)
        .center()
        .resizable(true)
        .focused(true)
        .background_color(tauri::window::Color(12, 14, 20, 255))
        .user_agent(login_nav::user_agent())
        .data_directory(data_dir)
        .on_navigation(move |nav_url| {
            if login_nav::is_loading_page(nav_url) {
                return true;
            }
            match login_nav::decide(nav_url) {
                login_nav::NavDecision::Allow => true,
                login_nav::NavDecision::OpenExternal => {
                    use tauri_plugin_opener::OpenerExt;
                    let _ = app_nav.opener().open_url(nav_url.as_str(), None::<&str>);
                    false
                }
                login_nav::NavDecision::Block => false,
            }
        })
        .on_page_load(move |_window, payload| {
            if payload.event() != PageLoadEvent::Finished {
                return;
            }
            on_login_popup_page_loaded(&app_page, payload.url());
        })
        .build()
        .map_err(|e| e.to_string())?;
    win.show().map_err(|e| e.to_string())?;
    win.set_focus().map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
async fn clear_ytm_auth(app: tauri::AppHandle) -> Result<(), String> {
    crate::rt::spawn_blocking(move || {
        auth_store::with_webview_on_main(&app, |handle| {
            auth_store::wipe_webview_auth_cookies(handle);
            Ok(())
        })
    })
    .await
    .map_err(|e| e.to_string())??;
    auth_store::forget_session();
    Ok(())
}

#[tauri::command]
async fn clear_login_webview_data(app: tauri::AppHandle) -> Result<(), String> {
    let app2 = app.clone();
    crate::rt::spawn_blocking(move || {
        auth_store::with_webview_on_main(&app2, |handle| {
            if let Some(win) = handle.get_webview_window("google-login") {
                let _ = win.destroy();
            }
            Ok(())
        })
    })
    .await
    .map_err(|e| e.to_string())??;
    let data_dir = crate::host::data_dir()
        .map_err(|e| e.to_string())?
        .join("webview-google-login");
    for attempt in 0..5 {
        if !data_dir.exists() {
            break;
        }
        match std::fs::remove_dir_all(&data_dir) {
            Ok(()) => break,
            Err(e) if attempt == 4 => {
                diag::debug(format!("[Zenith] could not wipe login profile: {e}"));
            }
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(150)).await,
        }
    }
    reset_login_sync_state();
    Ok(())
}

struct TrayMenu {
    play: MenuItem<tauri::Wry>,
    prev: MenuItem<tauri::Wry>,
    next: MenuItem<tauri::Wry>,
    like: MenuItem<tauri::Wry>,
    private: CheckMenuItem<tauri::Wry>,
    title: MenuItem<tauri::Wry>,
    show: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
    menu: Menu<tauri::Wry>,
    sleep: MenuItem<tauri::Wry>,
}

static TRAY_READY: AtomicBool = AtomicBool::new(false);
static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(true);
static CLOSE_ASK: AtomicBool = AtomicBool::new(false);
// Linux: klawisze mediów idą przez MPRIS, a skróty (portal lub XGrabKey) dopiero po włączeniu w ustawieniach
static GLOBAL_HOTKEYS_ON: AtomicBool = AtomicBool::new(!cfg!(target_os = "linux"));
static HOTKEY_LOCK: Mutex<()> = Mutex::new(());

fn debug_log_enabled() -> bool {
    std::env::var_os("ZENITH_DEBUG").is_some()
}

pub(crate) fn show_main_window(app: &tauri::AppHandle) {
    mark("show requested");
    if windows::ensure_main(app) {
        return;
    }
    if let Some(win) = app.get_webview_window("main") {
        wv2_mem::set_low(&win, false);
        windows::reveal_woken(&win);
        let _ = win.show();
        let _ = win.unminimize();
        windows::bring_back_if_lost(&win);
        let _ = win.set_focus();
    }
}

#[cfg(target_os = "linux")]
use mpris::mpris_update;

#[cfg(not(target_os = "linux"))]
use smtc::mpris_update;

/// `zenith --next` z drugiego procesu steruje działającym, bez wyciągania okna na wierzch.
fn cli_action(args: &[String]) -> Option<&'static str> {
    args.iter().skip(1).find_map(|a| match a.as_str() {
        "--toggle" => Some("toggle-play"),
        "--next" => Some("next"),
        "--prev" => Some("prev"),
        "--like" => Some("like"),
        _ => None,
    })
}

/// Argumenty pierwszego uruchomienia: link zenith:// i pliki z menedżera plików.
pub fn first_launch(args: &[String]) {
    if let Some(id) = deeplink::from_args(args) {
        deeplink::deliver(&id);
    }
    if let Ok(cwd) = std::env::current_dir() {
        file_open::deliver(file_open::from_args(args, &cwd));
    }
}

/// Start z autostartu ma zostać w zasobniku.
pub fn launched_minimized(args: &[String]) -> bool {
    autostart::launched_minimized(args)
}

/// Argumenty kolejnego uruchomienia; true, gdy trzeba pokazać okno (wszystko poza --toggle, --next itd.).
pub fn second_launch(args: &[String], cwd: &str) -> bool {
    if let Some(action) = cli_action(args) {
        tray_action(action);
        return false;
    }
    // link zenith:// z przeglądarki uruchamia drugą instancję, która oddaje go tutaj
    if let Some(id) = deeplink::from_args(args) {
        deeplink::deliver(&id);
    }
    file_open::deliver(file_open::from_args(args, std::path::Path::new(cwd)));
    true
}

pub fn tray_action(action: &str) {
    if action == "recognize" {
        recognize::toggle();
    } else if native_audio::is_headless() {
        native_audio::headless::action(action);
    } else {
        host::deliver("zenith-tray-action", action, false);
    }
}

// zwykły GNOME nie ma zasobnika: appindicator wpada wtedy w niewidoczną GtkStatusIcon, a zamknięcie chowa okno w nicość
#[cfg(target_os = "linux")]
pub fn tray_host_present() -> bool {
    let has = || -> zbus::Result<bool> {
        let conn = zbus::blocking::Connection::session()?;
        let dbus = zbus::blocking::fdo::DBusProxy::new(&conn)?;
        Ok(dbus.name_has_owner("org.kde.StatusNotifierWatcher".try_into()?)?)
    };
    has().unwrap_or(true) || (!native_wayland() && xembed_tray_present())
}

// i3bar, tint2 czy lxpanel mają tylko zasobnik XEmbed, do którego appindicator sam przechodzi
#[cfg(target_os = "linux")]
fn xembed_tray_present() -> bool {
    let Ok(x) = x11_dl::xlib::Xlib::open() else {
        return false;
    };
    // SAFETY: display sprawdzony na null i zamknięty raz; CString nazwy żyje przez XInternAtom
    unsafe {
        let d = (x.XOpenDisplay)(std::ptr::null());
        if d.is_null() {
            return false;
        }
        let name = std::ffi::CString::new(format!("_NET_SYSTEM_TRAY_S{}", (x.XDefaultScreen)(d)))
            .unwrap_or_default();
        let atom = (x.XInternAtom)(d, name.as_ptr(), 1);
        let owned = atom != 0 && (x.XGetSelectionOwner)(d, atom) != 0;
        (x.XCloseDisplay)(d);
        owned
    }
}

/// Menu na górze ekranu macOS; bez skrótów ze strzałkami, bo menu zabrałoby je polom tekstowym.
fn app_menu(app: &tauri::AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let t = i18n::current();
    let item = |id, key, keys| MenuItem::with_id(app, id, t.get(key), true, keys);
    let menu = Menu::default(app)?;
    if let Some(MenuItemKind::Submenu(zenith)) = menu.items()?.first() {
        zenith.insert(&item("app-settings", "settings", Some("Cmd+,"))?, 1)?;
    }
    let playback = Submenu::with_items(
        app,
        t.get("settingsCat_playback"),
        true,
        &[
            &item("app-play", "trayPlayPause", None)?,
            &item("app-next", "trayNext", None)?,
            &item("app-prev", "trayPrev", None)?,
            &item("app-like", "trayLike", None)?,
        ],
    )?;
    menu.insert(&playback, 3)?;
    Ok(menu)
}

fn app_menu_action(app: &tauri::AppHandle, id: &str) {
    match id {
        "app-play" => tray_action("toggle-play"),
        "app-next" => tray_action("next"),
        "app-prev" => tray_action("prev"),
        "app-like" => tray_action("like"),
        "app-settings" => {
            show_main_window(app);
            if !windows::defer_ui_event("zenith-tray-action", "open-settings") {
                let _ = app.emit_to("main", "zenith-tray-action", "open-settings");
            }
        }
        _ => {}
    }
}

// domyślna ikona to 16 px (Windows) albo 32 px (Linux), rozmyta w zasobniku przy skali powyżej 100%
pub(crate) fn default_tray_icon(app: &tauri::AppHandle) -> Option<tauri::image::Image<'static>> {
    let png: &[u8] = if cfg!(windows) {
        include_bytes!("../icons/32x32.png")
    } else if cfg!(target_os = "macos") {
        include_bytes!("../icons/tray-mac.png")
    } else {
        include_bytes!("../icons/128x128.png")
    };
    tauri::image::Image::from_bytes(png)
        .ok()
        .or_else(|| app.default_window_icon().cloned())
        .map(tauri::image::Image::to_owned)
}

fn setup_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    if !tray_host_present() {
        return Err("no StatusNotifier host".into());
    }
    // napisy wstawia label_menus, gdy menu już stoi
    let item = |id| MenuItem::with_id(app, id, "", true, None::<&str>);
    let play = item("tray-play")?;
    let prev = item("tray-prev")?;
    let next = item("tray-next")?;
    let like = item("tray-like")?;
    let on = native_audio::is_private();
    let private = CheckMenuItem::with_id(app, "tray-private", "", true, on, None::<&str>)?;
    let show = item("tray-show")?;
    let quit = item("tray-quit")?;
    let menu = Menu::with_items(app, &[&play, &prev, &next, &like, &private, &show, &quit])?;
    let title = MenuItem::with_id(app, "tray-title", "", false, None::<&str>)?;
    let sleep = MenuItem::with_id(app, "tray-sleep", "", false, None::<&str>)?;

    let icon = app_icon::for_tray()
        .filter(|_| !cfg!(target_os = "macos"))
        .or_else(|| default_tray_icon(app.handle()))
        .ok_or("missing default window icon")?;

    TrayIconBuilder::with_id("zenith-tray")
        // pasek menu macOS sam dobiera kolor do tła, więc ikona to sam kształt
        .icon_templated(icon)
        .menu(&menu)
        .tooltip("Zenith Player")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray-play" => tray_action("toggle-play"),
            "tray-prev" => tray_action("prev"),
            "tray-next" => tray_action("next"),
            "tray-like" => tray_action("like"),
            "tray-private" => apply_private(app, !native_audio::is_private()),
            "tray-show" => show_main_window(app),
            "tray-quit" => {
                windows::graceful_shutdown(app);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        })
        .build(app)?;

    app.manage(TrayMenu {
        play,
        prev,
        next,
        like,
        private,
        title,
        show,
        quit,
        menu,
        sleep,
    });
    label_menus(app.handle());
    let handle = app.handle().clone();
    std::thread::spawn(move || tray_status_loop(handle));
    TRAY_READY.store(true, Ordering::SeqCst);
    Ok(())
}

/// Tytuł utworu i odliczanie wyłącznika na górze menu zasobnika (dymków Linux nie ma) oraz w dymku ikony.
fn tray_status_loop(app: tauri::AppHandle) {
    let mut shown = [String::new(), String::new()];
    loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let Some(m) = app.try_state::<TrayMenu>() else {
            return;
        };
        let now = tray_status();
        if now == shown {
            continue;
        }
        let items = [&m.title, &m.sleep];
        for (item, old) in items.iter().zip(&shown) {
            if !old.is_empty() {
                let _ = m.menu.remove(*item);
            }
        }
        let mut at = 0;
        for (item, text) in items.iter().zip(&now) {
            // pojedynczy „&” w menu znaczy skrót klawiszowy i znika z tytułu
            let label = text.replace('&', "&&");
            if !text.is_empty() && item.set_text(label).is_ok() && m.menu.insert(*item, at).is_ok()
            {
                at += 1;
            }
        }
        if let Some(t) = app.tray_by_id("zenith-tray") {
            let _ = t.set_tooltip(Some(tray_tooltip(&now)));
        }
        shown = now;
    }
}

/// Utwór i odliczanie wyłącznika na górze menu zasobnika; puste, gdy nic nie gra albo wyłącznik stoi.
pub fn tray_status() -> [String; 2] {
    [
        clip(&native_audio::headless::now_line(), 60),
        sleep_line(native_audio::sleep_now(), &i18n::current()),
    ]
}

pub fn tray_tooltip(status: &[String; 2]) -> String {
    let lines: Vec<&str> = std::iter::once("Zenith Player")
        .chain(status.iter().map(String::as_str).filter(|l| !l.is_empty()))
        .collect();
    // NOTIFYICONDATA mieści 128 znaków razem z zerem na końcu
    clip(&lines.join("\n"), 120)
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    s.chars()
        .take(max - 1)
        .chain(std::iter::once('…'))
        .collect()
}

fn sleep_line((after, left): (Option<String>, u64), t: &i18n::Texts) -> String {
    match after.as_deref() {
        Some("track") => t.get("sleepStopsAfterTrack").into(),
        Some("queue") => t.get("sleepStopsAtQueueEnd").into(),
        _ if left > 0 => t
            .get("sleepStopsIn")
            .replace("{n}", &left.div_ceil(60).to_string()),
        _ => String::new(),
    }
}

/// Prywatna sesja z okna albo z zasobnika; Rust trzyma stan, bo bez okna zapisuje i wysyła odsłuchy sam.
fn apply_private(app: &tauri::AppHandle, on: bool) {
    set_private_engine(on);
    if let Some(m) = app.try_state::<TrayMenu>() {
        let _ = m.private.set_checked(on);
    }
    let flag = if on { "1" } else { "0" };
    if windows::main_alive(app) && !windows::defer_ui_event("zenith-private-session", flag) {
        let _ = app.emit_to("main", "zenith-private-session", flag);
    }
}

/// Silnik przestaje zapisywać i wysyłać odsłuchy, a status w Discordzie gaśnie od razu.
pub fn set_private_engine(on: bool) {
    native_audio::set_private(on);
    if on {
        crate::rt::spawn(async {
            let _ = discord::discord_clear_presence().await;
        });
    }
}

#[tauri::command]
fn set_private_session(app: tauri::AppHandle, on: bool) {
    apply_private(&app, on);
}

#[tauri::command]
fn private_session() -> bool {
    native_audio::is_private()
}

/// Napisy w menu zasobnika i w menu na górze ekranu macOS.
fn label_menus(app: &tauri::AppHandle) {
    if let Some(m) = app.try_state::<TrayMenu>() {
        let t = i18n::current();
        for (item, key) in [
            (&m.play, "trayPlayPause"),
            (&m.prev, "trayPrev"),
            (&m.next, "trayNext"),
            (&m.like, "trayLike"),
            (&m.show, "trayShow"),
            (&m.quit, "trayQuit"),
        ] {
            let _ = item.set_text(t.get(key));
        }
        let _ = m.private.set_text(t.get("privateSession"));
    }
    if cfg!(target_os = "macos") {
        let _ = app_menu(app).and_then(|menu| app.set_menu(menu));
    }
}

#[tauri::command]
fn set_close_to_tray(enabled: bool, ask: bool) -> bool {
    CLOSE_TO_TRAY.store(enabled, Ordering::SeqCst);
    CLOSE_ASK.store(enabled && ask, Ordering::SeqCst);
    enabled && TRAY_READY.load(Ordering::SeqCst)
}

#[tauri::command]
fn tray_available() -> bool {
    TRAY_READY.load(Ordering::SeqCst)
}

pub(crate) const HOTKEY_ACTIONS: [&str; 8] = [
    "toggle-play",
    "next",
    "prev",
    "volume-up",
    "volume-down",
    "like",
    "dislike",
    "recognize",
];

static HOTKEY_BINDINGS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
static HOTKEY_LIVE: Mutex<Vec<(tauri_plugin_global_shortcut::Shortcut, String)>> =
    Mutex::new(Vec::new());

pub fn default_hotkey_bindings() -> Vec<(String, String)> {
    vec![
        // na macOS ⌃⌥Spacja przełącza źródło wprowadzania
        (
            "toggle-play".into(),
            if cfg!(target_os = "macos") {
                "Ctrl+Alt+Super+Space".into()
            } else {
                "Ctrl+Alt+Space".into()
            },
        ),
        ("next".into(), "Ctrl+Alt+ArrowRight".into()),
        ("prev".into(), "Ctrl+Alt+ArrowLeft".into()),
        ("volume-up".into(), String::new()),
        ("volume-down".into(), String::new()),
        ("like".into(), String::new()),
        ("dislike".into(), String::new()),
        ("recognize".into(), String::new()),
    ]
}

/// Skróty z ustawień (`zenith_global_hotkeys`) na domyślnych, jak getHotkeyBindings w JS.
pub fn saved_hotkey_bindings() -> Vec<(String, String)> {
    let saved = prefs::value("zenith_global_hotkeys")
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .unwrap_or_default();
    default_hotkey_bindings()
        .into_iter()
        .map(|(a, acc)| {
            let acc = saved[&a].as_str().map_or(acc, String::from);
            (a, acc)
        })
        .collect()
}

/// Wtyczka „global-hotkeys” jest domyślnie włączona poza Linuksem (tam od 4.5.0 na życzenie).
pub fn hotkeys_enabled(identifier: &str) -> bool {
    prefs::plugin_flag("global-hotkeys").unwrap_or(!cfg!(target_os = "linux"))
        && hotkeys_for(identifier)
}

/// Na natywnym Waylandzie skróty przyjmuje tylko portal pulpitu.
#[cfg(target_os = "linux")]
pub fn portal_hotkeys(bindings: Vec<(String, String)>) {
    portal_hotkeys::sync(bindings);
}

fn is_reserved_accelerator(acc: &str) -> bool {
    let a = acc.trim().to_ascii_lowercase().replace(' ', "");
    matches!(
        a.as_str(),
        "ctrl+keyc"
            | "ctrl+keyv"
            | "ctrl+keyx"
            | "ctrl+keya"
            | "ctrl+keyq"
            | "ctrl+keyw"
            | "cmd+keyc"
            | "cmd+keyv"
            | "cmd+keyx"
            | "cmd+keya"
            | "cmd+keyq"
            | "cmd+keyw"
            | "super+keyc"
            | "super+keyv"
            | "super+keyx"
            | "super+keya"
            | "commandorcontrol+keyc"
            | "commandorcontrol+keyv"
            | "commandorcontrol+keyx"
            | "commandorcontrol+keya"
            | "commandorcontrol+keyq"
            | "commandorcontrol+keyw"
    )
}

pub fn parse_accelerator(acc: &str) -> Option<tauri_plugin_global_shortcut::Shortcut> {
    let acc = acc.trim();
    if acc.is_empty() || is_reserved_accelerator(acc) {
        return None;
    }
    acc.parse::<tauri_plugin_global_shortcut::Shortcut>().ok()
}

fn zenith_shortcuts() -> Vec<(tauri_plugin_global_shortcut::Shortcut, String)> {
    use tauri_plugin_global_shortcut::Shortcut;
    let bindings = {
        let b = HOTKEY_BINDINGS.lock().unwrap_or_else(|e| e.into_inner());
        if b.is_empty() {
            default_hotkey_bindings()
        } else {
            b.clone()
        }
    };
    let mut list: Vec<(Shortcut, String)> = Vec::new();
    for (action, acc) in bindings {
        if let Some(sc) = parse_accelerator(&acc) {
            if !list.iter().any(|(s, _)| *s == sc) {
                list.push((sc, action));
            }
        }
    }
    // klawisze mediów idą przez SMTC/MPRIS/Now Playing; RegisterHotKey zabierałby je innym odtwarzaczom
    list
}

pub(crate) fn hotkey_action_for(
    shortcut: &tauri_plugin_global_shortcut::Shortcut,
) -> Option<String> {
    let live = HOTKEY_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    live.iter()
        .find(|(s, _)| s == shortcut)
        .map(|(_, a)| a.clone())
}

// GTK na natywnym Waylandzie: brak globalnych skrótów, pozycji okien i „zawsze na wierzchu”
pub fn native_wayland() -> bool {
    cfg!(target_os = "linux")
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
        // GTK bierze pierwszy backend z listy, więc „x11,wayland” to X11
        && !std::env::var("GDK_BACKEND").is_ok_and(|b| b.starts_with("x11"))
}

// komendy mini odtwarzacza i okien tekstu; każda inna jest dla nich zamknięta, więc błąd XSS w nich nie sięgnie sesji
const AUX_COMMANDS: [&str; 11] = [
    "aux_emit",
    "close_window",
    "db_rate",
    "diag_ui_crash",
    "favorites_save",
    "furigana_lyrics",
    "lyrics_get",
    "romanize_lyrics",
    "translate_lyrics",
    "ui_texts",
    "ytm_action",
];

fn aux_may(command: &str, args: &tauri::ipc::InvokeBody) -> bool {
    // bez okna głównego mini tylko ocenia utwór; reszta zmian na koncie zostaje w oknie głównym
    let only_rates = || match args {
        tauri::ipc::InvokeBody::Json(a) => a["endpoint"]
            .as_str()
            .is_some_and(|e| e.starts_with("like/")),
        _ => false,
    };
    AUX_COMMANDS.contains(&command) && (command != "ytm_action" || only_rates())
}

fn aux_gate(
    handler: impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke) -> bool + Send + Sync + 'static {
    move |invoke| {
        let m = &invoke.message;
        if m.webview_ref().label() != "main" && !aux_may(m.command(), m.payload()) {
            invoke.resolver.reject("main window only");
            return true;
        }
        handler(invoke)
    }
}

/// Czego na tym pulpicie Linuksa aplikacja nie zrobi sama; karty wtyczek podają wtedy drogę ręczną.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinuxLimits {
    // pulpit, na którym okna nie zostaną na wierzchu
    pub no_pin: Option<String>,
    pub no_hotkeys: bool,
    pub no_pad: bool,
    pub no_keyring: bool,
}

// Sway nie ustawia XDG_CURRENT_DESKTOP, gdy startuje z konsoli
fn linux_desktop(env: impl Fn(&str) -> Option<String>) -> String {
    if env("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        return "hyprland".into();
    }
    if env("SWAYSOCK").is_some() {
        return "sway".into();
    }
    env("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase()
}

#[tauri::command(async)]
fn linux_limits() -> LinuxLimits {
    let wayland = native_wayland();
    #[cfg(target_os = "linux")]
    let (pins, hotkeys) = (
        windows::KWIN_PINS.load(Ordering::SeqCst),
        !wayland || portal_hotkeys::works(),
    );
    #[cfg(not(target_os = "linux"))]
    let (pins, hotkeys) = (true, true);
    LinuxLimits {
        no_pin: (wayland && !pins).then(|| linux_desktop(|k| std::env::var(k).ok())),
        no_hotkeys: !hotkeys,
        no_pad: dualsense::DENIED.load(Ordering::SeqCst),
        no_keyring: vault::missing(),
    }
}

/// Dla okna natywnego; komenda Tauri z tego pliku nie może być publiczna.
pub fn linux_limits_now() -> LinuxLimits {
    linux_limits()
}

// kopia testowa trzymała skróty systemowe i zainstalowany Zenith dostawał przy starcie „already registered”
pub fn hotkeys_for(identifier: &str) -> bool {
    identifier == "com.zenithplayer.desktop" || std::env::var_os("ZENITH_HOTKEYS").is_some()
}

fn apply_global_shortcuts(app: &tauri::AppHandle, enabled: bool) -> usize {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let _guard = HOTKEY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let enabled = enabled && hotkeys_for(&app.config().identifier);
    if enabled && !native_wayland() {
        let live = HOTKEY_LIVE.lock().unwrap_or_else(|e| e.into_inner());
        // okno woła to przy każdym starcie interfejsu po 2–3 razy; te same skróty zostają zarejestrowane
        if !live.is_empty() && *live == zenith_shortcuts() {
            return live.len();
        }
    }
    let gs = app.global_shortcut();
    // HOTKEY_LIVE czyta handler skrótu na wątku X11; trzymany podczas register() mógł zakleszczyć oba wątki
    let old = std::mem::take(&mut *HOTKEY_LIVE.lock().unwrap_or_else(|e| e.into_inner()));
    for (sc, _) in old {
        if gs.is_registered(sc) {
            let _ = gs.unregister(sc);
        }
    }
    // global-hotkey łapie klawisze tylko przez X11; na Waylandzie rejestracja „udaje się”, a skrót nigdy nie działa
    if native_wayland() {
        #[cfg(target_os = "linux")]
        {
            let bindings = HOTKEY_BINDINGS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            // pusta lista = start przed ustawieniami z frontendu, a portal przyjmuje skróty tylko raz
            if enabled && !bindings.is_empty() {
                portal_hotkeys::sync(bindings);
            } else if !enabled {
                portal_hotkeys::close();
            }
        }
        return 0;
    }
    if !enabled {
        return 0;
    }
    let mut live = Vec::new();
    for (shortcut, action) in zenith_shortcuts() {
        match gs.register(shortcut) {
            Ok(()) => live.push((shortcut, action)),
            Err(e) => diag::debug(format!(
                "[zenith] global shortcut {shortcut} unavailable: {e}"
            )),
        }
    }
    let n = live.len();
    *HOTKEY_LIVE.lock().unwrap_or_else(|e| e.into_inner()) = live;
    n
}

#[tauri::command]
fn set_global_hotkey_bindings(
    app: tauri::AppHandle,
    bindings: std::collections::HashMap<String, String>,
) -> Vec<String> {
    let mut list = Vec::new();
    let mut bad = Vec::new();
    for a in HOTKEY_ACTIONS {
        let acc = bindings.get(a).cloned().unwrap_or_default();
        if !acc.trim().is_empty() && parse_accelerator(&acc).is_none() {
            bad.push(a.to_string());
        }
        list.push((a.to_string(), acc));
    }
    *HOTKEY_BINDINGS.lock().unwrap_or_else(|e| e.into_inner()) = list;
    let on = GLOBAL_HOTKEYS_ON.load(Ordering::SeqCst);
    apply_global_shortcuts(&app, on);
    // nic nie próbowano rejestrować, więc nie ma czego zgłaszać jako zajęte przez inną aplikację
    if !on || native_wayland() {
        return bad;
    }
    let live = HOTKEY_LIVE.lock().unwrap_or_else(|e| e.into_inner());
    for (a, acc) in bindings {
        if let Some(sc) = parse_accelerator(&acc) {
            if !live.iter().any(|(s, _)| *s == sc) && !bad.contains(&a) {
                bad.push(a);
            }
        }
    }
    bad
}

#[tauri::command]
fn set_global_hotkeys(app: tauri::AppHandle, enabled: bool) -> usize {
    GLOBAL_HOTKEYS_ON.store(enabled, Ordering::SeqCst);
    apply_global_shortcuts(&app, enabled)
}

#[tauri::command]
async fn cover_cache_base() -> Result<String, String> {
    stream_proxy::ensure_ready().await?;
    stream_proxy::cover_base().ok_or_else(|| "proxy not ready".to_string())
}

/// Paczka pacmana i archiwum z install.sh mają binarkę z .deb, ale dpkg o nich nie wie; mówi o tym plik obok.
pub(crate) fn repackaged_deb() -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    cfg!(target_os = "linux")
        && ["managed-by-pacman", "installed-by-script"]
            .iter()
            .any(|f| exe.with_file_name("../lib/Zenith").join(f).exists())
}

// Flatpak i Nix mają binarkę tylko do odczytu, a rpm 6 (Fedora 45+) odrzuca niepodpisaną paczkę;
// wtedy zostaje link do wydania i menedżer pakietów
#[tauri::command(async)]
fn rpm_update_blocked() -> bool {
    use tauri::utils::{config::BundleType, platform::bundle_type};
    if cfg!(target_os = "linux")
        && (std::env::var_os("FLATPAK_ID").is_some()
            || repackaged_deb()
            || std::env::current_exe().is_ok_and(|p| p.starts_with("/nix/store")))
    {
        return true;
    }
    matches!(bundle_type(), Some(BundleType::Rpm))
        && std::process::Command::new("rpm")
            .args(["--eval", "%{_pkgverify_level}"])
            .output()
            .is_ok_and(|o| {
                matches!(
                    String::from_utf8_lossy(&o.stdout).trim(),
                    "signature" | "all"
                )
            })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
/// Zdarzenia i wątek UI rdzenia (host.rs) w starej aplikacji na WebView, do czasu usunięcia Tauri.
struct TauriUi(tauri::AppHandle);

impl host::Ui for TauriUi {
    fn emit(&self, to: Option<&str>, event: &str, payload: serde_json::Value) {
        let _ = match to {
            Some(label) => self.0.emit_to(label, event, payload),
            None => self.0.emit(event, payload),
        };
    }

    fn on_main(&self, f: Box<dyn FnOnce() + Send>) -> bool {
        self.0.run_on_main_thread(f).is_ok()
    }

    fn deliver(&self, event: &'static str, payload: &str, wake: bool) {
        if wake {
            windows::wake_for(&self.0, event, payload);
        } else if !windows::defer_ui_event(event, payload) {
            let _ = self.0.emit(event, payload);
        }
    }

    fn show_main(&self) {
        show_main_window(&self.0);
    }

    fn main_visible(&self) -> bool {
        self.0
            .get_webview_window("main")
            .is_some_and(|w| w.is_visible().unwrap_or(true) && !w.is_minimized().unwrap_or(false))
    }

    fn main_focused(&self) -> bool {
        self.0
            .get_webview_window("main")
            .is_some_and(|w| w.is_focused().unwrap_or(false))
    }

    fn remote_idle(&self) {
        // ostatni telefon odszedł: schowane okno może znowu zwolnić WebView
        if self.0.get_webview_window("main").is_some() && !self.main_visible() {
            windows::main_hidden(&self.0);
        }
    }
}

/// Wszystko poza oknem; woła to każda warstwa UI zaraz po `host::install`.
/// Koniec procesu bez Tauri: pozycja i liczniki do pliku stanu, potem dziennik zamknięcia.
pub fn stop_engine() {
    report::closing();
    native_audio::headless::save_on_quit();
    report::close();
}

pub fn start_engine() {
    if let Ok(dir) = host::log_dir() {
        report::init(&dir);
        crash::init(&dir);
        crash_send::start(&dir);
    }
    crash::watch_main(host::on_main);
    portable::cleanup_old_exe();
    cover_cache::init();
    if let Ok(dir) = host::cache_dir() {
        native_audio::set_spool_dir(dir.join("audio"));
    }
    downloads::init();
    db::init();
    innertube::restore_restricted();
    region::restore();
    quality::restore();
    user_plugins::init();
    other_players::watch();
    // pęk kluczy Linuksa może zapytać o hasło, a okno nie może na to czekać
    if cfg!(windows) {
        relay::init();
    } else {
        std::thread::spawn(relay::init);
    }
    karaoke::init();
    rt::spawn(stream_proxy::start_background());
    innertube::releases::start();
    stream::init();
    std::thread::spawn(move || {
        stream::wipe_netscape_cookie_file();
        browser_cookies::sweep_copies(&std::env::temp_dir());
        autostart::repair();
    });
    std::thread::spawn(move || {
        deps::hydrate();
        let report = deps::refresh_all();
        diag::log(format!(
            "[Zenith] deps player={} innertube={} updated_it={}",
            report.player_version.as_deref().unwrap_or("-"),
            report.innertube_version.as_deref().unwrap_or("-"),
            report.innertube_updated
        ));
    });
    native_audio::init();
    power::init();
}

/// Na samym początku procesu okna: log paniki, tożsamość dla Windows i proxy, zanim powstanie pierwszy klient HTTP.
pub fn prepare(id: &str) {
    report::install_panic_hook();
    #[cfg(windows)]
    windows::set_app_id(id);
    proxy::init(id);
    win_proxy::init();
}

/// Proces potomny (piaskownica JS, separacja karaoke) uruchamia ten sam exe; true = to on i już skończył.
pub fn run_child() -> bool {
    js_box::run_child() || ytdlp::run_child() || karaoke::run_child()
}

pub fn run() {
    if run_child() {
        return;
    }
    mark("app start");
    report::install_panic_hook();
    tauri::async_runtime::set(rt::runtime().handle().clone());
    let ctx = tauri::generate_context!();
    proxy::init(&ctx.config().identifier);
    win_proxy::init();
    #[cfg(windows)]
    if !webview2_check::ensure() {
        return;
    }
    safe_mode::begin(&ctx.config().identifier);
    webview_tuning::early_init();
    // GTK3 wysyła prgname jako Wayland app_id, a KWin szuka ikony w <app_id>.desktop, czyli Zenith.desktop z paczki
    #[cfg(target_os = "linux")]
    webkit2gtk::glib::set_prgname(Some("Zenith"));
    let mut ctx = windows::with_user_webview_args(ctx);
    if cfg!(target_os = "macos") {
        windows::native_mac_buttons(&mut ctx);
    }
    #[cfg(windows)]
    windows::set_app_id(&ctx.config().identifier);
    // start z autostartu do zasobnika: okno schowane w setup zdążyłoby mignąć
    if autostart::launched_minimized(&std::env::args().collect::<Vec<_>>()) {
        if let Some(w) = ctx.config_mut().app.windows.first_mut() {
            w.visible = false;
        }
    }
    let mut builder = tauri::Builder::default();
    if cfg!(target_os = "macos") {
        builder = builder.on_menu_event(|app, e| app_menu_action(app, e.id().as_ref()));
    }
    builder
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            // okno schowane w zasobniku ma uśpiony WebView2 (set_low), a samo show() go nie budzi
            if second_launch(&args, &cwd) {
                show_main_window(app);
            }
        }))
        .plugin(safe_mode::counter())
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|_, shortcut, event| {
                    use tauri_plugin_global_shortcut::ShortcutState;
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let Some(action) = hotkey_action_for(shortcut) else {
                        return;
                    };
                    tray_action(&action);
                })
                .build(),
        )
        .setup(|app| {
            mark("setup start");
            host::install(
                &app.config().identifier,
                Box::new(TauriUi(app.handle().clone())),
            );
            // przy zamykaniu systemu zapis idzie przez okno, więc Zenith ma kończyć się przed procesami WebView2
            // SAFETY: bez wskaźników, zmienia tylko kolejność zamykania tego procesu
            #[cfg(windows)]
            unsafe {
                windows_sys::Win32::System::Threading::SetProcessShutdownParameters(0x3FF, 0);
            }
            start_engine();
            if windows::light_theme() || windows::glass().is_some() {
                windows::apply_background(app.handle());
            }
            if prefs::value("zenith_zoom").is_some() {
                windows::apply_zoom(app.handle());
            }
            if let Some(main) = app.get_webview_window("main") {
                webview_tuning::tune(&main);
                #[cfg(target_os = "linux")]
                app_icon::window(&main);
                // 1280x800 z konfiguracji nie mieści się na 1366x768 ani na 1080p przy skali 150%
                windows::keep_on_screen(&main);
                windows::fit_first_open(&main);
            }
            if let Err(e) = setup_tray(app) {
                diag::debug(format!("[zenith] tray unavailable: {e}"));
                // menu macOS stoi też bez zasobnika
                label_menus(app.handle());
            }
            if autostart::launched_minimized(&std::env::args().collect::<Vec<_>>()) {
                if let Some(main) = app.get_webview_window("main") {
                    // bez zasobnika (np. GNOME bez rozszerzenia) nie byłoby jak wrócić do okna
                    if TRAY_READY.load(Ordering::SeqCst) {
                        wv2_mem::set_low(&main, true);
                    } else {
                        let _ = main.show();
                    }
                }
            }
            apply_global_shortcuts(app.handle(), GLOBAL_HOTKEYS_ON.load(Ordering::SeqCst));
            #[cfg(target_os = "linux")]
            if native_wayland() {
                windows::kwin_pin_aux_windows();
            }
            {
                use tauri::Listener;
                let handle = app.handle().clone();
                // bez okna głównego przyciski mini odtwarzacza obsługuje sam Rust
                app.listen_any("zenith-mini-action", move |ev| {
                    let Ok(action) = serde_json::from_str::<String>(ev.payload()) else {
                        return;
                    };
                    if action == "open-main" {
                        // budowa okna z komendy mini stanęłaby na jego własnym wątku, więc idzie z boku
                        let app = handle.clone();
                        std::thread::spawn(move || show_main_window(&app));
                    } else if native_audio::is_headless() {
                        native_audio::headless::mini_action(&action);
                    } else {
                        windows::defer_ui_event("zenith-mini-action", &action);
                    }
                });
            }
            first_launch(&std::env::args().collect::<Vec<_>>());
            wv2_mem::start_watch(app.handle());
            mark("setup end");
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                if window.label() != "main" {
                    return;
                }
                api.prevent_close();
                if CLOSE_TO_TRAY.load(Ordering::SeqCst)
                    && TRAY_READY.load(Ordering::SeqCst)
                    && !windows::is_shutting_down()
                {
                    // pierwsze zamknięcie pyta okno, co dalej; drugie chowa je nawet przy zawieszonym JS
                    if CLOSE_ASK.swap(false, Ordering::SeqCst) {
                        windows::wake_for(window.app_handle(), "zenith-close-ask", "");
                        let _ = window.unminimize();
                        let _ = window.set_focus();
                        return;
                    }
                    let _ = window.hide();
                    if let Some(wv) = window.app_handle().get_webview_window("main") {
                        wv2_mem::set_low(&wv, true);
                    }
                    // bez żywego JS nikt by tej blokady nie zdjął
                    if windows::main_alive(window.app_handle()) {
                        windows::hold_ui();
                        let _ = window.emit_to("main", "zenith-hidden-to-tray", ());
                    }
                    windows::main_hidden(window.app_handle());
                } else {
                    windows::graceful_shutdown(window.app_handle());
                }
            }
            WindowEvent::Resized(_) if window.label() == "main" => {
                if let Some(wv) = window.app_handle().get_webview_window("main") {
                    let minimized = wv.is_minimized().unwrap_or(false);
                    let hidden = minimized || !wv.is_visible().unwrap_or(true);
                    wv2_mem::set_low(&wv, hidden);
                    if minimized {
                        windows::main_minimized(window.app_handle());
                    } else if !hidden {
                        windows::ensure_main(window.app_handle());
                    }
                } else if window.is_visible().unwrap_or(false)
                    && !window.is_minimized().unwrap_or(true)
                {
                    // okno przywrócone z paska po zwolnieniu WebView
                    windows::ensure_main(window.app_handle());
                }
            }
            WindowEvent::Focused(focused) if window.label() == "main" => {
                if let Some(wv) = window.app_handle().get_webview_window("main") {
                    // chowane okno dostaje jeszcze fokus od WebView2, a widoczny WebView nie da się uśpić
                    let shown =
                        wv.is_visible().unwrap_or(true) && !wv.is_minimized().unwrap_or(false);
                    if *focused && shown {
                        wv2_mem::set_low(&wv, false);
                    }
                } else if *focused && !window.is_minimized().unwrap_or(true) {
                    windows::ensure_main(window.app_handle());
                }
            }
            // na natywnym Waylandzie tao zgłasza przy każdej zmianie (0,0) i nadpisałby zapisane pozycje
            WindowEvent::Moved(pos) if !native_wayland() => {
                windows::remember_position(window.app_handle(), window.label(), *pos);
            }
            WindowEvent::Destroyed => {
                let label = window.label().to_string();
                if windows::AUX_WINDOW_LABELS.contains(&label.as_str())
                    && !windows::is_shutting_down()
                {
                    let app = window.app_handle();
                    if windows::main_alive(app) && windows::ui_is_ready() {
                        let _ = app.emit_to("main", "zenith-aux-window-closed", label);
                    } else {
                        windows::note_aux_closed(app, &label);
                    }
                }
            }
            _ => {}
        })
        .invoke_handler(aux_gate(tauri::generate_handler![
            mpris_update,
            rpm_update_blocked,
            perf::perf_marks,
            native_audio::zaudio_available,
            recognize::recognize_toggle,
            other_players::other_players,
            native_audio::zaudio_duck,
            native_audio::zaudio_duck_meter,
            native_audio::vis::zaudio_spectrum,
            native_audio::zaudio_cmd,
            native_audio::zaudio_play,
            native_audio::zaudio_wait_ready,
            native_audio::zaudio_crossfade,
            native_audio::zaudio_preroll,
            native_audio::zaudio_tail,
            native_audio::zaudio_output_devices,
            native_audio::zaudio_set_output_device,
            native_audio::zaudio_set_exclusive,
            native_audio::zaudio_set_pause_on_loss,
            thumbbar::thumbbar_update,
            thumbbar::thumbbar_progress,
            deeplink::deeplink_register,
            native_audio::zaudio_plan,
            native_audio::zaudio_queue,
            native_audio::track_feel,
            native_audio::zaudio_manual,
            db::db_log_play,
            db::db_clear_plays,
            db::db_own_plays,
            db::db_recent,
            known::db_known,
            db::db_rate,
            db::db_disliked,
            db::smart_queue,
            db::taste_profile,
            db::taste_discover,
            recap::listening_recap,
            backup::backup_export,
            backup::backup_import,
            discover::discover_picks,
            local_files::local_scan,
            local_files::local_status,
            local_files::local_list,
            local_files::local_open_dropped,
            m3u::m3u_export,
            m3u::m3u_import,
            takeout::takeout_import,
            transfer::spotify_file_lists,
            transfer::transfer_load,
            transfer::transfer_save,
            local_files::local_pick_folder,
            local_tags::local_tags,
            local_tags::local_tags_save,
            library::lib_collections,
            library::lib_collection_save,
            smart::lib_smart_pending,
            library::lib_collection_delete,
            library::lib_collection_add,
            library::lib_collection_remove,
            library::lib_tags,
            library::lib_track_tags,
            library::lib_set_tags,
            library::lib_query,
            native_audio::zaudio_attach,
            native_audio::zaudio_snapshot,
            windows::ui_ready,
            windows::snap_layouts,
            cover_cache_base,
            cover_cache::local_art,
            spotify_auth::spotify_wait_for_code,
            spotify_auth::spotify_token_load,
            spotify_auth::spotify_token_save,
            export_file::save_playlist_export,
            audio_export::downloads_export,
            post_webhook,
            prefs::prefs_load,
            prefs::prefs_apply,
            db::db_notice,
            db::db_retry,
            prefs::favorites_load,
            prefs::favorites_save,
            clear_ytm_auth,
            clear_login_webview_data,
            auth_store::persist_ytm_session,
            auth_store::restore_ytm_session,
            auth_store::accounts_list,
            auth_store::accounts_remember,
            auth_store::accounts_switch,
            auth_store::accounts_use_channel,
            innertube::channels::account_channels,
            auth_store::accounts_forget,
            auth_store::clear_ytm_session_store,
            auth_store::forget_ytm_session_file,
            auth_store::sync_ytm_auth_to_main,
            auth_store::capture_ytm_login_session,
            open_google_login,
            close_google_login,
            windows::open_lyrics_overlay,
            windows::open_lyrics_second_screen,
            windows::open_mini_player,
            windows::close_window,
            windows::ui_keep,
            windows::aux_closed_take,
            windows::app_saved,
            autostart::autostart_get,
            autostart::autostart_set,
            set_close_to_tray,
            set_private_session,
            private_session,
            tray_available,
            set_global_hotkeys,
            linux_limits,
            windows::aux_emit,
            set_global_hotkey_bindings,
            lastfm::lastfm_status,
            lastfm::lastfm_set_keys,
            lastfm::lastfm_set_service,
            sleep_inhibit::sleep_inhibit_web,
            lastfm::lastfm_begin_auth,
            lastfm::lastfm_finish_auth,
            lastfm::lastfm_logout,
            lastfm::lastfm_now_playing,
            lastfm::lastfm_scrobble,
            scrobble_clean::scrobble_preview,
            listenbrainz::listenbrainz_status,
            listenbrainz::listenbrainz_set_token,
            listenbrainz::listenbrainz_logout,
            listenbrainz::listenbrainz_now_playing,
            listenbrainz::listenbrainz_submit,
            remote::remote_start,
            remote::remote_stop,
            remote::remote_info,
            remote::remote_forget_devices,
            remote::remote_push,
            remote::remote_firewall_status,
            remote::remote_firewall_allow,
            portable::app_is_portable,
            portable::portable_update_install,
            auto_update::auto_update_supported,
            auto_update::auto_update_prepare,
            auto_update::update_check,
            auto_update::auto_update_forget,
            auto_update::auto_update_restart,
            browser_cookies::browser_profiles,
            browser_cookies::browser_import_session,
            local_api::local_api_start,
            local_api::local_api_stop,
            local_api::local_api_new_token,
            local_api::local_api_widget,
            notify::song_notify_blocked,
            share_card::save_share_card,
            system_color::system_accent,
            windows::glass_supported,
            fonts::system_fonts,
            autoeq::autoeq_search,
            autoeq::autoeq_fetch,
            autoeq::peq_parse,
            native_audio::zaudio_set_peq,
            native_audio::zaudio_song_tweaks,
            native_audio::zaudio_waveform,
            room::room_create,
            room::room_join,
            room::room_leave,
            room::room_get_code,
            room::room_get_port,
            room::room_peer_count,
            room::room_broadcast,
            dualsense::dualsense_start,
            dualsense::dualsense_stop,
            dualsense::dualsense_rescan,
            dualsense::dualsense_set_led,
            stream::track_stream_url,
            stream::zvideo_stream,
            downloads::downloads_list,
            downloads::downloads_open_folder,
            downloads::downloads_add,
            downloads::downloads_delete,
            downloads::downloads_clear,
            stream::stream_last_failure,
            quality::quality_set,
            quality::network_metered,
            marks::track_marks,
            comments::track_comments,
            stream::clear_stream_cache,
            stream::search_videos,
            stream::resolve_alternate_stream,
            deps::refresh_playback_deps,
            innertube::ytm_browse_page,
            innertube::ytm_mood_groups,
            innertube::ytm_playlist_page,
            innertube::ytm_playlist_suggestions,
            innertube::ytm_resolve_url,
            innertube::ytm_playlist_details,
            innertube::ytm_episode_about,
            innertube::ytm_credits,
            innertube::ytm_taste,
            innertube::ytm_taste_save,
            smart::own_mixes,
            innertube::ytm_next_queue,
            innertube::ytm_like_status,
            innertube::ytm_related,
            innertube::ytm_search,
            innertube::ytm_suggestions,
            innertube::guess::ytm_guess,
            innertube::ytm_explicit,
            innertube::set_restricted,
            region::content_regions,
            proxy::proxy_get,
            proxy::proxy_set,
            proxy::app_restart,
            region::set_content_region,
            innertube::ytm_signed_in,
            innertube::ytm_session,
            innertube::ytm_account,
            innertube::ytm_action,
            innertube::cover::playlist_cover,
            innertube::uploads::uploads_add,
            innertube::uploads::uploads_stop,
            innertube::releases::releases_follow,
            innertube::releases::releases_list,
            innertube::releases::releases_check,
            link_import::playlist_import_link,
            link_import::spotify_link_meta,
            user_plugins::user_plugins_list,
            user_plugins::user_plugins_install,
            user_plugins::user_plugins_set_enabled,
            user_plugins::user_plugins_remove,
            lyrics::lyrics_get,
            lyrics::lyrics_clear_cache,
            romanize::romanize_lyrics,
            i18n::ui_texts,
            romanize::furigana_lyrics,
            romanize::translate_lyrics,
            ytm_api::ytm_report_play,
            discord::cmd::discord_update_presence,
            discord::discord_clear_presence,
            discord::discord_disconnect,
            discord::discord_status,
            diag::diag_logs,
            report::diag_system,
            report::diag_ui_crash,
            safe_mode::safe_mode,
            safe_mode::safe_mode_leave,
            diag::nerd_stats,
            cast::cast_discover,
            cast::cast_connect,
            cast::cast_load,
            cast::cast_cmd,
            cast::cast_disconnect,
            relay::relay_status,
            relay::relay_set_server,
            relay::relay_remote_set,
            relay::relay_remote_reset,
            relay::relay_group_code,
            relay::relay_group_reset,
            relay::relay_group_join,
            relay::relay_group_leave,
            relay::relay_handoff_send,
            relay::relay_handoff_pull,
            karaoke::karaoke_status,
            karaoke::karaoke_install,
            karaoke::karaoke_set,
            karaoke::karaoke_limit,
            karaoke::karaoke_remove
        ]))
        .build(ctx)
        .unwrap_or_else(|e| {
            #[cfg(windows)]
            webview2_check::fatal(&e.to_string());
            #[cfg(not(windows))]
            panic!("error while building tauri application: {e}");
        })
        .run(|app_handle, event| {
            // okno schowane do zasobnika trzeba móc przywrócić z Docka i Findera
            #[cfg(target_os = "macos")]
            if let RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } = event
            {
                show_main_window(app_handle);
            }
            #[cfg(target_os = "macos")]
            if let RunEvent::Opened { urls } = &event {
                file_open::deliver(file_open::from_urls(urls));
            }
            if let RunEvent::ExitRequested {
                code: None, api, ..
            } = &event
            {
                if native_audio::is_headless() && !windows::is_shutting_down() {
                    api.prevent_exit();
                    return;
                }
            }
            if let RunEvent::Exit = event {
                report::closing();
                use tauri_plugin_global_shortcut::GlobalShortcutExt;
                let _ = app_handle.global_shortcut().unregister_all();
                windows::save_at_exit(app_handle);
                windows::close_auxiliary_windows(app_handle);
                // zamykany Windows zabiłby instalator w połowie; następne uruchomienie pobierze wersję od nowa
                if cfg!(windows) && !windows::is_shutting_down() {
                    auto_update::auto_update_forget();
                } else {
                    auto_update::apply_on_exit();
                }
                safe_mode::closed();
                report::close();
            }
        });
}

#[cfg(test)]
mod hotkey_tests {
    use super::*;

    #[test]
    fn only_the_installed_app_takes_system_shortcuts() {
        assert!(hotkeys_for("com.zenithplayer.desktop"));
        if std::env::var_os("ZENITH_HOTKEYS").is_none() {
            assert!(!hotkeys_for("com.zenithplayer.qa"));
            assert!(!hotkeys_for("com.zenithplayer.q3"));
        }
    }

    #[test]
    fn compositors_are_known_even_without_the_desktop_variable() {
        let env = |set: &'static [(&str, &str)]| {
            linux_desktop(move |k| {
                let hit = set.iter().find(|(n, _)| *n == k);
                hit.map(|(_, v)| v.to_string())
            })
        };
        assert_eq!(env(&[("SWAYSOCK", "/run/sway.sock")]), "sway");
        assert_eq!(env(&[("HYPRLAND_INSTANCE_SIGNATURE", "x")]), "hyprland");
        assert_eq!(
            env(&[("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")]),
            "ubuntu:gnome"
        );
        assert_eq!(env(&[]), "");
    }

    #[test]
    fn command_line_flags_map_to_player_actions() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            cli_action(&args(&["zenith", "--toggle"])),
            Some("toggle-play")
        );
        assert_eq!(cli_action(&args(&["zenith", "--like"])), Some("like"));
        assert_eq!(cli_action(&args(&["zenith", "--minimized"])), None);
        // pierwszy argument to ścieżka programu, nie polecenie
        assert_eq!(cli_action(&args(&["--next"])), None);
    }

    #[test]
    fn mac_asks_for_every_service_the_scan_browses() {
        // usługa spoza NSBonjourServices nie daje na macOS żadnych wyników ani błędu
        let plist = include_str!("../Info.plist");
        for code in [include_str!("cast.rs"), include_str!("renderer/airplay.rs")] {
            let at = code.find(".browse(\"").unwrap() + 9;
            let name = code[at..].split(".local").next().unwrap();
            assert!(plist.contains(&format!("<string>{name}</string>")));
        }
    }

    #[test]
    fn long_tray_text_is_cut_by_characters_not_bytes() {
        assert_eq!(clip("abcdef", 4), "abc…");
        assert_eq!(clip("zażółć", 6), "zażółć");
    }

    #[test]
    fn tray_shows_minutes_rounded_up_or_the_stop_mode() {
        let t = i18n::texts("en");
        assert_eq!(sleep_line((None, 61), &t), "Stops in 2 min");
        assert_eq!(sleep_line((None, 0), &t), "");
        let queue = sleep_line((Some("queue".into()), 0), &t);
        assert_eq!(queue, "Stops when the queue ends");
    }

    #[test]
    fn default_bindings_parse() {
        for (a, acc) in default_hotkey_bindings() {
            assert!(HOTKEY_ACTIONS.contains(&a.as_str()));
            if !acc.is_empty() {
                assert!(parse_accelerator(&acc).is_some(), "{acc}");
            }
        }
    }

    #[test]
    fn accelerator_parsing() {
        assert!(parse_accelerator("Ctrl+Shift+KeyP").is_some());
        assert!(parse_accelerator("Alt+F9").is_some());
        assert!(parse_accelerator("").is_none());
        assert!(parse_accelerator("Ctrl+Nope").is_none());
        assert!(
            parse_accelerator("Ctrl+KeyV").is_none(),
            "Ctrl+V must not be a global hotkey"
        );
        assert!(parse_accelerator("Ctrl+KeyC").is_none());
        assert!(parse_accelerator("Ctrl+KeyQ").is_none());
    }
}

#[cfg(test)]
mod aux_gate_tests {
    use super::*;
    use serde_json::json;
    use tauri::ipc::InvokeBody;

    #[test]
    fn small_windows_reach_only_their_own_commands() {
        let none = InvokeBody::Json(json!({}));
        assert!(aux_may("lyrics_get", &none));
        for c in ["remote_info", "local_api_new_token", "downloads_export"] {
            assert!(!aux_may(c, &none), "{c}");
        }
        let act = |e: &str| aux_may("ytm_action", &InvokeBody::Json(json!({ "endpoint": e })));
        assert!(act("like/like") && act("like/removelike"));
        assert!(!act("playlist/delete"));
        assert!(!aux_may("ytm_action", &none));
    }

    // samo `emit` pozwoliłoby małemu oknu wysłać głównemu polecenie lokalnego API
    #[test]
    fn small_windows_cannot_emit_events() {
        let aux: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/small-windows.json")).unwrap();
        for p in aux["permissions"].as_array().unwrap() {
            let p = p.as_str().unwrap_or_default();
            assert!(!p.contains("emit") && !["core:default", "core:event:default"].contains(&p));
        }
    }
}

#[cfg(test)]
mod login_sync_tests {
    use super::*;

    #[test]
    fn a_reset_during_login_sync_leaves_one_loop() {
        let slot = AtomicU64::new(0);
        assert!(claim_login_sync(&slot, 3));
        assert!(!claim_login_sync(&slot, 3));
        // po resecie nowe pokolenie przejmuje miejsce, a stara pętla kończąc się go nie zwalnia
        assert!(claim_login_sync(&slot, 5));
        release_login_sync(&slot, 3);
        assert!(!claim_login_sync(&slot, 5));
        release_login_sync(&slot, 5);
        assert!(claim_login_sync(&slot, 5));
    }
}

#[cfg(test)]
mod webhook_address {
    #[test]
    fn plain_http_stays_inside_the_home_network() {
        let home = |u: &str| super::in_home_network(&url::Url::parse(u).unwrap());
        for ok in [
            "http://localhost:5678/x",
            "http://127.0.0.1/x",
            "http://[::1]/x",
            "http://192.168.1.20:8123/api/webhook/a",
            "http://10.0.0.5/x",
            "http://homeassistant.local:8123/api/webhook/a",
            "http://nas/x",
            "http://[fd00::1]/x",
        ] {
            assert!(home(ok), "{ok}");
        }
        for far in [
            "http://example.com/x",
            "http://8.8.8.8/x",
            "http://192.168.1.20.example.com/x",
            "http://local.example.com/x",
            "http://[2001:db8::1]/x",
        ] {
            assert!(!home(far), "{far}");
        }
    }
}

#[cfg(test)]
mod command_threads {
    use std::path::Path;

    fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                sources(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push((
                    p.display().to_string(),
                    std::fs::read_to_string(&p).unwrap(),
                ));
            }
        }
    }

    // komenda bez async działa na wątku okna, więc dysk, DPAPI czy rejestr zamrażają interfejs na czas operacji
    #[test]
    fn commands_that_touch_the_disk_or_secrets_run_off_the_window_thread() {
        const IO: [&str; 9] = [
            "std::fs::",
            "secret_store::",
            "write_atomic",
            "save(",
            "save_",
            "load(&app",
            "load_or_new_token",
            "opener()",
            "resolve_cookies",
        ];
        let mut files = Vec::new();
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut bad = Vec::new();
        for (file, text) in &files {
            let lines: Vec<&str> = text.lines().collect();
            for (i, l) in lines.iter().enumerate() {
                if !matches!(l.trim(), "#[tauri::command]" | "#[command]") {
                    continue;
                }
                let Some(sig) = lines[i + 1..].iter().position(|l| l.contains("fn ")) else {
                    continue;
                };
                let start = i + 1 + sig;
                if lines[start].contains("async fn") {
                    continue;
                }
                let end = lines[start..].iter().position(|l| *l == "}").unwrap_or(0);
                let body = lines[start..=start + end].join("\n");
                if IO.iter().any(|k| body.contains(k)) {
                    bad.push(format!("{file}: {}", lines[start].trim()));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
