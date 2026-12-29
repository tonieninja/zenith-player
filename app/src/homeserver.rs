// Ustawienia „Własny serwer”: Plex, Jellyfin, Bandcamp albo inny serwer OpenSubsonic i zamiana na wersje bezstratne.
use crate::ui::SetRow;
use std::cell::RefCell;
use zenith_player_lib::{self as zp, media_server as srv, prefs};

const ID: &str = "own-server";
const CONNECTED: &str = "own-server:connected:";

#[derive(Default)]
struct St {
    address: String,
    user: String,
    pass: String,
    busy: bool,
    // pola logowania do kolejnego serwera, gdy jakiś jest już połączony
    adding: bool,
    // klucz serwera, przy którym stoi `note`; pusty przy polach logowania
    at: String,
    // adres http spoza domu, o którym już ostrzegliśmy; drugie „Połącz” łączy mimo to
    warned: String,
    // odcień (1 dobrze, 2 źle) i treść
    note: (i32, String),
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub fn error(raw: &str) -> String {
    let key = match raw {
        "address" => "ownServerErrAddress",
        "login" => "ownServerErrLogin",
        "token" => "ownServerErrToken",
        "unsupported" => "ownServerErrKind",
        "connect" => "ownServerErrConnect",
        _ => return format!("{} ({raw})", tr("ownServerErrConnect")),
    };
    tr(key)
}

fn row(id: &str) -> SetRow {
    SetRow {
        id: format!("{ID}:{id}").into(),
        sub: 1,
        ..SetRow::default()
    }
}

fn field(id: &str, name: &str, desc: &str, value: &str) -> SetRow {
    SetRow {
        kind: 5,
        name: tr(name).into(),
        desc: if desc.is_empty() { String::new() } else { tr(desc) }.into(),
        value: value.into(),
        ..row(id)
    }
}

/// Stan w głównym wierszu ustawień.
pub fn fill(r: &mut SetRow) {
    let names: Vec<String> = srv::status().into_iter().map(|s| s.name).collect();
    if !names.is_empty() {
        r.note = names.join(", ").into();
        r.tone = 1;
    }
}

pub fn has(entry: &str) -> bool {
    entry == ID
}

pub fn rows(entry: &str) -> Option<Vec<SetRow>> {
    if !has(entry) {
        return None;
    }
    let mut rows = Vec::new();
    ST.with(|s| {
        let s = s.borrow();
        let note_at = |key: &str| if s.at == key { s.note.clone() } else { Default::default() };
        let servers = srv::status();
        for on in &servers {
            let (tone, note) = note_at(&on.key);
            let who = [on.user.as_str(), on.url.as_str()].into_iter();
            let who: Vec<&str> = who.filter(|x| !x.is_empty()).collect();
            rows.push(SetRow {
                kind: 3,
                name: on.name.as_str().into(),
                desc: who.join(" · ").into(),
                button: tr("ownServerCheck").into(),
                button_2: tr("lastfmDisconnect").into(),
                disabled: s.busy,
                note: note.into(),
                tone,
                ..row(&format!("connected:{}", on.key))
            });
            if on.exposed {
                rows.push(SetRow {
                    note: tr("ownServerOpen").into(),
                    tone: 2,
                    ..row(&format!("exposed:{}", on.key))
                });
            }
        }
        if !servers.is_empty() && !s.adding {
            rows.push(SetRow { kind: 3, button: tr("ownServerAdd").into(), disabled: s.busy, ..row("add") });
        } else {
            let (tone, note) = note_at("");
            rows.push(SetRow {
                button: "http://192.168.1.10:4533".into(),
                ..field("address", "ownServerAddress", "", &s.address)
            });
            rows.push(field("user", "ownServerUser", "", &s.user));
            rows.push(SetRow {
                password: true,
                ..field("pass", "ownServerPass", "ownServerPassDesc", &s.pass)
            });
            rows.push(SetRow {
                kind: 3,
                button: tr("lastfmConnect").into(),
                disabled: s.busy || !ready(&s),
                note: note.into(),
                tone,
                ..row("connect")
            });
            rows.push(SetRow {
                kind: 3,
                desc: tr("ownServerBandcamp").into(),
                button: "Bandcamp".into(),
                disabled: s.busy,
                ..row("bandcamp")
            });
        }
    });
    rows.push(SetRow {
        kind: 1,
        on: srv::lossless::enabled(),
        name: tr("losslessSwap").into(),
        desc: tr("losslessSwapDesc").into(),
        ..row("lossless")
    });
    if srv::connected() && srv::lossless::enabled() {
        rows.push(SetRow {
            kind: 1,
            on: server_first(),
            name: tr("losslessServerFirst").into(),
            desc: tr("losslessServerFirstDesc").into(),
            ..row("server-first")
        });
    }
    rows[0].first = true;
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    Some(rows)
}

/// Adres i login; samo hasło to klucz API, a bez obu serwer odpowiada „złe hasło”.
fn ready(s: &St) -> bool {
    !s.address.trim().is_empty() && !(s.user.trim().is_empty() && s.pass.trim().is_empty())
}

/// Pola panelu; bez przerysowania, bo pole trzyma kursor.
pub fn text(id: &str, value: &str) -> bool {
    let ours = ST.with(|s| {
        let mut s = s.borrow_mut();
        let field = match id.strip_prefix("own-server:") {
            Some("address") => &mut s.address,
            Some("user") => &mut s.user,
            Some("pass") => &mut s.pass,
            _ => return false,
        };
        *field = value.to_string();
        true
    });
    if ours {
        let off = ST.with(|s| s.borrow().busy || !ready(&s.borrow()));
        crate::settings::patch("own-server:connect", |r| r.disabled = off);
    }
    ours
}

pub fn toggle(id: &str) -> bool {
    let (key, on) = match id {
        "own-server:lossless" => (srv::lossless::ON, srv::lossless::enabled()),
        "own-server:server-first" => (srv::lossless::SERVER_FIRST, server_first()),
        _ => return false,
    };
    prefs::put(key, if on { "0" } else { "1" });
    true
}

fn server_first() -> bool {
    prefs::value(srv::lossless::SERVER_FIRST).as_deref() == Some("1")
}

fn tell(at: &str, tone: i32, text: String) {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.busy = false;
        s.at = at.to_string();
        s.note = (tone, text);
    });
}

/// Przycisk panelu; `refresh` przerysowuje ustawienia po odpowiedzi serwera.
pub fn press(id: &str, which: i32, refresh: fn()) -> bool {
    if let Some(key) = id.strip_prefix(CONNECTED) {
        if which == 2 {
            srv::disconnect(key);
            tell("", 0, String::new());
            crate::library::server_changed();
            return true;
        }
        let key = key.to_string();
        ST.with(|s| s.borrow_mut().busy = true);
        zp::rt::spawn(async move {
            let r = srv::check(&key).await;
            let _ = slint::invoke_from_event_loop(move || {
                match r {
                    Ok(()) => tell(&key, 1, tr("ownServerOk")),
                    Err(e) => tell(&key, 2, error(&e)),
                }
                refresh();
            });
        });
        return true;
    }
    match id {
        "own-server:add" => ST.with(|s| *s.borrow_mut() = St { adding: true, ..St::default() }),
        "own-server:bandcamp" => {
            ST.with(|s| s.borrow_mut().address = "bandcamp.com".into());
            crate::settings::open_url("https://bandcamp.com/settings");
        }
        "own-server:connect" => {
            let (address, user, pass, warned) = ST.with(|s| {
                let s = s.borrow();
                (s.address.clone(), s.user.clone(), s.pass.clone(), s.warned.clone())
            });
            if srv::risky(&address) && warned != address {
                tell("", 2, tr("ownServerOpen"));
                ST.with(|s| s.borrow_mut().warned = address);
                return true;
            }
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.busy = true;
                s.note = Default::default();
            });
            zp::rt::spawn(async move {
                let r = srv::connect(&address, &user, &pass).await;
                let _ = slint::invoke_from_event_loop(move || {
                    match r {
                        Ok(()) => {
                            // hasło nie ma po co dalej leżeć w pamięci
                            ST.take();
                            crate::library::server_changed();
                        }
                        Err(e) => tell("", 2, error(&e)),
                    }
                    refresh();
                });
            });
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_address_outside_home_needs_a_second_press() {
        assert!(text("own-server:address", "http://music.example.com") && !text("own-server:x", ""));
        assert!(press("own-server:connect", 1, || {}));
        let (busy, tone) = ST.with(|s| (s.borrow().busy, s.borrow().note.0));
        assert!(!busy && tone == 2);
        assert_ne!(error("login"), error("connect"));
        assert!(error("Boom").ends_with("(Boom)"));
    }

    #[test]
    fn the_panel_asks_for_a_login_until_connected() {
        let ids: Vec<String> = rows(ID).unwrap().iter().map(|r| r.id.to_string()).collect();
        assert_eq!(ids, ["address", "user", "pass", "connect", "bandcamp", "lossless"].map(|i| format!("{ID}:{i}")));
        assert!(rows("downloads").is_none());
    }
}
