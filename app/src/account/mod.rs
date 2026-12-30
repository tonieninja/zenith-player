pub mod po_token;
pub mod sign_in;

use crate::account::sign_in::{Job, Login, Said};
use crate::notifications::toast::Tone;
use crate::ui::{SetItem, SetRow};
use serde_json::Value;
use slint::{ComponentHandle, Image, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use std::time::Duration;
use zenith_player_lib::{self as zp, prefs};

const REMEMBER: &str = "zenith_remember_login";

#[derive(Clone, Default)]
struct Profile {
    name: String,
    email: String,
    avatar_url: String,
}

thread_local! {
    static LOGIN: RefCell<Option<Login>> = const { RefCell::new(None) };
    static PROFILE: RefCell<Option<Profile>> = const { RefCell::new(None) };
    static AVATAR: RefCell<Image> = RefCell::default();
    static BROWSERS: RefCell<Option<Vec<zp::BrowserProfile>>> = const { RefCell::new(None) };
    static GUEST: Cell<bool> = const { Cell::new(false) };
    static BUSY: Cell<Option<usize>> = const { Cell::new(None) };
    static TRY: Cell<u32> = const { Cell::new(0) };
    static ERROR: RefCell<String> = RefCell::default();
    static CHANNELS: RefCell<Option<Channels>> = const { RefCell::new(None) };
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

pub fn boot() {
    match zp::session_restore(remember()) {
        Ok(_) => {}
        Err(e) if e.contains("keyring") => {
            slint::Timer::single_shot(Duration::from_secs(2), || {
                crate::notifications::toast::push_for(&tr("keyringLocked"), Tone::Error, 12_000)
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
    static GEN: Cell<u64> = const { Cell::new(0) };
    static EXPIRED: Cell<bool> = const { Cell::new(false) };
}

pub fn expired() -> bool {
    EXPIRED.get()
}

fn load_profile() {
    let gen = GEN.get();
    zp::rt::spawn(async move {
        let ask = || async {
            let got = zp::innertube::account_native().await;
            let out = got.is_none() && zp::innertube::session_native().await == "out";
            (got, out)
        };
        let (mut got, mut out) = ask().await;
        if out && zp::session_rotate().await {
            (got, out) = ask().await;
        }
        if got.is_some() {
            zp::rt::spawn(zp::innertube::rates_resend());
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
        let pixels = bytes.and_then(|b| crate::graphics::covers::fit(&b, 72, 72, 1.0));
        let _ = slint::invoke_from_event_loop(move || {
            if GEN.get() != gen {
                return;
            }
            if out && !EXPIRED.replace(true) {
                crate::notifications::toast::push(&tr("sessionExpired"), Tone::Error);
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
            crate::window::top_bar::refresh();
        });
    });
}

fn changed() {
    GEN.set(GEN.get() + 1);
    EXPIRED.set(false);
    PROFILE.with(|s| *s.borrow_mut() = None);
    CHANNELS.with(|c| *c.borrow_mut() = None);
    FACES.with(|f| f.borrow_mut().clear());
    AVATAR.with(|a| *a.borrow_mut() = Image::default());
    zp::stream::clear_stream_cache();
    crate::views::home::load();
    crate::window::sidebar::drop_user();
    crate::window::sidebar::load_user();
    crate::library::forget_likes();
    crate::library::account_changed();
    crate::library::auto_download::account_changed();
    crate::views::explore::watch_releases();
    crate::settings::refresh();
    crate::window::top_bar::refresh();
    if signed_in() {
        load_profile();
        if GUEST.replace(false) {
            crate::views::collection::offer_guest_library();
        }
    } else {
        GUEST.set(true);
    }
}

pub fn online() {
    if !signed_in() {
        return;
    }
    if PROFILE.with(|p| p.borrow().is_none()) {
        load_profile();
        crate::window::sidebar::load_user();
    } else {
        zp::rt::spawn(zp::innertube::rates_resend());
    }
}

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

pub fn open(fresh: bool) {
    if LOGIN.with(|l| l.borrow_mut().as_mut().map(Login::front)).is_some() {
        return;
    }
    let Ok(dir) = zp::host::data_dir().map(|d| d.join(zp::LOGIN_PROFILE_DIR)) else {
        return;
    };
    crate::window::top_bar::login_busy(true);
    let attempt = TRY.get() + 1;
    TRY.set(attempt);
    let job = Job {
        dir,
        title: tr("loginWindowTitle"),
        proxy: zp::proxy_url(),
    };
    let task = zp::rt::spawn_blocking(move || {
        #[cfg(windows)]
        if !zp::webview2_ready() {
            return Err("no WebView2".to_string());
        }
        for _ in 0..40 {
            if !fresh || !job.dir.exists() || std::fs::remove_dir_all(&job.dir).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        std::fs::create_dir_all(&job.dir).map_err(|e| e.to_string())?;
        crate::account::sign_in::launch(&job, move |m| {
            let _ = slint::invoke_from_event_loop(move || heard(attempt, m));
        })
    });
    let _ = slint::spawn_local(async move {
        let made = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        if TRY.get() != attempt {
            return;
        }
        match made {
            Ok(login) => {
                LOGIN.with(|l| *l.borrow_mut() = Some(login));
                crate::settings::signing_changed();
            }
            Err(e) => failed(&e),
        }
    });
}

pub fn cancel_login() {
    close();
}

fn heard(attempt: u32, m: Said) {
    if TRY.get() != attempt {
        return;
    }
    match m {
        Said::Cookies(c) => {
            if zp::login_cookies(c).unwrap_or(false) {
                signed(true);
            }
        }
        Said::GaveUp => crate::notifications::toast::push(&tr("loginFailed"), Tone::Error),
        Said::Closed => {
            close();
            crate::notifications::toast::push(&tr("loginCancelled"), Tone::Info);
        }
        Said::Failed(e) => failed(&e),
    }
}

fn failed(e: &str) {
    close();
    zp::diag::warn(format!("[app] login window: {e}"));
    crate::notifications::toast::push(&tr("loginFailed"), Tone::Error);
}

fn close() {
    crate::window::top_bar::login_busy(false);
    TRY.set(TRY.get() + 1);
    if LOGIN.take().is_some() {
        crate::settings::signing_changed();
    }
}

pub fn signing() -> bool {
    LOGIN.with(|l| l.borrow().is_some())
}

fn save_session() {
    if let Err(e) = zp::session_persist() {
        zp::diag::warn(format!("[app] saving the sign-in: {e}"));
        if !e.contains("no auth cookies") {
            crate::notifications::toast::push(&tr("sessionSaveFailed"), Tone::Error);
        }
    }
}

fn signed(from_window: bool) {
    if remember() {
        save_session();
    }
    if from_window {
        close();
    }
    changed();
    crate::notifications::toast::push(&tr("loginSuccess"), Tone::Success);
    ask_history();
    channels_load(true);
}

fn ask_history() {
    const ASKED: &str = "zenith_ytm_history_asked";
    if crate::settings::plugin_on("ytm-history") || prefs::value(ASKED).is_some() {
        return;
    }
    prefs::put(ASKED, "1");
    crate::notifications::toast::push_action(&tr("ytmHistoryAsk"), Tone::Info, 15_000, &tr("ytmHistoryAskYes"), |_| {
        crate::settings::set_plugin_on("ytm-history", true);
        crate::audio::sound_settings::apply();
        crate::settings::refresh();
    });
}


#[derive(Clone)]
enum Channels {
    Loading,
    Failed,
    Ready(Vec<Value>),
}

pub fn channels_load(offer: bool) {
    if !offer {
        CHANNELS.with(|c| *c.borrow_mut() = Some(Channels::Loading));
        crate::settings::refresh();
    }
    let gen = GEN.get();
    let task = zp::rt::spawn(zp::innertube::channels::account_channels_native());
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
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
                crate::notifications::toast::push_action(&tr("accountChannelsDesc"), Tone::Info, 15_000, &tr("accountChannels"), |w| {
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
            out.push(bytes.and_then(|b| crate::graphics::covers::fit(&b, 72, 72, 1.0)));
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
                crate::notifications::toast::push(&tr("accountSwitched").replace("{name}", &name), Tone::Success);
            }
            Err(e) => {
                zp::diag::warn(format!("[app] switching channels: {e}"));
                crate::notifications::toast::push(&tr("accountChannelFailed"), Tone::Error);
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

fn sign_out() {
    close();
    zp::logout(remember());
    zp::offline_pages::forget_all();
    changed();
    crate::notifications::toast::push(&tr("loggedOut"), Tone::Info);
}

pub fn forget(id: &str) {
    if let Err(e) = zp::account_forget(id, remember()) {
        zp::diag::warn(format!("[app] forgetting the account: {e}"));
    }
    crate::settings::refresh();
    crate::window::top_bar::refresh();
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
            crate::notifications::toast::push(&tr("accountSwitched").replace("{name}", &name), Tone::Success);
        }
        Err(e) => {
            zp::diag::warn(format!("[app] switching accounts: {e}"));
            crate::notifications::toast::push(&tr("accountSwitchFailed"), Tone::Error);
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
        crate::menus::popup_menu::open(&w, "browser", anchor, items, |_, key| {
            if let Ok(i) = key.parse() {
                browser_pick(i, true);
            }
        });
        crate::menus::popup_menu::header(&w, "browser", &tr("biTitle"), false);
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
                crate::notifications::toast::push(&error, Tone::Error);
            }
            crate::settings::refresh();
        });
    });
}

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

pub fn owner_name() -> Option<String> {
    PROFILE.with(|p| p.borrow().as_ref().map(|p| p.name.clone())).filter(|n| !n.is_empty())
}

pub fn has_panel() -> bool {
    signed_in() || !others(false).is_empty()
}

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

pub fn fill_remember(r: &mut SetRow) {
    r.kind = 1;
    r.on = remember();
    if r.on && crate::settings::linux_notes::no_keyring() {
        r.note = tr("keyringNone").into();
    }
}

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

pub fn toggle(id: &str) -> bool {
    if id != "remember-login" {
        return false;
    }
    let on = !remember();
    prefs::put(REMEMBER, if on { "1" } else { "0" });
    if !on {
        zp::offline_pages::forget_all();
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
