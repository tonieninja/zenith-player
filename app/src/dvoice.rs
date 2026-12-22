// Ustawienia „Muzyka na kanale Discorda”: token bota, wybór kanału głosowego i nadawanie.
use crate::ui::SetRow;
use std::cell::RefCell;
use zenith_player_lib::{self as zp, discord_voice as dv};

const ID: &str = "discord-voice";

#[derive(Default)]
struct St {
    token: String,
    busy: bool,
    error: String,
    places: Option<Vec<dv::Place>>,
    picked: usize,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn error(raw: &str) -> String {
    match raw {
        "bad token" => tr("dvBadToken"),
        "left the channel" => tr("dvLeft"),
        _ => crate::toast::error_text(raw),
    }
}

pub fn fill(r: &mut SetRow) {
    // bez wybranego kanału przełącznik wszedłby na pierwszy z brzegu
    if dv::bot().is_some() && (last().is_some() || ST.with(|s| s.borrow().places.is_some())) {
        r.kind = 1;
        r.on = matches!(dv::state(), dv::State::On | dv::State::Joining);
    }
}

fn last() -> Option<String> {
    zp::prefs::value("zenith_discord_channel")
}

pub fn has(entry: &str) -> bool {
    entry == ID
}

fn row(id: &str) -> SetRow {
    SetRow {
        id: format!("{ID}:{id}").into(),
        sub: 1,
        ..SetRow::default()
    }
}

pub fn rows(entry: &str, refresh: fn()) -> Option<Vec<SetRow>> {
    if !has(entry) {
        return None;
    }
    let bot = dv::bot();
    let ask = bot.is_some() && ST.with(|s| s.borrow().places.is_none() && !s.borrow().busy && s.borrow().error.is_empty());
    if ask {
        look(refresh);
    }
    let mut rows = Vec::new();
    ST.with(|s| {
        let s = s.borrow();
        let Some(bot) = bot else {
            rows.push(SetRow { desc: tr("dvHow").into(), ..row("how") });
            rows.push(SetRow {
                kind: 5,
                name: tr("dvToken").into(),
                value: s.token.as_str().into(),
                password: true,
                ..row("token")
            });
            rows.push(SetRow {
                kind: 3,
                button: tr("lastfmConnect").into(),
                button_2: tr("dvPortal").into(),
                disabled: s.busy,
                note: s.error.as_str().into(),
                tone: 2,
                ..row("connect")
            });
            return;
        };
        let (tone, note) = match dv::state() {
            dv::State::Joining => (0, tr("dvJoining")),
            dv::State::On => (1, tr("dvOn")),
            dv::State::Failed(e) => (2, error(&e)),
            dv::State::Off => (2, s.error.clone()),
        };
        let place = s.places.as_ref().and_then(|p| p.get(s.picked));
        let none = s.places.as_ref().is_some_and(Vec::is_empty);
        rows.push(SetRow {
            kind: if place.is_some() { 2 } else { 0 },
            name: tr("dvChannel").into(),
            desc: if none { tr("dvNoChannels") } else { String::new() }.into(),
            value: place.map(|p| p.name.clone()).unwrap_or_default().into(),
            note: note.into(),
            tone,
            ..row("channel")
        });
        rows.push(SetRow {
            kind: 3,
            name: bot.into(),
            button: tr("dvRefresh").into(),
            button_2: tr("lastfmDisconnect").into(),
            disabled: s.busy,
            ..row("bot")
        });
    });
    rows[0].first = true;
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    Some(rows)
}

/// Lista kanałów z Discorda; pamiętana do odświeżenia albo rozłączenia.
fn look(refresh: fn()) {
    ST.with(|s| s.borrow_mut().busy = true);
    zp::rt::spawn(async move {
        let got = dv::places().await;
        let _ = slint::invoke_from_event_loop(move || {
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.busy = false;
                match got {
                    Ok(p) => {
                        let last = last();
                        s.picked = p.iter().position(|p| Some(&p.id) == last.as_ref()).unwrap_or(0);
                        s.places = Some(p);
                        s.error.clear();
                    }
                    Err(e) => s.error = error(&e),
                }
            });
            refresh();
        });
    });
}

/// Pole tokenu; bez przerysowania, bo trzyma kursor.
pub fn text(id: &str, value: &str) -> bool {
    if id != "discord-voice:token" {
        return false;
    }
    ST.with(|s| s.borrow_mut().token = value.to_string());
    true
}

pub fn toggle(id: &str) -> bool {
    if id != ID {
        return false;
    }
    if matches!(dv::state(), dv::State::On | dv::State::Joining) {
        dv::stop();
        return true;
    }
    let place = ST.with(|s| {
        let s = s.borrow();
        s.places.as_ref()?.get(s.picked).cloned()
    });
    if let Some(p) = place {
        begin(p);
        return true;
    }
    zp::rt::spawn(async {
        let got = dv::places().await;
        let _ = slint::invoke_from_event_loop(move || {
            match got.map(|all| all.into_iter().find(|p| Some(&p.id) == last().as_ref())) {
                Ok(Some(p)) => begin(p),
                Ok(None) => crate::toast::push(&tr("dvNoChannels"), crate::toast::Tone::Error),
                Err(e) => crate::toast::push(&error(&e), crate::toast::Tone::Error),
            }
            crate::settings::refresh();
        });
    });
    true
}

fn begin(p: dv::Place) {
    zp::prefs::put("zenith_discord_channel", &p.id);
    dv::start(p);
}

pub fn press(id: &str, which: i32, refresh: fn()) -> bool {
    match (id, which) {
        ("discord-voice:connect", 2) => crate::settings::open_url("https://discord.com/developers/applications"),
        ("discord-voice:connect", _) => {
            let token = ST.with(|s| {
                let mut s = s.borrow_mut();
                let empty = s.token.trim().is_empty();
                s.busy = !empty;
                s.error = if empty { tr("dvNoToken") } else { String::new() };
                s.token.clone()
            });
            if token.trim().is_empty() {
                return true;
            }
            zp::rt::spawn(async move {
                let r = dv::connect(&token).await;
                let _ = slint::invoke_from_event_loop(move || {
                    match r {
                        // token nie ma po co dalej leżeć w pamięci
                        Ok(()) => drop(ST.take()),
                        Err(e) => ST.with(|s| {
                            let mut s = s.borrow_mut();
                            s.busy = false;
                            s.error = error(&e);
                        }),
                    }
                    refresh();
                });
            });
        }
        ("discord-voice:bot", 2) => {
            dv::forget();
            ST.take();
        }
        ("discord-voice:bot", _) => look(refresh),
        _ => return false,
    }
    true
}

pub fn select_of(id: &str) -> Option<(Vec<(String, String)>, String)> {
    if id != "discord-voice:channel" {
        return None;
    }
    ST.with(|s| {
        let s = s.borrow();
        let all = s.places.iter().flatten().enumerate();
        Some((all.map(|(i, p)| (i.to_string(), p.name.clone())).collect(), s.picked.to_string()))
    })
}

pub fn choose(id: &str, value: &str) -> bool {
    if id != "discord-voice:channel" {
        return false;
    }
    let place = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.picked = value.parse().unwrap_or(0);
        s.places.as_ref()?.get(s.picked).cloned()
    });
    if let Some(p) = place {
        zp::prefs::put("zenith_discord_channel", &p.id);
        if matches!(dv::state(), dv::State::On | dv::State::Joining) {
            begin(p);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_channel_shows_as_picked() {
        let place = |id: &str| dv::Place { guild: "1".into(), id: id.into(), name: format!("S: {id}"), bitrate: 64_000 };
        ST.with(|s| s.borrow_mut().places = Some(vec![place("5"), place("6")]));
        assert!(choose("discord-voice:channel", "1"));
        let (all, now) = select_of("discord-voice:channel").unwrap();
        assert_eq!((all[1].1.as_str(), now.as_str()), ("S: 6", "1"));
        assert!(!choose("theme", "1") && rows("vst", || {}).is_none());
    }
}
