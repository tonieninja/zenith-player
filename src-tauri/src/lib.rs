mod app_icon;
mod audio_export;
mod auth_store;
mod autoeq;
mod autostart;
mod backup;
mod browser_cookies;
mod cast;
pub use cast::{
    cast_discover, connect_native as cast_connect, disconnect as cast_disconnect,
    live as cast_live, pair_finish as cast_pair_finish, pair_start as cast_pair_start,
    Device as CastDevice, Status as CastStatus,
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
    keep_signed_in as session_keep, logout_native as logout, persist_native as session_persist,
    remember_native as account_remember, restore_native as session_restore,
    rotate as session_rotate, switch_native as account_switch,
    use_channel_native as account_use_channel, AccountInfo, Identity, LOGIN_PROFILE_DIR,
};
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
    artist_key, db_artist_plays, db_clear_plays, db_disliked, db_notice, db_own_plays, db_rate,
    db_recent, db_retry, now_ms, played_today, recent_plays, shrink as shrink_db, taste_discover,
    taste_profile, title_key, Cand, Health as DbHealth, OwnPlays, RecentPlay,
    CHANGED as DB_CHANGED,
};
pub use deeplink::deeplink_register;
pub use diag::Level as LogLevel;
pub use discord::discord_status;
pub use discover::{discover_ready, discover_section};
pub use downloads::{
    downloads_add, downloads_clear, downloads_delete, downloads_folder, downloads_list,
    downloads_open_native, folder_path as download_dir, is_downloaded, only_saved, DownloadMeta,
    FOLDER as DOWNLOAD_DIR, ONLY as ONLY_SAVED,
};
pub use dualsense::{dualsense_set_led, dualsense_start, dualsense_stop};
pub use export_file::{image_file, playlist_file, save_text_as};
pub use fonts::system_fonts;
pub use friends::{friends_ready, friends_section};
pub use karaoke::parts as practice;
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
    lib_collection_add, lib_collection_delete, lib_collection_hide, lib_collection_move,
    lib_collection_remove, lib_collection_restore, lib_collection_save, lib_collections,
    lib_collections_with, lib_query, lib_set_tags, lib_tags, lib_track_tags, local_midnight,
    local_offset, today_local, Query as LibQuery, TrackIn as LibTrackIn,
};
pub use link_import::{link_meta_native, other_link, playlist_import_link_native};
pub use listenbrainz::{
    listenbrainz_logout, listenbrainz_set_token, listenbrainz_status, ListenbrainzStatus,
};
pub use local_api::{local_api_new_token, local_api_start, local_api_stop, local_api_widget};
pub use local_files::{
    is_local_id, local_browse, local_list, local_open_dropped, local_page, local_scan,
    local_status, pick_file_blocking, pick_folder_blocking, FOLDER as LOCAL_FOLDER,
    PAGE as LOCAL_PAGE,
};
pub use local_tags::{local_tags, local_tags_save, Tags as FileTags};
pub use login_nav::{
    decide_str as login_decide, is_finish_str as login_finished, user_agent as login_user_agent,
    NavDecision as LoginNav,
};
pub use lounge::{lounge_start, lounge_status, lounge_stop, LoungeStatus};
pub use m3u::import as m3u_import;
pub use notify::{song_notify_blocked, COVER as NOTIFY_COVER, FRONT as NOTIFY_FRONT};
pub use openrgb::lights;
pub use other_apps::{other_app_plays, other_apps, Found as OtherApp};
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
pub use rhythm::listening_rhythm;
pub use romanize::{furigana_lyrics, known_langs, romanize_lyrics, translate_lyrics, KNOWN_LANGS};
pub use safe_mode::{
    begin as safe_mode_begin, closed as safe_mode_closed, leave as safe_mode_forget,
    on as safe_mode_on, started as safe_mode_started, ui_ready as safe_mode_ready,
};
pub use scrobble_clean::{scrobble_preview, Listen as ScrobbleListen};
pub use smart::{lib_smart_pending, own_mixes, smart_artist, smart_liked, Rule as SmartRule};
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
pub mod pace;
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
pub mod rt;
pub mod rules;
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
pub use app_icon::{custom as custom_app_icon, from_file as app_icon_from_file};
pub use desktop::{glass as window_glass, glass_supported};
pub use system_color::system_accent;
#[cfg(windows)]
pub use system_color::{light_taskbar, sight};
mod takeout;
mod transfer;
pub mod updater;
pub mod user_plugins;
mod vault;
#[cfg(windows)]
mod webview2_check;
#[cfg(windows)]
pub use desktop::set_app_id;
#[cfg(windows)]
pub use webview2_check::ensure as webview2_ready;
mod win_proxy;
mod ytm_api;

pub(crate) use perf::mark;

/// Tekst spakowany przez build.rs.
pub fn unpack(packed: &[u8]) -> String {
    std::io::read_to_string(flate2::read::DeflateDecoder::new(packed)).expect("packed by build.rs")
}

pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

// Home Assistant i podobne stoją w domu pod zwykłym http; przez internet tytuły szłyby otwartym tekstem
fn in_home_network(url: &url::Url) -> bool {
    match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Some(url::Host::Ipv6(ip)) => {
            ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local()
        }
        Some(url::Host::Domain(name)) => {
            // „localhost.” z kropką na końcu to ten sam komputer
            let name = name.trim_end_matches('.');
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
        // adres webhooka sam jest hasłem
        .map_err(|e| e.without_url().to_string())?;
    Ok(res.status().as_u16())
}

fn debug_log_enabled() -> bool {
    std::env::var_os("ZENITH_DEBUG").is_some()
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
        "--window" => Some("show-window"),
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
    } else if action == "swap-output" {
        native_audio::swap_output();
    } else if native_audio::is_headless() {
        native_audio::headless::action(action);
    } else {
        host::deliver("zenith-tray-action", action, false);
    }
}

/// Okno Slinta rozmawia z zasobnikiem tylko po D-Bus, więc stary XEmbed (i3bar, tint2) mu nie wystarczy.
#[cfg(target_os = "linux")]
pub fn sni_host_present() -> bool {
    let has = || -> zbus::Result<bool> {
        let conn = zbus::blocking::Connection::session()?;
        let dbus = zbus::blocking::fdo::DBusProxy::new(&conn)?;
        Ok(dbus.name_has_owner("org.kde.StatusNotifierWatcher".try_into()?)?)
    };
    has().unwrap_or(true)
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
        Some("album") => t.get("sleepStopsAtAlbumEnd").into(),
        Some("queue") => t.get("sleepStopsAtQueueEnd").into(),
        _ if left > 0 => t
            .get("sleepStopsIn")
            .replace("{n}", &left.div_ceil(60).to_string()),
        _ => String::new(),
    }
}

/// Silnik przestaje zapisywać i wysyłać odsłuchy, a status w Discordzie gaśnie i wraca od razu.
pub fn set_private_engine(on: bool) {
    native_audio::set_private(on);
    if on {
        crate::rt::spawn(async {
            let _ = discord::discord_clear_presence().await;
        });
    } else {
        native_audio::headless::discord_refresh();
    }
}

fn private_session() -> bool {
    native_audio::is_private()
}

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
        ("quick-search".into(), String::new()),
        ("show-window".into(), String::new()),
        ("swap-output".into(), String::new()),
    ]
}

/// Skróty z ustawień (`zenith_global_hotkeys`) na domyślnych.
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

/// Bez wpisu to profil z 4.x, a tam skróty globalne były włączone wszędzie poza Linuksem; nowy ma je wyłączone.
pub fn hotkeys_enabled(identifier: &str) -> bool {
    prefs::plugin_flag("global-hotkeys").unwrap_or(!cfg!(target_os = "linux"))
        && hotkeys_for(identifier)
}

/// Na natywnym Waylandzie skróty przyjmuje tylko portal pulpitu; pusta lista oddaje mu je z powrotem.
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

pub fn parse_accelerator(acc: &str) -> Option<global_hotkey::hotkey::HotKey> {
    let acc = acc.trim();
    if acc.is_empty() || is_reserved_accelerator(acc) {
        return None;
    }
    acc.parse::<global_hotkey::hotkey::HotKey>().ok()
}

// natywny Wayland: brak globalnych skrótów, pozycji okien i „zawsze na wierzchu”
pub fn native_wayland() -> bool {
    cfg!(target_os = "linux")
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
        // GTK bierze pierwszy backend z listy, więc „x11,wayland” to X11
        && !std::env::var("GDK_BACKEND").is_ok_and(|b| b.starts_with("x11"))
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

fn linux_limits() -> LinuxLimits {
    let wayland = native_wayland();
    #[cfg(target_os = "linux")]
    let (pins, hotkeys) = (
        desktop::KWIN_PINS.load(std::sync::atomic::Ordering::SeqCst),
        !wayland || portal_hotkeys::works(),
    );
    #[cfg(not(target_os = "linux"))]
    let (pins, hotkeys) = (true, true);
    LinuxLimits {
        no_pin: (wayland && !pins).then(|| linux_desktop(|k| std::env::var(k).ok())),
        no_hotkeys: !hotkeys,
        no_pad: dualsense::DENIED.load(std::sync::atomic::Ordering::SeqCst),
        no_keyring: vault::missing(),
    }
}

pub fn linux_limits_now() -> LinuxLimits {
    linux_limits()
}

// kopia testowa trzymała skróty systemowe i zainstalowany Zenith dostawał przy starcie „already registered”
pub fn hotkeys_for(identifier: &str) -> bool {
    identifier == "com.zenithplayer.desktop" || std::env::var_os("ZENITH_HOTKEYS").is_some()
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

/// Koniec procesu: pozycja i liczniki do pliku stanu, potem dziennik zamknięcia.
pub fn stop_engine() {
    report::closing();
    native_audio::headless::save_on_quit();
    openrgb::quit();
    let _ = dualsense_stop();
    native_audio::vst::quit();
    report::close();
}

/// Wszystko poza oknem; woła to każda warstwa UI zaraz po `host::install`.
pub fn start_engine() {
    if let Ok(dir) = host::log_dir() {
        let closed = report::init(&dir);
        crash::init(&dir, closed);
        crash_send::start(&dir);
    }
    crash::watch_main(host::on_main);
    #[cfg(target_os = "linux")]
    if native_wayland() {
        desktop::kwin_pin_aux_windows();
    }
    portable::cleanup_old_exe();
    cover_cache::init();
    if let Ok(dir) = host::cache_dir() {
        native_audio::set_spool_dir(dir.join("audio"));
    }
    downloads::init();
    db::init();
    from4::run();
    #[cfg(windows)]
    crash_send::take_installer_choice();
    innertube::restore_restricted();
    region::restore();
    quality::restore();
    // odszyfrowanie loginu trwa, a na Linuksie pęk kluczy może zapytać o hasło
    std::thread::spawn(media_server::init);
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
        deeplink::repair();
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
    native_audio::vst::init();
    native_audio::init();
    power::init();
}

/// Na samym początku procesu okna: log paniki, tożsamość dla Windows i proxy, zanim powstanie pierwszy klient HTTP.
pub fn prepare(id: &str) {
    report::install_panic_hook();
    #[cfg(windows)]
    desktop::set_app_id(id);
    proxy::init(id);
    win_proxy::init();
}

/// MSI przy odinstalowaniu (wix/main.wxs): wpisy, które zakłada aplikacja, a nie instalator.
fn uninstalled() -> bool {
    let asked = std::env::args().nth(1).as_deref() == Some("--uninstalled");
    #[cfg(windows)]
    if let (true, Ok(exe)) = (asked, std::env::current_exe()) {
        autostart::forget(&exe);
        deeplink::forget(&exe);
    }
    asked
}

/// Proces potomny (piaskownica JS, separacja karaoke) uruchamia ten sam exe; true = to on i już skończył.
pub fn run_child() -> bool {
    uninstalled()
        || js_box::run_child()
        || ytdlp::run_child()
        || karaoke::run_child()
        || spotify_source::run_child()
        || native_audio::vst::run_scan()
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
        assert_eq!(
            cli_action(&args(&["zenith", "--window"])),
            Some("show-window")
        );
        assert_eq!(cli_action(&args(&["zenith", "--minimized"])), None);
        // pierwszy argument to ścieżka programu, nie polecenie
        assert_eq!(cli_action(&args(&["--next"])), None);
    }

    #[test]
    fn mac_asks_for_every_service_the_scan_browses() {
        // usługa spoza NSBonjourServices nie daje na macOS żadnych wyników ani błędu
        let plist = include_str!("../Info.plist");
        for code in [
            include_str!("cast.rs"),
            include_str!("renderer/airplay.rs"),
            include_str!("renderer/fcast.rs"),
        ] {
            let at = code.find("browse(\"_").unwrap() + 8;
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
        for (_, acc) in default_hotkey_bindings() {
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
