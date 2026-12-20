// Panel „Wspólne słuchanie” jak RoomOptions.tsx; pokój i nadawanie stanu są w silniku (room.rs).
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
    static POLL: slint::Timer = slint::Timer::default();
}

const ID: &str = "listening-room";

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

// liczba słuchaczy co 8 s, tylko gdy panel jest otwarty
fn poll() {
    POLL.with(|t| {
        if !t.running() {
            t.start(
                slint::TimerMode::Repeated,
                std::time::Duration::from_secs(8),
                || {
                    if zp::room_get_code().ok().flatten().is_none() || !crate::settings::is_open(ID) {
                        POLL.with(slint::Timer::stop);
                        return;
                    }
                    crate::settings::refresh();
                },
            );
        }
    });
}

pub fn rows() -> Vec<SetRow> {
    let code = zp::room_get_code().ok().flatten();
    let mut rows = vec![SetRow {
        desc: tr("roomWebRtcHint").into(),
        first: true,
        ..row("hint")
    }];
    ST.with(|s| {
        let s = s.borrow();
        match &code {
            Some(c) => {
                poll();
                rows.push(SetRow {
                    kind: 3,
                    name: format!("{}: {c}", tr("roomCode")).into(),
                    desc: format!("{}: {}", tr("roomPeers"), zp::room_peer_count().unwrap_or(0)).into(),
                    button: tr("roomLeave").into(),
                    ..row("leave")
                });
            }
            None => {
                rows.push(SetRow {
                    kind: 3,
                    button: tr("roomCreate").into(),
                    primary: true,
                    disabled: s.busy,
                    ..row("create")
                });
                rows.push(SetRow {
                    kind: 5,
                    value: s.input.as_str().into(),
                    button: tr("roomJoinPlaceholder").into(),
                    ..row("code")
                });
                rows.push(SetRow {
                    kind: 3,
                    button: tr("roomJoin").into(),
                    disabled: s.busy,
                    ..row("join")
                });
            }
        }
        if !s.error.is_empty() {
            rows.push(SetRow {
                desc: s.error.as_str().into(),
                ..row("error")
            });
        }
    });
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    rows
}

pub fn text(id: &str, value: &str) -> bool {
    if id != "listening-room:code" {
        return false;
    }
    let v: String = value.trim().to_uppercase().chars().take(6).collect();
    ST.with(|s| s.borrow_mut().input = v);
    true
}

fn set_error(e: &str) {
    ST.with(|s| s.borrow_mut().error = e.to_string());
}

pub fn press(id: &str) -> bool {
    match id {
        "listening-room:create" => {
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.busy = true;
                s.error.clear();
            });
            zp::rt::spawn(async {
                let ok = zp::room_create().await.is_ok();
                let _ = slint::invoke_from_event_loop(move || {
                    ST.with(|s| s.borrow_mut().busy = false);
                    if !ok {
                        set_error(&tr("roomCreateFailed"));
                    }
                    crate::settings::refresh();
                });
            });
        }
        "listening-room:join" | "listening-room:code" => {
            let code = ST.with(|s| s.borrow().input.clone());
            let valid = code.len() == 6 && code.chars().all(|c| c.is_ascii_alphanumeric());
            if valid && zp::room_join(code).unwrap_or(false) {
                set_error("");
            } else {
                set_error(&tr("roomJoinFailed"));
            }
        }
        "listening-room:leave" => match zp::room_leave() {
            Ok(()) => set_error(""),
            Err(e) => set_error(&crate::toast::error_text(&e)),
        },
        _ => return false,
    }
    true
}
