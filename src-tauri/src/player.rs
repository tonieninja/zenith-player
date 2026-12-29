use crate::quality::Tier;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};

// przy przesyłaniu na telewizor link googlevideo musi być przypięty do IPv4, które telewizor dzieli z komputerem
pub static PREFER_V4: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// jedna pula połączeń na tryb przekierowań; osobny klient na każde UA otwierał osobne TLS do tego samego hosta
pub fn client(ua: &str, secs: u64, follow: bool) -> Option<Http> {
    static CELLS: [OnceLock<reqwest::Client>; 4] = [const { OnceLock::new() }; 4];
    let v4 = PREFER_V4.load(std::sync::atomic::Ordering::Relaxed);
    let cell = &CELLS[usize::from(follow) + 2 * usize::from(v4)];
    let c = crate::stream_proxy::cached_client(cell, || {
        crate::win_proxy::wait();
        // serwery Google trzymają połączenie 240 s, a nowe kosztuje ok. 86 ms
        let mut b = reqwest::Client::builder().pool_idle_timeout(Duration::from_secs(230));
        if v4 {
            b = b.local_address(std::net::IpAddr::from(std::net::Ipv4Addr::UNSPECIFIED));
        }
        if follow {
            b.build()
        } else {
            b.redirect(reqwest::redirect::Policy::none()).build()
        }
    })?;
    Some(Http {
        c: c.clone(),
        ua: ua.to_string(),
        timeout: Duration::from_secs(secs),
    })
}

#[derive(Clone)]
pub struct Http {
    c: reqwest::Client,
    ua: String,
    timeout: Duration,
}

impl Http {
    pub fn get<U: reqwest::IntoUrl>(&self, url: U) -> reqwest::RequestBuilder {
        self.with(self.c.get(url))
    }

    pub fn post<U: reqwest::IntoUrl>(&self, url: U) -> reqwest::RequestBuilder {
        self.with(self.c.post(url))
    }

    fn with(&self, r: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let r = r.timeout(self.timeout);
        if self.ua.is_empty() {
            r
        } else {
            r.header(reqwest::header::USER_AGENT, &self.ua)
        }
    }
}
use std::time::{Duration, Instant};

use crate::now_secs;

const ANDROID_KEY: &str = "AIzaSyA8eiZmM1FaDVjRy-df2KTyQ_vfUWA0yam";
const PLAYER_URL: &str = "https://www.youtube.com/youtubei/v1/player";

const CHROME_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const VISIONOS_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";

const VISIONOS_OLD_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

const VISITOR_TTL: Duration = Duration::from_secs(6 * 3600);
// gość z nowym identyfikatorem przy każdym starcie wygląda jak bot, więc jeden służy przez tydzień
const VISITOR_KEY: &str = "zenith_visitor";
const VISITOR_KEPT_SECS: u64 = 7 * 24 * 3600;
const BOT_COOLDOWN: Duration = Duration::from_secs(10 * 60);

static VISITOR: Mutex<Option<(String, Instant)>> = Mutex::new(None);
static BOT_BLOCKED_AT: Mutex<Option<Instant>> = Mutex::new(None);
static RATE_LIMITED_AT: Mutex<Option<Instant>> = Mutex::new(None);
// po limicie YouTube każda kolejna próba przedłuża blokadę; 12 wywołań /player na utwór wystarcza na wszystkie warstwy
const CALLS_PER_VIDEO: u32 = 12;
const CALLS_WINDOW: Duration = Duration::from_secs(10 * 60);

pub(crate) fn parse_visitor_data(body: &str) -> Option<String> {
    let start = body.find('[')?;
    let v: Value = serde_json::from_str(&body[start..]).ok()?;
    let vd = v.pointer("/0/2/0/0/13")?.as_str()?.trim();
    if vd.len() >= 16 && vd.len() <= 2048 && vd.bytes().all(|b| b.is_ascii_graphic()) {
        Some(vd.to_string())
    } else {
        None
    }
}

/// Zapisany identyfikator gościa („kiedy:wartość”), póki nie minął jego tydzień.
fn kept_visitor(saved: &str, now: u64) -> Option<String> {
    let (at, v) = saved.split_once(':')?;
    let age = now.checked_sub(at.parse().ok()?)?;
    (age < VISITOR_KEPT_SECS && !v.is_empty()).then(|| v.to_string())
}

fn remember_visitor(vd: &str) {
    if let Ok(mut g) = VISITOR.lock() {
        *g = Some((vd.to_string(), Instant::now()));
    }
}

pub async fn visitor_data() -> Option<String> {
    if let Ok(g) = VISITOR.lock() {
        if let Some((v, at)) = g.as_ref() {
            if at.elapsed() < VISITOR_TTL {
                return Some(v.clone());
            }
        }
    }
    if let Some(v) = crate::prefs::value(VISITOR_KEY).and_then(|s| kept_visitor(&s, now_secs())) {
        remember_visitor(&v);
        return Some(v);
    }
    let http = client(CHROME_UA, 6, true)?;
    let body = crate::pace::page(http.get("https://www.youtube.com/sw.js_data")).await?;
    let vd = parse_visitor_data(&body)?;
    remember_visitor(&vd);
    cut().whole = None;
    crate::prefs::put(VISITOR_KEY, &format!("{}:{vd}", now_secs()));
    Some(vd)
}

fn status_reason(data: &Value) -> (&str, String) {
    let status = data
        .pointer("/playabilityStatus/status")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let reason = data
        .pointer("/playabilityStatus/reason")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    (status, reason)
}

// "Sign in to confirm your age" też ma LOGIN_REQUIRED, a blokadą adresu IP jest tylko "not a bot"
fn is_bot_check(data: &Value) -> bool {
    let (status, reason) = status_reason(data);
    status == "LOGIN_REQUIRED" && reason.contains("not a bot")
}

// jak _is_agegated w yt-dlp: osobne pole, status albo treść powodu, zależnie od klienta
pub fn is_age_gated(data: &Value) -> bool {
    if data
        .pointer("/playabilityStatus/desktopLegacyAgeGateReason")
        .is_some_and(|v| !v.is_null())
    {
        return true;
    }
    let (status, reason) = status_reason(data);
    matches!(status, "AGE_CHECK_REQUIRED" | "AGE_VERIFICATION_REQUIRED")
        || ["confirm your age", "age-restricted", "inappropriate"]
            .iter()
            .any(|s| reason.contains(s))
}

fn failure_kind(data: &Value) -> &'static str {
    let (status, reason) = status_reason(data);
    if is_age_gated(data) {
        "age"
    } else if is_bot_check(data) {
        "bot"
    } else if reason.contains("try again later") {
        // ten sam status ERROR co usunięty film, ale to limit zapytań z tego adresu (jak w yt-dlp)
        "ratelimit"
    } else if reason.contains("country") {
        "region"
    } else if status == "ERROR"
        || ["private", "removed", "terminated", "no longer available"]
            .iter()
            .any(|s| reason.contains(s))
    {
        "gone"
    } else {
        "blocked"
    }
}

type Kinds = Mutex<HashMap<String, &'static str>>;

fn kinds() -> &'static Kinds {
    static K: OnceLock<Kinds> = OnceLock::new();
    K.get_or_init(Default::default)
}

// klienci mówią różnie o tym samym filmie (np. visionos "not available" przy filmie dla dzieci), wygrywa najpewniejszy
fn kind_rank(k: &str) -> u8 {
    match k {
        "ratelimit" => 7,
        "dead" => 6,
        "age" => 5,
        "region" => 4,
        "bot" => 3,
        "blocked" => 2,
        _ => 1,
    }
}

pub fn note_kind(video_id: &str, kind: &'static str) {
    let mut m = kinds().lock().unwrap_or_else(|p| p.into_inner());
    if m.len() >= 256 {
        m.clear();
    }
    let e = m.entry(video_id.to_string()).or_insert(kind);
    if kind_rank(kind) > kind_rank(e) {
        *e = kind;
    }
}

fn says_unavailable(data: &Value) -> bool {
    let (status, reason) = status_reason(data);
    status == "UNPLAYABLE" && (reason.contains("unavailable") || reason.contains("not available"))
}

fn unavailable() -> &'static Mutex<HashMap<String, Vec<Client>>> {
    static U: OnceLock<Mutex<HashMap<String, Vec<Client>>>> = OnceLock::new();
    U.get_or_init(Default::default)
}

/// Jeden klient mówi tak też o filmie dla dzieci, który inny zagra; wszyscy goście to blokada kraju albo licencji.
fn note_unavailable(video_id: &str, client: Client) {
    let mut m = unavailable().lock().unwrap_or_else(|p| p.into_inner());
    if m.len() >= 64 {
        m.clear();
    }
    let said = m.entry(video_id.to_string()).or_default();
    said.push(client);
    let guests = crate::resolve_plan::GUEST_JS.iter();
    if guests.chain([&Client::Visionos]).all(|c| said.contains(c)) {
        note_kind(video_id, "region");
    }
}

pub fn failure_of(video_id: &str) -> Option<&'static str> {
    kinds()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(video_id)
        .copied()
}

pub fn forget_failure(video_id: &str) {
    unavailable()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(video_id);
    kinds()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(video_id);
}

fn active(at: &Mutex<Option<Instant>>) -> bool {
    at.lock()
        .ok()
        .and_then(|g| *g)
        .is_some_and(|at| at.elapsed() < BOT_COOLDOWN)
}

// blokada gościa: „not a bot” albo limit; zalogowany ma inne liczniki po stronie YouTube
pub fn bot_blocked() -> bool {
    active(&BOT_BLOCKED_AT) || rate_limited()
}

pub fn rate_limited() -> bool {
    active(&RATE_LIMITED_AT)
}

/// Ile jeszcze trwa przerwa po odmowie YouTube; None, gdy można pytać.
pub fn pause_left() -> Option<Duration> {
    let left = |at: &Mutex<Option<Instant>>| {
        let at = (*at.lock().ok()?)?;
        BOT_COOLDOWN.checked_sub(at.elapsed())
    };
    let all = [left(&BOT_BLOCKED_AT), left(&RATE_LIMITED_AT)];
    all.into_iter().flatten().chain(crate::pace::left()).max()
}

// nowy visitor, ale bez kasowania blokady: eskalacja zerująca ją sama napędzała lawinę zapytań
pub fn fresh_start() {
    forget_visitor();
    crate::potoken::check_again();
}

fn forget_visitor() {
    if let Ok(mut g) = VISITOR.lock() {
        *g = None;
    }
    crate::prefs::clear(VISITOR_KEY);
}

/// Co robić z visionOS, gdy YouTube ucina jego pliki albo odmawia mu odpowiedzi.
#[derive(Default)]
struct Cut {
    /// Adresy bez końca pliku i odmowy od startu programu.
    seen: u32,
    /// Do tej chwili pytamy najpierw starszą wersję, bo przed chwilą to ona pomogła.
    old_until: u64,
    visitor_at: u64,
    /// Klient, który z obecnym identyfikatorem gościa dostał już plik do końca.
    whole: Option<Client>,
}

static CUT: Mutex<Cut> = Mutex::new(Cut {
    seen: 0,
    old_until: 0,
    visitor_at: 0,
    whole: None,
});

fn cut() -> std::sync::MutexGuard<'static, Cut> {
    CUT.lock().unwrap_or_else(|p| p.into_inner())
}

fn note_cut(c: Client) {
    if matches!(c, Client::Visionos | Client::VisionosOld) {
        let mut cut = cut();
        cut.seen += 1;
        cut.whole = None;
    }
}

type Manifests = Mutex<VecDeque<(String, DirectAudio)>>;

// ostatnie adresy HLS od gości, czyli zapas, gdy zwykłe pliki dostają odmowę
fn manifests() -> std::sync::MutexGuard<'static, VecDeque<(String, DirectAudio)>> {
    static M: Manifests = Mutex::new(VecDeque::new());
    M.lock().unwrap_or_else(|p| p.into_inner())
}

fn note_manifest(key: &str, data: &Value, user_agent: &str) {
    let mut m = manifests();
    m.retain(|(k, _)| k != key);
    if let Some(url) = data.pointer("/streamingData/hlsManifestUrl") {
        let got = DirectAudio {
            url: url.as_str().unwrap_or("").to_string(),
            user_agent: user_agent.to_string(),
        };
        m.push_back((key.to_string(), got));
        if m.len() > 8 {
            m.pop_front();
        }
    }
}

fn manifest(key: &str) -> Option<DirectAudio> {
    let m = manifests();
    m.iter().find(|(k, _)| k == key).map(|(_, a)| a.clone())
}

fn picture_key(video_id: &str, moving: bool) -> String {
    format!("{}:{video_id}", if moving { "loop" } else { "video" })
}

/// Manifest HLS filmu, który ma obraz, ale jego zwykłe pliki nie dały się pobrać.
pub(crate) fn video_manifest(video_id: &str, moving: bool) -> Option<DirectAudio> {
    manifest(&picture_key(video_id, moving))
}

async fn hls_list(video_id: &str, small: bool) -> Option<DirectAudio> {
    let m = manifest(video_id)?;
    let dub = crate::dubs::chosen(video_id);
    let url = crate::hls::audio(&m.url, &m.user_agent, small, dub.as_deref()).await?;
    Some(DirectAudio {
        url,
        user_agent: m.user_agent,
    })
}

async fn hls_audio(video_id: &str) -> Option<DirectAudio> {
    let small = crate::quality::tier() == crate::quality::Tier::Low;
    let got = hls_list(video_id, small).await?;
    // otwarcie pobiera pierwszy kawałek, więc zły adres odpada tutaj, a dobry zaczyna grać z pamięci
    crate::hls::open(&got.url, &got.user_agent).await?;
    crate::diag::log(format!("[Zenith] innertube HLS ok for {video_id}"));
    calls_done(video_id);
    Some(got)
}

/// Nowa lista kawałków, gdy adresy poprzedniej wygasły w trakcie grania.
pub(crate) async fn fresh_hls(video_id: &str, small: bool) -> Option<DirectAudio> {
    if bot_blocked() || !take_call(video_id, Instant::now()) {
        return None;
    }
    let spec = spec(Client::Visionos);
    let visitor = visitor_data().await;
    let data = player_request(video_id, &spec, visitor.as_deref(), None, None).await;
    note_manifest(video_id, &data.ok()?, spec.user_agent);
    hls_list(video_id, small).await
}

/// Lista kawałków transmisji na żywo; `fresh`, gdy adresy poprzedniej wygasły.
pub(crate) async fn live_list(video_id: &str, fresh: bool) -> Option<DirectAudio> {
    let small = crate::quality::tier() == crate::quality::Tier::Low;
    if !fresh {
        if let Some(got) = hls_list(video_id, small).await {
            return Some(got);
        }
    }
    fresh_hls(video_id, small).await
}

fn mark_bot_blocked() {
    crate::pace::count_bot();
    crate::diag::warn("[Zenith] guest cooldown: youtube asked to confirm not a bot".into());
    if let Ok(mut g) = BOT_BLOCKED_AT.lock() {
        *g = Some(Instant::now());
    }
    fresh_start();
}

fn start_rate_cooldown(video_id: &str) {
    crate::diag::warn(format!("[Zenith] rate limited by youtube at {video_id}"));
    if let Ok(mut g) = RATE_LIMITED_AT.lock() {
        *g = Some(Instant::now());
    }
}

fn mark_rate_limited(video_id: &str) {
    start_rate_cooldown(video_id);
    note_kind(video_id, "ratelimit");
}

type Calls = Mutex<HashMap<String, (u32, Instant)>>;

fn calls() -> &'static Calls {
    static C: OnceLock<Calls> = OnceLock::new();
    C.get_or_init(Default::default)
}

fn take_call(video_id: &str, now: Instant) -> bool {
    take_from(calls(), CALLS_PER_VIDEO, video_id, now)
}

fn take_from(calls: &Calls, limit: u32, video_id: &str, now: Instant) -> bool {
    let mut m = calls.lock().unwrap_or_else(|p| p.into_inner());
    m.retain(|_, (_, at)| now.duration_since(*at) < CALLS_WINDOW);
    let e = m.entry(video_id.to_string()).or_insert((0, now));
    if e.0 >= limit {
        return false;
    }
    e.0 += 1;
    true
}

// zapytanie bez odpowiedzi YouTube (np. brak sieci) nie zużywa limitu, inaczej utwór po awarii stałby 10 minut
fn refund_call<T>(video_id: &str) -> Option<T> {
    refund(calls(), video_id);
    None
}

fn refund(calls: &Calls, video_id: &str) {
    let mut m = calls.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(e) = m.get_mut(video_id) {
        e.0 = e.0.saturating_sub(1);
    }
}

fn calls_done(video_id: &str) {
    calls()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .remove(video_id);
}

#[derive(Clone, Debug)]
pub struct DirectAudio {
    pub url: String,
    pub user_agent: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Client {
    Visionos,
    /// Pytany tylko wtedy, gdy nowszy dostaje pliki ucięte po pierwszym MB.
    VisionosOld,
    TvSamsung,
    WebEmbedded,
    Web,
    Mweb,
    WebMusic,
    WebCreator,
}

pub struct ClientSpec {
    pub name: &'static str,
    pub version: &'static str,
    pub client_id: i32,
    pub user_agent: &'static str,
    pub host: &'static str,
    pub needs_js: bool,
    pub needs_pot: bool,
    pub cookies: bool,
    pub extra: Value,
}

const SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/15.5 Safari/605.1.15,gzip(gfe)";
const TIZEN_UA: &str = "Mozilla/5.0 (SMART-TV; Linux; Tizen 2.4.0) AppleWebKit/538.1 (KHTML, like Gecko) Version/2.4.0 TV Safari/538.1";
const IPAD_UA: &str = "Mozilla/5.0 (iPad; CPU OS 16_7_10 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/16.6 Mobile/15E148 Safari/604.1,gzip(gfe)";

pub fn spec(c: Client) -> ClientSpec {
    let mut spec = built_in(c);
    // reguły szukają klienta po nazwie, a starsza wersja ma tę samą i straciłaby swoją
    if c != Client::VisionosOld {
        crate::rules::patch(&mut spec);
    }
    spec
}

fn built_in(c: Client) -> ClientSpec {
    let base = |name, version, client_id, user_agent| ClientSpec {
        name,
        version,
        client_id,
        user_agent,
        host: "www.youtube.com",
        needs_js: true,
        needs_pot: false,
        cookies: true,
        extra: json!({}),
    };
    match c {
        Client::Visionos => ClientSpec {
            needs_js: false,
            cookies: false,
            extra: json!({
                "deviceMake": "Apple",
                "deviceModel": "RealityDevice17,1",
                "osName": "visionOS",
                "osVersion": "26.5.23O471",
            }),
            ..base("VISIONOS", "1.02", 101, VISIONOS_UA)
        },
        Client::VisionosOld => ClientSpec {
            needs_js: false,
            cookies: false,
            extra: json!({
                "deviceMake": "Apple",
                "deviceModel": "RealityDevice14,1",
                "osName": "visionOS",
                "osVersion": "1.3.21O771",
            }),
            ..base("VISIONOS", "0.1", 101, VISIONOS_OLD_UA)
        },
        Client::TvSamsung => ClientSpec {
            extra: json!({
                "deviceMake": "Samsung",
                "deviceModel": "UKS9800",
                "osName": "Tizen",
                "osVersion": "2.4.0",
            }),
            ..base("TVHTML5", "5.20260707", 7, TIZEN_UA)
        },
        Client::WebEmbedded => base("WEB_EMBEDDED_PLAYER", "2.20260708.00.00", 56, SAFARI_UA),
        Client::Web => ClientSpec {
            needs_pot: true,
            ..base("WEB", "2.20260708.00.00", 1, CHROME_UA)
        },
        Client::Mweb => ClientSpec {
            needs_pot: true,
            ..base("MWEB", "2.20260708.05.00", 2, IPAD_UA)
        },
        Client::WebMusic => ClientSpec {
            needs_pot: true,
            host: "music.youtube.com",
            ..base("WEB_REMIX", "1.20260707.12.00", 67, CHROME_UA)
        },
        // yt-dlp: omija weryfikację wieku konta w UE, ale tylko z logowaniem i tokenem PO
        Client::WebCreator => ClientSpec {
            needs_pot: true,
            ..base("WEB_CREATOR", "1.20260708.06.00", 62, CHROME_UA)
        },
    }
}

#[derive(Clone)]
pub struct Auth {
    pub cookie: String,
    pub data_sync_id: Option<String>,
    pub who: crate::auth_store::Identity,
}

impl Auth {
    pub fn from_cookie_header(cookie: &str) -> Option<Auth> {
        let has_sid = cookie.split(';').any(|p| {
            let k = p.trim().split('=').next().unwrap_or("");
            matches!(k, "SAPISID" | "__Secure-3PAPISID" | "__Secure-1PAPISID")
        });
        (has_sid && !cookie.trim().is_empty()).then(|| {
            let who = crate::auth_store::identity();
            Auth {
                cookie: cookie.to_string(),
                data_sync_id: Some(who.sync_id.clone()).filter(|id| !id.is_empty()),
                who,
            }
        })
    }
}

pub fn parse_cipher(sc: &str) -> Option<(String, String, String)> {
    let mut url = None;
    let mut s = None;
    let mut sp = None;
    for (k, v) in url::form_urlencoded::parse(sc.as_bytes()) {
        match k.as_ref() {
            "url" => url = Some(v.to_string()),
            "s" => s = Some(v.to_string()),
            "sp" => sp = Some(v.to_string()),
            _ => {}
        }
    }
    Some((url?, s?, sp.unwrap_or_else(|| "signature".into())))
}

pub fn query_param(u: &str, key: &str) -> Option<String> {
    if let Some(v) = crate::sabr::param(u, key) {
        return Some(v);
    }
    if crate::hls::is(u) {
        return crate::hls::param(u, key);
    }
    let parsed = url::Url::parse(u).ok()?;
    let v = parsed
        .query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.to_string());
    v
}

pub fn set_param(u: &str, key: &str, value: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(u) else {
        return u.to_string();
    };
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| k != key)
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    {
        let mut q = parsed.query_pairs_mut();
        q.clear();
        for (k, v) in &pairs {
            q.append_pair(k, v);
        }
        q.append_pair(key, value);
    }
    parsed.to_string()
}

struct Candidate {
    score: i32,
    url: String,
    sig: Option<(String, String)>,
}

fn candidates(data: &Value) -> Vec<Candidate> {
    let mut formats: Vec<&Value> = Vec::new();
    for ptr in ["/streamingData/adaptiveFormats", "/streamingData/formats"] {
        if let Some(arr) = data.pointer(ptr).and_then(|v| v.as_array()) {
            formats.extend(arr);
        }
    }
    let id = data.pointer("/videoDetails/videoId");
    let chosen = id.and_then(Value::as_str).and_then(crate::dubs::chosen);
    let mut out = Vec::new();
    for audio_only in [true, false] {
        for fmt in &formats {
            // eksperyment DRM na klientach TV: taki format ma adres, ale bez licencji nie da się go odtworzyć
            if audio_only != is_audio_only_fmt(fmt) || fmt.get("drmFamilies").is_some() {
                continue;
            }
            // film z dubbingiem ma kilka ścieżek o tym samym itagu; oryginał nosi audioIsDefault
            let track = &fmt["audioTrack"];
            let language = match &chosen {
                Some(c) if track["id"] == c.as_str() => 2000,
                _ if track["audioIsDefault"] == false => -2000,
                _ => 0,
            };
            // ściśnięta dynamika („stable volume”) przegrywa z każdym zwykłym plikiem ok. 130 kb/s
            let drc = if fmt["isDrc"] == true { 25 } else { 0 };
            let score = format_score(fmt) - if audio_only { 0 } else { 1000 } + language - drc;
            if format_score(fmt) <= 0 {
                continue;
            }
            if let Some(u) = fmt.get("url").and_then(|v| v.as_str()) {
                if is_progressive_url(u) {
                    out.push(Candidate {
                        score,
                        url: u.to_string(),
                        sig: None,
                    });
                }
            } else if let Some(sc) = fmt.get("signatureCipher").and_then(|v| v.as_str()) {
                if let Some((u, s, sp)) = parse_cipher(sc) {
                    if is_progressive_url(&u) {
                        out.push(Candidate {
                            score,
                            url: u,
                            sig: Some((s, sp)),
                        });
                    }
                }
            }
        }
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.score));
    out
}

// sam obraz z adaptiveFormats: avc1, potem vp9; AV1 i reszta odpadają (ciężkie w CPU)
fn video_candidates(data: &Value, max_h: u32, avc: bool) -> Vec<Candidate> {
    let num = |f: &Value, k: &str| f.get(k).and_then(Value::as_i64).unwrap_or(0);
    let mut out: Vec<(i64, bool, i64, Candidate)> = Vec::new();
    // zwykły MP4 z „formats” (itag 18) da się przewijać w każdym odtwarzaczu, fMP4 z DASH w Media Foundation nie
    let list = ["/streamingData/adaptiveFormats", "/streamingData/formats"].map(|p| {
        let muxed = p.ends_with("/formats");
        data.pointer(p)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(move |f| (f, muxed))
    });
    for (fmt, muxed) in list.into_iter().flatten() {
        let mime = fmt.get("mimeType").and_then(Value::as_str).unwrap_or("");
        let codecs = mime.split("codecs=").nth(1).unwrap_or("").trim_matches('"');
        let base = if !mime.starts_with("video/") {
            continue;
        } else if avc && codecs.starts_with("avc1") {
            2000
        } else if codecs.starts_with("vp9") || codecs.starts_with("vp09") {
            1000
        } else {
            continue;
        };
        let height = num(fmt, "height");
        // powyżej 1080p YouTube daje już tylko vp9, a prośba o 1440p znaczy, że rozmiar obrazu jest ważniejszy
        let base = if height > 1080 { 3000 } else { base };
        if fmt.get("drmFamilies").is_some()
            || fmt.get("type").and_then(Value::as_str) == Some("FORMAT_STREAM_TYPE_OTF")
            || height <= 0
            || height > max_h as i64
        {
            continue;
        }
        let score = base + height - if num(fmt, "fps") > 30 { 100 } else { 0 };
        let found = match (
            fmt.get("url").and_then(Value::as_str),
            fmt.get("signatureCipher"),
        ) {
            (Some(u), _) => Some((u.to_string(), None)),
            (None, Some(sc)) => sc
                .as_str()
                .and_then(parse_cipher)
                .map(|(u, s, sp)| (u, Some((s, sp)))),
            _ => None,
        };
        if let Some((url, sig)) = found.filter(|(u, _)| is_progressive_url(u)) {
            out.push((
                score,
                muxed,
                num(fmt, "bitrate"),
                Candidate {
                    score: score as i32,
                    url,
                    sig,
                },
            ));
        }
    }
    out.sort_by_key(|(s, m, b, _)| (std::cmp::Reverse(*s), !*m, *b));
    out.into_iter().map(|(_, _, _, c)| c).collect()
}

fn aac_candidates(data: &Value) -> Vec<Candidate> {
    candidates(data)
        .into_iter()
        .filter(|c| query_param(&c.url, "mime").as_deref() == Some("audio/mp4"))
        .collect()
}

// ATV to nieruchoma okładka; goście nie podają musicVideoType, ale ATV zawsze wrzuca kanał „… - Topic”
fn still_image_upload(data: &Value) -> bool {
    let field = |p: &str| data.pointer(p).and_then(Value::as_str).unwrap_or("");
    field("/videoDetails/musicVideoType") == "MUSIC_VIDEO_TYPE_ATV"
        || field("/videoDetails/author").ends_with(" - Topic")
}

/// Wrzutka ze zdjęciem: w 360p zmierzone 11–78 kb/s, a najspokojniejszy prawdziwy teledysk 86 kb/s.
fn barely_moves(data: &Value) -> bool {
    data.pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|f| f.get("itag").and_then(Value::as_i64) == Some(134))
        .and_then(|f| f.get("averageBitrate")?.as_i64())
        .is_some_and(|b| b < 80_000)
}

// adres działa dopiero po reklamie przed utworem (yt-dlp _get_available_at_timestamp); wcześniej googlevideo daje 403
fn preroll_wait(data: &Value) -> Duration {
    fn ads(v: &Value, ms: &mut f64) {
        match v {
            Value::Object(m) => {
                if let Some(r) = m.get("instreamVideoAdRenderer") {
                    let len = r
                        .get("playerVars")
                        .and_then(Value::as_str)
                        .and_then(|q| {
                            url::form_urlencoded::parse(q.as_bytes())
                                .find(|(k, _)| k == "length_seconds")
                                .and_then(|(_, v)| v.parse::<f64>().ok())
                        })
                        .map(|s| s * 1000.0);
                    let skip = r.get("skipOffsetMilliseconds").and_then(Value::as_f64);
                    *ms += skip.or(len).unwrap_or(0.0);
                    return;
                }
                m.values().for_each(|x| ads(x, ms));
            }
            Value::Array(a) => a.iter().for_each(|x| ads(x, ms)),
            _ => {}
        }
    }
    let list = |key: &str| {
        data.get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    };
    let mut ms = 0.0;
    for p in list("adPlacements").filter(|p| {
        p.pointer("/adPlacementRenderer/config/adPlacementConfig/kind")
            .and_then(Value::as_str)
            == Some("AD_PLACEMENT_KIND_START")
    }) {
        ads(p, &mut ms);
    }
    for s in list("adSlots").filter(|s| {
        s.pointer("/adSlotRenderer/adSlotMetadata/triggerEvent")
            .and_then(Value::as_str)
            == Some("SLOT_TRIGGER_EVENT_BEFORE_CONTENT")
    }) {
        ads(s, &mut ms);
    }
    Duration::from_millis(ms.clamp(0.0, 15_000.0) as u64)
}

fn is_progressive_url(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    if u.is_empty() {
        return false;
    }
    if u.contains(".m3u8") || u.contains("manifest/hls") || u.contains("/sabr/") {
        return false;
    }
    if u.contains("manifest/dash") || u.contains("mime=text") {
        return false;
    }
    u.starts_with("https://") || u.starts_with("http://")
}

fn format_score(fmt: &Value) -> i32 {
    let itag = fmt.get("itag").and_then(|v| v.as_i64()).unwrap_or(0);
    let best = best_score(fmt, itag, crate::native_audio::available());
    match (crate::quality::tier(), itag) {
        (Tier::High, _) => best,
        // dalej na liście, bo utwór bez innych formatów i tak ma zagrać
        (_, 141 | 774) => best - 100,
        // przy ok. 50 kb/s Opus brzmi lepiej niż HE-AAC (139)
        (Tier::Low, 139) if crate::native_audio::available() => 122,
        (Tier::Low, 139) => 135,
        (Tier::Low, 249) => 130,
        (Tier::Low, 250) => 125,
        _ => best,
    }
}

fn best_score(fmt: &Value, itag: i64, native: bool) -> i32 {
    let mime = fmt
        .get("mimeType")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if native {
        match itag {
            // 774 to Opus ~256 kb/s, YouTube podaje go tylko kontom Premium
            774 => return 125,
            141 => return 122,
            // Opus 250 i 249 ma 67 i 50 kb/s, więc po odmowie 251 lepszy jest AAC 129 kb/s
            251 => return 120,
            _ => {}
        }
    }
    match itag {
        141 => 110,
        774 => 105,
        140 => 100,
        251 => 90,
        250 => 80,
        249 => 70,
        139 => 60,
        18 => 50,
        _ => {
            if mime.starts_with("audio/mp4") {
                85
            } else if mime.contains("mp4a") {
                82
            } else if mime.starts_with("audio/webm") || mime.contains("opus") {
                75
            } else if mime.starts_with("audio/") {
                40
            } else if mime.contains("audio/mp4") || mime.contains("mp4a") {
                45
            } else {
                0
            }
        }
    }
}

fn is_audio_only_fmt(fmt: &Value) -> bool {
    let mime = fmt
        .get("mimeType")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    mime.starts_with("audio/")
}

#[cfg(test)]
fn pick_audio_url(data: &Value) -> Option<String> {
    candidates(data)
        .into_iter()
        .find(|c| c.sig.is_none())
        .map(|c| c.url)
}

fn playable(data: &Value) -> bool {
    let status = data
        .pointer("/playabilityStatus/status")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    status.is_empty() || status.eq_ignore_ascii_case("ok")
}

const EMBED_URL: &str = "https://www.reddit.com/";

pub fn request_body(
    video_id: &str,
    spec: &ClientSpec,
    visitor: Option<&str>,
    sts: Option<u64>,
) -> Value {
    let mut client_obj = json!({
        "clientName": spec.name,
        "clientVersion": spec.version,
        "hl": "en",
        "gl": "US",
        "timeZone": "UTC",
        "utcOffsetMinutes": 0,
        "userAgent": spec.user_agent,
    });
    if let (Some(map), Some(dst)) = (spec.extra.as_object().cloned(), client_obj.as_object_mut()) {
        for (k, v) in map {
            dst.insert(k, v);
        }
    }
    if let (Some(vd), Some(dst)) = (visitor, client_obj.as_object_mut()) {
        dst.insert("visitorData".into(), Value::String(vd.to_string()));
    }
    let mut playback = json!({ "html5Preference": "HTML5_PREF_WANTS" });
    if let Some(sts) = sts {
        playback["signatureTimestamp"] = json!(sts);
    }
    let mut context = crate::innertube::context(client_obj);
    if spec.name == "WEB_EMBEDDED_PLAYER" {
        context["thirdParty"] = json!({ "embedUrl": EMBED_URL });
    }
    json!({
        "context": context,
        "videoId": video_id,
        "contentCheckOk": true,
        "racyCheckOk": true,
        "playbackContext": { "contentPlaybackContext": playback },
    })
}

fn json_str_field(html: &str, key: &str) -> Option<String> {
    let at = html.find(&format!("\"{key}\":\""))? + key.len() + 4;
    let rest = &html[at..];
    let v = &rest[..rest.find('"')?];
    (!v.is_empty()).then(|| v.to_string())
}

struct Embed {
    ctx: String,
    flags: String,
    version: Option<String>,
    visitor: Option<String>,
}

async fn embed_tokens(video_id: &str, user_agent: &str) -> Option<Embed> {
    let http = client(user_agent, 8, true)?;
    let page = http.get(format!("https://www.youtube.com/embed/{video_id}?html5=1"));
    let html = crate::pace::page(page.header("Referer", EMBED_URL)).await?;
    Some(Embed {
        ctx: json_str_field(&html, "embeddedPlayerEncryptedContext")?,
        flags: json_str_field(&html, "encryptedHostFlags")?,
        version: json_str_field(&html, "INNERTUBE_CLIENT_VERSION"),
        visitor: json_str_field(&html, "VISITOR_DATA"),
    })
}

static UPLOADS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Utwór wgrany przez użytkownika: gość go nie zobaczy, a pyta się o niego inaczej niż o zwykły film.
pub fn note_upload(video_id: &str) {
    let mut all = UPLOADS.lock().unwrap_or_else(|p| p.into_inner());
    all.insert(video_id.to_string());
}

pub fn is_upload(video_id: &str) -> bool {
    let all = UPLOADS.lock().unwrap_or_else(|p| p.into_inner());
    all.contains(video_id)
}

async fn player_request(
    video_id: &str,
    spec: &ClientSpec,
    visitor: Option<&str>,
    sts: Option<u64>,
    auth: Option<&Auth>,
) -> Result<Value, bool> {
    let embed = if spec.name == "WEB_EMBEDDED_PLAYER" {
        Some(embed_tokens(video_id, spec.user_agent).await.ok_or(false)?)
    } else {
        None
    };
    let visitor = embed
        .as_ref()
        .and_then(|e| e.visitor.as_deref())
        .or(visitor);
    let version = embed
        .as_ref()
        .and_then(|e| e.version.as_deref())
        .unwrap_or(spec.version);
    let mut body = request_body(video_id, spec, visitor, sts);
    if auth.is_some() && is_upload(video_id) {
        // bez listy wgranych utworów adres strumienia wygasa po ok. 30 sekundach
        body["playlistId"] = json!("MLPT");
    }
    if let Some(e) = &embed {
        body["context"]["client"]["clientVersion"] = json!(version);
        body["context"]["thirdParty"]["embeddedPlayerContext"] = json!({
            "embeddedPlayerEncryptedContext": e.ctx,
            "ancestorOriginsSupported": false,
        });
        body["playbackContext"]["contentPlaybackContext"]["encryptedHostFlags"] = json!(e.flags);
    }
    let http = client(spec.user_agent, 10, true).ok_or(false)?;
    if !crate::pace::urgent().await {
        note_kind(video_id, "ratelimit");
        return Err(false);
    }
    let origin = format!("https://{}", spec.host);
    let url = if spec.name == "VISIONOS" {
        format!("{PLAYER_URL}?prettyPrint=false&key={ANDROID_KEY}")
    } else {
        format!("https://{}/youtubei/v1/player?prettyPrint=false", spec.host)
    };
    let mut req = http
        .post(&url)
        .header("Content-Type", "application/json")
        .header("Origin", origin.as_str())
        .header("X-YouTube-Client-Name", spec.client_id.to_string())
        .header("X-YouTube-Client-Version", version);
    if let Some(vd) = visitor {
        req = req.header("X-Goog-Visitor-Id", vd);
    }
    if let Some(a) = auth.filter(|_| spec.cookies) {
        let authz = crate::ytm_api::sapisid_authorization(&a.cookie, &origin, now_secs());
        req = req
            .header("Cookie", a.cookie.as_str())
            .header("X-Origin", origin.as_str());
        for (k, v) in a.who.headers() {
            req = req.header(k, v);
        }
        if !authz.is_empty() {
            req = req.header("Authorization", authz);
        }
    }
    let res = req.json(&body).send().await.map_err(|e| {
        if e.is_connect() {
            crate::stream::note_network_failure();
        }
        false
    })?;
    if let Some(a) = auth.filter(|_| spec.cookies) {
        crate::auth_store::take_in(&a.cookie, res.headers());
    }
    crate::pace::seen(res.status().as_u16());
    if !res.status().is_success() {
        crate::diag::log(format!(
            "[Zenith] innertube {} {} http {}",
            spec.name,
            video_id,
            res.status().as_u16()
        ));
        if res.status().as_u16() == 429 {
            mark_rate_limited(video_id);
        }
        return Err(true);
    }
    let mut data: Value = res.json().await.map_err(|_| true)?;
    let context = data.pointer_mut("/responseContext");
    if let (Some(all), Some(vd)) = (context.and_then(Value::as_object_mut), visitor) {
        // YouTube nie odsyła identyfikatora, który dostał, a SABR wiąże z nim token gościa
        all.entry("visitorData").or_insert_with(|| json!(vd));
    }
    if let Some(db) = data
        .pointer("/playerConfig/audioConfig/loudnessDb")
        .and_then(Value::as_f64)
    {
        remember_loudness(video_id, db);
    }
    Ok(data)
}

/// Adres pingu odsłuchu z /player klienta WEB_REMIX z ciasteczkami, jak w ytmusicapi `get_song`.
pub async fn playback_stats_url(video_id: &str, auth: &Auth) -> Option<String> {
    // po limicie każde zapytanie przedłuża blokadę, a historia nie jest warta przerwy w odtwarzaniu
    if rate_limited() {
        return None;
    }
    let data = player_request(video_id, &spec(Client::WebMusic), None, None, Some(auth))
        .await
        .ok()?;
    data.pointer("/playbackTracking/videostatsPlaybackUrl/baseUrl")?
        .as_str()
        .map(String::from)
}

fn loudness_map() -> &'static Mutex<HashMap<String, f64>> {
    static MAP: OnceLock<Mutex<HashMap<String, f64>>> = OnceLock::new();
    MAP.get_or_init(Default::default)
}

pub(crate) fn remember_loudness(video_id: &str, db: f64) {
    if !db.is_finite() {
        return;
    }
    let mut m = loudness_map().lock().unwrap_or_else(|p| p.into_inner());
    if m.len() >= 512 {
        m.clear();
    }
    m.insert(video_id.to_string(), db);
}

/// Głośność utworu względem poziomu odniesienia YouTube (-14 LUFS), z odpowiedzi odtwarzacza.
pub fn loudness_db(video_id: &str) -> Option<f64> {
    loudness_map()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(video_id)
        .copied()
}

async fn finish_url(
    c: &Candidate,
    player: Option<&crate::player_js::Player>,
    pot: Option<&str>,
) -> Option<String> {
    let mut url = c.url.clone();
    let n = query_param(&url, "n");
    if c.sig.is_some() || n.is_some() {
        let p = player?;
        let sig_in: Vec<String> = c.sig.iter().map(|(s, _)| s.clone()).collect();
        let n_in: Vec<String> = n.iter().cloned().collect();
        let solved = match crate::player_js::solve(&p.id, n_in, sig_in).await {
            Ok(s) => s,
            Err(e) => {
                crate::diag::warn(format!("[Zenith] js challenge failed: {e}"));
                return None;
            }
        };
        if let Some((s, sp)) = &c.sig {
            url = set_param(&url, sp, solved.sig.get(s)?);
        }
        if let Some(n) = &n {
            url = set_param(&url, "n", solved.n.get(n)?);
        }
    }
    if let Some(t) = pot {
        url = set_param(&url, "pot", t);
    }
    Some(url)
}

pub async fn client_once(
    video_id: &str,
    client: Client,
    visitor: Option<&str>,
    auth: Option<&Auth>,
) -> Option<DirectAudio> {
    let spec = spec(client);
    let auth = auth.filter(|_| spec.cookies);
    if rate_limited() || (auth.is_none() && bot_blocked()) {
        return None;
    }
    if !take_call(video_id, Instant::now()) {
        crate::diag::warn(format!("[Zenith] innertube budget used up for {video_id}"));
        return None;
    }
    let player = if spec.needs_js {
        Some(
            crate::player_js::current()
                .await
                .or_else(|| refund_call(video_id))?,
        )
    } else {
        None
    };
    let premium = auth.is_some_and(|a| crate::stream::premium_known(a) == Some(true));
    let account = auth.and_then(|a| a.data_sync_id.as_deref());
    let session = account.or(visitor).unwrap_or_default();
    let pot = if wants_token(client, auth.is_some(), premium) {
        let id = crate::potoken::owner(video_id, session);
        Some(
            crate::potoken::mint(id)
                .await
                .or_else(|| refund_call(video_id))?,
        )
    } else {
        None
    };
    let data = match player_request(
        video_id,
        &spec,
        visitor,
        player.as_ref().and_then(|p| p.sts),
        auth,
    )
    .await
    {
        Ok(d) => d,
        Err(true) => {
            note_cut(client);
            return None;
        }
        Err(false) => return refund_call(video_id),
    };
    let kind = data.pointer("/videoDetails/musicVideoType");
    if kind.is_some_and(|k| k == crate::innertube::UPLOADED_TYPE) && !is_upload(video_id) {
        note_upload(video_id);
        return Box::pin(client_once(video_id, client, visitor, auth)).await;
    }
    let ready_at = tokio::time::Instant::now() + preroll_wait(&data);
    let status = data
        .pointer("/playabilityStatus/status")
        .and_then(|v| v.as_str())
        .unwrap_or("?");
    // „not a bot” u gościa dotyczy adresu IP, nie klienta, więc pozostali goście dostaliby to samo
    if is_bot_check(&data) && auth.is_none() {
        mark_bot_blocked();
    }
    if failure_kind(&data) == "ratelimit" {
        mark_rate_limited(video_id);
    }
    if !playable(&data) {
        let why = data
            .pointer("/playabilityStatus/errorCode")
            .or_else(|| data.pointer("/playabilityStatus/reason"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        crate::diag::log(format!(
            "[Zenith] innertube {} {}: {} {}",
            spec.name, video_id, status, why
        ));
        note_kind(video_id, failure_kind(&data));
        if says_unavailable(&data) {
            note_unavailable(video_id, client);
        }
        return None;
    }
    crate::dubs::note(video_id, &data);
    if auth.is_none() && !spec.needs_js {
        note_manifest(video_id, &data, spec.user_agent);
    }
    // zwykły adres transmisji to jeden pięciosekundowy kawałek, więc gra ją tylko HLS
    if data.pointer("/videoDetails/isLive") == Some(&Value::Bool(true)) {
        crate::live::adopt(video_id, &data);
        return None;
    }
    let mut data = data;
    // także przy pełnej liście: zwykły adres miewa tylko film 360p, a czysty dźwięk idzie przez SABR
    crate::sabr::fill(&mut data, spec.client_id, auth.is_some());
    let mut list = candidates(&data);
    if list.is_empty() {
        crate::diag::log(format!(
            "[Zenith] innertube {} {} playable but no progressive audio",
            spec.name, video_id
        ));
        // same strumienie SABR mówią coś tylko o tym kliencie; „dead” zasłaniałby prawdziwy powód od innych
        note_kind(video_id, "sabr");
        return None;
    }
    // odmowa SABR dotyczy klienta, nie formatu, więc jedna próba wystarcza
    let mut sabr = 0;
    list.retain(|c| {
        let is = crate::sabr::is(&c.url);
        sabr += usize::from(is);
        !is || sabr == 1
    });
    // odmowa dotyczy zwykle wszystkich plików naraz, więc z HLS w zapasie nie warto próbować każdego
    let spare = !spec.needs_js && manifest(video_id).is_some();
    for c in list.iter().take(if spare { 1 } else { 3 }) {
        let Some(url) = finish_url(c, player.as_ref(), pot.as_deref()).await else {
            continue;
        };
        tokio::time::sleep_until(ready_at).await;
        let alive = match crate::sabr::is(&url) {
            true => crate::sabr::open(&url, spec.user_agent).await.is_some(),
            false => audio_reachable(video_id, client, &url, spec.user_agent).await,
        };
        if alive {
            crate::diag::log(format!(
                "[Zenith] innertube {} ok for {}",
                spec.name, video_id
            ));
            calls_done(video_id);
            return Some(DirectAudio {
                url,
                user_agent: spec.user_agent.to_string(),
            });
        }
        crate::diag::log(format!(
            "[Zenith] innertube {} url dead (403?) for {}",
            spec.name, video_id
        ));
    }
    // SABR sam zgłasza odmowę, bo tylko on wie, że poszło o token
    if pot.is_some() && !list.iter().any(|c| crate::sabr::is(&c.url)) {
        crate::potoken::refused(session);
    }
    // klient przeszedł bramkę, więc to nie wiek ani region i eskalacja z odświeżonym player JS ma sens
    note_kind(video_id, "dead");
    note_cut(client);
    None
}

pub async fn resolve_with(
    video_id: &str,
    clients: &[Client],
    auth: Option<&Auth>,
) -> Option<(DirectAudio, Client)> {
    let visitor = visitor_data().await;
    for c in clients {
        if let Some(got) = client_once(video_id, *c, visitor.as_deref(), auth).await {
            return Some((got, *c));
        }
        // film 18+, którego nie odda nawet osadzony odtwarzacz, każdemu innemu gościowi odmówi tak samo
        if auth.is_none() && *c == Client::WebEmbedded && failure_of(video_id) == Some("age") {
            break;
        }
    }
    None
}

pub async fn url_reachable(url: &str, user_agent: &str) -> bool {
    for wait in [0u64, 700, 1800] {
        // zerowy sen też oddaje wątek, a wolne połączenie z serwerem brał wtedy koniec pliku zamiast początku
        if wait > 0 {
            tokio::time::sleep(Duration::from_millis(wait)).await;
        }
        match probe(url, user_agent, "bytes=0-98303").await {
            Ok(res) => {
                crate::stream_head::keep(url, res);
                return true;
            }
            Err(true) => continue,
            Err(false) => return false,
        }
    }
    false
}

/// Znany adres daje dźwięk od razu dopiero z początkiem w pamięci, a po starcie programu nie ma nawet połączenia.
pub async fn fetch_head(url: &str, user_agent: &str) {
    if crate::stream_head::get(url).is_none() {
        url_reachable(url, user_agent).await;
    }
}

/// Czy adres zagra. Gość, który dostał już plik do końca, nie czeka na koniec następnego: sprawdza się w tle.
async fn audio_reachable(video_id: &str, client: Client, url: &str, ua: &'static str) -> bool {
    let guest = matches!(client, Client::Visionos | Client::VisionosOld) && tail_at(url).is_some();
    if !guest || cut().whole != Some(client) {
        let alive = stream_reachable(url, ua).await;
        if alive && guest {
            cut().whole = Some(client);
        }
        return alive;
    }
    if !url_reachable(url, ua).await {
        return false;
    }
    let (id, url) = (video_id.to_string(), url.to_string());
    crate::rt::spawn(async move {
        // zerwana sieć niczego nie mówi o gościu
        for _ in 0..2 {
            if probe_tail(&url, ua).await != Err(true) {
                return;
            }
        }
        crate::diag::log(format!("[Zenith] the end of {id} is refused"));
        note_cut(client);
        crate::stream::drop_url(&id, &url);
    });
    true
}

// oba zakresy naraz oszczędzają jedną podróż; ogon jeszcze raz, bo adres mógł ożyć dopiero w trakcie ponowień początku
async fn stream_reachable(url: &str, user_agent: &str) -> bool {
    let (head, tail) = tokio::join!(
        url_reachable(url, user_agent),
        tail_reachable(url, user_agent)
    );
    head && (tail || tail_reachable(url, user_agent).await)
}

/// Bajt w dalszej części pliku; krótki przychodzi cały już z początkiem.
fn tail_at(url: &str) -> Option<u64> {
    let len = query_param(url, "clen")?.parse::<u64>().ok()?;
    (len > 400_000).then_some(len * 6 / 10)
}

// googlevideo oddaje pierwszy zakres nawet przy złym tokenie PO, a 403 przychodzi dopiero w środku utworu
async fn probe_tail(url: &str, user_agent: &str) -> Result<(), bool> {
    let Some(at) = tail_at(url) else {
        return Ok(());
    };
    let range = format!("bytes={at}-{}", at + 98_303);
    probe(url, user_agent, &range).await.map(drop)
}

async fn tail_reachable(url: &str, user_agent: &str) -> bool {
    probe_tail(url, user_agent).await.is_ok()
}

// Err(true): 403, więc adres może jeszcze ożyć
async fn probe(url: &str, user_agent: &str, range: &str) -> Result<reqwest::Response, bool> {
    let r = crate::stream_proxy::preferred_client()
        .ok_or(false)?
        .get(url)
        .header(reqwest::header::USER_AGENT, user_agent)
        .header("Range", range)
        .header("Referer", "https://www.youtube.com/")
        .header("Origin", "https://www.youtube.com")
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|_| false)?;
    match r.status().as_u16() {
        200 | 206 => Ok(r),
        403 => {
            crate::pace::count(403);
            Err(true)
        }
        code => {
            crate::diag::log(format!("[Zenith] stream probe http {code}"));
            Err(false)
        }
    }
}

// teledysk ma własny, mały budżet, żeby nigdy nie zjadał wywołań, których potrzebuje dźwięk tego samego utworu
// trzy klienty i jeszcze jedno wywołanie na odnowienie adresu po 403
const VIDEO_CALLS_PER_VIDEO: u32 = 4;
const VIDEO_CLIENTS: [Client; 3] = [Client::Visionos, Client::TvSamsung, Client::WebEmbedded];

fn video_calls() -> &'static Calls {
    static C: OnceLock<Calls> = OnceLock::new();
    C.get_or_init(Default::default)
}

struct Pick<'a> {
    budget: String,
    /// Pod tym kluczem zostaje manifest HLS, gdy film ma obraz.
    picture: Option<String>,
    of: &'a (dyn Fn(&Value) -> Option<Vec<Candidate>> + Sync),
}

// Err(true): nieruchoma okładka, pusty budżet albo przerwa dla gości, więc kolejny klient nic nie zmieni
async fn guest_once(
    video_id: &str,
    client: Client,
    visitor: Option<&str>,
    pick: &Pick<'_>,
) -> Result<DirectAudio, bool> {
    let budget = pick.budget.as_str();
    if bot_blocked() {
        return Err(true);
    }
    if !take_from(video_calls(), VIDEO_CALLS_PER_VIDEO, budget, Instant::now()) {
        return Err(true);
    }
    let unasked = || {
        refund(video_calls(), budget);
        false
    };
    let spec = spec(client);
    let player = if spec.needs_js {
        Some(crate::player_js::current().await.ok_or_else(unasked)?)
    } else {
        None
    };
    let sts = player.as_ref().and_then(|p| p.sts);
    let data = player_request(video_id, &spec, visitor, sts, None)
        .await
        .map_err(|answered| if answered { false } else { unasked() })?;
    if is_bot_check(&data) {
        mark_bot_blocked();
    }
    // przerwa obowiązuje też audio, ale wpis „ratelimit” w mapie błędów audio pokazałby zły powód przy utworze
    if failure_kind(&data) == "ratelimit" {
        start_rate_cooldown(video_id);
    }
    if !playable(&data) {
        return Err(false);
    }
    let Some(found) = (pick.of)(&data) else {
        return Err(true);
    };
    if let Some(key) = pick.picture.as_ref().filter(|_| !spec.needs_js) {
        note_manifest(key, &data, spec.user_agent);
    }
    let ready_at = tokio::time::Instant::now() + preroll_wait(&data);
    for c in found.iter().take(2) {
        let Some(url) = finish_url(c, player.as_ref(), None).await else {
            continue;
        };
        tokio::time::sleep_until(ready_at).await;
        if stream_reachable(&url, spec.user_agent).await {
            crate::diag::log(format!("[Zenith] guest {} ok for {budget}", spec.name));
            return Ok(DirectAudio {
                url,
                user_agent: spec.user_agent.to_string(),
            });
        }
    }
    Err(false)
}

/// Sam obraz teledysku (bez dźwięku) od klientów-gości: bez tokenu PO, ciasteczek i ukrytego okna.
pub async fn fetch_video(
    video_id: &str,
    max_h: u32,
    avc: bool,
    moving: bool,
) -> Option<DirectAudio> {
    let pick = |d: &Value| {
        (!still_image_upload(d) && !(moving && barely_moves(d)))
            .then(|| video_candidates(d, max_h, avc))
    };
    let pick = Pick {
        // osobno dla jakości, żeby wejściu na pełny ekran nie zabrakło wywołań po zwykłym widoku
        budget: format!("{max_h}:{video_id}"),
        picture: Some(picture_key(video_id, moving)),
        of: &pick,
    };
    guest_fetch(video_id, &pick).await
}

/// Dźwięk AAC w MP4 dla telewizorów DLNA i AirPlay, które nie grają Opus w WebM; ta sama droga gości co obraz.
pub async fn fetch_aac(video_id: &str) -> Option<DirectAudio> {
    let aac = |d: &Value| Some(aac_candidates(d));
    let pick = Pick {
        budget: format!("aac:{video_id}"),
        picture: None,
        of: &aac,
    };
    guest_fetch(video_id, &pick).await
}

async fn guest_fetch(video_id: &str, pick: &Pick<'_>) -> Option<DirectAudio> {
    if bot_blocked() {
        return None;
    }
    let visitor = visitor_data().await;
    for c in VIDEO_CLIENTS {
        match guest_once(video_id, c, visitor.as_deref(), pick).await {
            Ok(got) => return Some(got),
            Err(true) => return None,
            // ten sam obraz jest w HLS od razu, a następni klienci to kilka sekund skryptu odtwarzacza
            Err(false) if pick.picture.as_ref().is_some_and(|k| manifest(k).is_some()) => {
                return None
            }
            Err(false) => {}
        }
    }
    None
}

pub async fn fetch_direct_audio(video_id: &str) -> Option<DirectAudio> {
    if bot_blocked() {
        crate::diag::log(format!(
            "[Zenith] innertube skipped for {} (bot check cooldown)",
            video_id
        ));
        return None;
    }
    let now = now_secs();
    let (first, second) = match cut().old_until > now {
        true => (Client::VisionosOld, Client::Visionos),
        false => (Client::Visionos, Client::VisionosOld),
    };
    let (got, was_cut) = ask(video_id, first).await;
    if got.is_some() || bot_blocked() {
        return got;
    }
    // odpowiedź bez zwykłych plików (sam SABR) też ma manifest, a nowy gość ani starsza wersja nic tu nie zmienią
    if crate::live::of_video(video_id).is_some() {
        return None;
    }
    if !was_cut {
        return hls_audio(video_id).await;
    }
    let usual = another_visitor(video_id, first, second, now);
    // Opus od nowego gościa brzmi trochę lepiej niż AAC z HLS, ale nie jest wart dłuższej ciszy
    let wait = Duration::from_millis(1500);
    let (got, _) = crate::stream::better_or_ready(usual, hls_audio(video_id), wait).await;
    got
}

async fn ask(video_id: &str, c: Client) -> (Option<DirectAudio>, bool) {
    let visitor = visitor_data().await;
    let before = cut().seen;
    let got = client_once(video_id, c, visitor.as_deref(), None).await;
    (got, cut().seen != before)
}

async fn another_visitor(
    video_id: &str,
    first: Client,
    second: Client,
    now: u64,
) -> Option<DirectAudio> {
    // ucięcie zależy od identyfikatora gościa, więc pechowy nie może służyć przez cały tydzień
    let renew = {
        let mut c = cut();
        let old = now.saturating_sub(c.visitor_at) > 600;
        if old {
            c.visitor_at = now;
        }
        old
    };
    if renew {
        crate::diag::log("[Zenith] cut stream, trying a new visitor id".to_string());
        forget_visitor();
        let (got, still) = ask(video_id, first).await;
        if got.is_some() || !still || bot_blocked() {
            return got;
        }
    }
    let (got, _) = ask(video_id, second).await;
    if got.is_some() {
        cut().old_until = if second == Client::VisionosOld {
            now + 1800
        } else {
            0
        };
    }
    got
}

fn lists_premium_audio(data: &Value) -> bool {
    data.pointer("/streamingData/adaptiveFormats")
        .and_then(Value::as_array)
        .is_some_and(|a| {
            a.iter()
                .any(|f| matches!(f.get("itag").and_then(Value::as_i64), Some(141 | 774)))
        })
}

pub(crate) fn wants_token(client: Client, signed: bool, premium: bool) -> bool {
    match client {
        // zalogowany web_embedded bez tokenu PO GVS daje adresy z 403 (yt-dlp #17989, #18051)
        Client::WebEmbedded => signed,
        // konto Premium dostaje dźwięk z WEB_REMIX bez tokenu (not_required_for_premium w yt-dlp)
        Client::WebMusic if premium => false,
        c => spec(c).needs_pot,
    }
}

// zwykły film albo podcast nie ma 141/774 także na Premium, więc „nie” rozstrzyga tylko utwór muzyczny
fn premium_verdict(data: &Value) -> Option<bool> {
    if !playable(data) {
        return None;
    }
    if lists_premium_audio(data) {
        return Some(true);
    }
    let kind = data
        .pointer("/videoDetails/musicVideoType")
        .and_then(Value::as_str);
    matches!(kind, Some("MUSIC_VIDEO_TYPE_ATV" | "MUSIC_VIDEO_TYPE_OMV")).then_some(false)
}

// formaty 141 i 774 pokazuje tylko zalogowany WEB_REMIX; sama lista formatów nie potrzebuje tokenu PO
pub async fn has_premium_audio(video_id: &str, auth: &Auth) -> Option<bool> {
    let spec = spec(Client::WebMusic);
    let sts = crate::player_js::current().await.and_then(|p| p.sts);
    let visitor = visitor_data().await;
    let data = player_request(video_id, &spec, visitor.as_deref(), sts, Some(auth))
        .await
        .ok()?;
    premium_verdict(&data)
}

#[cfg(test)]
mod tests {
    use super::{is_bot_check, is_progressive_url, parse_visitor_data, pick_audio_url};
    use crate::quality::Tier;

    #[test]
    fn a_guest_keeps_one_identity_for_a_week() {
        let week = super::VISITOR_KEPT_SECS;
        let kept = |now| super::kept_visitor("1000:Cgt:abc%3D", now);
        assert_eq!(kept(1000 + week - 1).as_deref(), Some("Cgt:abc%3D"));
        assert_eq!(kept(1000 + week), None);
        // zegar cofnięty przed zapis
        assert_eq!(kept(10), None);
        assert_eq!(super::kept_visitor("1000:", 1001), None);
    }

    #[test]
    fn premium_account_plays_without_a_token() {
        use super::{wants_token, Client};
        assert!(!wants_token(Client::WebMusic, true, true));
        assert!(wants_token(Client::WebMusic, true, false));
        assert!(wants_token(Client::WebEmbedded, true, true));
        assert!(!wants_token(Client::WebEmbedded, false, false));
        assert!(!wants_token(Client::Visionos, false, false));
    }

    #[tokio::test]
    async fn a_proven_guest_does_not_wait_for_the_end_of_a_file() {
        use super::{cut, Client::Visionos};
        use axum::http::{HeaderMap, Response};
        use std::sync::atomic::{AtomicU16, Ordering::SeqCst};
        use std::time::Duration;
        // kod odpowiedzi na dalszą część pliku; 0 to milczący serwer
        static END: AtomicU16 = AtomicU16::new(403);
        let app = axum::Router::new().fallback(|h: HeaderMap| async move {
            let start = h["range"].to_str().unwrap().starts_with("bytes=0-");
            while !start && END.load(SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            Response::builder()
                .status(if start { 206 } else { END.load(SeqCst) })
                .header("Content-Range", "bytes 0-5/1000000")
                .body(axum::body::Body::from("abcdef"))
                .unwrap()
        });
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/a?clen=1000000", l.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(l, app).await });
        let ask = || super::audio_reachable("aaaaaaaaaaa", Visionos, &url, "test");

        assert!(!ask().await, "nobody vouches for this guest yet");
        END.store(206, SeqCst);
        assert!(ask().await);
        assert_eq!(cut().whole, Some(Visionos));
        END.store(0, SeqCst);
        let quick = tokio::time::timeout(Duration::from_secs(5), ask()).await;
        assert_eq!(quick, Ok(true), "plays before the end answers");
        END.store(403, SeqCst);
        let lost = async {
            while cut().whole.is_some() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let lost = tokio::time::timeout(Duration::from_secs(5), lost).await;
        assert!(lost.is_ok(), "a refused end takes the trust away");
        assert!(!ask().await);
    }

    #[tokio::test]
    #[ignore = "talks to youtube"]
    async fn live_native_layer() {
        let ids = [
            "kJQP7kiw5Fk",
            "9bZkp7q19f0",
            "OPf0YbXqDm0",
            "fJ9rUzIMcZQ",
            "60ItHLz5WEA",
        ];
        let mut ok = 0;
        for id in ids {
            let t = std::time::Instant::now();
            let got = super::fetch_direct_audio(id).await;
            println!(
                "native {id}: {} in {} ms",
                got.is_some(),
                t.elapsed().as_millis()
            );
            ok += got.is_some() as usize;
        }
        assert!(ok >= 4, "native layer {ok}/5");
    }

    #[tokio::test]
    #[ignore = "talks to youtube"]
    async fn live_sabr_gives_the_whole_file() {
        use super::Client::WebEmbedded;
        let visitor = super::visitor_data().await;
        let got = super::client_once("dQw4w9WgXcQ", WebEmbedded, visitor.as_deref(), None).await;
        let got = got.unwrap();
        assert!(crate::sabr::is(&got.url));
        let clen: usize = super::query_param(&got.url, "clen")
            .unwrap()
            .parse()
            .unwrap();
        let read = async |range: Option<&str>| {
            let r = crate::sabr::respond("dQw4w9WgXcQ", &got.url, &got.user_agent, range).await;
            axum::body::to_bytes(r.unwrap().into_body(), 1 << 26)
                .await
                .unwrap()
        };
        let all = read(None).await;
        assert_eq!(all.len(), clen);
        // bez uruchomionego silnika wygrywa AAC w MP4
        assert!(all.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) || &all[4..8] == b"ftyp");
        for at in [clen / 2, 700, clen - 10] {
            let last = (at + 40_000).min(clen - 1);
            let part = read(Some(&format!("bytes={at}-{last}"))).await;
            assert!(part[..] == all[at..=last], "{at}");
        }
    }

    #[tokio::test]
    #[ignore = "talks to youtube"]
    async fn live_video_formats() {
        use super::{video_candidates, Client};
        let visitor = super::visitor_data().await;
        for id in ["kJQP7kiw5Fk", "-4SQVBZNdEc", "9bZkp7q19f0", "khnokW3Mw24"] {
            for c in [Client::Visionos, Client::TvSamsung, Client::WebEmbedded] {
                let spec = super::spec(c);
                let player = if spec.needs_js {
                    crate::player_js::current().await
                } else {
                    None
                };
                let sts = player.as_ref().and_then(|p| p.sts);
                let Ok(data) =
                    super::player_request(id, &spec, visitor.as_deref(), sts, None).await
                else {
                    println!("{id} {}: no response", spec.name);
                    continue;
                };
                let fmts = data
                    .pointer("/streamingData/adaptiveFormats")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let video: Vec<_> = fmts
                    .iter()
                    .filter(|f| f["mimeType"].as_str().unwrap_or("").starts_with("video/"))
                    .collect();
                let direct = video.iter().filter(|f| f.get("url").is_some()).count();
                let ciphered = video
                    .iter()
                    .filter(|f| f.get("signatureCipher").is_some())
                    .count();
                let picked = video_candidates(&data, 720, true);
                let mut reach = "-".to_string();
                if let Some(cand) = picked.first() {
                    reach = match super::finish_url(cand, player.as_ref(), None).await {
                        Some(u) => {
                            let itag = super::query_param(&u, "itag").unwrap_or_default();
                            let head = super::probe(&u, spec.user_agent, "bytes=0-98303")
                                .await
                                .is_ok();
                            let tail = super::tail_reachable(&u, spec.user_agent).await;
                            format!("itag {itag} head {head} tail {tail}")
                        }
                        None => "finish_url failed".into(),
                    };
                }
                println!(
                    "{id} {}: status {} still {} video {} direct {direct} cipher {ciphered} sabr {} picked {} -> {reach}",
                    spec.name,
                    data.pointer("/playabilityStatus/status").and_then(|v| v.as_str()).unwrap_or("?"),
                    super::still_image_upload(&data),
                    video.len(),
                    data.pointer("/streamingData/serverAbrStreamingUrl").is_some(),
                    picked.len(),
                );
            }
            let got = super::fetch_video(id, 720, true, false)
                .await
                .map(|d| d.url);
            println!(
                "{id} fetch_video: {:?}",
                got.and_then(|u| super::query_param(&u, "itag"))
            );
        }
    }

    #[test]
    fn native_layer_needs_no_js_and_no_po_token() {
        let c = super::spec(super::Client::Visionos);
        assert_eq!(c.name, "VISIONOS");
        assert_eq!(c.client_id, 101);
        assert!(!c.needs_js && !c.needs_pot && !c.cookies);
    }

    #[test]
    fn web_clients_need_po_tokens_and_tv_does_not() {
        use super::{spec, Client};
        for c in [
            Client::Web,
            Client::Mweb,
            Client::WebMusic,
            Client::WebCreator,
        ] {
            assert!(spec(c).needs_pot, "{c:?}");
        }
        for c in [Client::TvSamsung, Client::WebEmbedded] {
            assert!(!spec(c).needs_pot && spec(c).needs_js, "{c:?}");
        }
        assert_eq!(spec(Client::WebMusic).host, "music.youtube.com");
    }

    #[test]
    fn body_carries_sts_and_embed_context() {
        use super::{request_body, spec, Client};
        let b = request_body(
            "dQw4w9WgXcQ",
            &spec(Client::WebEmbedded),
            Some("vd"),
            Some(20767),
        );
        assert_eq!(
            b.pointer("/playbackContext/contentPlaybackContext/signatureTimestamp"),
            Some(&json!(20767))
        );
        assert_eq!(
            b.pointer("/context/thirdParty/embedUrl"),
            Some(&json!("https://www.reddit.com/"))
        );
        assert_eq!(b.pointer("/context/client/visitorData"), Some(&json!("vd")));
        let v = request_body("dQw4w9WgXcQ", &spec(Client::Visionos), None, None);
        assert!(v
            .pointer("/playbackContext/contentPlaybackContext/signatureTimestamp")
            .is_none());
        assert_eq!(
            v.pointer("/context/client/deviceMake"),
            Some(&json!("Apple"))
        );
    }

    #[test]
    fn reads_embed_tokens_from_the_page() {
        let html = r#"x "embeddedPlayerEncryptedContext":"AAu-1_x","ancestorOriginsSupported":false "encryptedHostFlags":"AAuF" "a":"""#;
        assert_eq!(
            super::json_str_field(html, "embeddedPlayerEncryptedContext").as_deref(),
            Some("AAu-1_x")
        );
        assert_eq!(
            super::json_str_field(html, "encryptedHostFlags").as_deref(),
            Some("AAuF")
        );
        assert_eq!(super::json_str_field(html, "a"), None);
        assert_eq!(super::json_str_field(html, "nope"), None);
    }

    #[test]
    fn cipher_and_query_helpers() {
        let (u, s, sp) = super::parse_cipher("s=AB%3DC&sp=sig&url=https%3A%2F%2Fr1.googlevideo.com%2Fvideoplayback%3Fn%3Dxyz%26itag%3D251").unwrap();
        assert_eq!(s, "AB=C");
        assert_eq!(sp, "sig");
        assert_eq!(super::query_param(&u, "n").as_deref(), Some("xyz"));
        let u2 = super::set_param(&u, "n", "solved");
        assert_eq!(super::query_param(&u2, "n").as_deref(), Some("solved"));
        assert_eq!(super::query_param(&u2, "itag").as_deref(), Some("251"));
        let u3 = super::set_param(&u2, "sig", "a/b+c=");
        assert_eq!(super::query_param(&u3, "sig").as_deref(), Some("a/b+c="));
        assert!(super::parse_cipher("url=https%3A%2F%2Fx").is_none());
    }

    #[test]
    fn signed_in_needs_a_sapisid_cookie() {
        assert!(super::Auth::from_cookie_header("SAPISID=a; SID=b").is_some());
        assert!(super::Auth::from_cookie_header("__Secure-3PAPISID=a").is_some());
        assert!(super::Auth::from_cookie_header("NID=1").is_none());
        assert!(super::Auth::from_cookie_header("").is_none());
    }

    #[test]
    fn ciphered_formats_are_still_candidates() {
        let data = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "signatureCipher": "s=QQ&sp=sig&url=https%3A%2F%2Fr1.googlevideo.com%2Fvideoplayback%3Fitag%3D251" },
                    { "itag": 18, "mimeType": "video/mp4; codecs=\"avc1, mp4a.40.2\"", "url": "https://r1.googlevideo.com/videoplayback?itag=18" }
                ]
            }
        });
        let c = super::candidates(&data);
        assert_eq!(c.len(), 2);
        assert!(c[0].sig.is_some(), "audio-only first even with a cipher");
        assert!(c[1].url.contains("itag=18"));
    }

    #[test]
    fn parses_visitor_data() {
        let body = r#")]}'
[[null,null,[[[null,null,null,null,null,null,null,null,null,null,null,null,null,"CgtBQkNERUZHSElKSyiAgICA"]]]]]"#;
        assert_eq!(
            parse_visitor_data(body).as_deref(),
            Some("CgtBQkNERUZHSElKSyiAgICA")
        );
        assert_eq!(parse_visitor_data("garbage"), None);
    }

    #[test]
    fn detects_bot_check() {
        let d = json!({"playabilityStatus": {"status": "LOGIN_REQUIRED", "reason": "Sign in to confirm you are not a bot"}});
        assert!(is_bot_check(&d));
        let d = json!({"playabilityStatus": {"status": "LOGIN_REQUIRED", "reason": "This video is private"}});
        assert!(!is_bot_check(&d));
        let d = json!({"playabilityStatus": {"status": "LOGIN_REQUIRED", "reason": "Sign in to confirm your age"}});
        assert!(
            !is_bot_check(&d),
            "age gate must not start the bot cooldown"
        );
        let d = json!({"playabilityStatus": {"status": "LOGIN_REQUIRED", "reason": "Sign in to confirm you’re not a bot"}});
        assert!(is_bot_check(&d));
    }

    #[test]
    fn classifies_why_a_video_does_not_play() {
        use super::{failure_kind, is_age_gated};
        let ps = |status: &str, reason: &str| json!({"playabilityStatus": {"status": status, "reason": reason}});
        for d in [
            ps("LOGIN_REQUIRED", "Sign in to confirm your age"),
            ps("UNPLAYABLE", "Sorry, this content is age-restricted"),
            ps(
                "LOGIN_REQUIRED",
                "This video may be inappropriate for some users.",
            ),
            ps("AGE_VERIFICATION_REQUIRED", ""),
            json!({"playabilityStatus": {"status": "OK", "desktopLegacyAgeGateReason": 1}}),
        ] {
            assert!(is_age_gated(&d), "{d}");
            assert_eq!(failure_kind(&d), "age");
        }
        assert!(!is_age_gated(&ps("OK", "")));
        assert_eq!(
            failure_kind(&ps("LOGIN_REQUIRED", "Sign in to confirm you’re not a bot")),
            "bot"
        );
        assert_eq!(
            failure_kind(&ps(
                "UNPLAYABLE",
                "The uploader has not made this video available in your country"
            )),
            "region"
        );
        assert_eq!(
            failure_kind(&ps("ERROR", "This video is unavailable")),
            "gone"
        );
        assert_eq!(
            failure_kind(&ps("LOGIN_REQUIRED", "This video is private")),
            "gone"
        );
        assert_eq!(
            failure_kind(&ps("UNPLAYABLE", "This video is not available")),
            "blocked"
        );
        assert_eq!(
            failure_kind(&ps(
                "ERROR",
                "This content isn't available, try again later."
            )),
            "ratelimit"
        );
    }

    #[test]
    fn each_video_gets_a_bounded_number_of_player_calls() {
        use super::{calls_done, refund_call, take_call, CALLS_PER_VIDEO, CALLS_WINDOW};
        let t0 = std::time::Instant::now();
        let id = "budget00001";
        calls_done(id);
        for _ in 0..CALLS_PER_VIDEO {
            assert!(take_call(id, t0));
        }
        assert!(!take_call(id, t0), "13th call must be refused");
        assert!(refund_call::<()>(id).is_none());
        assert!(
            take_call(id, t0),
            "a call YouTube never answered comes back"
        );
        assert!(!take_call(id, t0));
        assert!(
            take_call("budget00002", t0),
            "other videos keep their own budget"
        );
        assert!(
            take_call(id, t0 + CALLS_WINDOW),
            "budget comes back after the window"
        );
        calls_done(id);
        calls_done("budget00002");
    }

    #[test]
    fn a_song_every_guest_client_calls_unavailable_is_blocked_here() {
        use super::{
            failure_of, forget_failure, note_kind, note_unavailable, says_unavailable, Client,
        };
        let reply = |reason: &str| json!({ "playabilityStatus": { "status": "UNPLAYABLE", "reason": reason } });
        assert!(says_unavailable(&reply("Video unavailable")));
        assert!(says_unavailable(&reply("This video is not available")));
        assert!(!says_unavailable(&reply(
            "This video is only available to Music Premium members"
        )));
        let id = "unavail0001";
        note_kind(id, "blocked");
        note_unavailable(id, Client::Visionos);
        note_unavailable(id, Client::WebEmbedded);
        assert_eq!(failure_of(id), Some("blocked"));
        note_unavailable(id, Client::TvSamsung);
        assert_eq!(failure_of(id), Some("region"));
        forget_failure(id);
        note_unavailable(id, Client::TvSamsung);
        assert_eq!(failure_of(id), None);
    }

    #[test]
    fn the_surest_reason_wins_per_video() {
        use super::{failure_of, forget_failure, note_kind};
        let id = "kindtest001";
        forget_failure(id);
        note_kind(id, "gone");
        note_kind(id, "blocked");
        note_kind(id, "age");
        note_kind(id, "bot");
        assert_eq!(failure_of(id), Some("age"));
        note_kind(id, "dead");
        assert_eq!(failure_of(id), Some("dead"));
        note_kind(id, "sabr");
        assert_eq!(failure_of(id), Some("dead"));
        note_kind(id, "ratelimit");
        assert_eq!(
            failure_of(id),
            Some("ratelimit"),
            "a limit stops everything"
        );
        assert_eq!(failure_of("kindtest002"), None);
        forget_failure(id);
        assert_eq!(failure_of(id), None);
    }

    #[test]
    fn waits_for_the_preroll_ad_only_before_content() {
        use std::time::Duration;
        let ad = |kind: &str, skip: Option<u64>| {
            let mut r = json!({"playerVars": "length_seconds=15&x=1"});
            if let Some(s) = skip {
                r["skipOffsetMilliseconds"] = json!(s);
            }
            json!({"adPlacementRenderer": {"config": {"adPlacementConfig": {"kind": kind}},
                "renderer": {"instreamVideoAdRenderer": r}}})
        };
        let d = json!({"adPlacements": [ad("AD_PLACEMENT_KIND_START", Some(6000)), ad("AD_PLACEMENT_KIND_END", None)]});
        assert_eq!(super::preroll_wait(&d), Duration::from_millis(6000));
        let d = json!({"adPlacements": [ad("AD_PLACEMENT_KIND_START", None)]});
        assert_eq!(super::preroll_wait(&d), Duration::from_secs(15));
        let slot = json!({"adSlots": [{"adSlotRenderer": {"adSlotMetadata": {"triggerEvent": "SLOT_TRIGGER_EVENT_BEFORE_CONTENT"},
            "fulfillmentContent": {"x": [{"instreamVideoAdRenderer": {"skipOffsetMilliseconds": 5000}}, {"instreamVideoAdRenderer": {"skipOffsetMilliseconds": 20000}}]}}}]});
        assert_eq!(
            super::preroll_wait(&slot),
            Duration::from_secs(15),
            "capped"
        );
        assert_eq!(super::preroll_wait(&json!({})), Duration::ZERO);
    }

    #[test]
    fn drm_formats_are_never_candidates() {
        let data = json!({"streamingData": {"adaptiveFormats": [
            { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "url": "https://g.example/drm", "drmFamilies": ["WIDEVINE"] },
            { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "https://g.example/m4a" }
        ]}});
        let c = super::candidates(&data);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].url, "https://g.example/m4a");
    }

    #[tokio::test]
    async fn a_lower_quality_asks_for_a_smaller_stream() {
        let fmt = |itag: u32, mime: &str| json!({ "itag": itag, "mimeType": mime, "url": format!("https://g.example/{itag}") });
        let opus = "audio/webm; codecs=\"opus\"";
        let data = json!({"streamingData": {"adaptiveFormats": [
            fmt(774, opus), fmt(251, opus), fmt(250, opus), fmt(249, opus),
            fmt(140, "audio/mp4; codecs=\"mp4a.40.2\""),
        ]}});
        let first = |tier| {
            let data = data.clone();
            crate::quality::with_tier(tier, async move {
                let all = super::candidates(&data);
                assert_eq!(all.len(), 5, "reszta zostaje na zapas");
                all[0].url.rsplit('/').next().unwrap().to_string()
            })
        };
        assert_eq!(first(Tier::High).await, "774");
        assert_eq!(first(Tier::Low).await, "249");
        let normal = first(Tier::Normal).await;
        assert!(matches!(normal.as_str(), "251" | "140"), "{normal}");
    }

    #[test]
    fn the_best_sounding_file_goes_first_and_squashed_ones_wait() {
        let mut itags = [139, 249, 250, 140, 251, 141, 774];
        itags.sort_by_key(|i| std::cmp::Reverse(super::best_score(&json!({}), *i, true)));
        assert_eq!(itags, [774, 141, 251, 140, 250, 249, 139]);
        let fmt = |name: &str, itag: u32, drc: bool| json!({ "itag": itag, "mimeType": "audio/webm", "isDrc": drc, "url": format!("https://g.example/{name}") });
        let data = json!({"streamingData": {"adaptiveFormats": [
            fmt("251-drc", 251, true), fmt("140-drc", 140, true), fmt("140", 140, false), fmt("251", 251, false),
        ]}});
        let urls: Vec<_> = super::candidates(&data)
            .into_iter()
            .map(|c| c.url)
            .collect();
        assert!(urls[..2].iter().all(|u| !u.ends_with("drc")), "{urls:?}");
        assert_eq!(
            urls.len(),
            4,
            "gdy zostanie tylko ściśnięta, i tak ma zagrać"
        );
    }

    #[test]
    fn premium_opus_beats_free_formats() {
        let data = json!({"streamingData": {"adaptiveFormats": [
            { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "url": "https://g.example/251" },
            { "itag": 774, "mimeType": "audio/webm; codecs=\"opus\"", "url": "https://g.example/774" },
            { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "https://g.example/140" }
        ]}});
        assert_eq!(super::candidates(&data)[0].url, "https://g.example/774");
        assert!(super::lists_premium_audio(&data));
        let free =
            json!({"streamingData": {"adaptiveFormats": [{ "itag": 251 }, { "itag": 140 }]}});
        assert!(!super::lists_premium_audio(&free));
        let ok = json!({"playabilityStatus": {"status": "OK"}});
        let with = |kind: &str, itags: serde_json::Value| {
            let mut d = ok.clone();
            d["videoDetails"] = json!({ "musicVideoType": kind });
            d["streamingData"] = json!({ "adaptiveFormats": itags });
            d
        };
        let free_itags = json!([{ "itag": 251 }]);
        assert_eq!(
            super::premium_verdict(&with("MUSIC_VIDEO_TYPE_ATV", json!([{ "itag": 774 }]))),
            Some(true)
        );
        assert_eq!(
            super::premium_verdict(&with("MUSIC_VIDEO_TYPE_ATV", free_itags.clone())),
            Some(false)
        );
        assert_eq!(
            super::premium_verdict(&with("MUSIC_VIDEO_TYPE_UGC", free_itags.clone())),
            None
        );
        assert_eq!(
            super::premium_verdict(&with("MUSIC_VIDEO_TYPE_PODCAST_EPISODE", free_itags)),
            None
        );
    }

    fn video_fixture() -> serde_json::Value {
        let v = |itag: u32, codec: &str, h: u32, fps: u32, extra: serde_json::Value| {
            let mime = if codec.starts_with("avc1") {
                "video/mp4"
            } else {
                "video/webm"
            };
            let mut f = json!({
                "itag": itag, "mimeType": format!("{mime}; codecs=\"{codec}\""),
                "height": h, "width": h * 16 / 9, "fps": fps, "bitrate": itag * 1000,
                "url": format!("https://r1.googlevideo.com/videoplayback?itag={itag}"),
            });
            for (k, x) in extra.as_object().cloned().unwrap_or_default() {
                f[k] = x;
            }
            f
        };
        let none = json!({});
        json!({"streamingData": {
            "formats": [{ "itag": 18, "mimeType": "video/mp4; codecs=\"avc1.42001E, mp4a.40.2\"", "height": 360, "url": "https://r1.googlevideo.com/videoplayback?itag=18" }],
            "adaptiveFormats": [
                v(137, "avc1.640028", 1080, 30, none.clone()),
                v(298, "avc1.4d4020", 720, 60, none.clone()),
                v(136, "avc1.4d401f", 720, 30, none.clone()),
                v(135, "avc1.4d401e", 480, 30, none.clone()),
                v(247, "vp9", 720, 30, none.clone()),
                v(302, "vp9", 720, 60, none.clone()),
                v(244, "vp9", 480, 30, none.clone()),
                v(271, "vp9", 1440, 30, none.clone()),
                v(400, "av01.0.12M.08", 1440, 30, none.clone()),
                v(398, "av01.0.05M.08", 720, 30, none.clone()),
                v(400, "vp9", 720, 30, json!({ "drmFamilies": ["WIDEVINE"] })),
                v(401, "vp9", 720, 30, json!({ "type": "FORMAT_STREAM_TYPE_OTF" })),
                v(402, "vp9", 720, 30, json!({ "url": "https://manifest.googlevideo.com/api/manifest/hls_playlist/x.m3u8" })),
                v(403, "vp9", 720, 30, json!({ "url": "https://r1.googlevideo.com/sabr/x" })),
                { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 1, "url": "https://r1.googlevideo.com/videoplayback?itag=251" }
            ]
        }})
    }

    #[test]
    fn video_picker_prefers_avc1_up_to_max_height() {
        let itags = |max_h, avc| -> Vec<String> {
            super::video_candidates(&video_fixture(), max_h, avc)
                .iter()
                .map(|c| super::query_param(&c.url, "itag").unwrap_or_default())
                .collect()
        };
        assert_eq!(
            itags(720, true),
            ["136", "298", "135", "18", "247", "302", "244"],
            "avc1 first, 30 fps beats 60 fps, nothing above 720"
        );
        assert_eq!(itags(720, false), ["247", "302", "244"], "vp9 only");
        assert_eq!(itags(480, true), ["135", "18", "244"]);
        assert_eq!(
            itags(360, true),
            ["18"],
            "muxed MP4 wins at the same height"
        );
        assert_eq!(itags(1080, true)[0], "137");
        assert_eq!(itags(1440, true)[..2], ["271", "137"]);
        assert_eq!(itags(1440, false)[0], "271");
        assert!(itags(144, true).is_empty());
    }

    #[test]
    fn video_picker_keeps_the_cipher() {
        let data = json!({"streamingData": {"adaptiveFormats": [
            { "itag": 136, "mimeType": "video/mp4; codecs=\"avc1.4d401f\"", "height": 720, "fps": 25,
              "signatureCipher": "s=QQ&sp=sig&url=https%3A%2F%2Fr1.googlevideo.com%2Fvideoplayback%3Fitag%3D136" },
            { "itag": 247, "mimeType": "video/webm; codecs=\"vp9\"", "height": 720, "signatureCipher": "url=https%3A%2F%2Fx" }
        ]}});
        let c = super::video_candidates(&data, 720, true);
        assert_eq!(c.len(), 1, "a cipher without s is dropped");
        assert_eq!(c[0].sig, Some(("QQ".into(), "sig".into())));
    }

    #[test]
    fn still_image_uploads_get_no_video() {
        let t = |d: serde_json::Value| super::still_image_upload(&d);
        assert!(t(
            json!({"videoDetails": {"musicVideoType": "MUSIC_VIDEO_TYPE_ATV"}})
        ));
        assert!(t(json!({"videoDetails": {"author": "Daft Punk - Topic"}})));
        assert!(!t(
            json!({"videoDetails": {"musicVideoType": "MUSIC_VIDEO_TYPE_OMV", "author": "officialpsy"}})
        ));
        assert!(!t(json!({"videoDetails": {"author": "Topic Talks"}})));
        assert!(!t(json!({})));
    }

    #[test]
    fn a_photo_upload_is_told_from_a_video_by_its_bitrate() {
        let t = |itag: u32, rate: u32| {
            super::barely_moves(&json!({"streamingData": {"adaptiveFormats": [
                { "itag": 137, "averageBitrate": 90_000 },
                { "itag": itag, "averageBitrate": rate }
            ]}}))
        };
        assert!(t(134, 78_000));
        assert!(!t(134, 151_000));
        assert!(!t(243, 20_000), "only the measured format decides");
        assert!(!super::barely_moves(&json!({})));
    }

    #[test]
    fn video_budget_is_separate_from_audio() {
        let now = std::time::Instant::now();
        let id = "vbudget0001";
        for _ in 0..super::VIDEO_CALLS_PER_VIDEO {
            assert!(super::take_from(
                super::video_calls(),
                super::VIDEO_CALLS_PER_VIDEO,
                id,
                now
            ));
        }
        assert!(!super::take_from(
            super::video_calls(),
            super::VIDEO_CALLS_PER_VIDEO,
            id,
            now
        ));
        // zapytanie bez odpowiedzi (np. brak sieci) wraca do budżetu
        super::refund(super::video_calls(), id);
        assert_eq!(
            super::video_calls().lock().unwrap()[id].0,
            super::VIDEO_CALLS_PER_VIDEO - 1
        );
        assert!(super::take_call(id, now), "audio budget untouched");
        super::calls_done(id);
    }
    use serde_json::json;

    #[test]
    fn rejects_hls() {
        assert!(!is_progressive_url(
            "https://manifest.googlevideo.com/api/manifest/hls_playlist/foo.m3u8"
        ));
        assert!(is_progressive_url(
            "https://rr1---sn-abc.googlevideo.com/videoplayback?id=x"
        ));
    }

    #[test]
    fn prefers_m4a() {
        let data = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "url": "https://g.example/opus" },
                    { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "https://g.example/m4a" }
                ]
            }
        });
        let picked = pick_audio_url(&data).as_deref().map(str::to_string);
        if crate::native_audio::available() {
            assert_eq!(picked.as_deref(), Some("https://g.example/opus"));
        } else {
            assert_eq!(picked.as_deref(), Some("https://g.example/m4a"));
        }
    }

    #[test]
    fn skips_muxed_when_opus_exists() {
        let data = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "url": "https://g.example/opus" }
                ],
                "formats": [
                    { "itag": 18, "mimeType": "video/mp4; codecs=\"avc1.42001E, mp4a.40.2\"", "url": "https://g.example/mux" }
                ]
            }
        });
        assert_eq!(
            pick_audio_url(&data).as_deref(),
            Some("https://g.example/opus")
        );
    }

    #[test]
    fn a_dubbed_video_plays_its_original_audio_track() {
        let track = |lang: &str, default: bool| json!({ "displayName": lang, "id": lang, "audioIsDefault": default });
        let data = json!({
            "streamingData": {
                "adaptiveFormats": [
                    { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "url": "https://g.example/de", "audioTrack": track("de", false) },
                    { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "https://g.example/de-aac", "audioTrack": track("de", false) },
                    { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "url": "https://g.example/en", "audioTrack": track("en", true) },
                    { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "url": "https://g.example/en-aac", "audioTrack": track("en", true) }
                ]
            }
        });
        let urls: Vec<_> = crate::player::candidates(&data)
            .into_iter()
            .map(|c| c.url)
            .collect();
        assert!(urls[..2].iter().all(|u| u.contains("/en")), "{urls:?}");
        assert_eq!(urls.len(), 4, "dubbing zostaje jako ostatnia deska ratunku");
    }
}

#[cfg(test)]
mod live_tests {
    #[tokio::test]
    #[ignore]
    async fn innertube_timing() {
        for id in [
            "dQw4w9WgXcQ",
            "kJQP7kiw5Fk",
            "9bZkp7q19f0",
            "OPf0YbXqDm0",
            "fJ9rUzIMcZQ",
        ] {
            let t = std::time::Instant::now();
            let got = super::fetch_direct_audio(id).await;
            println!(
                "innertube {id}: {:.2}s ok={}",
                t.elapsed().as_secs_f64(),
                got.is_some()
            );
        }
    }
}

#[cfg(test)]
mod chain_live {
    async fn plays(a: &super::DirectAudio) -> bool {
        let Some(http) = super::client(&a.user_agent, 15, false) else {
            return false;
        };
        let part = http.get(&a.url).header("Range", "bytes=0-65535").send();
        match part.await {
            Ok(r) if r.status().is_success() => r.bytes().await.is_ok_and(|b| b.len() > 60_000),
            _ => false,
        }
    }

    // gość bez tokenu PO, czyli to, co dostaje świeżo zainstalowana aplikacja
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "talks to youtube"]
    async fn daily_playback() {
        crate::player_js::init(std::env::temp_dir().join("zenith-daily-player"));
        let ids = ["kJQP7kiw5Fk", "9bZkp7q19f0", "OPf0YbXqDm0", "fJ9rUzIMcZQ"];
        let (mut direct, mut scripted) = (0, 0);
        for id in ids {
            if let Some(a) = super::fetch_direct_audio(id).await {
                direct += plays(&a).await as usize;
            }
            if let Some((a, _)) = super::resolve_with(id, crate::resolve_plan::GUEST_JS, None).await
            {
                scripted += plays(&a).await as usize;
            }
        }
        let n = ids.len();
        println!("playback: direct {direct}/{n}, player script {scripted}/{n}");
        if scripted == 0 {
            println!("::warning::no stream from the clients that need the player script");
        }
        // YouTube odmawia adresom centrów danych; to nic nie mówi o aplikacji na zwykłym łączu
        let verdict = match direct {
            3.. => "works",
            _ if super::bot_blocked() => "blocked",
            _ => panic!("direct {direct}/{n}"),
        };
        if let Ok(out) = std::env::var("GITHUB_OUTPUT") {
            use std::io::Write;
            let mut f = std::fs::File::options().append(true).open(out).unwrap();
            writeln!(f, "playback={verdict}").unwrap();
        }
        println!("verdict: {verdict}");
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "talks to youtube"]
    async fn every_layer_on_real_tracks() {
        crate::player_js::init(std::env::temp_dir().join("zenith-live-player"));
        let ids = [
            "kJQP7kiw5Fk",
            "9bZkp7q19f0",
            "OPf0YbXqDm0",
            "fJ9rUzIMcZQ",
            "60ItHLz5WEA",
            "JGwWNGJdvx8",
            "hT_nvWreIhg",
            "YQHsXMglC9A",
            "RgKAFK5djSk",
            "CevxZvSJLk8",
        ];
        let mut hits = std::collections::HashMap::new();
        for id in ids {
            for c in [
                super::Client::Visionos,
                super::Client::WebEmbedded,
                super::Client::TvSamsung,
            ] {
                let t = std::time::Instant::now();
                let got = super::resolve_with(id, &[c], None).await;
                let itag = got
                    .as_ref()
                    .and_then(|(g, _)| super::query_param(&g.url, "itag"));
                println!(
                    "{id} {c:?}: {:?} itag={itag:?} {} ms",
                    got.is_some(),
                    t.elapsed().as_millis()
                );
                if got.is_some() {
                    *hits.entry(format!("{c:?}")).or_insert(0) += 1;
                }
            }
        }
        println!("{hits:?}");
    }

    // lista filmów z ZENITH_IDS, bo korpus testowy zmienia się z każdą zmianą po stronie YouTube
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "talks to youtube"]
    async fn guest_corpus() {
        crate::player_js::init(std::env::temp_dir().join("zenith-live-player"));
        let ids = std::env::var("ZENITH_IDS").unwrap_or_default();
        let only = std::env::var("ZENITH_CLIENT")
            .ok()
            .and_then(|s| crate::resolve_plan::by_name(&s));
        let (mut ok, mut n, all) = (0, 0, std::time::Instant::now());
        for id in ids.split(',').filter(|s| s.len() == 11) {
            let t = std::time::Instant::now();
            let mut how = "none".to_string();
            if let Some(c) = only {
                if let Some((g, _)) = super::resolve_with(id, &[c], None).await {
                    how = format!("{c:?} itag={:?}", super::query_param(&g.url, "itag"));
                }
            } else if let Some(g) = super::fetch_direct_audio(id).await {
                how = format!("visionos itag={:?}", super::query_param(&g.url, "itag"));
            } else if let Some((g, c)) =
                super::resolve_with(id, crate::resolve_plan::GUEST_JS, None).await
            {
                how = format!("{c:?} itag={:?}", super::query_param(&g.url, "itag"));
            }
            n += 1;
            ok += (how != "none") as usize;
            println!(
                "{id} {how} {} ms bot_cooldown={}",
                t.elapsed().as_millis(),
                super::bot_blocked()
            );
        }
        println!("guest ok {ok}/{n} in {} s", all.elapsed().as_secs());
    }
}
