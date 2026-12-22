// Pilot w telefonie jak RemoteOptions.tsx i RelayRemoteSetting: serwer w silniku, tu start, panel i komendy okna.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, SetRow};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use zenith_player_lib::{self as zp, prefs};

#[derive(Default)]
struct St {
    port: Option<String>,
    pin: Option<String>,
    info: Option<zp::RemoteInfo>,
    fw: Option<zp::FirewallStatus>,
    fw_busy: bool,
    fw_failed: bool,
    error: String,
    // kod QR rysowany raz na adres
    qr: Option<(String, Image)>,
    relay_qr: Option<(String, Image)>,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
    static POLL: slint::Timer = slint::Timer::default();
}

const ID: &str = "remote-control";

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn on() -> bool {
    crate::settings::plugin_on(ID)
}

/// Kod QR z SVG silnika; ostre piksele, więc bez wygładzania przy skalowaniu.
fn qr_image(svg: &str, px: u32) -> Option<Image> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
    let mut map = tiny_skia::Pixmap::new(px, px)?;
    map.fill(tiny_skia::Color::WHITE);
    let k = px as f32 / tree.size().width().max(tree.size().height());
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut map.as_mut());
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(px, px);
    for (o, p) in buf.make_mut_slice().iter_mut().zip(map.pixels()) {
        let c = p.demultiply();
        *o = Rgba8Pixel::new(c.red(), c.green(), c.blue(), c.alpha());
    }
    Some(Image::from_rgba8(buf))
}

fn cached(slot: &mut Option<(String, Image)>, svg: &str) -> Image {
    if let Some((s, img)) = slot.as_ref().filter(|(s, _)| s == svg) {
        let _ = s;
        return img.clone();
    }
    let px = (180.0 * crate::settings::scale()).round() as u32;
    let img = qr_image(svg, px).unwrap_or_default();
    *slot = Some((svg.to_string(), img.clone()));
    img
}

/// Przy starcie aplikacji, gdy wtyczka jest włączona.
pub fn boot() {
    if on() {
        start();
    }
}

fn start() {
    zp::rt::spawn(async {
        let r = zp::remote_start_native().await;
        let fw = zp::remote_firewall_status().await;
        let _ = slint::invoke_from_event_loop(move || {
            ST.with(|s| {
                let mut s = s.borrow_mut();
                match r {
                    Ok(i) => {
                        s.info = Some(i);
                        s.error.clear();
                    }
                    Err(e) => s.error = format!("{}: {}", tr("remoteError"), toast::error_text(&e)),
                }
                s.fw = Some(fw);
            });
            crate::settings::refresh();
        });
    });
}

/// Włączenie albo wyłączenie wtyczki w ustawieniach.
pub fn applied() {
    if on() {
        start();
    } else {
        zp::remote_stop();
        ST.with(|s| s.borrow_mut().info = None);
    }
}

// licznik podłączonych telefonów co 3 s, tylko gdy panel jest otwarty
fn poll() {
    POLL.with(|t| {
        if t.running() {
            return;
        }
        t.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(3),
            || {
                if !on() || !crate::settings::is_open(ID) {
                    POLL.with(slint::Timer::stop);
                    return;
                }
                let info = zp::remote_info();
                let changed = ST.with(|s| {
                    let s = s.borrow();
                    s.info.as_ref().is_none_or(|i| {
                        (i.clients, i.paired_devices, &i.url) != (info.clients, info.paired_devices, &info.url)
                    })
                });
                if changed {
                    ST.with(|s| s.borrow_mut().info = Some(info));
                    crate::settings::refresh();
                }
            },
        );
    });
}

fn row(id: &str) -> SetRow {
    SetRow {
        id: format!("{ID}:{id}").into(),
        sub: 1,
        ..SetRow::default()
    }
}

pub fn rows() -> Vec<SetRow> {
    let on = on();
    if on {
        poll();
    }
    let pin_saved = prefs::value(zp::REMOTE_PIN_KEY).unwrap_or_default();
    let (port, pin) = ST.with(|s| {
        let s = s.borrow();
        (
            s.port.clone().unwrap_or_else(|| zp::remote_port().to_string()),
            s.pin.clone().unwrap_or(pin_saved),
        )
    });
    let pair = prefs::value(zp::REMOTE_PAIR_KEY).as_deref() != Some("0");
    let mut rows = Vec::new();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let url = s.info.as_ref().and_then(|i| i.url.clone());
        let mdns = s.info.as_ref().and_then(|i| i.mdns_url.clone());
        rows.push(SetRow {
            kind: if on { 6 } else { 0 },
            name: tr("remoteUrl").into(),
            desc: match mdns.filter(|_| on) {
                Some(m) => format!("{}\n{m}", tr("remoteUrlDesc")),
                None => tr("remoteUrlDesc"),
            }
            .into(),
            value: url.unwrap_or_else(|| tr("remoteStarting")).into(),
            first: true,
            ..row("url")
        });
        if let Some(fw) = s.fw.as_ref().filter(|f| on && f.windows && !f.rule_ok) {
            let text = if s.fw_failed {
                "remoteFwFailed"
            } else if fw.public_network {
                "remoteFwPublic"
            } else if fw.blocked {
                "remoteFwBlocked"
            } else {
                "remoteFwMissing"
            };
            rows.push(SetRow {
                kind: 3,
                desc: tr(text).into(),
                button: tr(if s.fw_busy { "remoteFwBusy" } else { "remoteFwFix" }).into(),
                disabled: s.fw_busy,
                ..row("firewall")
            });
        }
        let clients = s.info.as_ref().map_or(0, |i| i.clients);
        if let Some(cmd) = s.fw.as_ref().and_then(|f| f.open_port.clone()).filter(|_| on && clients == 0) {
            rows.push(SetRow {
                desc: format!("{}\n{cmd}", tr("remoteLinuxFw")).into(),
                ..row("open-port")
            });
        }
        if let Some(svg) = s.info.as_ref().and_then(|i| i.qr_svg.clone()).filter(|_| on) {
            let img = cached(&mut s.qr, &svg);
            rows.push(SetRow {
                kind: 8,
                icon: img,
                name: tr("remoteQrAlt").into(),
                ..row("qr")
            });
        }
        // bez PIN-u serwer i tak wpuszcza tylko sparowane telefony, więc link QR zostaje włączony
        rows.push(SetRow {
            kind: 1,
            on: pair || pin.trim().is_empty(),
            disabled: pin.trim().is_empty(),
            name: tr("remotePairMode").into(),
            desc: tr("remotePairModeDesc").into(),
            ..row("pair")
        });
        rows.push(SetRow {
            kind: 5,
            name: tr("remotePort").into(),
            desc: tr("remotePortDesc").into(),
            value: port.into(),
            ..row("port")
        });
        rows.push(SetRow {
            kind: 5,
            name: tr("remotePin").into(),
            desc: tr("remotePinDesc").into(),
            value: pin.into(),
            ..row("pin")
        });
        if let Some(i) = s.info.as_ref().filter(|_| on) {
            rows.push(SetRow {
                kind: if i.paired_devices > 0 { 3 } else { 0 },
                name: format!("{}: {}", tr("remoteClients"), i.clients).into(),
                desc: format!("{}: {}", tr("remotePaired"), i.paired_devices).into(),
                button: tr("remoteForget").into(),
                ..row("devices")
            });
        }
        if !s.error.is_empty() {
            rows.push(SetRow {
                desc: s.error.as_str().into(),
                ..row("error")
            });
        }
        rows.push(SetRow {
            desc: tr("remoteFirewall").into(),
            ..row("note")
        });
        if on {
            let relay = zp::relay::status();
            rows.push(SetRow {
                kind: 1,
                on: relay.remote_on,
                name: tr("relayRemote").into(),
                desc: tr("relayRemoteDesc").into(),
                ..row("relay")
            });
            if let Some(svg) = relay.remote_qr.filter(|_| relay.remote_on) {
                let img = cached(&mut s.relay_qr, &svg);
                rows.push(SetRow {
                    kind: 8,
                    icon: img,
                    name: tr("relayQrAlt").into(),
                    ..row("relay-qr")
                });
                rows.push(SetRow {
                    kind: 3,
                    desc: relay.server.into(),
                    button: tr("relayRemoteReset").into(),
                    ..row("relay-reset")
                });
            }
        }
    });
    if let Some(r) = rows.last_mut() {
        r.last = true;
    }
    rows
}

pub fn text(id: &str, value: &str) -> bool {
    let v = value.to_string();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        match id {
            "remote-control:port" => s.port = Some(v),
            "remote-control:pin" => s.pin = Some(v),
            _ => return false,
        }
        true
    })
}

/// apply z RemoteOptions: zły port wraca do zapisanego, zmiana portu albo PIN-u restartuje serwer.
fn apply() {
    let (port, pin) = ST.with(|s| {
        let s = s.borrow();
        (s.port.clone(), s.pin.clone())
    });
    let Some(n) = port
        .as_deref()
        .map_or(Some(zp::remote_port()), |p| p.trim().parse::<u16>().ok().filter(|n| *n >= 1024))
    else {
        ST.with(|s| s.borrow_mut().port = None);
        return;
    };
    let pin: String = pin
        .unwrap_or_else(|| prefs::value(zp::REMOTE_PIN_KEY).unwrap_or_default())
        .trim()
        .chars()
        .take(32)
        .collect();
    let changed = n != zp::remote_port() || pin != prefs::value(zp::REMOTE_PIN_KEY).unwrap_or_default();
    prefs::put(zp::REMOTE_PORT_KEY, &n.to_string());
    if pin.is_empty() {
        prefs::clear(zp::REMOTE_PIN_KEY);
    } else {
        prefs::put(zp::REMOTE_PIN_KEY, &pin);
    }
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.port = None;
        s.pin = None;
    });
    if changed && on() {
        start();
    }
}

pub fn press(w: &AppWindow, id: &str) -> bool {
    match id {
        "remote-control:port" | "remote-control:pin" => apply(),
        "remote-control:devices" => {
            let i = zp::remote_forget_devices();
            ST.with(|s| s.borrow_mut().info = Some(i));
        }
        "remote-control:relay-reset" => {
            zp::relay::remote_reset();
        }
        "remote-control:firewall" => {
            let public = ST.with(|s| {
                let mut s = s.borrow_mut();
                s.fw_busy = true;
                s.fw.as_ref().is_some_and(|f| f.public_network)
            });
            #[cfg(windows)]
            let hwnd = crate::chrome::hwnd_of(w).map_or(0, |h| h.0 as isize);
            #[cfg(not(windows))]
            let hwnd = {
                let _ = w;
                0
            };
            zp::rt::spawn(async move {
                let ok = zp::remote_firewall_allow_native(hwnd, public).await;
                let mut fw = zp::remote_firewall_status().await;
                if !ok {
                    fw.rule_ok = false;
                }
                let _ = slint::invoke_from_event_loop(move || {
                    ST.with(|s| {
                        let mut s = s.borrow_mut();
                        s.fw_busy = false;
                        s.fw_failed = !ok;
                        s.fw = Some(fw);
                    });
                    crate::settings::refresh();
                });
            });
        }
        _ => return false,
    }
    true
}

pub fn toggle(id: &str) -> bool {
    match id {
        "remote-control:pair" => {
            let pair = prefs::value(zp::REMOTE_PAIR_KEY).as_deref() != Some("0");
            prefs::put(zp::REMOTE_PAIR_KEY, if pair { "0" } else { "1" });
            if on() {
                start();
            }
        }
        "remote-control:relay" => {
            let now = zp::relay::status().remote_on;
            zp::relay::remote_set(!now);
        }
        _ => return false,
    }
    true
}

/// Komendy pilota, których silnik nie wykona sam (useRemoteBridge): polubienie, tasowanie, minutnik, granie.
pub fn command(w: &AppWindow, payload: &serde_json::Value) {
    let c: serde_json::Value = match payload.as_str() {
        Some(s) => serde_json::from_str(s).unwrap_or_default(),
        None => payload.clone(),
    };
    let track = |t: &serde_json::Value| {
        serde_json::json!({
            "id": t["id"], "type": "track",
            "title": t["title"].as_str().filter(|s| !s.is_empty()).map_or_else(|| tr("unknownTrack"), str::to_string),
            "artist": t["artist"].as_str().unwrap_or(""),
            "cover": t["cover"], "coverSmall": t["cover"],
            "coverLarge": if t["coverLarge"].is_string() { &t["coverLarge"] } else { &t["cover"] },
            "album": t["album"], "durationSec": t["durationSec"],
        })
    };
    match c["cmd"].as_str().unwrap_or("") {
        "like" => crate::keys::run(w, "like"),
        "shuffle" => crate::keys::run(w, "toggle-shuffle"),
        "sleep" => {
            let mins = c["minutes"].as_f64().unwrap_or(0.0);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64);
            let v = if mins > 0.0 {
                serde_json::json!({ "kind": "time", "endsAt": now + (mins * 60_000.0) as u64 })
            } else {
                serde_json::Value::Null
            };
            zp::native_audio::set_sleep_native(v);
            crate::player::poke();
        }
        "playTrack" => {
            let t = track(&c["track"]);
            crate::play::tracks(&t, std::slice::from_ref(&t), None);
        }
        cmd @ ("handoff" | "together") => {
            let list: Vec<serde_json::Value> = std::iter::once(&c["track"])
                .chain(c["next"].as_array().into_iter().flatten())
                .map(track)
                .collect();
            if let Some(first) = list.first() {
                crate::play::tracks(first, &list, None);
                if let Some(at) = c["position"].as_f64().filter(|p| *p > 0.0) {
                    zp::native_audio::headless::action(&format!("seek:{at}"));
                }
            }
            // w pokoju utwór zmienia się co kilka minut, więc bez komunikatu
            if cmd == "handoff" {
                let from = c["from"].as_str().unwrap_or("");
                toast::push(&tr("handoffFrom").replace("{device}", from), Tone::Info);
            }
        }
        _ => {}
    }
}
