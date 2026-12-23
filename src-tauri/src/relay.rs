//! Pilot w telefonie przez internet i przekazywanie odtwarzania między komputerami przez serwer ntfy.
// treść idzie zaszyfrowana kluczem z kodu QR albo kodu łączenia, więc serwer widzi tylko losowe tematy i adresy IP

use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use futures_util::StreamExt;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_SERVER: &str = "https://ntfy.sh";
const PAGE: &str = "https://zenithplayer.me/remote/";
// ntfy przyjmuje 4096 bajtów, dłuższą wiadomość zamienia w załącznik
pub(crate) const MAX_MSG: usize = 4000;
const MAX_ATTACHMENT: usize = 16 << 20;
// ntfy.sh odnawia jedno żądanie na 5 s i przyjmuje 250 wiadomości dziennie z jednego adresu
const PUBLISH_GAP: Duration = Duration::from_secs(5);
// stan wychodzi tylko do telefonu, który odezwał się w tym czasie; strona ponawia „hello” 3 min przed końcem
const ATTACHED_FOR: Duration = Duration::from_secs(900);
const FRESH_MS: i64 = 120_000;
const CLOCK_TELL_GAP: Duration = Duration::from_secs(60);
const OWN_CLOCK_TELL_GAP: Duration = Duration::from_secs(3600);
const ANSWER_WAIT: Duration = Duration::from_secs(30);
const NEXT_TRACKS: usize = 5;

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
pub(crate) struct Room {
    pub(crate) id: String,
    pub(crate) key: String,
}

impl Room {
    fn new() -> Option<Room> {
        let mut k = [0u8; 32];
        getrandom::getrandom(&mut k).ok()?;
        Some(Room {
            id: crate::remote::random_hex(16)?,
            key: B64.encode(k),
        })
    }

    pub(crate) fn valid(&self) -> bool {
        self.id.len() == 32
            && self.id.chars().all(|c| c.is_ascii_hexdigit())
            && self.key().is_some()
    }

    fn key(&self) -> Option<LessSafeKey> {
        let k: [u8; 32] = B64.decode(&self.key).ok()?.try_into().ok()?;
        Some(LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &k).ok()?))
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Peer {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
struct Cfg {
    server: String,
    me: String,
    name: String,
    remote_on: bool,
    remote: Option<Room>,
    group: Option<Room>,
    // z kodu łączenia; osobno, bo cudzy kod nie może przestawić serwera pilotowi. Pusty to ten sam co wyżej
    group_server: String,
    peers: Vec<Peer>,
}

impl Cfg {
    fn group_at(&self) -> &str {
        if self.group_server.is_empty() {
            &self.server
        } else {
            &self.group_server
        }
    }
}

#[derive(Default)]
struct Live {
    cfg: Cfg,
    path: Option<PathBuf>,
    attached: Option<Instant>,
    hello: bool,
    out_state: Option<(String, Instant)>,
    out_search: Option<String>,
    seen: VecDeque<(i64, u64)>,
    // (komputer, od kiedy): czekamy, aż przejmie utwór albo go odda
    sent_to: Option<(String, Instant)>,
    asked: Option<(String, Instant)>,
    blocked_until: Option<Instant>,
    // telefon z innym zegarem: odpowiedź, po której pokaże różnicę zamiast „Zenith isn't answering”
    tell_clock: bool,
    told_clock: Option<Instant>,
    told_own_clock: Option<Instant>,
}

static LIVE: OnceLock<Mutex<Live>> = OnceLock::new();
static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static GEN: OnceLock<tokio::sync::watch::Sender<u64>> = OnceLock::new();

fn live<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    let m = LIVE.get_or_init(Default::default);
    f(&mut m.lock().unwrap_or_else(|e| e.into_inner()))
}

fn gen() -> &'static tokio::sync::watch::Sender<u64> {
    GEN.get_or_init(|| tokio::sync::watch::channel(0).0)
}

/// Po każdej zmianie tematów (włączenie pilota, łączenie komputerów) nasłuch rusza od nowa.
static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub(crate) fn changed() {
    WAKE.notify_one();
    gen().send_modify(|g| *g += 1);
}

fn save(l: &Live) {
    let Some(p) = &l.path else {
        return;
    };
    let Ok(body) = serde_json::to_string(&l.cfg) else {
        return;
    };
    let keys = l.cfg.remote.is_some() || l.cfg.group.is_some();
    let done = if keys {
        crate::secret_store::write_session(p, &body)
    } else {
        crate::secret_store::write_private(p, &body)
    };
    if let Err(e) = done {
        crate::diag::warn(format!("[relay] settings not saved: {e}"));
    }
}

// do 4.11 plik był jawny; taki od razu zapisujemy jeszcze raz
fn load(path: &std::path::Path) -> Result<(Cfg, bool), String> {
    if !path.exists() {
        return Ok(Default::default());
    }
    let read = crate::secret_store::read_private(path);
    let (body, plain) = match read {
        Err(e) if crate::secret_store::no_key(&e) => return Err(e),
        r => r.unwrap_or_default(),
    };
    Ok((serde_json::from_str(&body).unwrap_or_default(), plain))
}

fn seen_path(l: &Live) -> Option<PathBuf> {
    Some(l.path.as_ref()?.with_file_name("relay_seen.json"))
}

/// Serwer, identyfikator i nazwa tego komputera.
pub(crate) fn me() -> (String, String, String) {
    live(|l| (l.cfg.server.clone(), l.cfg.me.clone(), l.cfg.name.clone()))
}

fn host_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .map(|s| clean_name(s.trim()))
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Zenith".into())
}

pub(crate) fn clean_name(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(64).collect()
}

pub fn init() {
    let mut path = crate::host::data_dir().ok().map(|d| d.join("relay.json"));
    let loaded = path.as_deref().map_or(Ok(Default::default()), load);
    let (cfg, plain) = loaded.unwrap_or_else(|e| {
        // bez ścieżki nic się nie zapisze, więc klucze telefonów doczekają startu z otwartym pękiem
        crate::diag::warn(format!("[relay] settings not read: {e}"));
        path = None;
        Default::default()
    });
    live(|l| {
        l.cfg = cfg;
        l.path = path;
        // bez tego przez 2 minuty po restarcie serwer mógłby powtórzyć podsłuchane komendy
        l.seen = seen_path(l)
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let read = l.cfg.clone();
        if l.cfg.server.is_empty() {
            l.cfg.server = DEFAULT_SERVER.into();
        }
        if l.cfg.me.len() != 16 {
            l.cfg.me = crate::remote::random_hex(8).unwrap_or_default();
        }
        if l.cfg.name.is_empty() {
            l.cfg.name = host_name();
        }
        if plain || l.cfg != read {
            save(l);
        }
    });
    if !STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) && !crate::safe_mode::on() {
        crate::rt::spawn(listen(remote_topic));
        crate::rt::spawn(listen(group_topic));
        crate::rt::spawn(listen(|_, _| crate::together::topic()));
        crate::rt::spawn(pump());
        crate::rt::spawn(crate::sync::run(gen().subscribe()));
        // poza Windowsem plik wczytuje się już po oknie, a od komputerów z grupy zależy przycisk w pasku
        event("peers", "");
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn seal(room: &Room, aad: &str, v: &Value) -> Option<String> {
    let mut v = v.clone();
    let mut n = [0u8; 8];
    getrandom::getrandom(&mut n).ok()?;
    v["ts"] = now_ms().into();
    v["n"] = u64::from_le_bytes(n).to_string().into();
    seal_bytes(room, aad, serde_json::to_vec(&v).ok()?).map(|b| b64(&b))
}

pub(crate) fn b64(raw: &[u8]) -> String {
    B64.encode(raw)
}

pub(crate) fn unb64(s: &str) -> Option<Vec<u8>> {
    B64.decode(s).ok()
}

pub(crate) fn seal_bytes(room: &Room, aad: &str, mut buf: Vec<u8>) -> Option<Vec<u8>> {
    let mut nonce = [0u8; 12];
    getrandom::getrandom(&mut nonce).ok()?;
    room.key()?
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(aad.as_bytes()),
            &mut buf,
        )
        .ok()?;
    let mut out = nonce.to_vec();
    out.extend(buf);
    Some(out)
}

pub(crate) fn open_raw(room: &Room, aad: &str, msg: &str) -> Option<Value> {
    let plain = open_bytes(room, aad, &B64.decode(msg.trim()).ok()?)?;
    serde_json::from_slice(&plain).ok()
}

pub(crate) fn open_bytes(room: &Room, aad: &str, raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < 12 + 16 {
        return None;
    }
    let (nonce, rest) = raw.split_at(12);
    let mut ct = rest.to_vec();
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let plain = room
        .key()?
        .open_in_place(nonce, Aad::from(aad.as_bytes()), &mut ct)
        .ok()?;
    let len = plain.len();
    ct.truncate(len);
    Some(ct)
}

// stara albo powtórzona wiadomość z podsłuchanego tematu nie może drugi raz przełączyć utworu
pub(crate) fn fresh(seen: &mut VecDeque<(i64, u64)>, v: &Value, now: i64) -> bool {
    let ts = v["ts"].as_i64().unwrap_or(0);
    let n = v["n"]
        .as_str()
        .and_then(|n| n.parse::<u64>().ok())
        .unwrap_or(0);
    let old = |t: i64| now.abs_diff(t) > FRESH_MS.unsigned_abs();
    if old(ts) || seen.contains(&(ts, n)) {
        return false;
    }
    seen.retain(|(t, _)| !old(*t));
    seen.push_back((ts, n));
    while seen.len() > 512 {
        seen.pop_front();
    }
    true
}

pub(crate) fn fresh_once(v: &Value) -> bool {
    live(|l| {
        let ok = fresh(&mut l.seen, v, now_ms());
        if let Some(p) = seen_path(l).filter(|_| ok) {
            let body = serde_json::to_string(&l.seen).unwrap_or_default();
            let _ = crate::fsx::write_atomic(&p, body);
        }
        ok
    })
}

/// Minuty, o które zegar komputera odbiega od serwera ntfy, gdy to już grozi odrzucaniem wiadomości.
fn own_clock_off(server_secs: i64, now: i64) -> Option<i64> {
    let off = now.saturating_sub(server_secs.saturating_mul(1000));
    (off.saturating_abs() > FRESH_MS / 2).then_some((off as f64 / 60_000.0).round() as i64)
}

// okna świeżości nie przesuwamy o czas serwera, bo wtedy to on decydowałby, które stare wiadomości przejdą
fn check_own_clock(v: &Value) {
    let Some(min) = v["time"].as_i64().and_then(|t| own_clock_off(t, now_ms())) else {
        return;
    };
    let due = live(|l| {
        let due = l
            .told_own_clock
            .is_none_or(|t| t.elapsed() >= OWN_CLOCK_TELL_GAP);
        if due {
            l.told_own_clock = Some(Instant::now());
        }
        due
    });
    if due {
        crate::diag::log(format!(
            "relay: this computer's clock is {min} min off the relay server"
        ));
        crate::host::emit(
            "zenith-relay",
            json!({ "kind": "clock", "device": "", "minutes": min }),
        );
    }
}

/// Minuty różnicy, gdy prawdziwe „hello” przyszło spoza okna świeżości; powtórka z okna nią nie jest.
fn clock_off(v: &Value, now: i64) -> Option<i64> {
    let off = v["ts"].as_i64()?.saturating_sub(now);
    (v["cmd"] == "hello" && off.saturating_abs() > FRESH_MS).then_some(off / 60_000)
}

fn open(room: &Room, aad: &str, msg: &str) -> Option<Value> {
    let v = open_raw(room, aad, msg)?;
    fresh_once(&v).then_some(v)
}

fn http() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        crate::win_proxy::wait();
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            // serwer przekaźnika nie może odbić żądania na inny adres, na przykład w sieci domowej
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default()
    })
}

pub(crate) async fn publish(server: &str, topic: &str, body: String) -> bool {
    let r = http()
        .post(format!("{server}/{topic}"))
        // bez kopii na serwerze i bez powiadomień przez Firebase: wiadomość żyje tylko w drodze
        .header("X-Cache", "no")
        .header("X-Firebase", "no")
        .timeout(Duration::from_secs(15))
        .body(body)
        .send()
        .await;
    match r {
        Ok(r) if r.status().is_success() => true,
        Ok(r) => {
            if r.status().as_u16() == 429 {
                let wait = r
                    .headers()
                    .get("retry-after")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(60)
                    .min(24 * 3600);
                live(|l| {
                    if l.cfg.server == server {
                        l.blocked_until = Some(Instant::now() + Duration::from_secs(wait));
                    }
                });
            }
            crate::diag::warn(format!("[Zenith] relay publish: http {}", r.status()));
            false
        }
        Err(e) => {
            // adres niesie nazwę tematu, a log trafia do zgłoszeń
            crate::diag::warn(format!("[Zenith] relay publish: {}", e.without_url()));
            false
        }
    }
}

fn remote_topic(c: &Cfg, running: bool) -> Option<String> {
    let r = c.remote.as_ref().filter(|_| c.remote_on && running)?;
    Some(format!("{}/zr{}u", c.server, r.id))
}

fn group_topic(c: &Cfg, _running: bool) -> Option<String> {
    Some(format!("{}/zh{}", c.group_at(), c.group.as_ref()?.id))
}

/// Grupa połączonych komputerów: serwer, klucz i identyfikator tego komputera.
#[derive(Clone)]
pub(crate) struct Link {
    pub(crate) server: String,
    pub(crate) room: Room,
    pub(crate) me: String,
}

impl Link {
    fn topic(&self) -> String {
        format!("{}/zh{}", self.server, self.room.id)
    }
}

pub(crate) fn group_link() -> Option<Link> {
    live(|l| {
        Some(Link {
            server: l.cfg.group_at().to_string(),
            room: l.cfg.group.clone()?,
            me: l.cfg.me.clone(),
        })
    })
}

/// `publish`, które serwer przechowa do 12 godzin (załącznik do 3), bo drugi komputer bywa wyłączony.
pub(crate) async fn publish_kept(
    link: &Link,
    msg: String,
    file: Option<Vec<u8>>,
) -> Result<(), String> {
    let r = http().put(link.topic()).header("X-Firebase", "no");
    let r = match file {
        Some(f) => r.header("X-Message", msg).header("X-Filename", "z").body(f),
        None => r.body(msg),
    };
    let r = r.timeout(Duration::from_secs(120)).send().await;
    let r = r.map_err(|e| e.without_url().to_string())?;
    match r.status() {
        s if s.is_success() => Ok(()),
        s => Err(format!("relay: http {s}")),
    }
}

pub(crate) async fn fetch_file(link: &Link, url: &str) -> Result<Vec<u8>, String> {
    // adres podaje serwer, więc nie może wskazać innego hosta ani sieci domowej
    if !url.starts_with(&format!("{}/file/", link.server)) {
        return Err("attachment from another server".into());
    }
    let plain = |e: reqwest::Error| e.without_url().to_string();
    let mut r = http()
        .get(url)
        .timeout(Duration::from_secs(120))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(plain)?;
    let mut out = Vec::new();
    while let Some(c) = r.chunk().await.map_err(plain)? {
        out.extend_from_slice(&c);
        if out.len() > MAX_ATTACHMENT {
            return Err("attachment too big".into());
        }
    }
    Ok(out)
}

/// Zmiany w bibliotece, które przyszły, gdy ten komputer był wyłączony.
pub(crate) async fn catch_up(link: &Link) {
    let r = http()
        .get(format!("{}/json?poll=1&since=12h", link.topic()))
        .timeout(Duration::from_secs(30))
        .send()
        .await;
    let body = match r {
        Ok(r) if r.status().is_success() => crate::rules::body(r, MAX_ATTACHMENT).await,
        _ => return,
    };
    for line in String::from_utf8_lossy(&body.unwrap_or_default()).lines() {
        let v: Value = serde_json::from_str(line).unwrap_or_default();
        if let Some(m) = v["message"].as_str() {
            crate::sync::on_message(link.clone(), m, attachment(&v)).await;
        }
    }
}

fn attachment(v: &Value) -> Option<String> {
    v["attachment"]["url"].as_str().map(str::to_string)
}

async fn listen(topic: fn(&Cfg, bool) -> Option<String>) {
    let mut g = gen().subscribe();
    let mut fails = 0u32;
    let mut seen = None;
    loop {
        // najpierw znacznik, potem odczyt: zmiana w międzyczasie i tak wywoła kolejne okrążenie
        g.mark_unchanged();
        let Some(at) = live(|l| topic(&l.cfg, crate::remote::running())) else {
            if g.changed().await.is_err() {
                return;
            }
            continue;
        };
        // serwer przechowuje zmiany w bibliotece, więc odda te z czasu uśpienia; komendy telefonu przepadają celowo
        let since = seen.filter(|_| at.contains("/zh"));
        let since = since.map_or(String::new(), |t: i64| format!("?since={t}"));
        let url = format!("{at}/json{since}");
        let res = tokio::select! {
            _ = g.changed() => { fails = 0; continue; }
            r = stream(&url, &mut seen) => r,
        };
        match res {
            Ok(()) => fails = 0,
            Err(e) => {
                fails += 1;
                crate::diag::warn(format!("[Zenith] relay listen: {e}"));
            }
        }
        let wait = Duration::from_secs(1 << fails.min(6));
        tokio::select! {
            _ = g.changed() => fails = 0,
            _ = tokio::time::sleep(wait) => {}
        }
    }
}

/// `seen`: czas serwera z ostatniej linii.
async fn stream(url: &str, seen: &mut Option<i64>) -> Result<(), String> {
    let plain = |e: reqwest::Error| e.without_url().to_string();
    let r = http().get(url).send().await.map_err(plain)?;
    if !r.status().is_success() {
        return Err(format!("http {}", r.status()));
    }
    let mut body = r.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    // ntfy wysyła keepalive co 45 s, więc dłuższa cisza to zerwane połączenie
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(100), body.next())
        .await
        .map_err(|_| "relay went silent".to_string())?
    {
        buf.extend_from_slice(&chunk.map_err(plain)?);
        while let Some(i) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=i).collect();
            if let Ok(v) = serde_json::from_slice::<Value>(&line) {
                *seen = v["time"].as_i64().or(*seen);
                if v["event"] == "open" || v["event"] == "keepalive" {
                    check_own_clock(&v);
                } else if v["event"] == "message" {
                    handle(
                        v["topic"].as_str().unwrap_or(""),
                        v["message"].as_str().unwrap_or(""),
                        attachment(&v),
                    );
                }
            }
        }
        if buf.len() > 64 * 1024 {
            return Err("relay line too long".into());
        }
    }
    Ok(())
}

fn handle(topic: &str, msg: &str, file: Option<String>) {
    if topic.starts_with("zj") {
        crate::together::on_message(topic, msg);
        return;
    }
    let (remote, group, me) =
        live(|l| (l.cfg.remote.clone(), l.cfg.group.clone(), l.cfg.me.clone()));
    if let Some(r) = remote.filter(|r| topic == format!("zr{}u", r.id)) {
        let Some(v) = open_raw(&r, "u", msg) else {
            return;
        };
        if fresh_once(&v) {
            on_phone(v);
        } else if let Some(min) = clock_off(&v, now_ms()) {
            let tell = live(|l| {
                let due = l.told_clock.is_none_or(|t| t.elapsed() >= CLOCK_TELL_GAP);
                if due {
                    l.told_clock = Some(Instant::now());
                    l.tell_clock = true;
                    WAKE.notify_one();
                }
                due
            });
            if tell {
                let way = if min < 0 { "behind" } else { "ahead of" };
                crate::diag::log(format!(
                    "relay: phone clock is {} min {way} this computer",
                    min.abs()
                ));
            }
        }
    } else if let Some(g) = group.filter(|g| topic == format!("zh{}", g.id)) {
        if let Some(v) = open(&g, "h", msg) {
            on_peer(&me, v);
        } else if let Some(link) = group_link() {
            let msg = msg.to_string();
            crate::rt::spawn(async move { crate::sync::on_message(link, &msg, file).await });
        }
    }
}

fn on_phone(v: Value) {
    live(|l| {
        l.attached = Some(Instant::now());
        WAKE.notify_one();
        if v["cmd"] == "hello" {
            l.hello = true;
        }
    });
    if v["cmd"] == "hello" {
        crate::remote::publish_headless();
    } else {
        crate::remote::forward(&v);
    }
}

/// remote_push przekazuje tu każdą wiadomość do telefonów; teksty piosenek zostają w sieci domowej.
pub(crate) fn outgoing(payload: &str) {
    if payload.starts_with("{\"type\":\"state\"") {
        live(|l| l.out_state = Some((payload.to_string(), Instant::now())));
    } else if payload.starts_with("{\"type\":\"search\"") {
        live(|l| l.out_search = Some(payload.to_string()));
    }
}

fn small(t: &Value) -> Value {
    json!({ "id": t["id"], "title": t["title"], "artist": t["artist"] })
}

// stan dla telefonu bez okna 300 utworów kolejki: bieżący, jeden przed nim i kilka następnych
fn compact(st: &Value, keep: usize) -> Value {
    let q = st["queue"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let off = st["queueOffset"].as_u64().unwrap_or(0) as usize;
    let at = (st["queueIndex"].as_u64().unwrap_or(0) as usize).saturating_sub(off);
    let from = at.saturating_sub(1).min(q.len());
    let to = (at + 1 + keep).min(q.len()).max(from);
    let t = &st["track"];
    let mut out = json!({
        "type": "state",
        "track": if t.is_object() {
            json!({ "id": t["id"], "title": t["title"], "artist": t["artist"], "cover": t["cover"] })
        } else {
            Value::Null
        },
        "queue": q[from..to].iter().map(small).collect::<Vec<_>>(),
        "queueOffset": off + from,
        "attach": ATTACHED_FOR.as_secs(),
    });
    for k in [
        "isPlaying",
        "position",
        "duration",
        "volume",
        "muted",
        "liked",
        "shuffle",
        "queueIndex",
        "sleepLeft",
    ] {
        out[k] = st[k].clone();
    }
    out
}

// czy telefon wie już wszystko: pozycję przy graniu sam przesuwa, więc liczy się tylko skok
fn same(prev: &Value, at: Instant, cur: &Value) -> bool {
    let strip = |v: &Value| {
        let mut v = v.clone();
        v["position"] = Value::Null;
        v["sleepLeft"] = ((v["sleepLeft"].as_f64().unwrap_or(0.0) / 60.0).ceil() as i64).into();
        v["volume"] = ((v["volume"].as_f64().unwrap_or(0.0) * 100.0).round() as i64).into();
        v
    };
    if strip(prev) != strip(cur) {
        return false;
    }
    let p = prev["position"].as_f64().unwrap_or(0.0);
    let run = if prev["isPlaying"] == true {
        at.elapsed().as_secs_f64()
    } else {
        0.0
    };
    (cur["position"].as_f64().unwrap_or(0.0) - (p + run)).abs() <= 3.0
}

fn trim_search(raw: &str) -> Value {
    let v: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
    let items: Vec<Value> = v["items"]
        .as_array()
        .map(|a| {
            a.iter()
                .take(10)
                .map(|t| json!({ "id": t["id"], "title": t["title"], "artist": t["artist"], "cover": t["cover"] }))
                .collect()
        })
        .unwrap_or_default();
    json!({ "type": "search", "req": v["req"], "items": items })
}

fn sealed_state(room: &Room, full: &Value) -> Option<(Value, String)> {
    [7, 3, 0].into_iter().find_map(|keep| {
        let c = compact(full, keep);
        seal(room, "d", &c)
            .filter(|m| m.len() <= MAX_MSG)
            .map(|m| (c, m))
    })
}

async fn pump() {
    let mut sent: Option<(Value, Instant)> = None;
    let mut last = Instant::now() - PUBLISH_GAP;
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if last.elapsed() < PUBLISH_GAP {
            continue;
        }
        let target = live(|l| {
            let attached = l.attached.is_some_and(|a| a.elapsed() < ATTACHED_FOR);
            let free = l.blocked_until.is_none_or(|b| Instant::now() >= b);
            let room = l
                .cfg
                .remote
                .clone()
                .filter(|_| l.cfg.remote_on && (attached || l.tell_clock) && free);
            room.map(|r| (l.cfg.server.clone(), r))
        });
        let Some((server, room)) = target else {
            // nikt nie słucha; po limicie zapytań nie ma kto obudzić, stąd minuta
            let _ = tokio::time::timeout(Duration::from_secs(60), WAKE.notified()).await;
            continue;
        };
        let topic = format!("zr{}d", room.id);
        if live(|l| std::mem::take(&mut l.tell_clock)) {
            if let Some(m) = seal(&room, "d", &json!({"type": "clock"})) {
                publish(&server, &topic, m).await;
                last = Instant::now();
            }
            continue;
        }
        // wyniki wyszukiwania czekają na ekranie, a stan może poczekać pięć sekund
        if let Some(s) = live(|l| l.out_search.take()) {
            if let Some(m) = seal(&room, "d", &trim_search(&s)).filter(|m| m.len() <= MAX_MSG) {
                publish(&server, &topic, m).await;
                last = Instant::now();
            }
            continue;
        }
        let (raw, hello) = live(|l| (l.out_state.clone(), std::mem::take(&mut l.hello)));
        let Some((mut full, at)) =
            raw.and_then(|(r, at)| Some((serde_json::from_str::<Value>(&r).ok()?, at)))
        else {
            continue;
        };
        crate::remote::advance(&mut full, at.elapsed());
        let Some((c, m)) = sealed_state(&room, &full) else {
            continue;
        };
        if !hello && sent.as_ref().is_some_and(|(p, at)| same(p, *at, &c)) {
            continue;
        }
        last = Instant::now();
        if publish(&server, &topic, m).await {
            sent = Some((c, Instant::now()));
        }
    }
}

pub(crate) fn valid_peer_id(s: &str) -> bool {
    s.len() == 16 && s.chars().all(|c| c.is_ascii_hexdigit())
}

pub(crate) fn yt_id(id: &str) -> bool {
    // pliku z dysku („L”) ani utworu z własnego serwera („S”) na drugim komputerze nie ma
    id.len() == 11
        && !id.ends_with(['L', 'S'])
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub(crate) fn slim(t: &Value, large: bool) -> Option<Value> {
    let id = t["id"].as_str().filter(|id| yt_id(id))?;
    let s = |k: &str| {
        t[k].as_str()
            .unwrap_or("")
            .chars()
            .take(300)
            .collect::<String>()
    };
    let img = |k: &str| Some(s(k)).filter(|u| u.starts_with("https://"));
    let mut o =
        json!({ "id": id, "title": s("title"), "artist": s("artist"), "album": s("album") });
    if let Some(c) = img("cover") {
        o["cover"] = c.into();
    }
    if let Some(c) = img("coverLarge").filter(|_| large) {
        o["coverLarge"] = c.into();
    }
    if let Some(d) = t["durationSec"]
        .as_f64()
        .filter(|d| d.is_finite() && *d > 0.0)
    {
        o["durationSec"] = d.into();
    }
    Some(o)
}

fn handoff_msg(to: &str, view: &Value, next: usize) -> Option<Value> {
    let track = slim(&view["track"], true)?;
    let rest: Vec<Value> = view["next"]
        .as_array()
        .map(|a| a.iter().filter_map(|t| slim(t, false)).take(next).collect())
        .unwrap_or_default();
    let pos = view["position"]
        .as_f64()
        .unwrap_or(0.0)
        .clamp(0.0, 86_400.0);
    Some(json!({ "type": "handoff", "to": to, "track": track, "next": rest, "position": pos }))
}

async fn send_group(v: Value) -> bool {
    let Some((server, g, me, name)) = live(|l| {
        let g = l.cfg.group.clone()?;
        Some((
            l.cfg.group_at().to_string(),
            g,
            l.cfg.me.clone(),
            l.cfg.name.clone(),
        ))
    }) else {
        return false;
    };
    let mut v = v;
    v["from"] = me.into();
    v["name"] = name.into();
    let Some(m) = seal(&g, "h", &v).filter(|m| m.len() <= MAX_MSG) else {
        return false;
    };
    publish(&server, &format!("zh{}", g.id), m).await
}

fn event(kind: &str, device: &str) {
    crate::host::emit("zenith-relay", json!({ "kind": kind, "device": device }));
}

fn add_peer(id: &str, name: &str) {
    let fresh = live(|l| {
        let had = l.cfg.peers.iter().any(|p| p.id == id && p.name == name);
        if !had {
            l.cfg.peers.retain(|p| p.id != id);
            l.cfg.peers.push(Peer {
                id: id.into(),
                name: name.into(),
            });
            // ponowna instalacja daje komputerowi nowe id, więc wypada najstarszy, a nie właśnie dodany
            if l.cfg.peers.len() > 32 {
                l.cfg.peers.remove(0);
            }
            save(l);
        }
        !had
    });
    if fresh {
        event("peers", name);
    }
}

fn command(v: Value) {
    if !STARTED.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    // bez okna pauzę obsłuży silnik, a przejęcie utworu i tak potrzebuje okna z kolejką
    if crate::native_audio::is_headless() && crate::native_audio::headless::api_command(&v) {
        return;
    }
    crate::host::deliver("zenith-api-cmd", &v.to_string(), true);
}

fn on_peer(me: &str, v: Value) {
    let Some(from) = v["from"].as_str().filter(|f| valid_peer_id(f) && *f != me) else {
        return;
    };
    let from = from.to_string();
    let name = clean_name(v["name"].as_str().unwrap_or(""));
    let name = if name.is_empty() {
        "Zenith".to_string()
    } else {
        name
    };
    let to_me = v["to"].as_str() == Some(me);
    match v["type"].as_str() {
        Some("hi") => {
            add_peer(&from, &name);
            crate::rt::spawn(send_group(json!({ "type": "here", "to": from })));
        }
        Some("here") if to_me => add_peer(&from, &name),
        Some("pull") if to_me => {
            add_peer(&from, &name);
            crate::rt::spawn(async move {
                let _ = hand_to(&from).await;
            });
        }
        Some("handoff") if to_me => {
            add_peer(&from, &name);
            live(|l| l.asked = None);
            let Some(track) = slim(&v["track"], true) else {
                return;
            };
            let next: Vec<Value> = v["next"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|t| slim(t, false))
                        .take(NEXT_TRACKS)
                        .collect()
                })
                .unwrap_or_default();
            let pos = v["position"]
                .as_f64()
                .filter(|p| p.is_finite())
                .unwrap_or(0.0);
            command(json!({
                "cmd": "handoff",
                "from": name,
                "track": track,
                "next": next,
                "position": pos.clamp(0.0, 86_400.0),
            }));
            crate::rt::spawn(send_group(json!({ "type": "took", "to": from })));
        }
        Some("took") if to_me => {
            let ours = live(|l| {
                let ok = l
                    .sent_to
                    .as_ref()
                    .is_some_and(|(to, at)| *to == from && at.elapsed() < ANSWER_WAIT * 2);
                if ok {
                    l.sent_to = None;
                }
                ok
            });
            if ours {
                command(json!({ "cmd": "pause" }));
                event("sent", &name);
            }
        }
        _ => {}
    }
}

fn peer_name(id: &str) -> String {
    live(|l| {
        l.cfg
            .peers
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Zenith".into())
    })
}

// kolejkę bierze z silnika Rust, więc przy zapasowym odtwarzaczu HTML nic nie wyśle; dopisać wysyłkę z okna
async fn hand_to(to: &str) -> Result<(), String> {
    let view = crate::native_audio::headless::handoff_view(NEXT_TRACKS).ok_or("nothing playing")?;
    let msg = [NEXT_TRACKS, 2, 0]
        .into_iter()
        .filter_map(|n| handoff_msg(to, &view, n))
        .find(|m| {
            live(|l| l.cfg.group.clone())
                .and_then(|g| seal(&g, "h", m))
                .is_some_and(|s| s.len() <= MAX_MSG - 200)
        })
        .ok_or("nothing playing")?;
    live(|l| l.sent_to = Some((to.to_string(), Instant::now())));
    if !send_group(msg).await {
        return Err("relay unavailable".into());
    }
    let to = to.to_string();
    crate::rt::spawn(async move {
        tokio::time::sleep(ANSWER_WAIT).await;
        let missed = live(|l| {
            let missed = l.sent_to.as_ref().is_some_and(|(t, _)| *t == to);
            if missed {
                l.sent_to = None;
            }
            missed
        });
        if missed {
            event("noanswer", &peer_name(&to));
        }
    });
    Ok(())
}

pub(crate) fn server_ok(s: &str) -> Option<String> {
    let s = s.trim().trim_end_matches('/');
    let u = url::Url::parse(s).ok()?;
    // strona pilota jest na HTTPS, a przeglądarka nie połączy jej ze zwykłym HTTP
    (u.scheme() == "https"
        && u.host_str().is_some()
        && u.query().is_none()
        && u.fragment().is_none())
    .then(|| s.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayStatus {
    pub server: String,
    pub name: String,
    pub remote_on: bool,
    pub remote_url: Option<String>,
    pub remote_qr: Option<String>,
    pub group_on: bool,
    // tylko gdy inny niż `server`
    pub group_server: Option<String>,
    pub peers: Vec<Peer>,
}

fn remote_link(server: &str, r: &Room) -> String {
    let mut link = format!("{PAGE}#r={}&k={}", r.id, r.key);
    if server != DEFAULT_SERVER {
        link.push_str("&s=");
        link.push_str(&url::form_urlencoded::byte_serialize(server.as_bytes()).collect::<String>());
    }
    link
}

pub fn status() -> RelayStatus {
    live(|l| {
        let c = &l.cfg;
        let url = c
            .remote
            .as_ref()
            .filter(|_| c.remote_on)
            .map(|r| remote_link(&c.server, r));
        RelayStatus {
            server: c.server.clone(),
            name: c.name.clone(),
            remote_on: c.remote_on,
            remote_qr: url.as_deref().and_then(crate::remote::qr_svg),
            remote_url: url,
            group_on: c.group.is_some(),
            group_server: (c.group.is_some() && c.group_at() != c.server)
                .then(|| c.group_at().to_string()),
            peers: c.peers.clone(),
        }
    })
}

fn group_code(server: &str, g: &Room) -> String {
    let body = json!({ "s": server, "r": g.id, "k": g.key }).to_string();
    format!("ZH1-{}", B64.encode(body))
}

fn parse_code(code: &str) -> Option<(String, Room)> {
    let body = B64.decode(code.trim().strip_prefix("ZH1-")?).ok()?;
    let v: Value = serde_json::from_slice(&body).ok()?;
    let room = Room {
        id: v["r"].as_str()?.to_string(),
        key: v["k"].as_str()?.to_string(),
    };
    let server = server_ok(v["s"].as_str()?)?;
    room.valid().then_some((server, room))
}

pub fn set_server(server: String) -> Result<RelayStatus, String> {
    let s = if server.trim().is_empty() {
        DEFAULT_SERVER.to_string()
    } else {
        server_ok(&server).ok_or("bad relay server")?
    };
    live(|l| {
        l.cfg.group_server = s.clone();
        l.cfg.server = s;
        save(l);
    });
    changed();
    Ok(status())
}

pub fn remote_set(on: bool) -> RelayStatus {
    live(|l| {
        if on && l.cfg.remote.as_ref().is_none_or(|r| !r.valid()) {
            l.cfg.remote = Room::new();
        }
        l.cfg.remote_on = on && l.cfg.remote.is_some();
        save(l);
    });
    changed();
    status()
}

pub fn remote_reset() -> RelayStatus {
    live(|l| {
        l.cfg.remote = Room::new();
        l.attached = None;
        save(l);
    });
    changed();
    status()
}

pub fn relay_code() -> Result<String, String> {
    let code = live(|l| {
        if l.cfg.group.as_ref().is_none_or(|g| !g.valid()) {
            new_group(l);
        }
        let g = l.cfg.group.as_ref()?;
        Some(group_code(l.cfg.group_at(), g))
    });
    changed();
    code.ok_or_else(|| "no randomness".into())
}

fn new_group(l: &mut Live) {
    l.cfg.group = Room::new();
    l.cfg.peers.clear();
    save(l);
}

pub fn group_reset() -> Result<String, String> {
    live(new_group);
    relay_code()
}

pub async fn group_join(code: String) -> Result<RelayStatus, String> {
    let (server, room) = parse_code(&code).ok_or("bad code")?;
    live(|l| {
        if l.cfg.group.as_ref() != Some(&room) {
            l.cfg.peers.clear();
        }
        l.cfg.group_server = server;
        l.cfg.group = Some(room);
        save(l);
    });
    changed();
    // nasłuch potrzebuje chwili na połączenie, inaczej odpowiedzi „here” przyszłyby przed nim
    tokio::time::sleep(Duration::from_secs(2)).await;
    send_group(json!({ "type": "hi" })).await;
    Ok(status())
}

pub fn group_leave() -> RelayStatus {
    live(|l| {
        l.cfg.group = None;
        l.cfg.peers.clear();
        save(l);
    });
    changed();
    status()
}

pub async fn handoff_send(to: String) -> Result<(), String> {
    if !valid_peer_id(&to) {
        return Err("unknown device".into());
    }
    hand_to(&to).await
}

pub async fn handoff_pull(from: String) -> Result<(), String> {
    if !valid_peer_id(&from) {
        return Err("unknown device".into());
    }
    live(|l| l.asked = Some((from.clone(), Instant::now())));
    if !send_group(json!({ "type": "pull", "to": from })).await {
        return Err("relay unavailable".into());
    }
    crate::rt::spawn(async move {
        tokio::time::sleep(ANSWER_WAIT).await;
        let missed = live(|l| {
            let missed = l.asked.as_ref().is_some_and(|(f, _)| *f == from);
            if missed {
                l.asked = None;
            }
            missed
        });
        if missed {
            event("noanswer", &peer_name(&from));
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Room {
        Room::new().unwrap()
    }

    #[test]
    fn a_computer_clock_far_from_the_relay_is_reported_in_minutes() {
        let now = 1_700_000_000_000;
        assert_eq!(own_clock_off(1_700_000_000, now), None);
        assert_eq!(own_clock_off(1_700_000_000 - 59, now), None);
        assert_eq!(own_clock_off(1_700_000_000 - 3600, now), Some(60));
        assert_eq!(own_clock_off(1_700_000_000 + 150, now), Some(-3));
        assert!(own_clock_off(i64::MIN, now).is_some() && own_clock_off(i64::MAX, now).is_some());
    }

    #[tokio::test]
    async fn a_broken_connection_remembers_how_far_it_got() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/zh0/json", server.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut to, _) = server.accept().await.unwrap();
            // zamknięcie gniazda z nieodczytanym żądaniem zrywa połączenie, zanim klient dostanie odpowiedź
            assert!(to.read(&mut [0; 1024]).await.unwrap() > 0);
            let said =
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"event\":\"open\",\"time\":7}\n{}\n";
            to.write_all(said.as_bytes()).await.unwrap();
        });
        let mut seen = None;
        let _ = stream(&url, &mut seen).await;
        assert_eq!(seen, Some(7));
    }

    #[test]
    fn only_a_hello_from_outside_the_window_reports_the_clock() {
        let now = now_ms();
        let hello = |ts: i64| json!({ "cmd": "hello", "ts": ts, "n": "1" });
        assert_eq!(clock_off(&hello(now - 5 * 60_000), now), Some(-5));
        assert_eq!(clock_off(&hello(now + 3 * 60_000), now), Some(3));
        assert_eq!(clock_off(&hello(now - 1000), now), None);
        // skrajny czas nie przekręca licznika na „świeżą”
        for ts in [i64::MIN, i64::MIN + now, i64::MAX] {
            assert!(clock_off(&hello(ts), now).is_some());
            assert!(!fresh(&mut VecDeque::new(), &hello(ts), now), "{ts}");
        }
        let next = json!({ "cmd": "next", "ts": now - 5 * 60_000, "n": "2" });
        assert_eq!(clock_off(&next, now), None);
    }

    #[test]
    fn sealed_messages_open_only_with_the_same_key_and_direction() {
        let r = room();
        let m = seal(&r, "u", &json!({ "cmd": "next" })).unwrap();
        let v = open_raw(&r, "u", &m).unwrap();
        assert_eq!(v["cmd"], "next");
        assert!(v["ts"].as_i64().unwrap() > 0);
        // odbita do drugiego tematu wiadomość telefonu nie przejdzie jako stan komputera
        assert!(open_raw(&r, "d", &m).is_none());
        assert!(open_raw(&room(), "u", &m).is_none());
        let mut bad = B64.decode(&m).unwrap();
        *bad.last_mut().unwrap() ^= 1;
        assert!(open_raw(&r, "u", &B64.encode(bad)).is_none());
        assert!(open_raw(&r, "u", "AAAA").is_none());
    }

    #[test]
    fn replayed_and_old_messages_are_dropped() {
        let mut seen = VecDeque::new();
        let now = 1_000_000_000;
        let v = json!({ "ts": now - 1000, "n": "7" });
        assert!(fresh(&mut seen, &v, now));
        assert!(!fresh(&mut seen, &v, now));
        assert!(!fresh(
            &mut seen,
            &json!({ "ts": now - FRESH_MS - 1, "n": "8" }),
            now
        ));
        assert!(fresh(
            &mut seen,
            &json!({ "ts": now - 1000, "n": "9" }),
            now
        ));
    }

    #[test]
    fn the_phone_gets_a_small_queue_window_that_fits_one_message() {
        let q: Vec<Value> = (0..300)
            .map(|i| json!({ "id": format!("id{i:09}"), "title": "x".repeat(120), "artist": "y".repeat(60), "cover": "https://i.ytimg.com/vi/abc/mqdefault.jpg" }))
            .collect();
        let st = json!({
            "type": "state", "track": q[150].clone(), "isPlaying": true, "position": 12.0, "duration": 200.0,
            "volume": 0.5, "muted": false, "liked": false, "shuffle": false,
            "queue": q, "queueOffset": 1000, "queueIndex": 1150, "sleepLeft": 0
        });
        let c = compact(&st, 7);
        assert_eq!(c["queueOffset"], 1149);
        // strona pilota planuje z tego następne „hello”
        assert_eq!(c["attach"], 900);
        assert_eq!(c["queue"].as_array().unwrap().len(), 9);
        assert_eq!(c["queue"][1]["id"], "id000000150");
        assert!(c["queue"][0].get("cover").is_none());
        let (_, m) = sealed_state(&room(), &st).unwrap();
        assert!(m.len() <= MAX_MSG);
        // pusta kolejka i brak utworu też dają poprawny stan
        let e = compact(&json!({ "type": "state", "track": null, "queue": [] }), 7);
        assert_eq!(e["queue"], json!([]));
        assert!(e["track"].is_null());
    }

    #[test]
    fn only_real_changes_and_seeks_go_out_again() {
        let a = json!({ "track": { "id": "a" }, "isPlaying": true, "position": 10.0, "volume": 0.5, "sleepLeft": 100 });
        let at = Instant::now() - Duration::from_secs(4);
        let mut b = a.clone();
        b["position"] = 14.2.into();
        b["sleepLeft"] = 96.into();
        assert!(same(&a, at, &b));
        b["position"] = 40.0.into();
        assert!(!same(&a, at, &b));
        let mut c = a.clone();
        c["position"] = 14.0.into();
        c["isPlaying"] = false.into();
        assert!(!same(&a, at, &c));
    }

    #[test]
    fn handoff_keeps_only_youtube_songs_and_safe_fields() {
        let view = json!({
            "track": { "id": "dQw4w9WgXcQ", "title": "T", "artist": "A", "cover": "https://x/c.jpg", "coverLarge": "javascript:alert(1)", "durationSec": 212.0, "extra": "drop" },
            "next": [
                { "id": "abcdefghijL", "title": "local file" },
                { "id": "AAAAAAAAAAA", "title": "N" }
            ],
            "position": 61.5
        });
        let m = handoff_msg("0123456789abcdef", &view, 5).unwrap();
        assert_eq!(m["track"]["id"], "dQw4w9WgXcQ");
        assert!(m["track"].get("coverLarge").is_none() && m["track"].get("extra").is_none());
        assert_eq!(m["next"].as_array().unwrap().len(), 1);
        assert_eq!(m["position"], 61.5);
        let local = json!({ "track": { "id": "abcdefghijL" }, "next": [] });
        assert!(handoff_msg("0123456789abcdef", &local, 5).is_none());
    }

    #[test]
    fn link_codes_carry_server_and_room_and_reject_junk() {
        let g = room();
        let code = group_code("https://ntfy.example.org", &g);
        assert_eq!(
            parse_code(&code),
            Some(("https://ntfy.example.org".into(), g.clone()))
        );
        assert!(parse_code("ZH1-AAAA").is_none());
        assert!(parse_code(&group_code("http://plain.example", &g)).is_none());
        let link = remote_link(DEFAULT_SERVER, &g);
        assert!(link.starts_with("https://zenithplayer.me/remote/#r="));
        assert!(!link.contains("&s="));
        assert!(remote_link("https://n.example/x", &g).ends_with("&s=https%3A%2F%2Fn.example%2Fx"));
        assert_eq!(
            server_ok(" https://n.example/ "),
            Some("https://n.example".into())
        );
        assert_eq!(server_ok("https://n.example/?a=1"), None);
    }

    #[test]
    fn topics_follow_the_switches() {
        let mut c = Cfg {
            remote: Some(room()),
            ..Cfg::default()
        };
        c.server = "https://mine".into();
        assert_eq!(remote_topic(&c, true), None);
        c.remote_on = true;
        assert_eq!(remote_topic(&c, false), None);
        assert!(remote_topic(&c, true).is_some_and(|t| t.starts_with("https://mine/zr")));
        assert_eq!(group_topic(&c, true), None);
        c.group = Some(room());
        assert!(group_topic(&c, true).is_some_and(|t| t.starts_with("https://mine/zh")));
        // kod od kogoś innego niesie swój serwer, a pilot zostaje przy swoim
        c.group_server = "https://theirs".into();
        assert!(group_topic(&c, true).is_some_and(|t| t.starts_with("https://theirs/zh")));
        assert!(remote_topic(&c, true).is_some_and(|t| t.starts_with("https://mine/zr")));
    }

    #[test]
    fn a_restart_remembers_messages_it_already_took() {
        let now = 1_000_000_000_000;
        let v = json!({ "ts": now - 60_000, "n": "18446744073709551615" });
        let mut seen = VecDeque::new();
        assert!(fresh(&mut seen, &v, now));
        let saved = serde_json::to_string(&seen).unwrap();
        let mut after: VecDeque<(i64, u64)> = serde_json::from_str(&saved).unwrap();
        assert!(!fresh(&mut after, &v, now + 5_000));
        // po oknie świeżości wpis nie jest już potrzebny, bo odrzuca go sam wiek
        assert!(fresh(
            &mut after,
            &json!({ "ts": now + 200_000, "n": "1" }),
            now + 200_000
        ));
        assert_eq!(after.len(), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_greeting_through_a_fake_ntfy_gets_an_encrypted_answer() {
        use axum::extract::Path;
        use axum::http::HeaderMap;
        use axum::routing::{get, post};
        let g = room();
        let peer = "fedcba9876543210";
        let topic = format!("zh{}", g.id);
        let hi = seal(
            &g,
            "h",
            &json!({ "type": "hi", "from": peer, "name": "Laptop" }),
        )
        .unwrap();
        let line = json!({ "event": "message", "topic": topic, "message": hi }).to_string() + "\n";
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(String, String, String)>();
        let app = axum::Router::new()
            .route(
                "/{topics}/json",
                get(move || {
                    let line = line.clone();
                    async move {
                        let first = futures_util::stream::iter([Ok::<_, std::io::Error>(line)]);
                        axum::body::Body::from_stream(first.chain(futures_util::stream::pending()))
                    }
                }),
            )
            .route(
                "/{topic}",
                post(move |Path(t): Path<String>, h: HeaderMap, body: String| {
                    let tx = tx.clone();
                    async move {
                        let cache = h.get("x-cache").and_then(|v| v.to_str().ok()).unwrap_or("");
                        let _ = tx.send((t, cache.to_string(), body));
                        "{}"
                    }
                }),
            );
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(l, app).await });
        live(|l| {
            l.cfg.server = format!("http://127.0.0.1:{port}");
            l.cfg.me = "0123456789abcdef".into();
            l.cfg.name = "PC".into();
            l.cfg.group = Some(g.clone());
        });
        let task = tokio::spawn(listen(group_topic));
        let (t, cache, body) = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .unwrap()
            .unwrap();
        task.abort();
        assert_eq!((t.as_str(), cache.as_str()), (topic.as_str(), "no"));
        let v = open_raw(&g, "h", &body).unwrap();
        assert_eq!(v["type"], "here");
        assert_eq!(v["to"], peer);
        assert_eq!(v["from"], "0123456789abcdef");
        assert!(live(|l| l
            .cfg
            .peers
            .iter()
            .any(|p| p.id == peer && p.name == "Laptop")));
    }
}
