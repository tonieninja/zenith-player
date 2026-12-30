use crate::ui::{AppWindow, MenuItem, Now};
use slint::ComponentHandle;
use std::cell::RefCell;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, CastDevice, CastStatus};

#[derive(Default)]
struct St {
    devices: Vec<CastDevice>,
    scanning: bool,
    device: Option<String>,
    tried: String,
    conn: &'static str,
    idle: String,
    anchor: [f32; 4],
    resume: (f64, bool),
    peers: Vec<zp::relay::Peer>,
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    static MAIN: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

pub fn install(w: &AppWindow) {
    MAIN.with(|m| *m.borrow_mut() = w.as_weak());
    switched(w);
}

fn allowed() -> bool {
    crate::audio::sound_settings::flag("zenith_cast", true)
}

pub fn switched(w: &AppWindow) {
    let on = allowed();
    w.global::<Now>().set_cast_on(on || !zp::relay::status().peers.is_empty());
    if !on && zp::cast_live().is_some() {
        zp::cast_disconnect();
    }
}

fn window() -> Option<AppWindow> {
    MAIN.with(|m| m.borrow().upgrade())
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub fn label(d: &CastDevice) -> String {
    match d.kind.as_str() {
        "dlna" => format!("{} · DLNA", d.name),
        "airplay" => format!("{} · AirPlay", d.name),
        "fcast" => format!("{} · FCast", d.name),
        _ => d.name.clone(),
    }
}

fn items() -> Vec<MenuItem> {
    let item = |key: String, label: String| MenuItem { key: key.into(), label: label.into(), ..Default::default() };
    ST.with(|s| {
        let s = s.borrow();
        let mut out: Vec<MenuItem> = s
            .devices
            .iter()
            .filter(|d| s.device.as_deref() != Some(d.name.as_str()))
            .map(|d| item(format!("dev:{}", d.id), label(d)))
            .collect();
        if s.device.is_some() {
            out.push(MenuItem { danger: true, ..item("stop".into(), tr("castStop")) });
        }
        if !s.scanning && s.devices.is_empty() && allowed() {
            let mut note = tr("castNoDevices");
            if cfg!(target_os = "macos") {
                note = format!("{note} {}", tr("castMacPermission"));
            }
            out.insert(0, MenuItem { section: zp::i18n::upper(&note).into(), ..item("rescan".into(), tr("castSearchAgain")) });
        }
        for p in &s.peers {
            out.push(item(format!("send:{}", p.id), tr("handoffSendTo").replace("{device}", &p.name)));
            out.push(item(format!("pull:{}", p.id), tr("handoffTakeFrom").replace("{device}", &p.name)));
        }
        out.push(item("phone".into(), tr("pluginName_remote-control")));
        out
    })
}

fn header(w: &AppWindow) {
    let (scanning, device) = ST.with(|s| (s.borrow().scanning, s.borrow().device.clone()));
    let text = if scanning {
        tr("castSearching")
    } else if let Some(d) = device {
        tr("castingTo").replace("{device}", &d)
    } else {
        String::new()
    };
    crate::menus::popup_menu::header(w, "cast", &text, scanning);
}

pub fn menu(w: &AppWindow, anchor: [f32; 4]) {
    if crate::menus::popup_menu::is_open("cast") {
        return crate::menus::popup_menu::close(w);
    }
    let peers = zp::relay::status().peers;
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.scanning = allowed();
        if !s.scanning {
            s.devices.clear();
        }
        s.anchor = anchor;
        s.peers = peers;
    });
    crate::menus::popup_menu::open(w, "cast", anchor, items(), pick);
    header(w);
    if allowed() {
        scan();
    }
}

fn scan() {
    let task = zp::rt::spawn(zp::cast_discover());
    let _ = slint::spawn_local(async move {
        let found = task.await.unwrap_or_default();
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.devices = found;
            s.scanning = false;
        });
        refresh_menu();
    });
}

fn refresh_menu() {
    let Some(w) = window() else { return };
    if crate::menus::popup_menu::is_open("cast") {
        crate::menus::popup_menu::update(&w, "cast", items());
        header(&w);
    }
}

fn pick(w: &AppWindow, key: &str) {
    match key {
        "stop" => zp::cast_disconnect(),
        "phone" => w.global::<crate::ui::Nav>().invoke_go("settings:devices:remote-control".into()),
        "rescan" => {
            ST.with(|s| s.borrow_mut().scanning = true);
            let anchor = ST.with(|s| s.borrow().anchor);
            crate::menus::popup_menu::open(w, "cast", anchor, items(), pick);
            header(w);
            scan();
        }
        _ if key.starts_with("send:") || key.starts_with("pull:") => {
            let (kind, id) = key.split_at(5);
            let (send, id) = (kind == "send:", id.to_string());
            let task = zp::rt::spawn(async move {
                if send {
                    zp::relay::handoff_send(id).await
                } else {
                    zp::relay::handoff_pull(id).await
                }
            });
            let _ = slint::spawn_local(async move {
                if !matches!(task.await, Ok(Ok(()))) {
                    crate::notifications::toast::push(&tr("handoffFailed"), crate::notifications::toast::Tone::Error);
                }
            });
        }
        _ => {
            let Some(id) = key.strip_prefix("dev:") else { return };
            let name = ST.with(|s| s.borrow().devices.iter().find(|d| d.id == id).map(|d| d.name.clone()));
            let Some(name) = name else { return };
            let snap = headless::shown_snapshot();
            let back = (headless::shown_position(&snap), !snap.paused && snap.has_source);
            let started = zp::cast_connect(id, |s: &CastStatus| {
                let s = s.clone();
                let _ = slint::invoke_from_event_loop(move || on_status(&s));
            });
            match started {
                Ok(_) => {
                    ST.with(|s| {
                        let mut s = s.borrow_mut();
                        s.device = Some(name);
                        s.tried = id.to_string();
                        s.conn = "connecting";
                        s.idle.clear();
                        s.resume = back;
                    });
                    headless::cast_here(back.0, back.1);
                    show(w);
                }
                Err(_) => crate::notifications::toast::push(
                    &tr("castConnectFailed").replace("{device}", &name),
                    crate::notifications::toast::Tone::Error,
                ),
            }
        }
    }
}

fn show(w: &AppWindow) {
    let device = ST.with(|s| s.borrow().device.clone());
    let now = w.global::<Now>();
    now.set_casting(device.is_some());
    now.set_cast_label(device.map_or(String::new(), |d| tr("castingTo").replace("{device}", &d)).into());
    crate::player::player_bar::poke();
}

fn not_loaded() -> &'static str {
    let ours = headless::api_state()["track"]["id"].as_str().is_some_and(zp::is_local_id);
    if ours || zp::only_saved() {
        "castFileBlocked"
    } else {
        "castLoadFailed"
    }
}

pub fn load_failed(error: &str) {
    let Some(device) = ST.with(|s| s.borrow().device.clone()) else { return };
    let key = if error == "not castable" { "castNotCastable" } else { not_loaded() };
    crate::notifications::toast::push(&tr(key).replace("{device}", &device), crate::notifications::toast::Tone::Error);
}

fn pair(id: String, name: String) {
    let task = zp::rt::spawn(zp::cast_pair_start(id));
    let _ = slint::spawn_local(async move {
        let Some(w) = window() else { return };
        if !matches!(task.await, Ok(Ok(()))) {
            let msg = tr("castConnectFailed").replace("{device}", &name);
            return crate::notifications::toast::push(&msg, crate::notifications::toast::Tone::Error);
        }
        let code = crate::dialogs::form_dialog::field("phoneCastCode", String::new(), "0000".into(), false);
        crate::dialogs::form_dialog::show(&w, crate::dialogs::form_dialog::Kind::TvCode, &serde_json::Value::Null, name.clone(), vec![code]);
        let f = w.global::<crate::ui::Form>();
        f.set_desc(tr("castNeedsPairing").replace("{device}", &name).into());
        f.set_left(tr("npCancel").into());
        f.set_ok(tr("lastfmConnect").into());
        f.set_open(true);
    });
}

pub fn pair_code(w: &AppWindow, code: String) {
    if code.is_empty() {
        return;
    }
    let f = w.global::<crate::ui::Form>();
    f.set_failed(Default::default());
    f.set_busy(true);
    let id = ST.with(|s| s.borrow().tried.clone());
    let dev = format!("dev:{id}");
    let task = zp::rt::spawn(async move {
        let done = zp::cast_pair_finish(code).await;
        if done.is_err() {
            let _ = zp::cast_pair_start(id).await;
        }
        done
    });
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        let ok = matches!(task.await, Ok(Ok(())));
        let Some(w) = weak.upgrade() else { return };
        let f = w.global::<crate::ui::Form>();
        f.set_busy(false);
        if ok {
            crate::dialogs::form_dialog::close(&w);
            pick(&w, &dev);
        } else {
            f.set_failed(tr("handoffBadCode").into());
        }
    });
}

fn on_status(s: &CastStatus) {
    let Some(w) = window() else { return };
    if s.conn == "closed" {
        let (was, conn, resume) = ST.with(|st| {
            let mut st = st.borrow_mut();
            (st.device.take(), std::mem::take(&mut st.conn), st.resume)
        });
        if was.is_none() {
            return;
        }
        if !s.error.is_empty() {
            let base = if conn == "connecting" { tr("castConnectFailed") } else { tr("castLost") };
            let id = ST.with(|st| st.borrow().tried.clone());
            if s.error.contains("pairing required") && id.starts_with("airplay:") {
                pair(id, s.device.clone());
            } else {
                crate::notifications::toast::push(&base.replace("{device}", &s.device), crate::notifications::toast::Tone::Error);
            }
        }
        let (t, play) = if conn == "connecting" { resume } else { (s.time, false) };
        headless::cast_ended(t);
        if play {
            crate::player::player_bar::on_action("toggle-play");
        }
        show(&w);
        refresh_menu();
        return;
    }
    let idle = if s.player == "IDLE" { s.idle.clone() } else { String::new() };
    let before = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.conn = s.conn;
        std::mem::replace(&mut st.idle, idle.clone())
    });
    if idle == "ERROR" && before != "ERROR" {
        crate::notifications::toast::push(&tr(not_loaded()).replace("{device}", &s.device), crate::notifications::toast::Tone::Error);
    }
    crate::player::player_bar::poke();
}
