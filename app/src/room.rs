// Panel „Słuchanie razem”: tworzenie pokoju, dołączanie kodem i lista gości; łączność jest w silniku (together.rs).
use crate::toast::{self, Tone};
use crate::ui::SetRow;
use std::cell::RefCell;
use zenith_player_lib as zp;

#[derive(Default)]
struct St {
    input: String,
    busy: bool,
    error: String,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
}

pub const ID: &str = "listening-room";

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn row(id: &str) -> SetRow {
    SetRow {
        id: format!("{ID}:{id}").into(),
        sub: 1,
        ..SetRow::default()
    }
}

fn adds_row() -> SetRow {
    SetRow {
        kind: 1,
        name: tr("togetherAdds").into(),
        on: zp::together::adds(),
        ..row("adds")
    }
}

pub fn toggle(id: &str) -> bool {
    if id != "listening-room:adds" {
        return false;
    }
    zp::prefs::put(zp::together::ADDS, if zp::together::adds() { "0" } else { "1" });
    zp::together::adds_changed();
    true
}

pub fn rows() -> Vec<SetRow> {
    let mut rows = vec![SetRow {
        desc: tr("togetherHint").into(),
        first: true,
        ..row("hint")
    }];
    match zp::together::status() {
        Some(s) => {
            let host = s.host;
            rows.push(SetRow {
            kind: 3,
            name: if s.host {
                format!("{}: {}", tr("roomCode"), s.code)
            } else {
                tr("togetherWith").replace("{name}", &s.host_name)
            }
            .into(),
            // opis chowa się w dymku, a gospodarz ma widzieć, kto słucha
            note: match s.guests.is_empty() {
                true if s.host => tr("togetherNobody"),
                true => String::new(),
                false => format!("{}: {}", tr("roomPeers"), s.guests.join(", ")),
            }
            .into(),
            button: tr("handoffCopy").into(),
            button_2: tr("roomLeave").into(),
            ..row("live")
            });
            if host {
                rows.push(adds_row());
            }
        }
        None => ST.with(|s| {
            let s = s.borrow();
            rows.push(SetRow {
                kind: 3,
                button: tr("roomCreate").into(),
                primary: true,
                disabled: s.busy,
                ..row("create")
            });
            rows.push(adds_row());
            rows.push(SetRow {
                kind: 5,
                value: s.input.as_str().into(),
                button: tr("togetherCode").into(),
                button_2: tr("roomJoin").into(),
                disabled: s.busy,
                ..row("code")
            });
            if !s.error.is_empty() {
                rows.push(SetRow {
                    desc: s.error.as_str().into(),
                    ..row("error")
                });
            }
        }),
    }
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    rows
}

pub fn text(id: &str, value: &str) -> bool {
    if id != "listening-room:code" {
        return false;
    }
    ST.with(|s| s.borrow_mut().input = value.trim().chars().take(120).collect());
    true
}

fn connect(task: impl std::future::Future<Output = Result<(), String>> + Send + 'static, failed: &'static str) {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.busy = true;
        s.error.clear();
    });
    let task = zp::rt::spawn(task);
    let _ = slint::spawn_local(async move {
        let ok = matches!(task.await, Ok(Ok(())));
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.busy = false;
            s.error = if ok { String::new() } else { tr(failed) };
        });
        crate::settings::refresh();
    });
}

pub fn press(id: &str, second: bool) -> bool {
    match id {
        "listening-room:create" => connect(zp::together::create(), "roomCreateFailed"),
        "listening-room:code" => {
            let code = ST.with(|s| s.borrow().input.clone());
            connect(async move { zp::together::join(&code).await }, "roomJoinFailed");
        }
        "listening-room:live" if second => leave(),
        "listening-room:live" => {
            if let Some(s) = zp::together::status() {
                crate::settings::copy(&s.code, "shareCardCopied");
            }
        }
        _ => return false,
    }
    true
}

/// Także po wyłączeniu wtyczki: pokój bez panelu nie może grać dalej w tle.
pub fn leave() {
    let task = zp::rt::spawn(zp::together::leave());
    let _ = slint::spawn_local(async move {
        let _ = task.await;
        crate::settings::refresh();
    });
}

/// Zdarzenie „zenith-together” z silnika.
pub fn on_event(p: &serde_json::Value) {
    let say = |key: &str, tone| {
        let text = |k: &str| p[k].as_str().unwrap_or("").to_string();
        let msg = tr(key).replace("{name}", &text("name")).replace("{title}", &text("title"));
        toast::push(&msg, tone);
    };
    match p["kind"].as_str().unwrap_or("") {
        // dla gościa to pierwsza odpowiedź gospodarza, a panel i tak pokazuje, z kim słucha
        "joined" if p["name"] != "" => say("togetherJoined", Tone::Success),
        "left" => say("togetherLeft", Tone::Info),
        "added" => say("togetherAdded", Tone::Info),
        "ended" => say("togetherEnded", Tone::Info),
        _ => {}
    }
    if crate::settings::is_open(ID) {
        crate::settings::refresh();
    }
}
