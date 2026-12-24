use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, Query,
    },
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PAGE: &str = include_str!("../remote/index.html");
// AGPL: link do źródła prowadzi do tagu wersji, która działa, a nie do bieżącego main
static PAGE_HTML: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    PAGE.replace(
        "zenith-player/tree/main",
        concat!("zenith-player/tree/v", env!("CARGO_PKG_VERSION")),
    )
});
const BYE: &str = "{\"type\":\"bye\"}";
const ICON: &[u8] = include_bytes!("../icons/128x128.png");
const ICON_256: &[u8] = include_bytes!("../icons/128x128@2x.png");
const ICON_512: &[u8] = include_bytes!("../icons/icon.png");
// launcher Androida przycina ikonę maskable do koła 80%, więc logo ma margines na pełnym tle
const ICON_MASKABLE: &[u8] = include_bytes!("../remote/icon-maskable.png");
// adresy względne, bo ta sama strona działa też pod zenithplayer.me/remote/
const MANIFEST: &str = include_str!("../remote/manifest.webmanifest");
const MDNS_HOST: &str = "zenith.local.";

struct Server {
    port: u16,
    pin: String,
    pair: bool,
    pair_token: String,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    mdns: Option<mdns_sd::ServiceDaemon>,
}

lazy_static::lazy_static! {
    static ref SERVER: Mutex<Option<Server>> = Mutex::new(None);
    static ref LAST_STATE: Mutex<String> = Mutex::new(String::from("{}"));
    static ref STATE_AT: Mutex<Instant> = Mutex::new(Instant::now());
    static ref TX: tokio::sync::broadcast::Sender<String> = tokio::sync::broadcast::channel(32).0;
    // licznik na adres: jeden host z błędnym PIN-em nie blokuje pilota wszystkim pozostałym
    static ref FAILS: Mutex<Fails> = Mutex::new(Fails::new());
    // adresów IPv6 w sieci lokalnej jest dowolnie dużo, więc licznik per IP sam nie zatrzyma zgadywania
    static ref GLOBAL_FAILS: Mutex<GlobalFails> = Mutex::new(GlobalFails::default());
    static ref CLIENTS: Mutex<u32> = Mutex::new(0);
    static ref LAST_LYRICS: Mutex<String> = Mutex::new(String::new());
    static ref DEVICE_KEYS: Mutex<VecDeque<Device>> = Mutex::new(Default::default());
    static ref NONCES: Mutex<VecDeque<(IpAddr, String, Instant)>> = Mutex::new(Default::default());
    static ref KEYS_FILE: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);
    // podbijany przy każdej zmianie uprawnień; połączone telefony sprawdzają wtedy dostęp od nowa
    static ref GEN: tokio::sync::watch::Sender<u64> = tokio::sync::watch::channel(0).0;
}

const GLOBAL_LIMIT: u32 = 20;
const GLOBAL_WINDOW: Duration = Duration::from_secs(60);

#[derive(Default)]
struct GlobalFails {
    window: Option<Instant>,
    count: u32,
    until: Option<Instant>,
    // każda kolejna seria podwaja blokadę, bo stała minuta przepuszczała 4 cyfry w kilka godzin
    strikes: u32,
}

fn bump_gen() {
    GEN.send_modify(|g| *g = g.wrapping_add(1));
}

fn is_lan(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => lan_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return lan_v4(v4);
            }
            v6.is_loopback()
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || (v6.segments()[0] & 0xfe00) == 0xfc00
        }
    }
}

// obca domena wskazująca na ten adres (DNS rebinding) i cudza strona w przeglądarce nie dostają odpowiedzi
fn same_site(headers: &axum::http::HeaderMap) -> bool {
    let host = headers
        .get(axum::http::header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let bare = match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(""),
        None => host.split(':').next().unwrap_or(""),
    };
    if bare != "localhost" && !bare.ends_with(".local") && bare.parse::<IpAddr>().is_err() {
        return false;
    }
    headers
        .get(axum::http::header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .is_none_or(|o| {
            o.strip_prefix("http://")
                .or_else(|| o.strip_prefix("https://"))
                .is_some_and(|rest| rest == host)
        })
}

fn lan_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || (o[0] == 100 && (o[1] & 0xc0) == 64)
}

fn lan_ip() -> Option<Ipv4Addr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

// bez losowości token byłby samymi zerami, więc lepiej odmówić parowania
pub(crate) fn random_hex(n: usize) -> Option<String> {
    let mut b = vec![0u8; n];
    getrandom::getrandom(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

pub(crate) fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut diff = u8::from(a.len() != b.len());
    for (i, x) in b.iter().enumerate() {
        diff |= x ^ a.get(i).copied().unwrap_or(0);
    }
    diff == 0 && !b.is_empty()
}

fn save_keys() {
    let path = KEYS_FILE.lock().ok().and_then(|g| g.clone());
    let keys: Vec<(String, u64)> = DEVICE_KEYS
        .lock()
        .map(|k| k.iter().map(|d| (d.key.clone(), d.seen)).collect())
        .unwrap_or_default();
    if let Some(p) = path {
        // ucięty plik przy awarii wylogowałby wszystkie sparowane telefony
        let body = serde_json::to_string(&keys).unwrap_or_else(|_| "[]".into());
        let done = if keys.is_empty() {
            crate::secret_store::write_private(&p, &body)
        } else {
            crate::secret_store::write_session(&p, &body)
        };
        if let Err(e) = done {
            crate::diag::warn(format!("[remote] paired phones not saved: {e}"));
        }
    }
}

fn parse_keys(body: &str, today: u64) -> VecDeque<Device> {
    // do 4.10 plik miał same klucze bez daty; liczą się jak użyte dziś
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Stored {
        Old(String),
        Dated(String, u64),
    }
    let mut out = VecDeque::new();
    for x in serde_json::from_str::<Vec<Stored>>(body).unwrap_or_default() {
        let (key, seen) = match x {
            Stored::Old(k) => (k, today),
            Stored::Dated(k, d) => (k, d),
        };
        if key.len() == 48 && fresh(seen, today) {
            add_device_key(&mut out, Device { key, seen }, None);
        }
    }
    out
}

fn load_keys(path: std::path::PathBuf) {
    let (body, plain) = match crate::secret_store::read_private(&path) {
        // pusta lista nie może zastąpić kluczy, których ten start nie odczyta
        Err(e) if crate::secret_store::no_key(&e) => return,
        r => r.unwrap_or_default(),
    };
    if let Ok(mut k) = DEVICE_KEYS.lock() {
        *k = parse_keys(&body, today());
    }
    if let Ok(mut f) = KEYS_FILE.lock() {
        *f = Some(path);
    }
    if plain {
        save_keys();
    }
}

type Fails = std::collections::HashMap<IpAddr, (u32, Option<Instant>)>;

#[derive(Clone)]
struct Device {
    key: String,
    // dzień ostatniego połączenia, licząc od 1970
    seen: u64,
}

const KEY_DAYS: u64 = 90;

fn today() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400)
}

fn fresh(seen: u64, today: u64) -> bool {
    today.saturating_sub(seen) <= KEY_DAYS
}

// HTTP w sieci lokalnej każdy może podsłuchać, więc PIN ani klucz nigdy nie jadą wprost, tylko jako podpis liczby
fn mac(secret: &str, msg: &str) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
    let tag = ring::hmac::sign(&key, msg.as_bytes());
    tag.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn key_id(key: &str) -> String {
    mac(key, "id")[..16].to_string()
}

const NONCE_TTL: Duration = Duration::from_secs(60);

fn add_nonce(ip: IpAddr) -> Option<String> {
    let n = random_hex(16)?;
    let mut q = NONCES.lock().ok()?;
    q.retain(|(_, _, at)| at.elapsed() < NONCE_TTL);
    // limit na adres: jedno urządzenie nie wypchnie liczb pozostałym
    if q.iter().filter(|(i, _, _)| *i == ip).count() >= 64 {
        let oldest = q.iter().position(|(i, _, _)| *i == ip)?;
        q.remove(oldest);
    }
    q.push_back((ip, n.clone(), Instant::now()));
    Some(n)
}

// każda liczba działa raz, więc powtórzone żądanie z podsłuchu nic nie da
fn take_nonce(n: &str, ip: IpAddr) -> bool {
    let Ok(mut q) = NONCES.lock() else {
        return false;
    };
    let found = q
        .iter()
        .position(|(i, x, at)| *i == ip && x == n && at.elapsed() < NONCE_TTL);
    found.is_some_and(|i| q.remove(i).is_some())
}

/// Kim jest połączony telefon; po zmianie uprawnień sprawdzany od nowa.
#[derive(Clone, Debug, PartialEq)]
enum Who {
    Key(String),
    Pin(String),
}

fn paired_key(q: &Proof) -> Option<String> {
    let (id, n, h) = (q.id.as_deref()?, q.n.as_deref()?, q.h.as_deref()?);
    let today = today();
    let mut keys = DEVICE_KEYS.lock().ok()?;
    let d = keys
        .iter_mut()
        .find(|d| ct_eq(id, &key_id(&d.key)) && fresh(d.seen, today))?;
    if !ct_eq(h, &mac(&d.key, &format!("key:{n}"))) {
        return None;
    }
    let key = d.key.clone();
    let save = d.seen != today;
    d.seen = today;
    drop(keys);
    if save {
        save_keys();
    }
    Some(key)
}

fn server_auth() -> Option<(String, bool)> {
    SERVER
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| (s.pin.clone(), s.pair)))
}

// bez PIN-u wchodzą tylko telefony sparowane kodem QR, a nie każdy w tej samej sieci
fn only_paired(pin: &str, pair: bool) -> bool {
    pair || pin.is_empty()
}

// o drodze decyduje tryb: w trybie QR sam klucz, w trybie PIN sam PIN, więc zmiana PIN-u odcina wszystkich
fn auth(q: &Proof, ip: IpAddr) -> Result<Who, StatusCode> {
    let n = q.n.as_deref().unwrap_or("");
    if !take_nonce(n, ip) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    // bez wpisu serwera (start, zmiana portu, zatrzymanie) nie ma PIN-u do porównania, więc nikt nie wchodzi
    let Some((pin, pair)) = server_auth() else {
        return Err(StatusCode::UNAUTHORIZED);
    };
    if only_paired(&pin, pair) {
        return paired_key(q).map(Who::Key).ok_or(StatusCode::UNAUTHORIZED);
    }
    pin_ok(q.h.as_deref(), &mac(&pin, &format!("pin:{n}")), ip)?;
    Ok(Who::Pin(pin))
}

fn still_ok(who: &Who) -> bool {
    match (who, server_auth()) {
        (Who::Key(k), Some((pin, pair))) => {
            only_paired(&pin, pair)
                && DEVICE_KEYS
                    .lock()
                    .is_ok_and(|d| d.iter().any(|d| d.key == *k))
        }
        (Who::Pin(p), Some((pin, pair))) => !only_paired(&pin, pair) && *p == pin,
        _ => false,
    }
}

fn note_global_fail(g: &mut GlobalFails, now: Instant) {
    if g.window
        .is_none_or(|w| now.duration_since(w) > GLOBAL_WINDOW)
    {
        g.window = Some(now);
        g.count = 0;
    }
    g.count += 1;
    if g.count >= GLOBAL_LIMIT {
        g.until = Some(now + GLOBAL_WINDOW * (1 << g.strikes.min(6)));
        g.strikes += 1;
        g.window = None;
    }
}

fn globally_locked(now: Instant) -> bool {
    GLOBAL_FAILS
        .lock()
        .ok()
        .and_then(|g| g.until)
        .is_some_and(|until| now < until)
}

fn record_fail(f: &mut Fails, ip: IpAddr) {
    note_fail(f, ip);
    if let Ok(mut g) = GLOBAL_FAILS.lock() {
        note_global_fail(&mut g, Instant::now());
    }
}

fn note_fail(f: &mut Fails, ip: IpAddr) {
    if f.len() > 256 {
        f.retain(|_, e| e.1.is_some());
    }
    let e = f.entry(ip).or_default();
    e.0 += 1;
    if e.0.is_multiple_of(8) {
        // każda kolejna seria 8 błędów podwaja blokadę (do ~1 h), więc 4-cyfrowy PIN nie pada w jedną noc
        let secs = 60 << (e.0 / 8 - 1).min(6);
        e.1 = Some(Instant::now() + Duration::from_secs(secs));
    }
}

fn locked(ip: IpAddr) -> Result<std::sync::MutexGuard<'static, Fails>, StatusCode> {
    let f = FAILS
        .lock()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let now = Instant::now();
    if globally_locked(now)
        || f.get(&ip)
            .and_then(|e| e.1)
            .is_some_and(|until| now < until)
    {
        return Err(StatusCode::TOO_MANY_REQUESTS);
    }
    Ok(f)
}

fn pin_ok(given: Option<&str>, want: &str, ip: IpAddr) -> Result<(), StatusCode> {
    let mut f = locked(ip)?;
    if ct_eq(given.unwrap_or(""), want) {
        f.remove(&ip);
        if let Ok(mut g) = GLOBAL_FAILS.lock() {
            g.strikes = 0;
        }
        Ok(())
    } else {
        record_fail(&mut f, ip);
        Err(StatusCode::UNAUTHORIZED)
    }
}

#[derive(Deserialize, Default)]
struct Proof {
    // liczba od serwera i jej podpis PIN-em, kluczem telefonu albo jednorazowym kodem z QR
    n: Option<String>,
    h: Option<String>,
    // skrót klucza, który telefon już ma; ponowne skanowanie QR podmienia go zamiast dokładać nowy
    id: Option<String>,
}

const MAX_DEVICE_KEYS: usize = 32;

/// Przy limicie wypada najstarszy telefon, a nie wszystkie naraz.
fn add_device_key(keys: &mut VecDeque<Device>, device: Device, old: Option<&str>) {
    if let Some(old) = old {
        keys.retain(|d| key_id(&d.key) != old);
    }
    while keys.len() >= MAX_DEVICE_KEYS {
        keys.pop_front();
    }
    keys.push_back(device);
}

async fn api_pair(ConnectInfo(addr): ConnectInfo<SocketAddr>, Query(q): Query<Proof>) -> Response {
    let ip = addr.ip();
    let n = q.n.as_deref().unwrap_or("");
    if !take_nonce(n, ip) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut f = match locked(ip) {
        Ok(f) => f,
        Err(c) => return c.into_response(),
    };
    let code = {
        let mut g = match SERVER.lock() {
            Ok(g) => g,
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };
        match g.as_mut() {
            Some(s)
                if s.pair
                    && ct_eq(
                        q.h.as_deref().unwrap_or(""),
                        &mac(&s.pair_token, &format!("pair:{n}")),
                    ) =>
            {
                let Some(t) = random_hex(12) else {
                    return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                };
                Some(std::mem::replace(&mut s.pair_token, t))
            }
            _ => None,
        }
    };
    let Some(code) = code else {
        record_fail(&mut f, ip);
        return StatusCode::UNAUTHORIZED.into_response();
    };
    f.remove(&ip);
    drop(f);
    // telefon liczy ten sam klucz z kodu QR, więc odpowiedź nie musi go nieść
    let device = Device {
        key: mac(&code, &format!("new:{n}"))[..48].to_string(),
        seen: today(),
    };
    if let Ok(mut k) = DEVICE_KEYS.lock() {
        add_device_key(&mut k, device, q.id.as_deref());
    }
    save_keys();
    json_response("{}".into())
}

fn json_response(body: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

async fn api_nonce(ConnectInfo(addr): ConnectInfo<SocketAddr>) -> Response {
    match (add_nonce(addr.ip()), server_auth()) {
        (Some(n), Some((pin, pair))) => {
            json_response(json!({ "n": n, "pair": only_paired(&pin, pair) }).to_string())
        }
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn manifest() -> Response {
    (
        [(header::CONTENT_TYPE, "application/manifest+json")],
        MANIFEST,
    )
        .into_response()
}

fn png(bytes: &'static [u8]) -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "max-age=86400"),
        ],
        bytes,
    )
        .into_response()
}

pub(crate) fn sanitize(v: &Value) -> Option<Value> {
    let cmd = v.get("cmd")?.as_str()?;
    let num = |k: &str| v.get(k).and_then(|x| x.as_f64()).filter(|x| x.is_finite());
    let s = |k: &str, max: usize| {
        v.get(k)
            .and_then(|x| x.as_str())
            .map(|x| x.chars().take(max).collect::<String>())
    };
    Some(match cmd {
        "toggle" | "play" | "pause" | "next" | "prev" | "like" | "mute" | "shuffle" | "loop" => {
            json!({ "cmd": cmd })
        }
        "volume" => json!({ "cmd": cmd, "value": num("value")?.clamp(0.0, 1.0) }),
        "seek" => json!({ "cmd": cmd, "value": num("value")?.max(0.0) }),
        "sleep" => json!({ "cmd": cmd, "minutes": num("minutes")?.clamp(0.0, 600.0).floor() }),
        // id chroni przed skokiem w zły utwór, gdy kolejka zmieniła się, zanim telefon dostał stan
        "jump" => json!({
            "cmd": cmd,
            "index": num("index")?.max(0.0) as u64,
            "id": s("id", 64).filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')),
        }),
        "search" => {
            json!({ "cmd": cmd, "query": s("query", 200)?, "req": num("req").unwrap_or(0.0) })
        }
        "playTrack" | "addTrack" | "playNextTrack" => {
            let t = v.get("track")?;
            let id = t.get("id")?.as_str()?;
            if id.is_empty()
                || id.len() > 64
                || !id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            {
                return None;
            }
            let f = |k: &str| {
                t.get(k)
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .chars()
                    .take(500)
                    .collect::<String>()
            };
            json!({ "cmd": cmd, "track": { "id": id, "title": f("title"), "artist": f("artist"), "cover": f("cover") } })
        }
        _ => return None,
    })
}

pub(crate) fn forward(v: &Value) -> bool {
    let Some(clean) = sanitize(v) else {
        return false;
    };
    // stare połączenie po zatrzymaniu pilota nie steruje już odtwarzaczem
    if SERVER.lock().map(|g| g.is_none()).unwrap_or(true) {
        return false;
    }
    #[cfg(test)]
    if let Ok(path) = std::env::var("ZENITH_REMOTE_E2E_LOG") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "{clean}");
        }
    }
    if !STARTED.load(std::sync::atomic::Ordering::SeqCst) {
        return true;
    }
    if !crate::native_audio::is_headless() {
        crate::host::emit("zenith-remote-cmd", clean);
    } else if clean["cmd"] == "search" {
        crate::rt::spawn(search_headless(clean));
    } else if !crate::native_audio::headless::api_command(&clean) {
        // polubienie potrzebuje konta, a tasowanie i „graj teraz” żyją w oknie, więc ono wstaje na tę jedną komendę
        crate::host::deliver("zenith-api-cmd", &clean.to_string(), true);
    }
    true
}

/// Bez okna stan dla telefonu składa silnik; polubienie zna tylko okno, więc zostaje z jego ostatniego stanu tego utworu.
pub fn publish_headless() {
    if !crate::native_audio::is_headless() || SERVER.lock().map(|g| g.is_none()).unwrap_or(true) {
        return;
    }
    let mut st = crate::native_audio::headless::remote_state();
    let last: Value = LAST_STATE
        .lock()
        .ok()
        .and_then(|g| serde_json::from_str(&g).ok())
        .unwrap_or_default();
    let own = LIKED.lock().ok().and_then(|g| g.clone());
    match own {
        Some((id, liked)) if st["track"]["id"] == id.as_str() => st["liked"] = liked.into(),
        _ if last["track"]["id"] == st["track"]["id"] => {
            st["liked"] = last["liked"].as_bool().unwrap_or(false).into();
        }
        _ => {}
    }
    let id = st["track"]["id"].as_str().unwrap_or("").to_string();
    remote_push(st.to_string());
    let sent: Value = LAST_LYRICS
        .lock()
        .ok()
        .and_then(|g| serde_json::from_str(&g).ok())
        .unwrap_or_default();
    if !id.is_empty() && sent["trackId"].as_str() != Some(id.as_str()) {
        lyrics_headless(id, &st["track"]);
    }
}

/// Telewizor powtarza stan co kilka sekund, a telefon ma dostać tylko to, czego jeszcze nie pokazuje.
pub fn publish_changed() {
    if SERVER.lock().map(|g| g.is_none()).unwrap_or(true) {
        return;
    }
    let last: Value = serde_json::from_str(&aged_state()).unwrap_or_default();
    if differs(&last, &crate::native_audio::headless::remote_state()) {
        publish_headless();
    }
}

fn differs(a: &Value, b: &Value) -> bool {
    let far = |k: &str, by: f64| {
        (a[k].as_f64().unwrap_or(-1.0) - b[k].as_f64().unwrap_or(-1.0)).abs() > by
    };
    far("position", 2.0)
        || far("volume", 0.005)
        || far("sleepLeft", 5.0)
        || [
            "isPlaying",
            "muted",
            "track",
            "queue",
            "queueIndex",
            "shuffle",
        ]
        .iter()
        .any(|k| a[k] != b[k])
}

static LYRICS_FOR: Mutex<String> = Mutex::new(String::new());
static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn lyrics_headless(id: String, track: &Value) {
    {
        let mut g = LYRICS_FOR.lock().unwrap_or_else(|p| p.into_inner());
        if *g == id {
            return;
        }
        *g = id.clone();
    }
    if !STARTED.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let t = crate::lyrics::TrackIn {
        id: id.clone(),
        title: track["title"].as_str().unwrap_or("").into(),
        artist: track["artist"].as_str().unwrap_or("").into(),
        duration_sec: None,
    };
    let cfg = crate::native_audio::headless::plan_value("lyrics");
    let track = track.clone();
    crate::rt::spawn(async move {
        let r = if cfg.is_object() {
            crate::lyrics::as_guest(t, &cfg).await
        } else {
            crate::lyrics::lyrics_native(track, None, None).await.ok()
        };
        if crate::native_audio::headless::api_state()["track"]["id"] == id.as_str() {
            remote_push(lyrics_payload(&id, r.as_ref()));
        }
    });
}

/// Do 400 linii z czasem albo zwykły tekst do 20 tys. znaków.
fn lyrics_payload(id: &str, r: Option<&crate::lyrics::LyricsResult>) -> String {
    let synced: Vec<Value> = r
        .and_then(|r| r.synced.as_ref())
        .map(|l| {
            l.iter()
                .take(400)
                .map(|l| json!({ "t": (l.time * 100.0).round() / 100.0, "x": l.text }))
                .collect()
        })
        .unwrap_or_default();
    let plain = synced.is_empty().then(|| {
        r.and_then(|r| r.text.as_deref())
            .unwrap_or("")
            .chars()
            .take(20_000)
            .collect::<String>()
    });
    json!({ "type": "lyrics", "trackId": id, "synced": synced, "plain": plain }).to_string()
}

// okładka z miniatury filmu, a nie z YouTube Music; wystarczy do listy wyników w telefonie
async fn search_headless(c: Value) {
    let items: Vec<Value> = crate::stream::yt_search(c["query"].as_str().unwrap_or(""), 30)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|f| {
            let cover = format!("https://i.ytimg.com/vi/{}/mqdefault.jpg", f.id);
            json!({ "id": f.id, "title": f.title, "artist": f.channel, "cover": cover })
        })
        .collect();
    remote_push(json!({ "type": "search", "req": c["req"], "items": items }).to_string());
}

async fn page() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-cache"),
            (
                header::HeaderName::from_static("x-content-type-options"),
                "nosniff",
            ),
            (
                header::HeaderName::from_static("referrer-policy"),
                "no-referrer",
            ),
        ],
        PAGE_HTML.as_str(),
    )
        .into_response()
}

async fn api_state(ConnectInfo(addr): ConnectInfo<SocketAddr>, Query(q): Query<Proof>) -> Response {
    // strona pyta tylko o kod odpowiedzi, a jawny stan widziałby każdy w sieci
    match auth(&q, addr.ip()) {
        Ok(_) => StatusCode::NO_CONTENT.into_response(),
        Err(code) => code.into_response(),
    }
}

async fn ws_upgrade(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    ws: WebSocketUpgrade,
    Query(q): Query<Proof>,
) -> Response {
    let n = q.n.clone().unwrap_or_default();
    match auth(&q, addr.ip()) {
        Ok(who) => ws
            .max_message_size(16 * 1024)
            .on_upgrade(move |s| client(s, who, n))
            .into_response(),
        Err(code) => code.into_response(),
    }
}

async fn client(socket: WebSocket, who: Who, n: String) {
    let (mut sink, mut stream) = socket.split();
    // klucz telefonu jest losowy; PIN da się zgadnąć z podsłuchanego podpisu, więc chroni tylko przed przypadkowym okiem
    let mut seal = crate::remote_seal::Seal::new(
        match &who {
            Who::Key(k) => k,
            Who::Pin(p) => p,
        },
        &n,
    );
    let mut rx = TX.subscribe();
    let mut gen = GEN.subscribe();
    // uprawnienia mogły się zmienić między sprawdzeniem PIN-u a zapisaniem się na zmiany
    if !still_ok(&who) {
        let _ = sink.send(Message::Text(seal.close(BYE).into())).await;
        let _ = sink.send(Message::Close(None)).await;
        return;
    }
    if let Ok(mut c) = CLIENTS.lock() {
        *c += 1;
    }
    publish_headless();
    let first = aged_state();
    let lyrics = LAST_LYRICS.lock().map(|g| g.clone()).unwrap_or_default();
    let mut ok = sink
        .send(Message::Text(seal.close(&first).into()))
        .await
        .is_ok();
    if ok && !lyrics.is_empty() {
        ok = sink
            .send(Message::Text(seal.close(&lyrics).into()))
            .await
            .is_ok();
    }
    if ok {
        loop {
            tokio::select! {
                Ok(()) = gen.changed() => {
                    if !still_ok(&who) {
                        let _ = sink.send(Message::Text(seal.close(BYE).into())).await;
                        let _ = sink.send(Message::Close(None)).await;
                        break;
                    }
                }
                msg = rx.recv() => match msg {
                    Ok(s) => {
                        let bye = s == BYE;
                        if sink.send(Message::Text(seal.close(&s).into())).await.is_err() || bye {
                            let _ = sink.send(Message::Close(None)).await;
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                },
                inc = stream.next() => match inc {
                    Some(Ok(Message::Text(t))) => {
                        if let Some(v) = seal.open(t.as_str()).and_then(|t| serde_json::from_str::<Value>(&t).ok()) { forward(&v); }
                    }
                    Some(Ok(Message::Ping(p))) => { let _ = sink.send(Message::Pong(p)).await; }
                    Some(Ok(_)) => {}
                    _ => break,
                },
            }
        }
    }
    let left = CLIENTS
        .lock()
        .map(|mut c| {
            *c = c.saturating_sub(1);
            *c
        })
        .unwrap_or(0);
    if left == 0 && STARTED.load(std::sync::atomic::Ordering::SeqCst) {
        crate::host::remote_idle();
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub running: bool,
    pub port: u16,
    pub url: Option<String>,
    pub mdns_url: Option<String>,
    pub qr_url: Option<String>,
    pub qr_svg: Option<String>,
    pub clients: u32,
    pub paired_devices: u32,
}

fn info() -> RemoteInfo {
    let (port, pair, mdns) = SERVER
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().map(|s| {
                (
                    Some(s.port),
                    s.pair.then(|| s.pair_token.clone()),
                    s.mdns.is_some(),
                )
            })
        })
        .unwrap_or((None, None, false));
    let url = port.map(|p| {
        format!(
            "http://{}:{}/",
            lan_ip()
                .map(|i| i.to_string())
                .unwrap_or_else(|| "127.0.0.1".into()),
            p
        )
    });
    let mdns_url = port
        .filter(|_| mdns)
        .map(|p| format!("http://zenith.local:{p}/"));
    let qr_url = match (&url, pair) {
        (Some(u), Some(t)) => Some(format!("{u}#pair={t}")),
        (u, _) => u.clone(),
    };
    let qr_svg = qr_url.as_deref().and_then(qr_svg);
    RemoteInfo {
        running: port.is_some(),
        port: port.unwrap_or(0),
        url,
        mdns_url,
        qr_url,
        qr_svg,
        clients: CLIENTS.lock().map(|c| *c).unwrap_or(0),
        paired_devices: DEVICE_KEYS.lock().map(|k| k.len() as u32).unwrap_or(0),
    }
}

async fn start_with(port: u16, pin: String, pair: bool) -> Result<RemoteInfo, String> {
    if let Ok(dir) = crate::host::data_dir() {
        let _ = std::fs::create_dir_all(&dir);
        load_keys(dir.join("remote_devices.json"));
    }
    STARTED.store(true, std::sync::atomic::Ordering::SeqCst);
    let r = start_server(port, pin, pair).await;
    crate::relay::changed();
    r
}

pub const PORT_KEY: &str = "zenith_remote_port";
pub const PIN_KEY: &str = "zenith_remote_pin";
pub const PAIR_KEY: &str = "zenith_remote_pair";
pub const DEFAULT_PORT: u16 = 8765;

/// Zapisany port spoza 1024–65535 to domyślny.
pub fn saved_port() -> u16 {
    crate::prefs::value(PORT_KEY)
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|p| *p >= 1024)
        .unwrap_or(DEFAULT_PORT)
}

/// Port, PIN i parowanie z ustawień.
pub async fn start_native() -> Result<RemoteInfo, String> {
    let pin = crate::prefs::value(PIN_KEY).unwrap_or_default();
    let pair = crate::prefs::value(PAIR_KEY).as_deref() != Some("0");
    let r = start_with(saved_port(), pin, pair).await;
    publish_headless();
    r
}

static LIKED: Mutex<Option<(String, bool)>> = Mutex::new(None);

/// Polubienie zna okno, a stan dla telefonu składa silnik.
pub fn liked_changed(id: &str, liked: bool) {
    if let Ok(mut g) = LIKED.lock() {
        *g = Some((id.to_string(), liked));
    }
    publish_headless();
}

fn stop_inner(s: &mut Server) {
    if let Some(tx) = s.shutdown.take() {
        let _ = tx.send(());
    }
    if let Some(d) = s.mdns.take() {
        let _ = d.shutdown();
    }
}

fn start_mdns(port: u16) -> Option<mdns_sd::ServiceDaemon> {
    let d = mdns_sd::ServiceDaemon::new().ok()?;
    // adresów pilnuje biblioteka: laptop zmienia sieć, a pilot bywa włączony, zanim jakaś się pojawi
    let svc = mdns_sd::ServiceInfo::new(
        "_http._tcp.local.",
        "Zenith Remote",
        MDNS_HOST,
        "",
        port,
        &[("path", "/")][..],
    );
    let ok = svc.is_ok_and(|s| {
        let mut s = s.enable_addr_auto();
        // serwer słucha tylko na IPv4
        s.set_interfaces(vec![mdns_sd::IfKind::IPv4]);
        d.register(s).is_ok()
    });
    if !ok {
        let _ = d.shutdown();
        return None;
    }
    Some(d)
}

// zatrzymany serwer zwalnia port, dopiero gdy jego zadanie się obudzi; szybkie wył./wł. trafiało na „port zajęty”
async fn bind_retry(addr: SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    let mut tries = 0;
    loop {
        match tokio::net::TcpListener::bind(addr).await {
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && tries < 10 => {
                tries += 1;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            r => return r,
        }
    }
}

async fn start_server(port: u16, pin: String, pair: bool) -> Result<RemoteInfo, String> {
    let pin: String = pin.trim().chars().take(32).collect();
    let pair = only_paired(&pin, pair);
    {
        let mut g = SERVER.lock().map_err(|e| e.to_string())?;
        if let Some(s) = g.as_mut() {
            if s.port == port || port == 0 {
                s.pin = pin;
                if s.pair != pair {
                    s.pair = pair;
                    s.pair_token = random_hex(12).ok_or("no randomness")?;
                }
                drop(g);
                bump_gen();
                return Ok(info());
            }
            stop_inner(s);
            *g = None;
        }
    }
    let port = if port == 0 { 8765 } else { port };
    let pair_token = random_hex(12).ok_or("no randomness")?;
    // testy zostają na tym komputerze, bo nasłuch na zewnątrz otwiera pytanie zapory
    let host = if cfg!(test) {
        [127, 0, 0, 1]
    } else {
        [0, 0, 0, 0]
    };
    let listener = bind_retry(SocketAddr::from((host, port)))
        .await
        .map_err(|e| format!("port {port}: {e}"))?;
    let router = Router::new()
        .route("/", get(page))
        .route("/icon.png", get(|| async { png(ICON) }))
        .route("/icon-256.png", get(|| async { png(ICON_256) }))
        .route("/icon-512.png", get(|| async { png(ICON_512) }))
        .route("/icon-maskable.png", get(|| async { png(ICON_MASKABLE) }))
        .route("/manifest.webmanifest", get(manifest))
        .route("/api/nonce", get(api_nonce))
        .route("/api/pair", get(api_pair))
        .route("/api/state", get(api_state))
        .route("/ws", get(ws_upgrade))
        .layer(axum::middleware::from_fn(
            |ConnectInfo(addr): ConnectInfo<SocketAddr>,
             req: axum::extract::Request,
             next: axum::middleware::Next| async move {
                if !is_lan(addr.ip()) || !same_site(req.headers()) {
                    return StatusCode::FORBIDDEN.into_response();
                }
                // własny nagłówek wymusza preflight CORS, więc obca strona w przeglądarce nie zgaduje PIN-u
                // ani nie blokuje pilota obrazkiem bez nagłówka Origin
                if req.uri().path().starts_with("/api/")
                    && !req.headers().contains_key("x-zenith-remote")
                {
                    return StatusCode::FORBIDDEN.into_response();
                }
                next.run(req).await
            },
        ));
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    // wpis przed startem nasłuchu, żeby pierwsze żądania nie trafiły na serwer bez PIN-u
    *SERVER.lock().map_err(|e| e.to_string())? = Some(Server {
        port,
        pin,
        pair,
        pair_token,
        shutdown: Some(tx),
        mdns: None,
    });
    FAILS.lock().map_err(|e| e.to_string())?.clear();
    *GLOBAL_FAILS.lock().map_err(|e| e.to_string())? = GlobalFails::default();
    tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = rx.await;
        })
        .await;
    });
    let mdns = if std::env::var("ZENITH_REMOTE_MDNS").as_deref() == Ok("0") {
        None
    } else {
        start_mdns(port)
    };
    if let Some(d) = mdns {
        let mut g = SERVER.lock().map_err(|e| e.to_string())?;
        match g.as_mut().filter(|s| s.port == port) {
            Some(s) => s.mdns = Some(d),
            None => {
                let _ = d.shutdown();
            }
        }
    }
    bump_gen();
    Ok(info())
}

pub fn remote_stop() {
    if let Ok(mut g) = SERVER.lock() {
        if let Some(mut s) = g.take() {
            stop_inner(&mut s);
        }
    }
    let _ = TX.send(String::from(BYE));
    bump_gen();
    crate::relay::changed();
}

pub fn remote_forget_devices() -> RemoteInfo {
    if let Ok(mut k) = DEVICE_KEYS.lock() {
        k.clear();
    }
    save_keys();
    bump_gen();
    info()
}

pub fn remote_info() -> RemoteInfo {
    info()
}

pub fn remote_push(payload: String) {
    if SERVER.lock().map(|g| g.is_none()).unwrap_or(true) || payload.len() > 512 * 1024 {
        return;
    }
    if payload.starts_with("{\"type\":\"lyrics\"") {
        if let Ok(mut g) = LAST_LYRICS.lock() {
            if *g == payload {
                return;
            }
            *g = payload.clone();
        }
    }
    if payload.starts_with("{\"type\":\"state\"") {
        if let Ok(mut g) = LAST_STATE.lock() {
            if *g == payload {
                return;
            }
            *g = payload.clone();
        }
        if let Ok(mut at) = STATE_AT.lock() {
            *at = Instant::now();
        }
    }
    crate::relay::outgoing(&payload);
    let _ = TX.send(payload);
}

/// Zapisany stan ma pozycję i minutnik z chwili wysłania, a telefon kotwiczy je na chwili odbioru.
pub(crate) fn advance(st: &mut Value, age: Duration) {
    let s = age.as_secs_f64();
    if st["isPlaying"] == true {
        if let Some(p) = st["position"].as_f64() {
            let d = st["duration"]
                .as_f64()
                .filter(|d| *d > 0.0)
                .unwrap_or(f64::MAX);
            st["position"] = (p + s).min(d).into();
        }
    }
    if let Some(left) = st["sleepLeft"].as_f64().filter(|l| *l > 0.0) {
        st["sleepLeft"] = (left - s).max(0.0).into();
    }
}

fn aged_state() -> String {
    let raw = LAST_STATE.lock().map(|g| g.clone()).unwrap_or_default();
    let age = STATE_AT.lock().map(|at| at.elapsed()).unwrap_or_default();
    match serde_json::from_str::<Value>(&raw) {
        Ok(mut v) if v.is_object() => {
            advance(&mut v, age);
            v.to_string()
        }
        _ => raw,
    }
}

pub(crate) fn qr_svg(u: &str) -> Option<String> {
    qrcode::QrCode::new(u.as_bytes()).ok().map(|c| {
        c.render::<qrcode::render::svg::Color>()
            .quiet_zone(true)
            .module_dimensions(1, 1)
            .dark_color(qrcode::render::svg::Color("#000000"))
            .light_color(qrcode::render::svg::Color("#ffffff"))
            .build()
    })
}

pub(crate) fn running() -> bool {
    SERVER.lock().map(|g| g.is_some()).unwrap_or(false)
}

#[derive(serde::Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FirewallStatus {
    pub windows: bool,
    pub rule_ok: bool,
    pub public_network: bool,
    // reguła blokująca (np. po „Anuluj” w okienku zapory Windows) wygrywa z każdą regułą zezwalającą
    pub blocked: bool,
    // polecenie otwierające port, gdy na Linuksie działa ufw albo firewalld go zamyka
    pub open_port: Option<String>,
}

// „1025-65535/tcp 8765/tcp” z firewall-cmd; domyślna strefa Fedory ma otwarte wysokie porty
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn port_open(ports: &str, port: u16) -> bool {
    ports
        .split_whitespace()
        .filter_map(|p| p.strip_suffix("/tcp"))
        .any(|p| {
            let (a, b) = p.split_once('-').unwrap_or((p, p));
            matches!((a.parse::<u16>(), b.parse::<u16>()), (Ok(a), Ok(b)) if a <= port && port <= b)
        })
}

#[cfg(target_os = "linux")]
fn linux_firewall(port: u16) -> Option<String> {
    // reguły ufw czyta tylko root, więc bez niego wiadomo najwyżej, że ufw jest włączony
    let ufw = std::fs::read_to_string("/etc/ufw/ufw.conf").unwrap_or_default();
    if ufw
        .lines()
        .any(|l| l.trim().eq_ignore_ascii_case("enabled=yes"))
    {
        return Some(format!("sudo ufw allow {port}/tcp"));
    }
    let out = std::process::Command::new("firewall-cmd")
        .arg("--list-ports")
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    (!port_open(&String::from_utf8_lossy(&out.stdout), port)).then(|| {
        format!("sudo firewall-cmd --permanent --add-port={port}/tcp && sudo firewall-cmd --reload")
    })
}

#[cfg(windows)]
pub const FIREWALL_RULE: &str = "Zenith Player (local network)";
// deinstalator wersji z instalatora kasuje reguły po nazwie, więc portable ma własną
#[cfg(windows)]
const FIREWALL_RULE_PORTABLE: &str = "Zenith Player portable (local network)";

// sama nazwa szuka najpierw obok exe, a portable leży np. w Pobranych obok dowolnych plików
#[cfg(windows)]
pub(crate) fn hidden_powershell() -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let exe = std::path::Path::new(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut c = std::process::Command::new(exe);
    c.args(["-NoProfile", "-NonInteractive", "-Command"]);
    c.creation_flags(0x0800_0000);
    c
}

pub async fn remote_firewall_status() -> FirewallStatus {
    #[cfg(windows)]
    {
        tokio::task::spawn_blocking(|| {
            let exe = std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let ip = lan_ip().map(|i| i.to_string()).unwrap_or_default();
            // liczy się profil sieci z adresu w kodzie QR (Domain=1, Private=2, Public=4, Any=0), a nie np. karty
            // Hyper-V; ścieżkę porównuje PowerShell, bo netsh pisze w stronie OEM i gubi polskie znaki z nazwy konta
            let script = "$ProgressPreference = 'SilentlyContinue'; \
                 $bits = @{ DomainAuthenticated = 1; Private = 2; Public = 4 }; \
                 $idx = if ($env:ZENITH_IP) { @(Get-NetIPAddress -IPAddress $env:ZENITH_IP -ErrorAction SilentlyContinue).InterfaceIndex }; \
                 $nets = @(if ($idx) { Get-NetConnectionProfile -InterfaceIndex $idx -ErrorAction SilentlyContinue }); \
                 if (-not $nets) { $nets = @(Get-NetConnectionProfile) }; \
                 $need = 0; $nets | ForEach-Object { $need = $need -bor [int]$bits[[string]$_.NetworkCategory] }; \
                 if ($need -eq 0) { $need = 2 }; \
                 $rules = @(Get-NetFirewallApplicationFilter -Program ([WildcardPattern]::Escape($env:ZENITH_EXE)) -ErrorAction SilentlyContinue | Get-NetFirewallRule | \
                   Where-Object { $_.Enabled -eq 'True' -and $_.Direction -eq 'Inbound' }); \
                 $blocked = @($rules | Where-Object { $_.Action -eq 'Block' -and ([int]$_.Profile -eq 0 -or ([int]$_.Profile -band $need)) }).Count -gt 0; \
                 $ok = -not $blocked -and @($rules | Where-Object { $_.Action -eq 'Allow' -and ([int]$_.Profile -eq 0 -or ([int]$_.Profile -band $need) -eq $need) }).Count -gt 0; \
                 '{0}{1}{2}' -f [int](($need -band 4) -ne 0), [int]$ok, [int]$blocked";
            let out = hidden_powershell()
                .arg(script)
                .env("ZENITH_EXE", exe)
                .env("ZENITH_IP", ip)
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .unwrap_or_default();
            FirewallStatus {
                windows: true,
                public_network: out.starts_with('1'),
                rule_ok: out.get(1..2) == Some("1"),
                blocked: out.get(2..3) == Some("1"),
                open_port: None,
            }
        })
        .await
        .unwrap_or_default()
    }
    #[cfg(target_os = "linux")]
    {
        let port = SERVER.lock().ok().and_then(|g| g.as_ref().map(|s| s.port));
        let check = tokio::task::spawn_blocking(move || linux_firewall(port?));
        FirewallStatus {
            open_port: check.await.ok().flatten(),
            ..Default::default()
        }
    }
    // macOS sam pyta o zgodę przy pierwszym połączeniu
    #[cfg(target_os = "macos")]
    {
        FirewallStatus::default()
    }
}

// najpierw kasuje wszystkie reguły tego exe, bo blokada z okienka zapory wygrywa z regułą zezwalającą
// cmd rozwinie %ZMIENNA% w ścieżce exe; poprawić, gdy ktoś zgłosi taką ścieżkę
#[cfg(windows)]
fn firewall_args(exe: &str, name: &str, public_network: bool) -> String {
    // sieć publiczna (hotel, kawiarnia) tylko po kliknięciu pod ostrzeżeniem, które to opisuje
    let profile = if public_network {
        "private,domain,public"
    } else {
        "private,domain"
    };
    format!(
        "/c netsh advfirewall firewall delete rule name=all dir=in program=\"{exe}\" & \
         netsh advfirewall firewall add rule name=\"{name}\" dir=in action=allow program=\"{exe}\" \
         profile={profile} remoteip=localsubnet protocol=any enable=yes"
    )
}

// okno Zenith jako właściciel zgody UAC; bez niego Windows pokazuje ją tylko jako mrugający przycisk na pasku
#[cfg(windows)]
fn shell_wait(verb: &str, file: &str, args: &str, hwnd: isize) -> Result<u32, u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, WaitForSingleObject, INFINITE,
    };
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
        SHELLEXECUTEINFOW,
    };
    let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, file, args) = (w(verb), w(file), w(args));
    // SAFETY: SHELLEXECUTEINFOW to struktura C z liczb i wskaźników, dla której same zera są poprawne
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    sei.hwnd = hwnd as _;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = args.as_ptr();
    sei.nShow = 0;
    // SAFETY: verb, file i args kończą się zerem i żyją przez wywołanie, a hProcess z NOCLOSEPROCESS zamykamy raz
    unsafe {
        if ShellExecuteExW(&mut sei) == 0 {
            return Err(GetLastError());
        }
        // kopia uchwytu, bo na x86 struktura jest packed i referencja do pola się nie skompiluje
        let process = sei.hProcess;
        if process.is_null() {
            return Err(0);
        }
        WaitForSingleObject(process, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(process, &mut code);
        CloseHandle(process);
        Ok(code)
    }
}

/// Reguła zapory przez okno UAC; false, gdy użytkownik odmówił albo reguła nadal nie działa.
pub async fn firewall_allow(hwnd: isize, public_network: bool) -> bool {
    #[cfg(windows)]
    {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let name = if crate::portable::is_portable() {
            FIREWALL_RULE_PORTABLE
        } else {
            FIREWALL_RULE
        };
        let args = firewall_args(&exe.to_string_lossy(), name, public_network);
        let cmd = std::path::Path::new(
            &std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()),
        )
        .join(r"System32\cmd.exe");
        // HWND to nie Send, więc do wątku idzie liczba
        let res = tokio::task::spawn_blocking(move || {
            shell_wait("runas", &cmd.to_string_lossy(), &args, hwnd)
        })
        .await
        .unwrap_or(Err(0));
        if let Err(code) = res {
            // 1223 = ERROR_CANCELLED, czyli „Nie” w oknie UAC
            crate::diag::warn(format!("[remote] firewall elevation failed: {code}"));
            return false;
        }
        remote_firewall_status().await.rule_ok
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, public_network);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_source_link_points_at_the_running_version() {
        let tag = concat!("zenith-player/tree/v", env!("CARGO_PKG_VERSION"), "\"");
        assert!(PAGE.contains("zenith-player/tree/main\""));
        assert!(PAGE_HTML.contains(tag));
        assert!(!PAGE_HTML.contains("tree/main"));
    }

    #[test]
    fn a_key_with_something_added_is_another_key() {
        assert!(ct_eq("key", "key"));
        for wrong in ["", "ke", "kex", &format!("key{}", "x".repeat(256))] {
            assert!(!ct_eq(wrong, "key"), "{wrong}");
        }
        assert!(!ct_eq("", ""));
    }

    #[test]
    fn pairing_past_the_limit_drops_only_the_oldest_phone_and_a_rescan_replaces_its_key() {
        let dev = |k: &str| Device {
            key: k.into(),
            seen: 1,
        };
        let has = |keys: &VecDeque<Device>, k: &str| keys.iter().any(|d| d.key == k);
        let mut keys = VecDeque::new();
        for i in 0..MAX_DEVICE_KEYS {
            add_device_key(&mut keys, dev(&format!("k{i}")), None);
        }
        add_device_key(&mut keys, dev("new"), None);
        assert_eq!(keys.len(), MAX_DEVICE_KEYS);
        assert!(!has(&keys, "k0") && has(&keys, "k1") && has(&keys, "new"));
        add_device_key(&mut keys, dev("again"), Some(&key_id("k5")));
        assert_eq!(keys.len(), MAX_DEVICE_KEYS);
        assert!(!has(&keys, "k5") && has(&keys, "again") && has(&keys, "k1"));
    }

    #[test]
    fn a_phone_unused_for_three_months_has_to_pair_again() {
        let k = |c: &str| c.repeat(48);
        let body = format!(
            r#"["{}",["{}",1000],["{}",909],["short",1000]]"#,
            k("a"),
            k("b"),
            k("c")
        );
        let keys = parse_keys(&body, 1000);
        let got: Vec<_> = keys.iter().map(|d| (d.key.clone(), d.seen)).collect();
        assert_eq!(got, [(k("a"), 1000), (k("b"), 1000)]);
    }

    #[test]
    fn a_number_from_the_server_works_once_and_only_for_its_address() {
        let (a, b): (IpAddr, IpAddr) =
            ("10.250.1.1".parse().unwrap(), "10.250.1.2".parse().unwrap());
        let n = add_nonce(a).unwrap();
        assert!(!take_nonce(&n, b));
        assert!(take_nonce(&n, a) && !take_nonce(&n, a));
        let first = add_nonce(b).unwrap();
        for _ in 0..100 {
            add_nonce(a).unwrap();
        }
        assert!(take_nonce(&first, b));
    }

    #[test]
    fn firewalld_ranges_are_read() {
        assert!(port_open("1025-65535/udp 1025-65535/tcp", 8765));
        assert!(port_open("22/tcp 8765/tcp", 8765));
        assert!(!port_open("1025-65535/udp 22/tcp", 8765));
        assert!(!port_open("", 8765));
    }

    #[test]
    fn headless_lyrics_have_the_window_shape() {
        let r = crate::lyrics::LyricsResult {
            synced: Some(vec![crate::lyrics::Line {
                time: 1.234,
                text: "a".into(),
                ..Default::default()
            }]),
            text: Some("a".into()),
            ..Default::default()
        };
        let v: Value = serde_json::from_str(&lyrics_payload("id1", Some(&r))).unwrap();
        assert_eq!(
            v,
            json!({"type": "lyrics", "trackId": "id1", "synced": [{"t": 1.23, "x": "a"}], "plain": null})
        );
        let v: Value = serde_json::from_str(&lyrics_payload("id1", None)).unwrap();
        assert_eq!(
            (v["synced"].as_array().map(Vec::len), v["plain"].as_str()),
            (Some(0), Some(""))
        );
    }
    #[cfg(windows)]
    #[test]
    fn shell_wait_exit_code() {
        let cmd = format!(r"{}\System32\cmd.exe", std::env::var("SystemRoot").unwrap());
        assert_eq!(shell_wait("open", &cmd, "/c exit 0", 0), Ok(0));
        assert_eq!(shell_wait("open", &cmd, "/c exit 3", 0), Ok(3));
        assert!(shell_wait("open", r"C:\zenith-no-such.exe", "", 0).is_err());
    }
    #[cfg(windows)]
    #[test]
    fn firewall_args_profiles() {
        let a = firewall_args(r"C:\Users\Zoś ’x\zenith-player.exe", FIREWALL_RULE, false);
        assert!(
            a.starts_with("/c netsh advfirewall firewall delete rule name=all dir=in program=\"")
        );
        assert!(a.contains(
            r#"program="C:\Users\Zoś ’x\zenith-player.exe" profile=private,domain remoteip"#
        ));
        assert!(firewall_args("x", FIREWALL_RULE, true).contains("profile=private,domain,public "));
    }
    #[test]
    fn lan_filter() {
        assert!(is_lan("192.168.1.5".parse().unwrap()));
        assert!(is_lan("10.0.0.1".parse().unwrap()));
        assert!(is_lan("127.0.0.1".parse().unwrap()));
        assert!(is_lan("::ffff:192.168.0.2".parse().unwrap()));
        assert!(!is_lan("8.8.8.8".parse().unwrap()));
        assert!(!is_lan("2001:db8::1".parse().unwrap()));
    }
    fn get(port: u16, path: &str) -> String {
        http(
            port,
            &format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Zenith-Remote: 1\r\nConnection: close\r\n\r\n"),
        )
    }

    fn nonce(port: u16) -> String {
        let r = get(port, "/api/nonce");
        let i = r.find("\"n\":\"").expect(&r) + 5;
        r[i..i + 32].to_string()
    }

    /// Teksty z ramek serwera po nagłówku 101, odszyfrowane jak na telefonie; niepełna ostatnia ramka czeka.
    fn ws_texts(all: &[u8], seal: &crate::remote_seal::Seal) -> String {
        let Some(mut i) = all.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4) else {
            return String::new();
        };
        let mut out = String::new();
        while i + 2 <= all.len() {
            let (len, at) = match all[i + 1] & 0x7f {
                126 if i + 4 <= all.len() => {
                    (u16::from_be_bytes([all[i + 2], all[i + 3]]) as usize, i + 4)
                }
                127 if i + 10 <= all.len() => (
                    u64::from_be_bytes(all[i + 2..i + 10].try_into().unwrap()) as usize,
                    i + 10,
                ),
                126 | 127 => break,
                n => (n as usize, i + 2),
            };
            let Some(body) = all.get(at..at + len) else {
                break;
            };
            out += &crate::remote_seal::read_down(seal, &String::from_utf8_lossy(body))
                .unwrap_or_default();
            i = at + len;
        }
        out
    }

    fn pin_proof(port: u16, pin: &str) -> String {
        let n = nonce(port);
        format!("n={n}&h={}", mac(pin, &format!("pin:{n}")))
    }

    fn http(port: u16, req: &str) -> String {
        use std::io::{Read, Write};
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_millis(800)))
            .unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut out = vec![0u8; 65536];
        let n = s.read(&mut out).unwrap_or(0);
        String::from_utf8_lossy(&out[..n]).into_owned()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn server_roundtrip() {
        let port = 18799;
        start_server(port, "1234".into(), false).await.unwrap();
        remote_push("{\"type\":\"state\",\"isPlaying\":true}".into());
        let r = tokio::task::spawn_blocking(move || {
            (
                http(port, "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"),
                get(port, "/api/state?pin=1234"),
                get(port, &format!("/api/state?{}", pin_proof(port, "1234"))),
                http(port, "GET /api/nonce HTTP/1.1\r\nHost: evil.example\r\nX-Zenith-Remote: 1\r\nConnection: close\r\n\r\n"),
                http(port, "GET /api/nonce HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Zenith-Remote: 1\r\nOrigin: https://evil.example\r\nConnection: close\r\n\r\n"),
                get(port, &format!("/api/state?{}", pin_proof(port, "4321"))),
                // obrazek albo fetch no-cors z obcej strony: bez własnego nagłówka, więc bez sprawdzania PIN-u
                http(port, "GET /api/nonce HTTP/1.1\r\nHost: 127.0.0.2\r\nConnection: close\r\n\r\n"),
            )
        })
        .await
        .unwrap();
        assert!(
            r.0.starts_with("HTTP/1.1 200") && r.0.contains("Zenith Remote"),
            "{}",
            r.0
        );
        assert!(r.1.starts_with("HTTP/1.1 401"), "{}", r.1);
        assert!(
            r.2.starts_with("HTTP/1.1 204") && !r.2.contains("isPlaying"),
            "{}",
            r.2
        );
        assert!(r.5.starts_with("HTTP/1.1 401"), "{}", r.5);
        assert!(r.3.starts_with("HTTP/1.1 403"), "{}", r.3);
        assert!(r.4.starts_with("HTTP/1.1 403"), "{}", r.4);
        assert!(r.6.starts_with("HTTP/1.1 403"), "{}", r.6);
        let i = info();
        let svg = i.qr_svg.unwrap();
        assert!(i.running && svg.contains("<svg"));
        // atrybut podany dwa razy to błąd XML i okno rysowało pusty biały kwadrat
        for once in ["viewBox=", "shape-rendering=", " width="] {
            let head = svg.split('>').find(|t| t.contains("<svg")).unwrap();
            assert_eq!(head.matches(once).count(), 1, "{head}");
        }
        let ws = tokio::task::spawn_blocking(move || {
            use std::io::{Read, Write};
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.set_read_timeout(Some(Duration::from_millis(800)))
                .unwrap();
            let n = nonce(port);
            let seal = crate::remote_seal::Seal::new("1234", &n);
            let proof = format!("n={n}&h={}", mac("1234", &format!("pin:{n}")));
            let req = format!(
                "GET /ws?{proof} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n"
            );
            s.write_all(req.as_bytes()).unwrap();
            let mut all = Vec::new();
            let mut buf = vec![0u8; 65536];
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline && !ws_texts(&all, &seal).contains("isPlaying") {
                match s.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => all.extend_from_slice(&buf[..n]),
                    Err(_) => {}
                }
            }
            let head = String::from_utf8_lossy(&all).into_owned();
            assert!(head.starts_with("HTTP/1.1 101"), "{head}");
            assert!(!head.contains("isPlaying"), "state goes out sealed: {head}");
            assert!(ws_texts(&all, &seal).contains("isPlaying"));
            (s, all, seal)
        })
        .await
        .unwrap();
        start_server(port, "9999".into(), false).await.unwrap();
        let got = tokio::task::spawn_blocking(move || {
            use std::io::Read;
            let (mut s, mut all, seal) = ws;
            let mut buf = vec![0u8; 65536];
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline && !ws_texts(&all, &seal).contains(BYE) {
                match s.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => all.extend_from_slice(&buf[..n]),
                    Err(_) => {}
                }
            }
            ws_texts(&all, &seal)
        })
        .await
        .unwrap();
        assert!(
            got.contains(BYE),
            "phone with the old pin must be dropped: {got}"
        );
        remote_stop();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
        assert!(!info().running);
        assert_eq!(
            auth(&Proof::default(), "127.0.0.1".parse().unwrap()),
            Err(StatusCode::UNAUTHORIZED)
        );

        let port = 18798;
        start_server(port, String::new(), true).await.unwrap();
        let qr = info().qr_url.unwrap();
        let tok = qr.split("pair=").nth(1).unwrap().to_string();
        let r = tokio::task::spawn_blocking(move || {
            let key_proof = |key: &str| {
                let n = nonce(port);
                format!("id={}&n={n}&h={}", key_id(key), mac(key, &format!("key:{n}")))
            };
            let a = get(port, &format!("/api/state?{}", key_proof(&"0".repeat(48))));
            let n = nonce(port);
            let pair = |n: &str| {
                let h = mac(&tok, &format!("pair:{n}"));
                get(port, &format!("/api/pair?n={n}&h={h}"))
            };
            let b = pair(&n);
            let c = pair(&nonce(port));
            let key = mac(&tok, &format!("new:{n}"))[..48].to_string();
            assert!(!b.contains(&key), "{b}");
            let q = format!("/api/state?{}", key_proof(&key));
            let d = get(port, &q);
            let replayed = get(port, &q);
            assert!(replayed.starts_with("HTTP/1.1 401"), "{replayed}");
            let m = http(
                port,
                "GET /manifest.webmanifest HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
            );
            (a, b, c, d, m)
        })
        .await
        .unwrap();
        assert!(r.0.starts_with("HTTP/1.1 401"), "{}", r.0);
        assert!(r.1.starts_with("HTTP/1.1 200"), "{}", r.1);
        assert!(
            r.2.starts_with("HTTP/1.1 401"),
            "token must be single-use: {}",
            r.2
        );
        assert!(r.3.starts_with("HTTP/1.1 204"), "{}", r.3);
        assert!(r.4.contains("Zenith Remote"), "{}", r.4);
        start_server(port, "1234".into(), true).await.unwrap();
        let r = tokio::task::spawn_blocking(move || {
            get(port, &format!("/api/state?{}", pin_proof(port, "1234")))
        })
        .await
        .unwrap();
        assert!(
            r.starts_with("HTTP/1.1 401"),
            "pin must not bypass pairing: {r}"
        );
        remote_stop();
    }

    #[test]
    fn lockout_doubles() {
        let mut f = Fails::new();
        let ip: IpAddr = "192.168.1.9".parse().unwrap();
        let left = |f: &Fails| {
            f[&ip]
                .1
                .unwrap()
                .saturating_duration_since(Instant::now())
                .as_secs()
        };
        for _ in 0..7 {
            note_fail(&mut f, ip);
        }
        assert!(f[&ip].1.is_none());
        note_fail(&mut f, ip);
        assert!((55..=60).contains(&left(&f)));
        for _ in 0..8 {
            note_fail(&mut f, ip);
        }
        assert!((115..=120).contains(&left(&f)));
        for _ in 0..800 {
            note_fail(&mut f, ip);
        }
        assert!(left(&f) <= 3840);
    }

    #[test]
    fn a_stored_state_moves_on_by_the_time_since_it_was_sent() {
        let mut st =
            json!({ "isPlaying": true, "position": 10.0, "duration": 12.0, "sleepLeft": 300.0 });
        advance(&mut st, Duration::from_secs(5));
        assert_eq!(
            (st["position"].as_f64(), st["sleepLeft"].as_f64()),
            (Some(12.0), Some(295.0))
        );
        let mut paused = json!({ "isPlaying": false, "position": 10.0, "sleepLeft": 0 });
        advance(&mut paused, Duration::from_secs(5));
        assert_eq!(
            paused,
            json!({ "isPlaying": false, "position": 10.0, "sleepLeft": 0 })
        );
    }

    #[test]
    fn the_phone_hears_about_volume_and_jumps_but_not_about_every_second() {
        let st = |position: f64, volume: f64| json!({ "isPlaying": true, "position": position, "volume": volume, "muted": false });
        assert!(!differs(&st(10.0, 0.5), &st(11.0, 0.5)));
        assert!(differs(&st(10.0, 0.5), &st(60.0, 0.5)));
        assert!(differs(&st(10.0, 0.5), &st(10.0, 0.4)));
        assert!(differs(&Value::Null, &st(0.0, 0.5)));
    }

    #[test]
    fn without_a_pin_only_paired_phones_get_in() {
        assert!(only_paired("", false));
        assert!(only_paired("123456", true));
        assert!(!only_paired("123456", false));
    }

    #[test]
    fn global_lock_grows_with_each_series() {
        let t0 = Instant::now();
        let mut g = GlobalFails::default();
        let mut locks = Vec::new();
        for _ in 0..3 {
            for _ in 0..GLOBAL_LIMIT {
                note_global_fail(&mut g, t0);
            }
            locks.push(g.until.unwrap().duration_since(t0).as_secs());
        }
        assert_eq!(locks, [60, 120, 240]);
    }

    #[test]
    fn global_limit_locks_everyone() {
        let t0 = Instant::now();
        let mut g = GlobalFails::default();
        for _ in 0..GLOBAL_LIMIT - 1 {
            note_global_fail(&mut g, t0);
        }
        assert!(g.until.is_none());
        note_global_fail(&mut g, t0);
        assert!(g.until.is_some_and(|u| u > t0));
        let mut g = GlobalFails::default();
        for _ in 0..GLOBAL_LIMIT - 1 {
            note_global_fail(&mut g, t0);
        }
        note_global_fail(&mut g, t0 + GLOBAL_WINDOW + Duration::from_secs(1));
        assert!(g.until.is_none() && g.count == 1);
    }

    #[test]
    fn sanitize_cmds() {
        assert_eq!(
            sanitize(&json!({"cmd":"volume","value":3})).unwrap()["value"],
            1.0
        );
        assert!(sanitize(&json!({"cmd":"rm -rf"})).is_none());
        assert!(sanitize(&json!({"cmd":"playTrack","track":{"id":"../x"}})).is_none());
        let j = sanitize(&json!({"cmd":"jump","index":3,"id":"a/b"})).unwrap();
        // skok w kolejce czyta liczbę całkowitą, a 3.0 nią nie jest
        assert!(j["id"].is_null() && j["index"].as_u64() == Some(3));
        let j = sanitize(&json!({"cmd":"jump","index":3,"id":"dQw4w9WgXcQ"})).unwrap();
        assert_eq!(j["id"], "dQw4w9WgXcQ");
        assert!(sanitize(&json!({"cmd":"playTrack","track":{"id":"dQw4w9WgXcQ"}})).is_some());
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore]
    async fn e2e_serve() {
        let port: u16 = std::env::var("ZENITH_E2E_PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(18890);
        std::env::set_var("ZENITH_REMOTE_MDNS", "0");
        start_server(port, "4321".into(), false).await.unwrap();
        remote_push(
            r#"{"type":"state","isPlaying":true,"position":10,"duration":200,"volume":0.5,"liked":false,"shuffle":false,"sleepLeft":0,"track":{"id":"t1","title":"E2E Song","artist":"Test Artist","cover":""},"queue":[]}"#.into(),
        );
        remote_push(
            r#"{"type":"lyrics","trackId":"t1","synced":[{"t":0,"x":"first line"},{"t":9,"x":"current line"},{"t":60,"x":"later line"}],"plain":null}"#.into(),
        );
        println!("E2E_READY {port}");
        tokio::time::sleep(Duration::from_secs(900)).await;
    }
}
