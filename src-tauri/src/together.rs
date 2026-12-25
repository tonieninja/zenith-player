//! Słuchanie razem przez internet: gospodarz rozsyła utwór i sekundę, goście grają to samo u siebie.
// serwer i szyfrowanie jak w relay.rs; z krótkiego kodu wychodzi i temat, i klucz, więc serwer go nie zna

use crate::native_audio::headless;
use crate::relay::{self, Room};
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const AAD: &str = "j";
const NEXT: usize = 3;
// 32 znaki bez 0/O i 1/I, czyli 5 bitów na znak: 60 bitów kodu i kosztowne wyliczenie klucza
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LEN: usize = 12;
const ROUNDS: u32 = 200_000;
// ntfy.sh przyjmuje 250 wiadomości dziennie, więc seria przeskoków ma iść jedną
const GAP: Duration = Duration::from_millis(1500);
const MAX_GUESTS: usize = 50;
/// O tyle sekund gość może się rozjechać z gospodarzem, zanim przeskoczy.
const DRIFT: f64 = 0.35;
/// Po takim czasie od startu utworu pozycja gościa jest już prawdziwa, a nie wczytywana.
const SETTLE: Duration = Duration::from_secs(4);

struct Session {
    code: String,
    server: String,
    room: Room,
    host: bool,
    guests: Vec<(String, String)>,
    seen: VecDeque<(i64, u64)>,
    /// Ostatni stan od gospodarza.
    now: Option<Value>,
    /// Nowy gość czeka na stan, choć nic się nie zmieniło.
    greet: bool,
}

pub struct Status {
    pub code: String,
    pub host: bool,
    pub guests: Vec<String>,
    pub host_name: String,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

fn with<R>(f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    let mut s = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    s.as_mut().map(f)
}

fn open(code: String, server: String, host: bool) -> Option<Session> {
    let room = derive(&code)?;
    Some(Session {
        code,
        server,
        room,
        host,
        guests: Vec::new(),
        seen: VecDeque::new(),
        now: None,
        greet: false,
    })
}

fn derive(code: &str) -> Option<Room> {
    let mut out = [0u8; 48];
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        std::num::NonZeroU32::new(ROUNDS)?,
        b"zenith listen together",
        code.as_bytes(),
        &mut out,
    );
    Some(Room {
        id: out[..16].iter().map(|b| format!("{b:02x}")).collect(),
        key: B64.encode(&out[16..]),
    })
}

fn new_code() -> Option<String> {
    let mut b = [0u8; CODE_LEN];
    getrandom::getrandom(&mut b).ok()?;
    Some(
        b.iter()
            .map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char)
            .collect(),
    )
}

/// Kod do pokazania i wklejenia; obcy serwer dopisany po małpie, bo gość musi słuchać na tym samym.
fn shown(code: &str, server: &str) -> String {
    let code = format!("{}-{}-{}", &code[..4], &code[4..8], &code[8..]);
    match server.strip_prefix("https://") {
        Some(host) if server != relay::DEFAULT_SERVER => format!("{code}@{host}"),
        _ => code,
    }
}

pub(crate) fn parse(text: &str) -> Option<(String, String)> {
    let (code, server) = match text.trim().split_once('@') {
        Some((c, s)) => (c, relay::server_ok(&format!("https://{s}"))?),
        None => (text, relay::DEFAULT_SERVER.to_string()),
    };
    let code: String = code
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let ok = code.len() == CODE_LEN && code.bytes().all(|b| ALPHABET.contains(&b));
    ok.then_some((code, server))
}

pub(crate) fn topic() -> Option<String> {
    with(|s| format!("{}/zj{}", s.server, s.room.id))
}

/// Gość gra kolejkę gospodarza, więc jego silnik nie dokłada radia od siebie.
pub fn guest() -> bool {
    with(|s| !s.host).unwrap_or(false)
}

pub fn status() -> Option<Status> {
    with(|s| Status {
        code: shown(&s.code, &s.server),
        host: s.host,
        guests: s.guests.iter().map(|g| g.1.clone()).collect(),
        host_name: s
            .now
            .as_ref()
            .and_then(|v| v["name"].as_str())
            .map(relay::clean_name)
            .unwrap_or_default(),
    })
}

pub async fn create() -> Result<(), String> {
    leave().await;
    let server = relay::me().0;
    let code = new_code().ok_or("no random numbers")?;
    start(code, server, true).await?;
    // kod pokoju, którego serwer nie przyjął, nie zadziałałby u nikogo
    if !send(json!({ "type": "open" })).await {
        close();
        return Err("relay refused".into());
    }
    crate::rt::spawn(tell());
    Ok(())
}

pub async fn join(text: &str) -> Result<(), String> {
    let (code, server) = parse(text).ok_or("bad code")?;
    leave().await;
    start(code, server, false).await?;
    // nasłuch łączy się chwilę, więc pierwsze powitanie może wyprzedzić odpowiedź
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        send(json!({ "type": "hi" })).await;
        for _ in 0..40 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if with(|s| s.now.is_some()).ok_or("cancelled")? {
                return Ok(());
            }
        }
    }
    close();
    Err("no answer".into())
}

async fn start(code: String, server: String, host: bool) -> Result<(), String> {
    let s = tokio::task::spawn_blocking(move || open(code, server, host))
        .await
        .map_err(|e| e.to_string())?
        .ok_or("no session")?;
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
    relay::changed();
    Ok(())
}

pub async fn leave() {
    let Some(host) = with(|s| s.host) else {
        return;
    };
    send(json!({ "type": if host { "end" } else { "bye" } })).await;
    close();
}

fn close() {
    *SESSION.lock().unwrap_or_else(|e| e.into_inner()) = None;
    WAKE.notify_one();
    relay::changed();
}

/// Gospodarz może nie brać utworów od gości.
pub const ADDS: &str = "zenith_together_adds";

pub fn adds() -> bool {
    crate::prefs::value(ADDS).as_deref() != Some("0")
}

/// Gość dokłada utwór do kolejki gospodarza. None: nie jest gościem i utwór idzie do własnej; false: gospodarz nie bierze.
pub fn propose(track: &Value) -> Option<bool> {
    // starsza wersja u gospodarza nie wysyła tego pola i bierze wszystko
    let open = with(|s| (!s.host).then(|| s.now.as_ref().is_none_or(|v| v["adds"] != false)))??;
    if let Some(t) = relay::slim(track, true).filter(|_| open) {
        crate::rt::spawn(async move { send(json!({ "type": "add", "track": t })).await });
    }
    Some(open)
}

/// Goście od razu dowiadują się o zmianie zgody na dokładanie.
pub fn adds_changed() {
    with(|s| s.greet = true);
    WAKE.notify_one();
}

async fn send(v: Value) -> bool {
    let (_, me, name) = relay::me();
    let Some((server, topic, body)) = with(|s| {
        let mut v = v;
        v["from"] = me.into();
        v["name"] = name.into();
        let body = relay::seal(&s.room, AAD, &v).filter(|m| m.len() <= relay::MAX_MSG)?;
        Some((s.server.clone(), format!("zj{}", s.room.id), body))
    })
    .flatten() else {
        return false;
    };
    relay::publish(&server, &topic, body).await
}

/// Silnik woła po każdej zmianie: nowy utwór, pauza, przewinięcie.
pub(crate) fn changed() {
    if with(|s| s.host).unwrap_or(false) {
        WAKE.notify_one();
    }
}

async fn tell() {
    let mut sent: Option<(Value, Instant)> = None;
    let mut misses = 0;
    loop {
        WAKE.notified().await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let Some(greet) = with(|s| s.host.then(|| std::mem::take(&mut s.greet))).flatten() else {
            return;
        };
        // pusta kolejka też jest odpowiedzią, bez niej gość dostałby „nie ma takiego pokoju”
        let view = headless::handoff_view(NEXT).unwrap_or_default();
        let playing = headless::api_state()["playing"] == true;
        let now = now_msg(&view, playing);
        let known = sent.as_ref().is_some_and(|(p, at)| same(p, *at, &now));
        if known && !greet {
            continue;
        }
        if send(now.clone()).await {
            sent = Some((now, Instant::now()));
            misses = 0;
        } else {
            with(|s| s.greet |= greet);
            misses += 1;
            // następna zmiana budzi od razu, a bez niej gość czekałby na wiadomość do końca utworu
            let _ = tokio::time::timeout(send_again(misses), WAKE.notified()).await;
            WAKE.notify_one();
        }
        tokio::time::sleep(GAP).await;
    }
}

fn send_again(misses: u32) -> Duration {
    (GAP * (1 << misses.min(6))).min(Duration::from_secs(60))
}

// pliku z dysku gość nie ma, więc zamiast utworu idzie null i u gościa jest cisza
fn now_msg(view: &Value, playing: bool) -> Value {
    let next: Vec<Value> = view["next"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| relay::slim(t, false))
        .take(NEXT)
        .collect();
    let position = view["position"].as_f64().unwrap_or(0.0);
    json!({
        "type": "now",
        "track": relay::slim(&view["track"], true),
        "next": next,
        "position": position.clamp(0.0, 86_400.0),
        "playing": playing,
        "adds": adds(),
    })
}

fn same(prev: &Value, at: Instant, now: &Value) -> bool {
    let ids = |v: &Value| -> Vec<Value> {
        let next = v["next"].as_array().into_iter().flatten();
        std::iter::once(&v["track"])
            .chain(next)
            .map(|t| t["id"].clone())
            .collect()
    };
    if prev["playing"] != now["playing"] || ids(prev) != ids(now) {
        return false;
    }
    let ran = if prev["playing"] == true {
        at.elapsed().as_secs_f64()
    } else {
        0.0
    };
    let want = prev["position"].as_f64().unwrap_or(0.0) + ran;
    (now["position"].as_f64().unwrap_or(0.0) - want).abs() <= 1.5
}

/// Gdzie gospodarz jest teraz, licząc od chwili wysłania wiadomości.
// zegary obu komputerów muszą się zgadzać; mierzyć różnicę, gdy ktoś zgłosi stałe przesunięcie
fn expected(v: &Value, now_ms: i64) -> f64 {
    let at = v["position"].as_f64().filter(|p| p.is_finite());
    let ago = (now_ms - v["ts"].as_i64().unwrap_or(now_ms)) as f64 / 1000.0;
    let ran = if v["playing"] == true {
        ago.clamp(0.0, 86_400.0)
    } else {
        0.0
    };
    (at.unwrap_or(0.0) + ran).clamp(0.0, 86_400.0)
}

fn event(kind: &str, name: &str, title: &str) {
    crate::host::emit(
        "zenith-together",
        json!({ "kind": kind, "name": name, "title": title }),
    );
}

pub(crate) fn on_message(topic: &str, msg: &str) {
    let me = relay::me().1;
    let got = with(|s| {
        if topic.strip_prefix("zj") != Some(&s.room.id) {
            return None;
        }
        let v = relay::open_raw(&s.room, AAD, msg)?;
        relay::fresh(&mut s.seen, &v, relay::now_ms()).then_some((v, s.host))
    });
    let Some((v, host)) = got.flatten() else {
        return;
    };
    let from = v["from"].as_str().unwrap_or("").to_string();
    if !relay::valid_peer_id(&from) || from == me {
        return;
    }
    let name = relay::clean_name(v["name"].as_str().unwrap_or(""));
    match (v["type"].as_str().unwrap_or(""), host) {
        ("hi", true) => {
            with(|s| {
                s.greet = true;
                s.guests.retain(|g| g.0 != from);
                if s.guests.len() < MAX_GUESTS {
                    s.guests.push((from, name.clone()));
                }
            });
            WAKE.notify_one();
            event("joined", &name, "");
        }
        ("bye", true) => {
            with(|s| s.guests.retain(|g| g.0 != from));
            event("left", &name, "");
        }
        ("add", true) if adds() => {
            if let Some(t) = relay::slim(&v["track"], true) {
                headless::api_command(&json!({ "cmd": "addTrack", "track": t }));
                WAKE.notify_one();
                event("added", &name, t["title"].as_str().unwrap_or(""));
            }
        }
        ("now", false) => follow(v),
        ("end", false) => {
            close();
            event("ended", &name, "");
        }
        _ => {}
    }
}

fn follow(v: Value) {
    let first = with(|s| s.now.replace(v.clone()).is_none()).unwrap_or(false);
    if first {
        event("joined", "", "");
    }
    let here = headless::api_state()["track"]["id"].clone();
    let track = relay::slim(&v["track"], true);
    match track {
        Some(t) if t["id"] != here => crate::host::deliver(
            "zenith-api-cmd",
            &json!({
                "cmd": "together",
                "track": t,
                "next": v["next"].as_array().into_iter().flatten()
                    .filter_map(|t| relay::slim(t, false)).take(NEXT).collect::<Vec<_>>(),
                "position": expected(&v, relay::now_ms()),
            })
            .to_string(),
            true,
        ),
        _ => align(&v),
    }
    crate::rt::spawn(async move {
        tokio::time::sleep(SETTLE).await;
        if with(|s| s.now.as_ref() == Some(&v)).unwrap_or(false) {
            align(&v);
        }
    });
}

fn align(v: &Value) {
    let st = headless::api_state();
    let known = v["track"]["id"].is_string() && st["track"]["id"] == v["track"]["id"];
    let play = known && v["playing"] == true;
    if (st["playing"] == true) != play {
        headless::api_command(&json!({ "cmd": if play { "play" } else { "pause" } }));
    }
    let want = expected(v, relay::now_ms());
    let off = (st["position"].as_f64().unwrap_or(0.0) - want).abs();
    if known && off > DRIFT {
        headless::api_command(&json!({ "cmd": "seek", "value": want }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str) -> Value {
        json!({ "id": id, "title": "Song", "artist": "Band", "cover": "https://x/y.jpg" })
    }

    #[test]
    fn a_message_that_did_not_go_out_is_sent_again_less_and_less_often() {
        let secs = |n| send_again(n).as_secs();
        assert_eq!([secs(1), secs(2), secs(5), secs(400)], [3, 6, 48, 60]);
    }

    #[test]
    fn codes_survive_how_people_type_them() {
        let code = "ABCDEFGH2345";
        assert_eq!(shown(code, relay::DEFAULT_SERVER), "ABCD-EFGH-2345");
        let own = shown(code, "https://ntfy.example.org");
        assert_eq!(own, "ABCD-EFGH-2345@ntfy.example.org");
        for typed in ["ABCD-EFGH-2345", " abcdefgh2345 ", "abcd efgh 2345"] {
            let want = (code.to_string(), relay::DEFAULT_SERVER.to_string());
            assert_eq!(parse(typed), Some(want));
        }
        let want = (code.to_string(), "https://ntfy.example.org".to_string());
        assert_eq!(parse(&own), Some(want));
        for bad in [
            "",
            "ABCD-EFGH-234",
            "ABCD-EFGH-2340",
            "ABCD-EFGH-2345@",
            "żółw",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        let made = new_code().unwrap();
        assert!(parse(&made).is_some());
        let (a, b) = (derive(code).unwrap(), derive(&made).unwrap());
        assert!(a.valid() && a != b);
    }

    #[test]
    fn only_real_changes_reach_the_guests() {
        let view = json!({
            "track": track("aaaaaaaaaaa"),
            "next": [track("bbbbbbbbbbb"), track("ddddddddddL")],
            "position": 30.0,
        });
        let now = now_msg(&view, true);
        assert_eq!(
            now["next"].as_array().unwrap().len(),
            1,
            "bez pliku z dysku"
        );
        let at = Instant::now();
        assert!(same(&now, at, &now));
        let moved = |k: &str, v: Value| {
            let mut n = now.clone();
            n[k] = v;
            n
        };
        assert!(same(&now, at, &moved("position", json!(31.0))));
        assert!(!same(&now, at, &moved("position", json!(60.0))));
        assert!(!same(&now, at, &moved("playing", json!(false))));
        assert!(!same(&now, at, &moved("next", json!([]))));
        let local = json!({ "track": track("ddddddddddL"), "next": [], "position": 0.0 });
        assert!(now_msg(&local, true)["track"].is_null());
        assert!(now_msg(&Value::Null, false)["track"].is_null());
    }

    #[test]
    fn a_guest_counts_the_way_since_the_message_left() {
        let v = |playing| json!({ "position": 10.0, "ts": 1_000_000, "playing": playing });
        assert_eq!(expected(&v(true), 1_002_500), 12.5);
        assert_eq!(expected(&v(false), 1_002_500), 10.0);
        // zegar gościa spóźniony względem gospodarza nie cofa utworu
        assert_eq!(expected(&v(true), 990_000), 10.0);
    }

    #[test]
    fn a_host_keeps_the_list_of_guests_and_answers_them() {
        let mut s = open("ABCDEFGH2345".into(), "https://x".into(), true).unwrap();
        let room = s.room.clone();
        s.greet = false;
        *SESSION.lock().unwrap() = Some(s);
        let topic = format!("zj{}", room.id);
        let say = |kind: &str| {
            let v = json!({ "type": kind, "from": "fedcba9876543210", "name": "Ola" });
            relay::seal(&room, AAD, &v).unwrap()
        };
        let hi = say("hi");
        on_message(&topic, &hi);
        assert_eq!(status().unwrap().guests, ["Ola"]);
        assert!(with(|s| std::mem::take(&mut s.greet)).unwrap());
        on_message(&topic, &hi);
        assert!(!with(|s| s.greet).unwrap(), "powtórzona wiadomość");
        on_message("zj0", &say("bye"));
        assert_eq!(status().unwrap().guests.len(), 1, "cudzy temat");
        on_message(&topic, &say("bye"));
        assert!(status().unwrap().guests.is_empty() && !guest());
        close();
        assert!(status().is_none() && super::topic().is_none());
    }
}
