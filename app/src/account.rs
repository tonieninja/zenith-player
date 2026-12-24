// Konto Google w oknie: ciasteczka z okna logowania (WebView, tak jak przy tokenach w potoken.rs) idą do sesji silnika.
use crate::toast::Tone;
use crate::ui::{SetItem, SetRow};
use serde_json::Value;
use slint::{ComponentHandle, Image, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use std::time::Duration;
use zenith_player_lib::{self as zp, prefs};

const REMEMBER: &str = "zenith_remember_login";
// open_google_login czekał 280 ms po stronie YouTube, bo ciasteczka sesji dochodzą chwilę po załadowaniu
const CAPTURE_DELAY: Duration = Duration::from_millis(280);
const CAPTURE_TRIES: u32 = 10;

#[derive(Clone, Default)]
struct Profile {
    name: String,
    email: String,
    avatar_url: String,
}

struct Login {
    webview: wry::WebView,
    #[cfg(not(target_os = "linux"))]
    _host: crate::ui::LoginHost,
    #[cfg(target_os = "linux")]
    host: gtk::Window,
    #[cfg(target_os = "linux")]
    _pump: slint::Timer,
    _context: wry::WebContext,
}

thread_local! {
    static LOGIN: RefCell<Option<Login>> = const { RefCell::new(None) };
    static CAPTURE: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    static PROFILE: RefCell<Option<Profile>> = const { RefCell::new(None) };
    static AVATAR: RefCell<Image> = RefCell::default();
    // None = lista zamknięta, Some = profile przeglądarek
    static BROWSERS: RefCell<Option<Vec<zp::BrowserProfile>>> = const { RefCell::new(None) };
    // sesja zaczęła się bez konta, więc po zalogowaniu pytamy o bibliotekę z tego komputera
    static GUEST: Cell<bool> = const { Cell::new(false) };
    static BUSY: Cell<Option<usize>> = const { Cell::new(None) };
    // numer próby logowania; „Anuluj” go podnosi, bo okno powstaje dopiero po chwili
    static TRY: Cell<u32> = const { Cell::new(0) };
    static ERROR: RefCell<String> = RefCell::default();
    // lista kanałów pod wierszem „Zmień kanał”; None, dopóki nikt jej nie otworzył
    static CHANNELS: RefCell<Option<Channels>> = const { RefCell::new(None) };
    // awatary w kolejności CHANNELS; znikają razem z listą
    static FACES: RefCell<Vec<Image>> = const { RefCell::new(Vec::new()) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub fn remember() -> bool {
    prefs::value(REMEMBER).as_deref() != Some("0")
}

pub fn signed_in() -> bool {
    zp::innertube::signed_in_native()
}

/// Start: sesja z pliku (tylko z „zapamiętaj logowanie”) zanim cokolwiek zapyta YouTube Music.
pub fn boot() {
    match zp::session_restore(remember()) {
        Ok(_) => {}
        Err(e) if e.contains("keyring") => {
            slint::Timer::single_shot(Duration::from_secs(2), || {
                crate::toast::push_for(&tr("keyringLocked"), Tone::Error, 12_000)
            });
        }
        Err(e) => zp::diag::warn(format!("[app] restoring the sign-in: {e}")),
    }
    zp::session_keep();
    if signed_in() {
        load_profile();
    } else {
        GUEST.set(true);
    }
}

thread_local! {
    // rośnie z każdą zmianą konta: spóźniony profil zapisałby cudzą sesję pod swoją nazwą
    static GEN: Cell<u64> = const { Cell::new(0) };
    static EXPIRED: Cell<bool> = const { Cell::new(false) };
}

/// Ciasteczka są, ale Google ich już nie uznaje.
pub fn expired() -> bool {
    EXPIRED.get()
}

/// Nazwa, e-mail i awatar; konto trafia na listę do przełączania.
fn load_profile() {
    let gen = GEN.get();
    zp::rt::spawn(async move {
        let ask = || async {
            let got = zp::innertube::account_native().await;
            let out = got.is_none() && zp::innertube::session_native().await == "out";
            (got, out)
        };
        let (mut got, mut out) = ask().await;
        // świeże ciasteczka potrafią przywrócić sesję, którą YouTube przed chwilą odrzucił
        if out && zp::session_rotate().await {
            (got, out) = ask().await;
        }
        let profile = got.map(|v: Value| Profile {
            name: v["name"].as_str().unwrap_or_default().to_string(),
            email: v["email"].as_str().unwrap_or_default().to_string(),
            avatar_url: v["avatarUrl"].as_str().unwrap_or_default().to_string(),
        });
        let bytes = match profile.as_ref().map(|p| p.avatar_url.clone()) {
            Some(url) if !url.is_empty() => zp::cover_cache::get(72, url).await.ok(),
            _ => None,
        };
        let pixels = bytes.and_then(|b| crate::covers::fit(&b, 72, 72, 1.0));
        let _ = slint::invoke_from_event_loop(move || {
            if GEN.get() != gen {
                return;
            }
            if out && !EXPIRED.replace(true) {
                crate::toast::push(&tr("sessionExpired"), Tone::Error);
                crate::library::session_expired();
            }
            if let Some(p) = &profile {
                let saved = zp::account_remember(&p.name, &p.email, &p.avatar_url, remember());
                if let Err(e) = saved {
                    zp::diag::warn(format!("[app] remembering the account: {e}"));
                }
            }
            PROFILE.with(|s| *s.borrow_mut() = profile);
            AVATAR.with(|a| *a.borrow_mut() = pixels.map(Image::from_rgb8).unwrap_or_default());
            crate::settings::refresh();
            crate::topbar::refresh();
        });
    });
}

/// Po zmianie konta wszystko, co pochodzi z konta, wczytuje się od nowa.
fn changed() {
    GEN.set(GEN.get() + 1);
    EXPIRED.set(false);
    PROFILE.with(|s| *s.borrow_mut() = None);
    CHANNELS.with(|c| *c.borrow_mut() = None);
    FACES.with(|f| f.borrow_mut().clear());
    AVATAR.with(|a| *a.borrow_mut() = Image::default());
    zp::stream::clear_stream_cache();
    crate::home::load();
    crate::sidebar::drop_user();
    crate::sidebar::load_user();
    crate::library::forget_likes();
    crate::library::account_changed();
    crate::autodl::account_changed();
    crate::explore::watch_releases();
    crate::settings::refresh();
    crate::topbar::refresh();
    if signed_in() {
        load_profile();
        if GUEST.replace(false) {
            crate::collection::offer_guest_library();
        }
    } else {
        GUEST.set(true);
    }
}

/// Sieć wróciła: profil, którego start bez sieci nie wczytał.
pub fn online() {
    if signed_in() && PROFILE.with(|p| p.borrow().is_none()) {
        load_profile();
        crate::sidebar::load_user();
    }
}

/// „nazwa · e-mail” bieżącego konta.
pub fn line() -> Option<String> {
    PROFILE.with(|p| {
        let p = p.borrow();
        let p = p.as_ref()?;
        Some(if p.email.is_empty() {
            p.name.clone()
        } else {
            format!("{} · {}", p.name, p.email)
        })
    })
}

// --- okno logowania ---

/// open_google_login: otwarte okno tylko wraca na wierzch; `fresh` (inne konto) czyści profil okna.
pub fn open(fresh: bool) {
    if LOGIN.with(|l| l.borrow().is_some()) {
        focus();
        return;
    }
    let Ok(dir) = zp::host::data_dir().map(|d| d.join(zp::LOGIN_PROFILE_DIR)) else {
        return;
    };
    if fresh {
        let _ = std::fs::remove_dir_all(&dir);
    }
    if let Err(e) = std::fs::create_dir_all(&dir) {
        zp::diag::warn(format!("[app] login profile: {e}"));
        return;
    }
    crate::topbar::login_busy(true);
    let attempt = TRY.get() + 1;
    TRY.set(attempt);
    #[cfg(windows)]
    let _ = slint::spawn_local(async move {
        // instalator nie przerywa się bez WebView2, więc brakujący dochodzi dopiero tutaj
        match zp::rt::spawn_blocking(zp::webview2_ready).await {
            Ok(true) if TRY.get() == attempt => build(dir, attempt),
            _ => settle(attempt, Err("no WebView2".into())),
        }
    });
    #[cfg(not(windows))]
    build(dir, attempt);
}

/// „Anuluj” na nakładce logowania.
pub fn cancel_login() {
    close();
}

fn settle(attempt: u32, made: Result<Login, String>) {
    if TRY.get() != attempt {
        return made.map(hide).unwrap_or_default();
    }
    match made {
        Ok(login) => LOGIN.with(|l| *l.borrow_mut() = Some(login)),
        Err(e) => {
            crate::topbar::login_busy(false);
            zp::diag::warn(format!("[app] login window: {e}"));
            crate::toast::push(&tr("loginFailed"), Tone::Error);
        }
    }
}

fn builder(context: &mut wry::WebContext) -> wry::WebViewBuilder<'_> {
    let b = wry::WebViewBuilder::new_with_web_context(context)
        .with_url(
            "https://accounts.google.com/ServiceLogin?service=youtube&passive=true\
             &continue=https%3A%2F%2Fmusic.youtube.com%2F",
        )
        .with_user_agent(zp::login_user_agent())
        .with_background_color((12, 14, 20, 255))
        .with_navigation_handler(|url| match zp::login_decide(&url) {
            zp::LoginNav::Allow => true,
            zp::LoginNav::OpenExternal => {
                let _ = open::that_detached(&url);
                false
            }
            zp::LoginNav::Block => false,
        })
        // „Pomoc” i podobne linki w nowej karcie idą do przeglądarki, a nie do okna bez paska adresu
        .with_new_window_req_handler(|url, _| {
            if zp::login_decide(&url) != zp::LoginNav::Block {
                let _ = open::that_detached(&url);
            }
            wry::NewWindowResponse::Deny
        })
        .with_download_started_handler(|_, _| false)
        .with_on_page_load_handler(|event, url| {
            if matches!(event, wry::PageLoadEvent::Finished) && zp::login_finished(&url) {
                let _ = slint::invoke_from_event_loop(|| schedule_capture(0));
            }
        });
    let proxy = zp::proxy_url();
    // bez własnych argumentów wry wyłącza SmartScreen, a z nimi pomija proxy, więc idzie ono tędy
    #[cfg(windows)]
    let b = wry::WebViewBuilderExtWindows::with_additional_browser_args(b, browser_args(proxy.as_deref()));
    with_proxy(b, proxy.as_deref())
}

#[cfg(windows)]
fn browser_args(proxy: Option<&str>) -> String {
    match proxy.and_then(proxy_config) {
        Some(wry::ProxyConfig::Http(e)) => format!("--proxy-server=http://{}:{}", e.host, e.port),
        Some(wry::ProxyConfig::Socks5(e)) => format!("--proxy-server=socks5://{}:{}", e.host, e.port),
        None => String::new(),
    }
}

// macOS przyjmuje proxy w WebView dopiero od wersji 14, więc tam działa proxy systemu (proxy::through)
pub fn with_proxy<'a>(b: wry::WebViewBuilder<'a>, url: Option<&str>) -> wry::WebViewBuilder<'a> {
    match url.and_then(proxy_config) {
        Some(cfg) if !cfg!(target_os = "macos") => b.with_proxy_config(cfg),
        _ => b,
    }
}

fn proxy_config(url: &str) -> Option<wry::ProxyConfig> {
    let (scheme, rest) = url.split_once("://")?;
    let hostport = rest.rsplit('@').next()?.trim_end_matches('/');
    let (host, port) = hostport.rsplit_once(':')?;
    let end = wry::ProxyEndpoint {
        host: host.to_string(),
        port: port.to_string(),
    };
    match scheme {
        "http" | "https" => Some(wry::ProxyConfig::Http(end)),
        s if s.starts_with("socks5") => Some(wry::ProxyConfig::Socks5(end)),
        _ => None,
    }
}

#[cfg(not(target_os = "linux"))]
fn build(dir: std::path::PathBuf, attempt: u32) {
    use i_slint_backend_winit::WinitWindowAccessor;
    use slint::ComponentHandle;
    let host = match crate::ui::LoginHost::new() {
        Ok(h) => h,
        Err(e) => return settle(attempt, Err(e.to_string())),
    };
    host.set_title_text(tr("loginWindowTitle").into());
    host.window().on_close_requested(move || {
        let _ = slint::invoke_from_event_loop(move || cancelled(attempt));
        slint::CloseRequestResponse::HideWindow
    });
    // winit tworzy okno dopiero w następnym obiegu pętli, a WebView2 potrzebuje gotowego HWND
    let made = host.show().map_err(|e| e.to_string()).and_then(|()| {
        slint::spawn_local(async move {
            let made = match host.window().winit_window().await {
                Ok(win) => {
                    let mut context = wry::WebContext::new(Some(dir));
                    builder(&mut context)
                        .build(&*win)
                        .map(|webview| Login {
                            webview,
                            _host: host.clone_strong(),
                            _context: context,
                        })
                        .map_err(|e| e.to_string())
                }
                Err(e) => Err(e.to_string()),
            };
            // pokazane okno trzyma się samo, więc bez tego puste zostałoby na ekranie
            if made.is_err() {
                let _ = host.hide();
            }
            settle(attempt, made);
        })
        .map(drop)
        .map_err(|e| e.to_string())
    });
    if let Err(e) = made {
        settle(attempt, Err(e));
    }
}

// Okno Slinta (winit) nie ma GTK, którego wymaga webkit2gtk, więc na Linuksie logowanie ma własne okno GTK.
#[cfg(target_os = "linux")]
fn build(dir: std::path::PathBuf, attempt: u32) {
    settle(attempt, build_gtk(dir, attempt));
}

#[cfg(target_os = "linux")]
fn build_gtk(dir: std::path::PathBuf, attempt: u32) -> Result<Login, String> {
    use gtk::prelude::*;
    use wry::WebViewBuilderExtUnix;
    gtk::init().map_err(|e| e.to_string())?;
    let host = gtk::Window::new(gtk::WindowType::Toplevel);
    host.set_title(&tr("loginWindowTitle"));
    host.set_default_size(500, 700);
    host.set_position(gtk::WindowPosition::Center);
    host.connect_delete_event(move |_, _| {
        let _ = slint::invoke_from_event_loop(move || cancelled(attempt));
        gtk::glib::Propagation::Stop
    });
    let mut context = wry::WebContext::new(Some(dir));
    let webview = builder(&mut context)
        .build_gtk(&host)
        .map_err(|e| e.to_string())?;
    host.show_all();
    let pump = slint::Timer::default();
    pump.start(slint::TimerMode::Repeated, Duration::from_millis(16), || {
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
    });
    Ok(Login {
        webview,
        host,
        _pump: pump,
        _context: context,
    })
}

fn focus() {
    #[cfg(target_os = "linux")]
    LOGIN.with(|l| {
        if let Some(l) = l.borrow().as_ref() {
            use gtk::prelude::*;
            l.host.present();
        }
    });
    #[cfg(not(target_os = "linux"))]
    LOGIN.with(|l| {
        if let Some(l) = l.borrow().as_ref() {
            use slint::ComponentHandle;
            let _ = l._host.show();
            let _ = l.webview.focus();
        }
    });
}

/// Okno zamknięte krzyżykiem, zanim konto się zalogowało.
fn cancelled(attempt: u32) {
    if TRY.get() == attempt {
        close();
        crate::toast::push(&tr("loginCancelled"), Tone::Info);
    }
}

fn close() {
    crate::topbar::login_busy(false);
    TRY.set(TRY.get() + 1);
    CAPTURE.with(|c| c.borrow_mut().take());
    if let Some(l) = LOGIN.with(|l| l.borrow_mut().take()) {
        hide(l);
    }
}

fn hide(login: Login) {
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::*;
        // SAFETY: nikt poza nami go nie używa; close() zostawia okno, bo obsługa „delete” wstrzymuje zamknięcie
        unsafe { login.host.destroy() };
        // zegar pompy ginie razem z oknem, więc zniknięcie trzeba wysłać do serwera okien tutaj
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        use slint::ComponentHandle;
        let _ = login._host.hide();
    }
}

/// queue_login_capture i schedule_login_cookie_sync: kilka prób co sekundę, aż ciasteczka konta dojdą.
fn schedule_capture(attempt: u32) {
    let delay = if attempt == 0 {
        CAPTURE_DELAY
    } else {
        Duration::from_secs(1)
    };
    let t = slint::Timer::default();
    t.start(slint::TimerMode::SingleShot, delay, move || capture(attempt));
    CAPTURE.with(|c| *c.borrow_mut() = Some(t));
}

fn capture(attempt: u32) {
    let cookies = LOGIN.with(|l| l.borrow().as_ref().map(|l| l.webview.cookies()));
    let Some(cookies) = cookies else { return };
    let raw: Vec<zp::RawCookie> = cookies
        .unwrap_or_default()
        .into_iter()
        .map(|c| zp::RawCookie {
            name: c.name().to_string(),
            value: c.value().to_string(),
            host: c.domain().unwrap_or_default().to_string(),
            path: c.path().unwrap_or("/").to_string(),
            secure: c.secure().unwrap_or(false),
            http_only: c.http_only().unwrap_or(false),
        })
        .collect();
    if zp::login_cookies(raw).unwrap_or(false) {
        signed(true);
    } else if attempt + 1 < CAPTURE_TRIES {
        schedule_capture(attempt + 1);
    } else {
        crate::toast::push(&tr("loginFailed"), Tone::Error);
    }
}

fn save_session() {
    if let Err(e) = zp::session_persist() {
        zp::diag::warn(format!("[app] saving the sign-in: {e}"));
        // bez zapisu po restarcie trzeba się zalogować od nowa, więc mówimy o tym od razu
        if !e.contains("no auth cookies") {
            crate::toast::push(&tr("sessionSaveFailed"), Tone::Error);
        }
    }
}

/// Nowa sesja: zapis do pliku tylko z „zapamiętaj logowanie”, potem wszystko z konta od nowa.
fn signed(from_window: bool) {
    if remember() {
        save_session();
    }
    if from_window {
        close();
    }
    changed();
    crate::toast::push(&tr("loginSuccess"), Tone::Success);
    ask_history();
    // biblioteka bywa na koncie marki, a logowanie wybiera zawsze główny kanał
    channels_load(true);
}

/// Bez wysyłania historii rekomendacje YouTube Music nie uczą się z tego, co gra Zenith; pytanie raz.
fn ask_history() {
    const ASKED: &str = "zenith_ytm_history_asked";
    if crate::settings::plugin_on("ytm-history") || prefs::value(ASKED).is_some() {
        return;
    }
    prefs::put(ASKED, "1");
    crate::toast::push_action(&tr("ytmHistoryAsk"), Tone::Info, 15_000, &tr("ytmHistoryAskYes"), |_| {
        crate::settings::set_plugin_on("ytm-history", true);
        crate::sound::apply();
        crate::settings::refresh();
    });
}


#[derive(Clone)]
enum Channels {
    Loading,
    Failed,
    Ready(Vec<Value>),
}

/// `offer`: po zalogowaniu lista pokazuje się tylko przy kilku kanałach, razem z toastem prowadzącym do niej.
pub fn channels_load(offer: bool) {
    if !offer {
        CHANNELS.with(|c| *c.borrow_mut() = Some(Channels::Loading));
        crate::settings::refresh();
    }
    let gen = GEN.get();
    let task = zp::rt::spawn(zp::innertube::channels::account_channels_native());
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        // po zmianie konta byłyby to kanały poprzedniego
        if GEN.get() != gen {
            return;
        }
        let list: Vec<Value> = got
            .ok()
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        if offer {
            if list.len() > 1 {
                faces_load(&list);
                CHANNELS.with(|c| *c.borrow_mut() = Some(Channels::Ready(list)));
                crate::toast::push_action(&tr("accountChannelsDesc"), Tone::Info, 15_000, &tr("accountChannels"), |w| {
                    w.global::<crate::ui::Nav>().invoke_go("settings:account:google-account".into());
                });
            }
            return;
        }
        faces_load(&list);
        let state = if list.is_empty() { Channels::Failed } else { Channels::Ready(list) };
        CHANNELS.with(|c| *c.borrow_mut() = Some(state));
        crate::settings::refresh();
    });
}

fn faces_load(list: &[Value]) {
    FACES.with(|f| f.borrow_mut().clear());
    let urls: Vec<String> = list.iter().map(|c| s(c, "avatar")).collect();
    let task = zp::rt::spawn(async move {
        let mut out = Vec::new();
        for url in urls {
            let bytes = zp::cover_cache::get(72, url).await.ok();
            out.push(bytes.and_then(|b| crate::covers::fit(&b, 72, 72, 1.0)));
        }
        out
    });
    let _ = slint::spawn_local(async move {
        let Ok(got) = task.await else { return };
        let faces = got.into_iter().map(|p| p.map(Image::from_rgb8).unwrap_or_default());
        FACES.with(|f| *f.borrow_mut() = faces.collect());
        crate::settings::refresh();
    });
}

fn channel_row() -> SetRow {
    let state = CHANNELS.with(|c| c.borrow().clone());
    let (desc, button, list) = match state {
        None => (tr("accountChannelsDesc"), tr("accountChannels"), Vec::new()),
        Some(Channels::Loading) => (tr("accountChannelsLoading"), tr("working"), Vec::new()),
        Some(Channels::Failed) => (tr("accountChannelsFailed"), tr("retry"), Vec::new()),
        Some(Channels::Ready(l)) => (
            tr(if l.len() > 1 { "accountChannelsDesc" } else { "accountChannelsOne" }),
            tr("accountChannels"),
            l,
        ),
    };
    let faces = FACES.with(|f| f.borrow().clone());
    let items: Vec<SetItem> = list
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let sub: Vec<&str> = ["handle", "email"]
                .iter()
                .filter_map(|k| c[*k].as_str().filter(|s| !s.is_empty()))
                .collect();
            let active = c["active"].as_bool() == Some(true);
            SetItem {
                title: if active { format!("{} ✓", s(c, "name")) } else { s(c, "name") }.into(),
                note: sub.join(" • ").into(),
                button: if active { String::new() } else { tr("accountUse") }.into(),
                lead: true,
                icon: faces.get(i).cloned().unwrap_or_default(),
                ..SetItem::default()
            }
        })
        .collect();
    SetRow {
        kind: 3,
        name: tr("accountChannels").into(),
        desc: desc.into(),
        button: button.into(),
        disabled: matches!(CHANNELS.with(|c| c.borrow().clone()), Some(Channels::Loading)),
        items: ModelRc::new(VecModel::from(items)),
        ..row("channel")
    }
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

/// Kanał, którego Google nie przyjmie, wraca do poprzedniego.
fn channel_pick(i: usize) {
    let Some(Channels::Ready(list)) = CHANNELS.with(|c| c.borrow().clone()) else {
        return;
    };
    let Some(to) = list.get(i).cloned() else {
        return;
    };
    if to["active"].as_bool() == Some(true) {
        return;
    }
    let who = |v: &Value| serde_json::from_value::<zp::Identity>(v.clone()).ok();
    let from = list.iter().find(|c| c["active"].as_bool() == Some(true)).and_then(who);
    let Some(target) = who(&to) else {
        return;
    };
    CHANNELS.with(|c| *c.borrow_mut() = None);
    FACES.with(|f| f.borrow_mut().clear());
    let persist = remember();
    let task = zp::rt::spawn(async move {
        zp::account_use_channel(target, persist)?;
        if zp::innertube::session_native().await == "in" {
            return Ok(());
        }
        if let Some(from) = from {
            let _ = zp::account_use_channel(from, persist);
        }
        Err("channel refused".to_string())
    });
    let name = s(&to, "name");
    let _ = slint::spawn_local(async move {
        match task.await.map_err(|e| e.to_string()).and_then(|r| r) {
            Ok(()) => {
                changed();
                crate::toast::push(&tr("accountSwitched").replace("{name}", &name), Tone::Success);
            }
            Err(e) => {
                zp::diag::warn(format!("[app] switching channels: {e}"));
                crate::toast::push(&tr("accountChannelFailed"), Tone::Error);
                crate::settings::refresh();
            }
        }
    });
}

pub fn channel_item(id: &str, i: usize) -> bool {
    if id != "google-account:channel" {
        return false;
    }
    channel_pick(i);
    true
}

/// Wylogowanie zawsze po potwierdzeniu.
pub fn ask_sign_out() {
    let ask = crate::library::Ask {
        title: tr("logoutConfirm"),
        text: tr("logoutDesc"),
        ok: tr("logout"),
        danger: true,
        ..Default::default()
    };
    crate::library::ask_free(ask, |_, which| {
        if which == 1 {
            sign_out();
        }
    });
}

/// Lista innych kont zostaje, profil okna logowania znika.
fn sign_out() {
    close();
    zp::logout(remember());
    zp::kept::forget_all();
    changed();
    crate::toast::push(&tr("loggedOut"), Tone::Info);
}

/// Usuwa zapamiętane konto z listy.
pub fn forget(id: &str) {
    if let Err(e) = zp::account_forget(id, remember()) {
        zp::diag::warn(format!("[app] forgetting the account: {e}"));
    }
    crate::settings::refresh();
    crate::topbar::refresh();
}

pub fn switch(id: &str) {
    let name = zp::accounts()
        .into_iter()
        .find(|a| a.id == id)
        .map(|a| if a.email.is_empty() { a.name } else { a.email })
        .unwrap_or_default();
    match zp::account_switch(id, remember()) {
        Ok(()) => {
            changed();
            crate::toast::push(&tr("accountSwitched").replace("{name}", &name), Tone::Success);
        }
        Err(e) => {
            zp::diag::warn(format!("[app] switching accounts: {e}"));
            crate::toast::push(&tr("accountSwitchFailed"), Tone::Error);
        }
    }
}


fn browsers_open() {
    ERROR.with(|e| e.borrow_mut().clear());
    zp::rt::spawn(async {
        let list = zp::rt::spawn_blocking(zp::browser_list)
            .await
            .unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            BROWSERS.with(|b| *b.borrow_mut() = Some(list));
            crate::settings::refresh();
        });
    });
}

/// Pusta biblioteka: profile przeglądarek w menu przy przycisku, błąd w toaście.
pub fn browser_menu(w: &crate::ui::AppWindow, anchor: [f32; 4]) {
    let weak = w.as_weak();
    ERROR.with(|e| e.borrow_mut().clear());
    let task = zp::rt::spawn_blocking(zp::browser_list);
    let _ = slint::spawn_local(async move {
        let list = task.await.unwrap_or_default();
        let Some(w) = weak.upgrade() else { return };
        let item = |key: String, label: String| crate::ui::MenuItem { key: key.into(), label: label.into(), ..Default::default() };
        let mut items: Vec<_> = list.iter().enumerate().map(|(i, p)| item(i.to_string(), format!("{} · {}", p.browser, p.profile))).collect();
        if items.is_empty() {
            items.push(item(String::new(), tr("biNone")));
        }
        BROWSERS.with(|b| *b.borrow_mut() = Some(list));
        crate::menu::open(&w, "browser", anchor, items, |_, key| {
            if let Ok(i) = key.parse() {
                browser_pick(i, true);
            }
        });
        crate::menu::header(&w, "browser", &tr("biTitle"), false);
    });
}

fn import_error(e: &zp::ImportError, browser: &str) -> String {
    let key = match e {
        zp::ImportError::Locked => "biLocked",
        zp::ImportError::AppBound => "biAppBound",
        zp::ImportError::NoGoogle => "biNoGoogle",
        zp::ImportError::Keyring => "biKeyring",
        zp::ImportError::Unreadable(_) => "biFailed",
    };
    tr(key).replace("{browser}", browser)
}

/// `toast`: wybór spoza Ustawień, gdzie nie widać wiersza z błędem.
fn browser_pick(i: usize, toast: bool) {
    let Some(p) = BROWSERS.with(|b| b.borrow().as_ref().and_then(|l| l.get(i).cloned())) else {
        return;
    };
    if BUSY.get().is_some() {
        return;
    }
    BUSY.set(Some(i));
    ERROR.with(|e| e.borrow_mut().clear());
    crate::settings::refresh();
    zp::rt::spawn(async move {
        let path = p.path.clone();
        let read = zp::rt::spawn_blocking(move || zp::browser_read(&path)).await;
        let outcome: Result<bool, String> = match read {
            Ok(Ok(cookies)) => match zp::login_cookies(cookies) {
                // ciasteczka przeszły, ale Google ich nie uznał: sesja w tej przeglądarce już wygasła
                Ok(true) => Ok(zp::innertube::session_native().await == "in"),
                Ok(false) => Ok(false),
                Err(_) => Err(tr("biNoGoogle").replace("{browser}", &p.browser)),
            },
            Ok(Err(e)) => Err(import_error(&e, &p.browser)),
            Err(e) => Err(e.to_string()),
        };
        let _ = slint::invoke_from_event_loop(move || {
            BUSY.set(None);
            match outcome {
                Ok(true) => {
                    BROWSERS.with(|b| *b.borrow_mut() = None);
                    signed(false);
                }
                Ok(false) => {
                    zp::logout(false);
                    ERROR.with(|e| *e.borrow_mut() = tr("biExpired").replace("{browser}", &p.browser));
                }
                Err(text) => ERROR.with(|e| *e.borrow_mut() = text),
            }
            let error = ERROR.with(|e| e.borrow().clone());
            if toast && !error.is_empty() {
                crate::toast::push(&error, Tone::Error);
            }
            crate::settings::refresh();
        });
    });
}

// --- ustawienia ---

/// Wiersz „Konto Google”: awatar, nazwa i e-mail, zaloguj albo wyloguj.
pub fn fill(r: &mut SetRow) {
    let profile = PROFILE.with(|p| p.borrow().clone());
    let on = signed_in();
    r.kind = 3;
    r.lead = true;
    r.icon = AVATAR.with(|a| a.borrow().clone());
    match (on, profile) {
        (true, Some(p)) => {
            r.name = p.name.into();
            r.desc = [p.email, tr("settingAccountDesc")]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
                .into();
        }
        (true, None) => {
            r.name = tr("loggedIn").into();
            r.desc = tr("settingAccountDesc").into();
        }
        (false, _) => {
            r.name = tr("accounts").into();
            r.desc = tr("libraryEmptyDesc").into();
        }
    }
    r.button = tr(if on { "logout" } else { "signIn" }).into();
    r.primary = !on;
    // czerwony przycisk
    r.armed = on;
}

fn row(id: &str) -> SetRow {
    SetRow {
        id: format!("google-account:{id}").into(),
        sub: 1,
        ..SetRow::default()
    }
}

pub fn others(on: bool) -> Vec<zp::AccountInfo> {
    zp::accounts()
        .into_iter()
        .filter(|a| !(on && a.active))
        .collect()
}

/// Nazwa konta z profilu: menedżer playlist rozpoznaje po niej własne listy.
pub fn owner_name() -> Option<String> {
    PROFILE.with(|p| p.borrow().as_ref().map(|p| p.name.clone())).filter(|n| !n.is_empty())
}

/// Bez konta i bez zapamiętanych kont panel powtarzałby tylko „Zaloguj się” z wiersza.
pub fn has_panel() -> bool {
    signed_in() || !others(false).is_empty()
}

/// Panel konta: inne zapamiętane konta (przełącz, usuń z listy), „Zmień kanał” i „Dodaj kolejne konto” jak menu na pasku.
pub fn rows() -> Vec<SetRow> {
    let on = signed_in();
    let mut rows: Vec<SetRow> = others(on)
        .iter()
        .map(|a| {
            let who = if a.email.is_empty() { &a.name } else { &a.email };
            SetRow {
                kind: 3,
                name: tr("accountSwitchTo").replace("{name}", who).into(),
                button: tr("accountUse").into(),
                button_2: tr("baRemove").into(),
                ..row(&format!("use:{}", a.id))
            }
        })
        .collect();
    if on {
        rows.push(channel_row());
        rows.push(SetRow {
            kind: 3,
            name: tr("accountAdd").into(),
            button: tr("accountAdd").into(),
            ..row("add")
        });
    }
    if let Some(r) = rows.first_mut() {
        r.first = true;
    }
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    rows
}

/// Wiersz „Zapamiętaj logowanie”.
pub fn fill_remember(r: &mut SetRow) {
    r.kind = 1;
    r.on = remember();
    if r.on && crate::linux_notes::no_keyring() {
        r.note = tr("keyringNone").into();
    }
}

/// Wiersz „Sesja z przeglądarki” i lista profili pod nim.
pub fn fill_browser(r: &mut SetRow) {
    r.kind = 3;
    let busy = BUSY.get();
    r.button = tr("biButton").into();
    r.disabled = busy.is_some();
    let Some(list) = BROWSERS.with(|b| b.borrow().clone()) else {
        return;
    };
    let items: Vec<SetItem> = list
        .iter()
        .enumerate()
        .map(|(i, p)| SetItem {
            title: format!("{} · {}", p.browser, p.profile).into(),
            note: Default::default(),
            button: tr(if busy == Some(i) { "working" } else { "biUse" }).into(),
            ..SetItem::default()
        })
        .collect();
    r.items = ModelRc::new(VecModel::from(items));
    let error = ERROR.with(|e| e.borrow().clone());
    r.desc = if list.is_empty() {
        tr("biNone")
    } else if !error.is_empty() {
        error
    } else {
        tr("biDesc")
    }
    .into();
}

pub fn browser_item(id: &str, i: usize) -> bool {
    if id != "browser-session" {
        return false;
    }
    browser_pick(i, false);
    true
}

pub fn press(id: &str, which: i32) -> bool {
    match id {
        "google-account" if signed_in() => ask_sign_out(),
        "google-account" => open(false),
        "google-account:add" => open(signed_in()),
        "browser-session" => browsers_open(),
        "google-account:channel" => channels_load(false),
        _ => match id.strip_prefix("google-account:use:") {
            Some(acc) if which == 2 => forget(acc),
            Some(acc) => switch(acc),
            None => return false,
        },
    }
    true
}

/// „Zapamiętaj logowanie”: wyłączenie kasuje plik sesji, włączenie zapisuje bieżącą.
pub fn toggle(id: &str) -> bool {
    if id != "remember-login" {
        return false;
    }
    let on = !remember();
    prefs::put(REMEMBER, if on { "1" } else { "0" });
    if !on {
        zp::kept::forget_all();
    }
    if on {
        if signed_in() {
            save_session();
        }
    } else if let Err(e) = zp::forget_session_file() {
        zp::diag::warn(format!("[app] forgetting the saved sign-in: {e}"));
    }
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn proxy_urls_become_wry_endpoints() {
        let http = super::proxy_config("http://user:pw@10.0.0.1:8080/").unwrap();
        assert!(matches!(http, wry::ProxyConfig::Http(e) if e.host == "10.0.0.1" && e.port == "8080"));
        let socks = super::proxy_config("socks5h://proxy.lan:1080").unwrap();
        assert!(matches!(socks, wry::ProxyConfig::Socks5(e) if e.host == "proxy.lan"));
        assert!(super::proxy_config("ftp://x:1").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn the_login_window_keeps_smartscreen_and_the_proxy() {
        let args = super::browser_args(Some("http://127.0.0.1:18999"));
        assert_eq!(args, "--proxy-server=http://127.0.0.1:18999");
        assert_eq!(super::browser_args(None), "");
    }
}
