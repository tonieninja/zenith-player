// Prawa strona paska tytułu: tryb awaryjny, prywatna sesja i konto z menu.
use crate::account;
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, MenuItem, Nav, Top};
use slint::ComponentHandle;
use std::cell::RefCell;
use zenith_player_lib as zp;

thread_local! {
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// Tryb „Tylko pobrane” z ustawień, menu konta i dymka.
pub fn only_saved(on: bool) {
    zp::prefs::put(zp::ONLY_SAVED, if on { "1" } else { "0" });
    refresh();
    crate::autodl::soon();
    crate::settings::refresh();
}

/// Konto, sieć, język albo prywatna sesja się zmieniły.
pub fn refresh() {
    let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) else {
        return;
    };
    let top = w.global::<Top>();
    let (signed, offline) = (account::signed_in() && !account::expired(), crate::net::offline());
    let who = if signed {
        account::owner_name().unwrap_or_else(|| tr("loggedIn"))
    } else {
        tr("login")
    };
    let menu = signed || zp::only_saved() || (!offline && !account::others(signed).is_empty());
    let label = if offline { tr("offlineBadge") } else { who.clone() };
    let tip = match (menu, offline) {
        (true, _) => tr("accounts"),
        (false, true) => tr("openDownloads"),
        _ => who,
    };
    top.set_signed(signed);
    top.set_offline(offline);
    top.set_has_menu(menu);
    top.set_account(label.into());
    top.set_account_tip(tip.into());
    top.set_private_on(zp::native_audio::is_private());
}

pub fn set_private(on: bool) {
    zp::set_private_engine(on);
    refresh();
}

pub fn login_busy(on: bool) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        w.global::<Top>().set_login_busy(on);
    }
}

fn items(signed: bool, offline: bool) -> Vec<MenuItem> {
    let item = |key: &str, label: String, danger: bool| MenuItem {
        key: key.into(),
        label: label.into(),
        danger,
        ..Default::default()
    };
    let others = account::others(signed);
    let who = |a: &zp::AccountInfo| {
        if a.email.is_empty() {
            a.name.clone()
        } else {
            a.email.clone()
        }
    };
    let mut out = Vec::new();
    if offline {
        out.push(item("downloads", tr("openDownloads"), false));
        if zp::only_saved() {
            out.push(item("online", tr("dlOnlyOff"), false));
        }
    }
    for a in &others {
        let label = tr("accountSwitchTo").replace("{name}", &who(a));
        out.push(item(&format!("use:{}", a.id), label, false));
    }
    if signed && !offline {
        out.push(item("channel", tr("accountChannels"), false));
    }
    out.push(if signed {
        item("add", tr("accountAdd"), false)
    } else {
        item("login", tr("login"), false)
    });
    for a in &others {
        let label = tr("accountForget").replace("{name}", &who(a));
        out.push(item(&format!("forget:{}", a.id), label, true));
    }
    if signed {
        out.push(item("logout", tr("logout"), true));
    }
    out
}

fn pick(w: &AppWindow, key: &str) {
    let go = |to: &str| w.global::<Nav>().invoke_go(to.into());
    match key {
        "downloads" => go("downloads"),
        "online" => only_saved(false),
        "channel" => {
            go("settings:account:google-account");
            account::channels_load(false);
        }
        "add" => account::open(true),
        "login" => account::open(false),
        "logout" => account::ask_sign_out(),
        _ => match key.split_once(':') {
            Some(("use", id)) => account::switch(id),
            Some(("forget", id)) => account::forget(id),
            _ => {}
        },
    }
}

fn account_click(w: &AppWindow, anchor: [f32; 4]) {
    if crate::menu::is_open("account") {
        return crate::menu::close(w);
    }
    let top = w.global::<Top>();
    let (signed, offline) = (top.get_signed(), top.get_offline());
    if !top.get_has_menu() {
        return pick(w, if offline { "downloads" } else { "login" });
    }
    crate::menu::open(w, "account", anchor, items(signed, offline), pick);
    if let Some(line) = account::line().filter(|_| signed) {
        crate::menu::header(w, "account", &line, false);
    }
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    let top = w.global::<Top>();
    let weak = w.as_weak();
    top.on_account_click(move |x, y, width, height| {
        if let Some(w) = weak.upgrade() {
            account_click(&w, [x, y, width, height]);
        }
    });
    top.on_toggle_private(|| {
        let on = !zp::native_audio::is_private();
        set_private(on);
        // okno nie ma dymków title, więc co się włączyło, mówi toast
        if on {
            toast::push(&tr("privateSessionOn"), Tone::Info);
        }
    });
    top.on_cancel_login(account::cancel_login);
    top.on_leave_safe(|| {
        zp::safe_mode_forget();
        crate::shell::restart();
    });
    if zp::safe_mode_on() {
        top.set_safe(true);
        toast::push_for(&tr("safeModeHint"), Tone::Info, 20_000);
    }
    refresh();
    crate::net::watch();
}

#[cfg(test)]
mod tests {
    #[test]
    fn signed_out_menu_offers_only_signing_in() {
        // testy nie mają zapamiętanych kont, więc lista innych jest pusta
        let keys = |signed, offline| -> Vec<String> {
            let list = super::items(signed, offline);
            list.iter().map(|i| i.key.to_string()).collect()
        };
        assert_eq!(keys(false, false), ["login"]);
        assert_eq!(keys(true, false), ["channel", "add", "logout"]);
        assert_eq!(keys(true, true), ["downloads", "add", "logout"]);
    }
}
