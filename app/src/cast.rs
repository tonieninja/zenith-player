// Przycisk Cast w pasku jak CastButton.tsx: Chromecast, DLNA i AirPlay z wykrywania, prowadzi je silnik (headless).
use crate::ui::{AppWindow, MenuItem, Now};
use slint::ComponentHandle;
use std::cell::RefCell;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, CastDevice, CastStatus};

#[derive(Default)]
struct St {
    devices: Vec<CastDevice>,
    scanning: bool,
    // urządzenie bieżącej sesji i stan sprzed ostatniego zdarzenia (komunikat błędu zależy od tego, czy już grało)
    device: Option<String>,
    conn: &'static str,
    idle: String,
    anchor: [f32; 4],
    // miejsce i odtwarzanie sprzed wyboru urządzenia: nieudane połączenie wraca do nich zamiast do 0:00
    resume: (f64, bool),
    // Play Anywhere: komputery z tej samej grupy przekaźnika
    peers: Vec<zp::relay::Peer>,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
    static MAIN: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

pub fn install(w: &AppWindow) {
    MAIN.with(|m| *m.borrow_mut() = w.as_weak());
}

fn window() -> Option<AppWindow> {
    MAIN.with(|m| m.borrow().upgrade())
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// castDeviceLabel: ten sam telewizor bywa na liście jako Chromecast, DLNA i AirPlay.
pub fn label(d: &CastDevice) -> String {
    match d.kind.as_str() {
        "dlna" => format!("{} · DLNA", d.name),
        "airplay" => format!("{} · AirPlay", d.name),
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
        if !s.scanning && s.devices.is_empty() {
            let mut note = tr("castNoDevices");
            if cfg!(target_os = "macos") {
                note = format!("{note} {}", tr("castMacPermission"));
            }
            out.insert(0, MenuItem { section: note.to_uppercase().into(), ..item("rescan".into(), tr("castSearchAgain")) });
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
    crate::menu::header(w, "cast", &text, scanning);
}

pub fn menu(w: &AppWindow, anchor: [f32; 4]) {
    if crate::menu::is_open("cast") {
        return crate::menu::close(w);
    }
    // połączone komputery czyta dopiero otwarte menu, bo przycisk siedzi w pasku przez cały czas
    let peers = zp::relay::status().peers;
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.scanning = true;
        s.anchor = anchor;
        s.peers = peers;
    });
    crate::menu::open(w, "cast", anchor, items(), pick);
    header(w);
    scan();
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
    if crate::menu::is_open("cast") {
        crate::menu::update(&w, "cast", items());
        header(&w);
    }
}

fn pick(w: &AppWindow, key: &str) {
    match key {
        "stop" => zp::cast_disconnect(),
        "phone" => w.global::<crate::ui::Nav>().invoke_go("settings:devices:remote-control".into()),
        "rescan" => {
            ST.with(|s| s.borrow_mut().scanning = true);
            // keepOpen: menu zostaje i pokazuje wykrywanie
            let anchor = ST.with(|s| s.borrow().anchor);
            crate::menu::open(w, "cast", anchor, items(), pick);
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
                    crate::toast::push(&tr("handoffFailed"), crate::toast::Tone::Error);
                }
            });
        }
        _ => {
            let Some(id) = key.strip_prefix("dev:") else { return };
            let name = ST.with(|s| s.borrow().devices.iter().find(|d| d.id == id).map(|d| d.name.clone()));
            let Some(name) = name else { return };
            let snap = headless::shown_snapshot();
            let back = (snap.t, !snap.paused && snap.has_source);
            let started = zp::cast_connect(id, |s: &CastStatus| {
                let s = s.clone();
                let _ = slint::invoke_from_event_loop(move || on_status(&s));
            });
            match started {
                Ok(_) => {
                    ST.with(|s| {
                        let mut s = s.borrow_mut();
                        s.device = Some(name);
                        s.conn = "connecting";
                        s.idle.clear();
                        s.resume = back;
                    });
                    headless::cast_here(back.0, back.1);
                    show(w);
                }
                Err(_) => crate::toast::push(
                    &tr("castConnectFailed").replace("{device}", &name),
                    crate::toast::Tone::Error,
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
    crate::player::poke();
}

/// Utwór nie trafił na telewizor; po końcu sesji komunikat daje już `on_status`.
pub fn load_failed(error: &str) {
    let Some(device) = ST.with(|s| s.borrow().device.clone()) else { return };
    let key = if error == "not castable" { "castNotCastable" } else { "castLoadFailed" };
    crate::toast::push(&tr(key).replace("{device}", &device), crate::toast::Tone::Error);
}

/// Zdarzenie sesji (useCast i useCastControl): koniec z komunikatem, błąd wczytania raz na utwór.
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
            let msg = if s.error.contains("pairing required") { tr("castNeedsPairing") } else { base };
            crate::toast::push(&msg.replace("{device}", &s.device), crate::toast::Tone::Error);
        }
        // telewizor, który nie odpowiedział, nie ma swojej pozycji; utwór wraca tam, gdzie był, i gra dalej
        let (t, play) = if conn == "connecting" { resume } else { (s.time, false) };
        headless::cast_ended(t);
        if play {
            crate::player::on_action("toggle-play");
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
        crate::toast::push(&tr("castLoadFailed").replace("{device}", &s.device), crate::toast::Tone::Error);
    }
    crate::player::poke();
}
