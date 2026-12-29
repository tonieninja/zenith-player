use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

use crate::now_secs;
use crate::player::{self, Auth, Client, DirectAudio};
use crate::quality::{self, Tier};
use crate::resolve_plan::{self, Step};
use crate::stream_proxy;
use crate::ytm_api;

type CacheMap = HashMap<String, (String, String, u64, Tier)>;
type StreamCache = Mutex<CacheMap>;

static STREAM_CACHE: OnceLock<StreamCache> = OnceLock::new();

fn cache_file() -> Option<std::path::PathBuf> {
    Some(crate::host::local_data_dir().ok()?.join("stream-urls.json"))
}

// adresy żyją kilka godzin, więc po restarcie aplikacji pierwszy utwór gra bez ponownego rozwiązywania
fn get_cache() -> &'static StreamCache {
    STREAM_CACHE.get_or_init(|| {
        let now = now_secs();
        let mut map: CacheMap = cache_file()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        map.retain(|_, (url, _, ts, _)| cache_fresh(url, *ts, now));
        Mutex::new(map)
    })
}

// wołane pod blokadą cache, więc numer zapisu rośnie w kolejności zmian; starszy stan nie nadpisze nowszego
fn save_cache(map: &CacheMap) {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    static WRITTEN: Mutex<u64> = Mutex::new(0);
    let (Some(p), Ok(body)) = (cache_file(), serde_json::to_vec(map)) else {
        return;
    };
    let n = SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    // wolny dysk albo antywirus nie może trzymać blokady, na którą czeka każde rozwiązywanie adresu
    crate::rt::spawn_blocking(move || {
        let Ok(mut last) = WRITTEN.lock() else { return };
        if n > *last {
            *last = n;
            let _ = std::fs::write(p, body);
        }
    });
}

fn url_expiry(url: &str) -> Option<u64> {
    if crate::hls::is(url) {
        return crate::hls::param(url, "expire")?.parse().ok();
    }
    let q = url.split_once('?')?.1;
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == "expire").then(|| v.parse::<u64>().ok()).flatten()
    })
}

fn cache_fresh(url: &str, fetched_at: u64, now: u64) -> bool {
    match url_expiry(url) {
        Some(exp) => now + 600 < exp && now.saturating_sub(fetched_at) < 3 * 3600,
        None => now.saturating_sub(fetched_at) < 240,
    }
}

/// Zwykły plik zapamiętany kontu Premium, zanim było wiadomo o Premium, w przerwie albo po spóźnionej odpowiedzi.
/// Krótki termin starcza na utwór wczytany z wyprzedzeniem, a następne granie pyta o 256 kb/s od nowa.
fn second_best(url: &str, tier: Tier, premium: bool, fetched_at: u64, now: u64) -> bool {
    premium && tier == Tier::High && !premium_file(url) && now.saturating_sub(fetched_at) >= 600
}

fn premium_file(url: &str) -> bool {
    matches!(
        player::query_param(url, "itag").as_deref(),
        Some("141" | "774")
    )
}

pub(crate) fn validate_video_id(video_id: &str) -> Result<(), String> {
    if video_id.len() == 11
        && video_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        Ok(())
    } else {
        Err("invalid video id".into())
    }
}

// silnik strumieni rusza dopiero po init, bo wcześniej nie zna katalogów ani ciasteczek
static READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub const RECOVERY_ATTEMPTS: usize = resolve_plan::RECOVERY.len();

static PREFERRED: Mutex<Option<Client>> = Mutex::new(None);
static PREFERRED_LOADED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn init() {
    READY.store(true, Ordering::SeqCst);
    if let Ok(dir) = crate::host::local_data_dir() {
        crate::player_js::init(dir.join("player-js"));
        for old in ["yt-dlp-cache", "bin"] {
            let p = dir.join(old);
            if p.is_dir() {
                std::thread::spawn(move || {
                    let _ = std::fs::remove_dir_all(p);
                });
            }
        }
    }
}

fn pref_file() -> Option<std::path::PathBuf> {
    Some(
        crate::host::local_data_dir()
            .ok()?
            .join("stream-client.txt"),
    )
}

fn preferred_client() -> Option<Client> {
    if !PREFERRED_LOADED.swap(true, Ordering::SeqCst) {
        if let Some(c) = pref_file()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| resolve_plan::by_name(&s))
            // 4.5.0 mógł zapisać tv_samsung, a ten czeka teraz na reklamę przed każdym utworem
            .filter(|c| *c != Client::TvSamsung)
        {
            if let Ok(mut g) = PREFERRED.lock() {
                g.get_or_insert(c);
            }
        }
    }
    PREFERRED.lock().ok().and_then(|g| *g)
}

fn set_preferred(c: Client) {
    // tv_samsung czeka kilka sekund na reklamę przed utworem, więc jako pierwszy wybór spowalniałby każdy utwór
    if c == Client::Visionos || c == Client::TvSamsung || player::spec(c).needs_pot {
        return;
    }
    if let Ok(mut g) = PREFERRED.lock() {
        if *g == Some(c) {
            return;
        }
        *g = Some(c);
    }
    if let Some(p) = pref_file() {
        let _ = std::fs::write(p, resolve_plan::name(c));
    }
}

fn auth() -> Option<Auth> {
    let mut a = Auth::from_cookie_header(&ytm_api::resolve_cookies_public())?;
    a.data_sync_id = a.data_sync_id.or_else(|| data_sync_id(&a.cookie));
    Some(a)
}

// klucz to SAPISID, bo reszta nagłówka zmienia się przy każdej rotacji ciasteczek, a konto zostaje to samo
static PREMIUM: Mutex<Option<(u64, bool)>> = Mutex::new(None);
/// Konto, które ostatnio miało Premium: pierwszy utwór po starcie nie czeka wtedy na sprawdzenie.
const PREMIUM_SEEN: &str = "zenith_premium_seen";
const PREMIUM_WAIT: Duration = Duration::from_secs(6);
// bez pomiaru: tyle najczęściej zajmuje konto Premium od zera; potem liczy się to, co zmierzone na tym łączu
static PREMIUM_TOOK: Took = Took::new(2500, 500, PREMIUM_WAIT.as_millis() as u32);
// 5 zmierzonych startów gościa: 203, 251, 458, 542 i 1164 ms
static GUEST_TOOK: Took = Took::new(1000, 300, 2500);

/// Ostatnie czasy odpowiedzi w ms: czekać warto tyle, w ile mieści się 19 na 20 z nich.
struct Took {
    last: Mutex<VecDeque<u32>>,
    unknown: u32,
    least: u32,
    most: u32,
}

impl Took {
    const fn new(unknown: u32, least: u32, most: u32) -> Self {
        Self {
            last: Mutex::new(VecDeque::new()),
            unknown,
            least,
            most,
        }
    }

    fn add(&self, t: Duration) {
        let mut l = self.last.lock().unwrap_or_else(|p| p.into_inner());
        l.push_back(t.as_millis().min(self.most as u128) as u32);
        if l.len() > 40 {
            l.pop_front();
        }
    }

    fn wait(&self) -> Duration {
        let l = self.last.lock().unwrap_or_else(|p| p.into_inner());
        let mut all: Vec<u32> = l.iter().copied().collect();
        // z paru pomiarów nic nie wynika, a jeden szybki uciąłby wszystkie następne
        let ms = if all.len() < 5 {
            self.unknown
        } else {
            all.sort_unstable();
            // zapas ćwierci, bo następny pomiar bywa odrobinę gorszy od najgorszego dotąd
            all[(all.len() * 19).div_ceil(20) - 1] * 5 / 4
        };
        Duration::from_millis(ms.clamp(self.least, self.most) as u64)
    }
}

/// Obie drogi naraz. Lepsza wygrywa, gdy zdąży przed `wait` od startu; druga wartość: nie zdążyła.
pub(crate) async fn better_or_ready<T>(
    better: impl std::future::Future<Output = Option<T>>,
    ready: impl std::future::Future<Output = Option<T>>,
    wait: Duration,
) -> (Option<T>, bool) {
    let end = tokio::time::Instant::now() + wait;
    tokio::pin!(better, ready);
    let ready = tokio::select! {
        biased;
        b = &mut better => return match b {
            Some(b) => (Some(b), false),
            None => (ready.await, false),
        },
        r = &mut ready => r,
    };
    if ready.is_none() {
        return (better.await, false);
    }
    match tokio::time::timeout_at(end, better).await {
        Ok(b) => (b.or(ready), false),
        Err(_) => (ready, true),
    }
}
static PREMIUM_PROBING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PREMIUM_MISSES: AtomicU64 = AtomicU64::new(0);
static PREMIUM_PAUSED_UNTIL: AtomicU64 = AtomicU64::new(0);
const PREMIUM_PAUSE: u64 = 10 * 60;

// dwie wpadki z rzędu (np. wolne łącze) wstrzymują próbę na 10 min, żeby nie opóźniała każdego startu
fn note_premium(got: bool, now: u64) {
    if got {
        PREMIUM_MISSES.store(0, Ordering::SeqCst);
    } else if PREMIUM_MISSES.fetch_add(1, Ordering::SeqCst) + 1 >= 2 {
        PREMIUM_MISSES.store(0, Ordering::SeqCst);
        PREMIUM_PAUSED_UNTIL.store(now + PREMIUM_PAUSE, Ordering::SeqCst);
        crate::diag::warn(
            "[Zenith] premium audio paused for 10 min after two slow starts".to_string(),
        );
    }
}

fn premium_paused(now: u64) -> bool {
    now < PREMIUM_PAUSED_UNTIL.load(Ordering::SeqCst)
}

// reszta ciasteczek odnawia się co kilka minut, a konto zostaje to samo
fn login_of(cookie: &str) -> Option<&str> {
    cookie.split(';').find_map(|p| {
        let (k, v) = p.trim().split_once('=')?;
        matches!(k, "SAPISID" | "__Secure-3PAPISID").then_some(v)
    })
}

fn account_key(a: &Auth) -> Option<u64> {
    let sapisid = login_of(&a.cookie)?;
    let (n, page) = (a.who.auth_user, &a.who.page_id);
    Some(cookie_fingerprint(&format!("{sapisid} {n} {page}")))
}

/// Znacznik zalogowanego konta i kanału; 0 u gościa.
pub(crate) fn login_tag() -> u64 {
    auth().and_then(|a| account_key(&a)).unwrap_or(0)
}

pub(crate) fn premium_known(a: &Auth) -> Option<bool> {
    let key = account_key(a)?;
    premium_checked(key).or_else(|| {
        let seen = crate::prefs::value(PREMIUM_SEEN)?;
        (seen == key.to_string()).then_some(true)
    })
}

fn premium_checked(key: u64) -> Option<bool> {
    let g = PREMIUM.lock().ok()?;
    g.filter(|(k, _)| *k == key).map(|(_, p)| p)
}

fn set_premium(key: u64, p: bool) {
    if let Ok(mut g) = PREMIUM.lock() {
        *g = Some((key, p));
    }
    PREMIUM_MISSES.store(0, Ordering::SeqCst);
    PREMIUM_PAUSED_UNTIL.store(0, Ordering::SeqCst);
    let seen = if p { key.to_string() } else { String::new() };
    crate::prefs::put_later(PREMIUM_SEEN, seen);
    crate::diag::log(format!("[Zenith] premium audio: {p}"));
}

fn check_premium_later(video_id: &str, a: Auth) {
    let Some(key) = account_key(&a) else {
        return;
    };
    if PREMIUM_PROBING.swap(true, Ordering::SeqCst) {
        return;
    }
    let vid = video_id.to_string();
    crate::rt::spawn(async move {
        if let Some(p) = player::has_premium_audio(&vid, &a).await {
            set_premium(key, p);
        }
        PREMIUM_PROBING.store(false, Ordering::SeqCst);
    });
}

// Premium (141/774) daje tylko zalogowany WEB_REMIX; gość dostałby co najwyżej Opus 251
async fn premium_audio(video_id: &str) -> Option<DirectAudio> {
    if quality::tier() != Tier::High {
        return None;
    }
    let a = auth()?;
    let known = premium_known(&a);
    // zapamiętane Premium mogło wygasnąć, więc raz na uruchomienie i tak sprawdza je YouTube
    if account_key(&a).is_some_and(|k| premium_checked(k).is_none()) {
        check_premium_later(video_id, a.clone());
    }
    match known {
        Some(true) if premium_paused(now_secs()) => None,
        Some(true) => {
            let began = std::time::Instant::now();
            let got = tokio::time::timeout(
                PREMIUM_WAIT,
                run_clients(video_id, &[Client::WebMusic], Some(&a)),
            )
            .await
            .ok()
            .flatten();
            note_premium(got.is_some(), now_secs());
            if got.is_some() {
                PREMIUM_TOOK.add(began.elapsed());
            }
            got
        }
        _ => None,
    }
}

static DATASYNC: Mutex<Option<(u64, String, u64)>> = Mutex::new(None);

fn cookie_fingerprint(cookie: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    login_of(cookie).unwrap_or(cookie).hash(&mut h);
    h.finish()
}

fn data_sync_id(cookie: &str) -> Option<String> {
    let fp = cookie_fingerprint(cookie);
    let g = DATASYNC.lock().ok()?;
    g.as_ref()
        .filter(|(f, _, at)| *f == fp && now_secs().saturating_sub(*at) < 6 * 3600)
        .map(|(_, id, _)| id.clone())
}

pub fn parse_data_sync_id(page: &str) -> Option<String> {
    let i = page.find("\"DATASYNC_ID\":\"")?;
    let rest = &page[i + 15..];
    let raw = &rest[..rest.find('"')?];
    let id = raw.split("||").next()?.trim();
    (!id.is_empty() && id.len() < 200).then(|| id.to_string())
}

async fn warm_data_sync_id(a: &Auth) -> Option<String> {
    if let Some(id) = a.data_sync_id.clone() {
        return Some(id);
    }
    // ta strona podaje id głównego kanału konta 0
    if a.who != Default::default() {
        return None;
    }
    let http = crate::player::client(crate::login_nav::user_agent(), 10, true)?;
    let page = http.get("https://music.youtube.com/");
    let page = crate::pace::page(page.header("Cookie", a.cookie.as_str())).await?;
    let id = parse_data_sync_id(&page)?;
    crate::potoken::note_page(&id, &page);
    if let Ok(mut g) = DATASYNC.lock() {
        *g = Some((cookie_fingerprint(&a.cookie), id.clone(), now_secs()));
    }
    Some(id)
}

/// Identyfikator zalogowanego konta, do którego YouTube wiąże tokeny PO.
pub async fn account_id() -> Option<String> {
    warm_data_sync_id(&auth()?).await
}

async fn run_clients(
    video_id: &str,
    clients: &[Client],
    auth: Option<&Auth>,
) -> Option<DirectAudio> {
    let mut a = auth.cloned();
    if let Some(x) = a.as_mut() {
        if clients.iter().any(|c| player::spec(*c).needs_pot) {
            x.data_sync_id = warm_data_sync_id(x).await;
        }
    }
    let (got, c) = player::resolve_with(video_id, clients, a.as_ref()).await?;
    if auth.is_none() {
        set_preferred(c);
    }
    Some(got)
}

pub async fn recover_upstream(
    video_id: &str,
    attempt: usize,
    failed_url: &str,
) -> Option<stream_proxy::Upstream> {
    READY.load(Ordering::SeqCst).then_some(())?;
    let clients = *resolve_plan::RECOVERY.get(attempt)?;
    let lock = resolve_lock(video_id);
    let _held = lock.lock().await;
    if let Some(cur) = stream_proxy::current_upstream(video_id) {
        if cur.url != failed_url {
            return Some(cur);
        }
    }
    let signed = attempt + 1 == resolve_plan::RECOVERY.len();
    let a = if signed { auth() } else { None };
    if signed && a.is_none() {
        return None;
    }
    // inny itag w połowie utworu to inny plik, więc przerwany strumień Premium najpierw próbuje znów Premium
    let premium_failed = premium_file(failed_url);
    let again = if attempt == 0 && premium_failed {
        premium_audio(video_id).await
    } else {
        None
    };
    let got = match again {
        Some(g) => g,
        // gość dałby 251 o innym rozmiarze i źródło padłoby na „stream changed size”; front rozwiąże utwór od nowa
        None if premium_failed => return None,
        None => run_clients(video_id, clients, a.as_ref()).await?,
    };
    if got.url == failed_url {
        return None;
    }
    crate::diag::log(format!(
        "[Zenith] stream recovered for {video_id} (client set {attempt})"
    ));
    let _ = remember_and_proxy(video_id, &got.url, &got.user_agent, now_secs());
    Some(stream_proxy::Upstream {
        url: got.url,
        user_agent: got.user_agent,
    })
}

static NETWORK_FAILED_AT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn note_network_failure() {
    NETWORK_FAILED_AT.store(now_secs(), Ordering::SeqCst);
}

// wiek, region i usunięcie zna tylko odpowiedź YouTube, a skoro przyszła, to sieć działała
fn reported_failure(
    kind: Option<&'static str>,
    restricted: bool,
    network_at: u64,
    now: u64,
) -> Option<&'static str> {
    match kind {
        // filtr YouTube odpowiada tak samo jak przy usuniętym filmie
        Some("gone") if restricted => Some("restricted"),
        Some(k @ ("age" | "region" | "gone" | "ratelimit")) => Some(k),
        _ if network_at > 0 && now.saturating_sub(network_at) < 60 => Some("network"),
        k => k,
    }
}

pub fn stream_last_failure(video_id: Option<String>) -> Option<String> {
    let kind = video_id.as_deref().and_then(player::failure_of);
    reported_failure(
        kind,
        crate::innertube::restricted(),
        NETWORK_FAILED_AT.load(Ordering::SeqCst),
        now_secs(),
    )
    .map(String::from)
}

/// Adres i jakość, w których utwór przyszedł.
pub(crate) fn cached(video_id: &str) -> Option<(String, Tier)> {
    let (url, _, _, tier) = get_cache().lock().ok()?.get(video_id)?.clone();
    Some((url, tier))
}

/// Konto z Premium, więc grać może też 256 kb/s.
pub(crate) fn plays_premium() -> bool {
    auth().is_some_and(|a| premium_known(&a) == Some(true))
}

pub fn evict_cached_url(video_id: &str) {
    if let Ok(mut cache) = get_cache().lock() {
        if cache.remove(video_id).is_some() {
            save_cache(&cache);
        }
    }
    stream_proxy::remove_direct_url(video_id);
}

/// Adres z uciętym końcem: następne granie pyta o nowy, chyba że ktoś już go podmienił.
pub(crate) fn drop_url(video_id: &str, url: &str) {
    if cached(video_id).is_some_and(|(u, _)| u == url) {
        evict_cached_url(video_id);
    }
}

/// Jawny plik z czasów yt-dlp; nic go już nie tworzy ani nie czyta.
pub fn wipe_netscape_cookie_file() {
    if let Ok(dir) = crate::host::local_data_dir() {
        let path = dir.join("bin").join("youtube-cookies.txt");
        let _ = std::fs::remove_file(path);
    }
}

fn remember_and_proxy(
    video_id: &str,
    url: &str,
    user_agent: &str,
    now: u64,
) -> Result<String, String> {
    let mut cache = get_cache()
        .lock()
        .map_err(|e| format!("Cache lock error: {}", e))?;
    let tier = quality::tier();
    if let Some((_, _, ts, had)) = cache.get(video_id) {
        if *ts > now && *had == tier {
            if let Some(proxy) = stream_proxy::proxy_url(video_id) {
                return Ok(proxy);
            }
        }
    }
    stream_proxy::store_upstream(
        video_id,
        stream_proxy::Upstream {
            url: url.to_string(),
            user_agent: user_agent.to_string(),
        },
    );
    cache.insert(
        video_id.to_string(),
        (url.to_string(), user_agent.to_string(), now, tier),
    );
    while cache.len() > stream_proxy::MAX_DIRECT_URLS {
        let oldest = cache
            .iter()
            .min_by_key(|(_, (_, _, ts, _))| *ts)
            .map(|(k, _)| k.clone());
        if let Some(k) = oldest {
            stream_proxy::remove_direct_url(&k);
            cache.remove(&k);
        } else {
            break;
        }
    }
    save_cache(&cache);
    drop(cache);
    stream_proxy::proxy_url(video_id).ok_or_else(|| "stream proxy not ready".to_string())
}

#[derive(Serialize)]
pub struct SearchHit {
    id: String,
    title: String,
    artist: String,
    cover: String,
    cover_small: String,
    cover_large: String,
}

type ResolveLocks = Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>;

fn resolve_lock(video_id: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static LOCKS: OnceLock<ResolveLocks> = OnceLock::new();
    let locks = LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = locks.lock().unwrap_or_else(|e| e.into_inner());
    map.retain(|_, l| std::sync::Arc::strong_count(l) > 1);
    map.entry(video_id.to_string())
        .or_insert_with(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

static INNERTUBE_MISS: AtomicU64 = AtomicU64::new(0);

pub fn innertube_struggling() -> bool {
    let now = now_secs();
    let at = INNERTUBE_MISS.load(Ordering::SeqCst);
    at > 0 && now.saturating_sub(at) < 15 * 60
}

type UpstreamFuture =
    std::pin::Pin<Box<dyn std::future::Future<Output = Option<stream_proxy::Upstream>> + Send>>;

pub fn upstream_on_demand(video_id: String) -> UpstreamFuture {
    Box::pin(async move {
        READY.load(Ordering::SeqCst).then_some(())?;
        get_stream_url(video_id.clone(), None).await.ok()??;
        stream_proxy::current_upstream(&video_id)
    })
}

/// Adres do zapisania na dysku; w innej jakości niż grana idzie osobno, żeby nie podmienić grającego utworu.
pub async fn file_url(video_id: String) -> Result<Option<String>, String> {
    let tier = quality::file_tier();
    let own = crate::media_server::is_server_id(&video_id);
    if own || tier == quality::tier() || crate::downloads::has_file(&video_id) {
        return get_stream_url(video_id, None).await;
    }
    validate_video_id(&video_id)?;
    READY.store(true, Ordering::SeqCst);
    stream_proxy::ensure_ready().await?;
    let key = stream_proxy::video_key(&video_id, 0);
    if Box::pin(find_file(&video_id, &key, tier)).await.is_none() {
        return Ok(None);
    }
    Ok(stream_proxy::video_url(&key))
}

async fn find_file(video_id: &str, key: &str, tier: Tier) -> Option<stream_proxy::Upstream> {
    let now = now_secs();
    let got = quality::with_tier(tier, find_audio(video_id, false, now)).await?;
    let up = stream_proxy::Upstream {
        url: got.url,
        user_agent: got.user_agent,
    };
    stream_proxy::store_video(key, up.clone(), now);
    Some(up)
}

pub async fn get_stream_url(
    video_id: String,
    fresh: Option<bool>,
) -> Result<Option<String>, String> {
    Box::pin(resolve(video_id, fresh, false)).await
}

async fn note_file_loudness(id: &str) {
    if player::loudness_db(id).is_some() {
        return;
    }
    let Some(path) = crate::downloads::source_for(id) else {
        return;
    };
    let db = crate::rt::spawn_blocking(move || {
        crate::local_tags::loudness(&path).or_else(|| crate::native_audio::sampled_loudness(&path))
    })
    .await;
    if let Ok(Some(db)) = db {
        player::remember_loudness(id, db);
    }
}

// light: wersja zastępcza bez 45 s eskalacji, bo każda z kilku kandydatek powtarzałaby cały łańcuch zapytań
async fn resolve(
    video_id: String,
    fresh: Option<bool>,
    light: bool,
) -> Result<Option<String>, String> {
    validate_video_id(&video_id)?;
    if fresh == Some(true) {
        crate::media_server::lossless::give_up(&video_id);
    }
    if !crate::downloads::has_file(&video_id) {
        if let Some(u) = crate::media_server::stream_url(&video_id).await {
            return Ok(Some(u));
        }
    }
    if crate::live::is_id(&video_id) {
        return Ok(crate::live::stream_url(&video_id).await);
    }
    // także przy fresh: ścieżki błędów odtwarzania wołają fresh, a bez sieci pobrany plik to jedyne źródło
    if crate::downloads::has_file(&video_id) {
        crate::stream_proxy::ensure_ready().await?;
        if let Some(u) = crate::stream_proxy::offline_url(&video_id) {
            note_file_loudness(&video_id).await;
            return Ok(Some(u));
        }
    }
    // plik upuszczony w poprzedniej sesji albo usunięty z dysku; na YouTube zagrałoby obce nagranie o tym tytule
    if crate::local_files::is_local_id(&video_id) {
        player::note_kind(&video_id, "gone");
        return Ok(None);
    }
    READY.store(true, Ordering::SeqCst);
    quality::refresh_metered();
    crate::mark(format!("get_stream_url start {video_id}"));
    let lock = resolve_lock(&video_id);
    let started = std::time::Instant::now();
    let _held = lock.lock().await;
    let waited = started.elapsed() > Duration::from_millis(200);
    let vid = video_id.clone();
    let r = get_stream_url_locked(video_id, fresh.filter(|f| *f && !waited), light).await;
    crate::mark(format!(
        "get_stream_url end {vid} ok={}",
        matches!(r, Ok(Some(_)))
    ));
    r
}

async fn get_stream_url_locked(
    video_id: String,
    fresh: Option<bool>,
    light: bool,
) -> Result<Option<String>, String> {
    stream_proxy::ensure_ready().await?;
    let now = now_secs();
    let force = fresh.unwrap_or(false);
    if force {
        evict_cached_url(&video_id);
    }

    if !force {
        let premium = plays_premium();
        let cache = get_cache()
            .lock()
            .map_err(|e| format!("Cache lock error: {}", e))?;
        if let Some((url, ua, timestamp, tier)) = cache.get(&video_id) {
            if cache_fresh(url, *timestamp, now)
                && *tier == quality::tier()
                && !second_best(url, *tier, premium, *timestamp, now)
            {
                stream_proxy::store_upstream(
                    &video_id,
                    stream_proxy::Upstream {
                        url: url.clone(),
                        user_agent: ua.clone(),
                    },
                );
                if let Some(proxy) = stream_proxy::proxy_url(&video_id) {
                    return Ok(Some(proxy));
                }
            }
        }
    }
    let got = find_audio(&video_id, light, now).await;
    // brak sieci, limit, wiek ani kraj nie mówią nic o wersjach klientów
    if got.is_some() || refused(&video_id, &["blocked", "dead"]) {
        crate::rules::outcome(got.is_some());
    }
    crate::potoken::warm();
    let live = got.is_none() && crate::live::of_video(&video_id).is_some();
    let got = match got {
        None if !light && !live && youtube_changed(&video_id) => {
            crate::ytdlp::find(&video_id).await
        }
        got => got,
    };
    match got {
        Some(got) => remember_and_proxy(&video_id, &got.url, &got.user_agent, now).map(Some),
        None => Ok(None),
    }
}

// brak sieci, limit, wiek ani kraj nie zależą od wersji klientów, a prywatnego pliku yt-dlp bez konta nie znajdzie
fn youtube_changed(video_id: &str) -> bool {
    !player::is_upload(video_id) && refused(video_id, &["blocked", "dead", "sabr"])
}

// samo failure_of bez sieci też mówi „blocked”, bo żaden klient nie odpowiedział
fn refused(video_id: &str, kinds: &[&str]) -> bool {
    stream_last_failure(Some(video_id.into())).is_some_and(|k| kinds.contains(&k.as_str()))
}

async fn find_audio(video_id: &str, light: bool, now: u64) -> Option<DirectAudio> {
    player::forget_failure(video_id);
    // po limicie każde zapytanie przedłuża blokadę: najwyżej jedna próba z kontem, potem cisza do końca przerwy
    if player::bot_blocked() {
        if !player::rate_limited() {
            if let Some(a) = auth() {
                if let Some(got) = run_clients(video_id, resolve_plan::SIGNED_IN, Some(&a)).await {
                    return Some(got);
                }
            }
        }
        let kind = if player::rate_limited() {
            "ratelimit"
        } else {
            "bot"
        };
        player::note_kind(video_id, kind);
        crate::diag::warn(format!(
            "[Zenith] {video_id} skipped during {kind} cooldown"
        ));
        return None;
    }
    if player::is_upload(video_id) {
        return uploaded_audio(video_id).await;
    }
    let premium = async {
        let got = premium_audio(video_id).await?;
        crate::mark(format!("layer premium {video_id}"));
        Some(got)
    };
    let wait = PREMIUM_TOOK.wait();
    let (got, late) = better_or_ready(premium, usual_audio(video_id, light, now), wait).await;
    if late {
        // ile by to jeszcze trwało, nie wiadomo; dłuższy wpis pozwoli następnym razem poczekać dłużej
        PREMIUM_TOOK.add(wait * 3 / 2);
        note_premium(false, now_secs());
    }
    got
}

async fn usual_audio(video_id: &str, light: bool, now: u64) -> Option<DirectAudio> {
    let head_start = if innertube_struggling() {
        Duration::ZERO
    } else {
        GUEST_TOOK.wait()
    };
    let began = std::time::Instant::now();
    // na stercie, bo razem mają 36 KB, a stos wątku kończył się w połowie drogi do proxy
    let mut innertube = Box::pin(player::fetch_direct_audio(video_id));
    let mut it_done = false;
    tokio::select! {
        r = &mut innertube => {
            it_done = true;
            if let Some(got) = r {
                GUEST_TOOK.add(began.elapsed());
                crate::mark(format!("layer innertube {video_id}"));
                return Some(got);
            }
            if crate::live::of_video(video_id).is_some() {
                return None;
            }
            INNERTUBE_MISS.store(now.max(1), Ordering::SeqCst);
        }
        // samo przekroczenie czasu to nie porażka; zapisane tutaj trzymało oba wyścigi na zawsze, podwajając zapytania
        _ = tokio::time::sleep(head_start) => {}
    }
    let signed = auth();
    let mut second: Vec<Client> = Vec::new();
    if let Some(p) = preferred_client() {
        second.push(p);
    }
    for c in resolve_plan::GUEST_JS {
        if !second.contains(c) {
            second.push(*c);
        }
    }
    let vid = video_id.to_string();
    let mut js_layer = Box::pin(async move {
        if let Some(got) = run_clients(&vid, &second, None).await {
            return Some(got);
        }
        let a = auth()?;
        run_clients(&vid, resolve_plan::SIGNED_IN, Some(&a)).await
    });
    let mut js_done = false;
    while !(js_done && it_done) {
        tokio::select! {
            r = &mut js_layer, if !js_done => {
                js_done = true;
                if let Some(got) = r {
                    // gość odpowiedziałby najwcześniej teraz, więc następnym razem dostanie więcej czasu
                    if !it_done {
                        GUEST_TOOK.add(began.elapsed());
                    }
                    crate::mark(format!("layer js {video_id}"));
                    return Some(got);
                }
            }
            r = &mut innertube, if !it_done => {
                it_done = true;
                if let Some(got) = r {
                    GUEST_TOOK.add(began.elapsed());
                    crate::mark(format!("layer innertube {video_id}"));
                    return Some(got);
                }
                INNERTUBE_MISS.store(now.max(1), Ordering::SeqCst);
            }
        }
    }

    // każdy klient dostaje tę samą bramkę wieku albo brak filmu; 45 s eskalacji tylko opóźniałoby wersję zastępczą
    let hopeless = matches!(
        player::failure_of(video_id),
        Some("age" | "region" | "gone" | "ratelimit" | "bot")
    );
    if !hopeless && !light {
        if let Some(got) = escalate(video_id, signed).await {
            crate::mark(format!("layer escalation {video_id}"));
            return Some(got);
        }
    }
    if player::failure_of(video_id).is_none() {
        player::note_kind(
            video_id,
            if player::bot_blocked() {
                "bot"
            } else {
                "blocked"
            },
        );
    }
    crate::diag::error(format!(
        "[Zenith] no stream for {video_id}: {}",
        player::failure_of(video_id).unwrap_or("?")
    ));
    None
}

async fn uploaded_audio(video_id: &str) -> Option<DirectAudio> {
    for delay in resolve_plan::retry_delays_ms() {
        let Some(a) = auth() else {
            player::note_kind(video_id, "gone");
            return None;
        };
        if *delay > 0 {
            tokio::time::sleep(Duration::from_millis(*delay)).await;
            player::fresh_start();
            crate::player_js::forget();
        }
        let got = run_clients(video_id, resolve_plan::UPLOADED, Some(&a)).await;
        if got.is_some() || player::rate_limited() {
            return got;
        }
    }
    if player::failure_of(video_id).is_none() {
        player::note_kind(video_id, "blocked");
    }
    crate::diag::error(format!("[Zenith] no stream for the uploaded {video_id}"));
    None
}

async fn escalate(video_id: &str, signed: Option<Auth>) -> Option<DirectAudio> {
    let deadline = std::time::Instant::now() + Duration::from_secs(45);
    let blocked = || player::rate_limited() || (signed.is_none() && player::bot_blocked());
    for (round, delay) in resolve_plan::retry_delays_ms().iter().enumerate() {
        if std::time::Instant::now() >= deadline || blocked() {
            break;
        }
        if *delay > 0 {
            tokio::time::sleep(Duration::from_millis(*delay)).await;
        }
        if round > 0 {
            player::fresh_start();
            crate::player_js::forget();
        }
        if let Some(got) = player::fetch_direct_audio(video_id).await {
            return Some(got);
        }
        let steps = resolve_plan::escalation(signed.is_some(), crate::potoken::ready());
        for step in steps {
            if std::time::Instant::now() >= deadline || blocked() {
                break;
            }
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let fut = async {
                match step {
                    Step::Guest(c) => run_clients(video_id, c, None).await,
                    Step::SignedIn(c) => run_clients(video_id, c, signed.as_ref()).await,
                }
            };
            if let Ok(Some(got)) = tokio::time::timeout(left, fut).await {
                return Some(got);
            }
        }
    }
    None
}

// kodek z ostatniego żądania, żeby odświeżenie po 403 w proxy wybrało ten sam rodzaj obrazu
static VIDEO_AVC: AtomicBool = AtomicBool::new(true);

// okno pyta od nowa przy każdym otwarciu, a każde pytanie o utwór bez obrazu to wywołania /player
const NO_VIDEO_TTL: u64 = 30 * 60;

fn no_video() -> &'static Mutex<HashMap<String, u64>> {
    static M: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

fn no_video_known(map: &mut HashMap<String, u64>, video_id: &str, now: u64) -> bool {
    map.retain(|_, at| now.saturating_sub(*at) < NO_VIDEO_TTL);
    map.contains_key(video_id)
}

pub async fn zvideo_stream(
    video_id: String,
    max_height: u32,
    avc: bool,
    moving: bool,
) -> Result<Option<String>, String> {
    validate_video_id(&video_id)?;
    let max_h = max_height.clamp(144, 1440).min(quality::max_video_height());
    let key = stream_proxy::video_key(&video_id, max_h);
    stream_proxy::ensure_ready().await?;
    VIDEO_AVC.store(avc, Ordering::Relaxed);
    let lock = resolve_lock(&format!("v:{video_id}"));
    let _held = lock.lock().await;
    let now = now_secs();
    let hit = stream_proxy::video_upstream(&key).filter(|(u, at)| cache_fresh(&u.url, *at, now));
    if hit.is_none() {
        // zdjęcie nie nadaje się na pętlę, ale teledysk wybrany ręcznie dalej może je pokazać
        let miss = format!("{video_id}{}", if moving { "/loop" } else { "" });
        let skip = {
            let mut known = no_video().lock().unwrap_or_else(|e| e.into_inner());
            no_video_known(&mut known, &miss, now)
        };
        if skip {
            return Ok(None);
        }
        let Some(got) = player::fetch_video(&video_id, max_h, avc, moving).await else {
            // bez sieci nikt nie powiedział, że film nie ma obrazu
            if NETWORK_FAILED_AT.load(Ordering::SeqCst) >= now {
                return Err("network".into());
            }
            // blokada gościa mówi tylko „nie teraz”, a manifest, że obraz jest, choć jego plik dostał odmowę
            if !player::bot_blocked() && player::video_manifest(&video_id, moving).is_none() {
                no_video()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(miss, now);
            }
            return Ok(None);
        };
        let up = stream_proxy::Upstream {
            url: got.url,
            user_agent: got.user_agent,
        };
        stream_proxy::store_video(&key, up, now);
    }
    Ok(stream_proxy::video_url(&key))
}

/// Teledysk zapisany do `path`: Media Foundation przegląda fMP4 skokami po całym pliku, co przez sieć urywa obraz.
pub async fn zvideo_file(
    video_id: String,
    max_height: u32,
    moving: bool,
    path: std::path::PathBuf,
) -> Result<bool, String> {
    if let Some(dir) = path.parent() {
        let _ = tokio::fs::create_dir_all(dir).await;
    }
    let whole = whole_video(&video_id, max_height, moving, &path).await;
    if matches!(whole, Ok(true)) {
        return whole;
    }
    // odmowa na początku albo w środku pliku: ten sam obraz jest jeszcze w kawałkach HLS
    let Some(m) = player::video_manifest(&video_id, moving) else {
        return whole;
    };
    if let Err(e) = &whole {
        crate::diag::warn(format!(
            "[Zenith] video of {video_id} goes on from hls: {e}"
        ));
        let _ = tokio::fs::remove_file(&path).await;
    }
    let max_h = max_height.clamp(144, 1080).min(quality::max_video_height());
    crate::hls::save_video(&m.url, &m.user_agent, max_h, &path).await
}

async fn whole_video(
    video_id: &str,
    max_height: u32,
    moving: bool,
    path: &std::path::Path,
) -> Result<bool, String> {
    use tokio::io::AsyncWriteExt;
    let Some(url) = zvideo_stream(video_id.into(), max_height, true, moving).await? else {
        return Ok(false);
    };
    let err = |e: &dyn std::fmt::Display| e.to_string();
    let client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .map_err(|e| err(&e))?;
    let mut res = client
        .get(&url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| err(&e))?;
    // create_new nie nadpisze cudzego pliku ani nie pójdzie za podłożonym dowiązaniem
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .await
        .map_err(|e| err(&e))?;
    while let Some(chunk) = res.chunk().await.map_err(|e| err(&e))? {
        file.write_all(&chunk).await.map_err(|e| err(&e))?;
    }
    file.flush().await.map_err(|e| err(&e))?;
    drop(file);
    let path = path.to_path_buf();
    let fixed = crate::rt::spawn_blocking(move || crate::remux::defragment(&path))
        .await
        .map_err(|e| err(&e))?;
    fixed.map_err(|e| err(&e))?;
    Ok(true)
}

pub async fn recover_video(key: &str, failed_url: &str) -> Option<stream_proxy::Upstream> {
    let (video_id, max_h) = key.split_once('/')?;
    let lock = resolve_lock(&format!("v:{video_id}"));
    let _held = lock.lock().await;
    if let Some((cur, _)) = stream_proxy::video_upstream(key) {
        if cur.url != failed_url {
            return Some(cur);
        }
    }
    // wysokość 0 to dźwięk pobierany w innej jakości niż grany
    if max_h == "0" {
        return Box::pin(find_file(video_id, key, quality::file_tier())).await;
    }
    let avc = VIDEO_AVC.load(Ordering::Relaxed);
    let got = player::fetch_video(video_id, max_h.parse().ok()?, avc, false).await?;
    let up = stream_proxy::Upstream {
        url: got.url,
        user_agent: got.user_agent,
    };
    stream_proxy::store_video(key, up.clone(), now_secs());
    Some(up)
}

pub fn clear_stream_cache() {
    if let Ok(mut cache) = get_cache().lock() {
        for key in cache.keys().cloned().collect::<Vec<_>>() {
            stream_proxy::remove_direct_url(&key);
        }
        cache.clear();
        save_cache(&cache);
    }
    stream_proxy::clear_all_direct_urls();
}

pub fn parse_length(s: &str) -> Option<f64> {
    let mut total = 0f64;
    let mut any = false;
    for part in s.trim().split(':') {
        let n: f64 = part.trim().parse().ok()?;
        total = total * 60.0 + n;
        any = true;
    }
    any.then_some(total)
}

fn text_of(v: &Value) -> Option<String> {
    if let Some(s) = v.get("simpleText").and_then(|x| x.as_str()) {
        return Some(s.to_string());
    }
    let runs = v.get("runs")?.as_array()?;
    let s: String = runs
        .iter()
        .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
        .collect();
    (!s.is_empty()).then_some(s)
}

fn collect_videos<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(m) => {
            if let Some(r) = m.get("videoRenderer") {
                out.push(r);
                return;
            }
            for x in m.values() {
                collect_videos(x, out);
            }
        }
        Value::Array(a) => {
            for x in a {
                collect_videos(x, out);
            }
        }
        _ => {}
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub duration: Option<f64>,
}

pub fn parse_search(data: &Value) -> Vec<Found> {
    let mut list = Vec::new();
    collect_videos(data, &mut list);
    list.into_iter()
        .filter_map(|r| {
            let id = r.get("videoId")?.as_str()?.to_string();
            validate_video_id(&id).ok()?;
            let title = r.get("title").and_then(text_of).unwrap_or_default();
            let channel = r
                .get("ownerText")
                .or_else(|| r.get("longBylineText"))
                .or_else(|| r.get("shortBylineText"))
                .and_then(text_of)
                .unwrap_or_default();
            let duration = r
                .get("lengthText")
                .and_then(text_of)
                .and_then(|t| parse_length(&t));
            Some(Found {
                id,
                title,
                channel,
                duration,
            })
        })
        .collect()
}

pub async fn yt_search(query: &str, limit: usize) -> Result<Vec<Found>, String> {
    yt_search_in(query, limit, "en", true).await
}

/// `only_videos` odsiewa kanały i playlisty, ale wyłącza też poprawianie zapytań pisanych ze słuchu.
pub async fn yt_search_in(
    query: &str,
    limit: usize,
    lang: &str,
    only_videos: bool,
) -> Result<Vec<Found>, String> {
    let lang = crate::lyrics::Lang::of(lang);
    let spec = player::spec(Client::Web);
    let http = player::client(spec.user_agent, 12, true).ok_or("http client")?;
    crate::pace::turn().await?;
    let body = json!({
        "context": crate::innertube::context(json!({ "clientName": spec.name, "clientVersion": spec.version, "hl": lang.hl, "gl": lang.gl })),
        "query": query,
        "params": if only_videos { "EgIQAQ%3D%3D" } else { "" },
    });
    let res = http
        .post("https://www.youtube.com/youtubei/v1/search?prettyPrint=false")
        .header("Content-Type", "application/json")
        .header("Origin", "https://www.youtube.com")
        .header("X-YouTube-Client-Name", spec.client_id.to_string())
        .header("X-YouTube-Client-Version", spec.version)
        .json(&body)
        .send()
        .await
        .map_err(|e| {
            note_network_failure();
            e.to_string()
        })?;
    crate::pace::seen(res.status().as_u16());
    if !res.status().is_success() {
        return Err(format!("search http {}", res.status().as_u16()));
    }
    let data: Value = res.json().await.map_err(|e| e.to_string())?;
    let mut found = parse_search(&data);
    found.truncate(limit);
    Ok(found)
}

pub async fn search_videos(query: String, limit: u32) -> Result<Vec<SearchHit>, String> {
    READY.store(true, Ordering::SeqCst);
    let limit = limit.min(30) as usize;
    let found = yt_search(&query, limit).await?;
    Ok(found
        .into_iter()
        .map(|f| SearchHit {
            cover: format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", f.id),
            cover_small: format!("https://i.ytimg.com/vi/{}/mqdefault.jpg", f.id),
            cover_large: format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", f.id),
            title: if f.title.is_empty() {
                "Unknown".into()
            } else {
                f.title
            },
            artist: if f.channel.is_empty() {
                "Unknown".into()
            } else {
                f.channel
            },
            id: f.id,
        })
        .collect())
}

pub async fn resolve_alternate_stream(
    video_id: String,
    query: String,
    title: Option<String>,
    duration: Option<f64>,
    age_bypass: Option<bool>,
    candidates: Option<Vec<String>>,
) -> Result<Option<String>, String> {
    validate_video_id(&video_id)?;
    // zepsuty albo zniknięty plik z dysku nie ma zastępstwa; wyszukiwanie po nazwie pliku zagrałoby obcy utwór
    if crate::local_files::is_local_id(&video_id) {
        return Ok(None);
    }
    READY.store(true, Ordering::SeqCst);
    if player::failure_of(&video_id) == Some("age") && age_bypass == Some(false) {
        return Ok(None);
    }
    // inne nagranie tego samego utworu trafi w tę samą blokadę adresu, a tylko dołoży zapytań
    if matches!(player::failure_of(&video_id), Some("ratelimit" | "bot"))
        || player::rate_limited()
        || (player::bot_blocked() && auth().is_none())
    {
        return Ok(None);
    }
    // piosenka z YouTube Music zwykle nie ma blokady wieku teledysku, a jej tytuł nie pasuje do filtru wyszukiwania filmów
    let twins = candidates
        .unwrap_or_default()
        .into_iter()
        .filter(|c| c != &video_id && validate_video_id(c).is_ok());
    for alt in twins.take(2) {
        if let Some(url) = play_alternate(&video_id, alt).await {
            return Ok(Some(url));
        }
    }
    let q: String = query
        .chars()
        .filter(|c| !c.is_control())
        .take(160)
        .collect();
    if q.trim().is_empty() {
        return Ok(None);
    }
    let found = yt_search(&format!("{} audio", q.trim()), 6).await?;
    let want = title.as_deref().map(norm_title).filter(|t| !t.is_empty());
    let found: Vec<(String, Option<f64>, String)> = found
        .into_iter()
        .filter(|f| {
            want.as_ref()
                .is_none_or(|w| norm_title(&f.title).contains(w.as_str()))
        })
        .map(|f| (f.id, f.duration, f.channel))
        .collect();
    let picks = pick_alternates(&video_id, duration, found);
    for alt in picks.into_iter().take(1) {
        if let Some(url) = play_alternate(&video_id, alt).await {
            return Ok(Some(url));
        }
    }
    Ok(None)
}

async fn play_alternate(video_id: &str, alt: String) -> Option<String> {
    Box::pin(resolve(alt.clone(), None, true)).await.ok()??;
    // adres pod id zastępczego nagrania: po wygaśnięciu linku proxy odświeża ten film, nie oryginał
    stream_proxy::current_upstream(&alt)?;
    crate::diag::log(format!(
        "[Zenith] playing alternate upload {} for {}",
        alt, video_id
    ));
    stream_proxy::proxy_url(&alt)
}

fn norm_title(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn pick_alternates(
    video_id: &str,
    duration: Option<f64>,
    found: Vec<(String, Option<f64>, String)>,
) -> Vec<String> {
    let mut c: Vec<(u8, f64, String)> = found
        .into_iter()
        .filter(|(id, _, _)| id != video_id && validate_video_id(id).is_ok())
        .filter_map(|(id, dur, ch)| {
            let diff = match (duration.filter(|d| *d > 0.0), dur) {
                (Some(want), Some(got)) => (want - got).abs(),
                (Some(_), None) => return None,
                (None, _) => 0.0,
            };
            if diff > 7.0 {
                return None;
            }
            let topic = if ch.ends_with(" - Topic") { 0 } else { 1 };
            Some((topic, diff, id))
        })
        .collect();
    c.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    });
    c.into_iter().map(|x| x.2).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_slow_premium_starts_pause_it_for_a_while_not_for_the_session() {
        use super::{note_premium, premium_paused, PREMIUM_PAUSE};
        let t = 1_000_000;
        note_premium(false, t);
        note_premium(true, t);
        note_premium(false, t);
        assert!(!premium_paused(t), "a success in between resets the count");
        note_premium(false, t);
        assert!(premium_paused(t + 1));
        assert!(
            !premium_paused(t + PREMIUM_PAUSE),
            "Premium comes back after the pause"
        );
    }

    #[test]
    fn only_the_cut_address_is_dropped() {
        use super::*;
        let (id, url) = ("cutcutcut01", "https://x.googlevideo.com/a");
        let kept = (url.to_string(), String::new(), 1, Tier::High);
        get_cache().lock().unwrap().insert(id.into(), kept);
        drop_url(id, "https://x.googlevideo.com/older");
        assert!(cached(id).is_some());
        drop_url(id, url);
        assert!(cached(id).is_none());
    }

    #[test]
    fn nothing_that_used_to_hold_premium_back_does_it_now() {
        use super::*;
        let a = Auth {
            cookie: "SAPISID=premium-test".into(),
            data_sync_id: None,
            who: Default::default(),
        };
        let key = account_key(&a).unwrap();
        set_premium(key, true);
        // strona z tokenami nie działa (w testach nigdy), a Premium i tak wolno pytać, bo tokenu nie potrzebuje
        assert!(!crate::potoken::ready());
        assert_eq!(premium_known(&a), Some(true));
        assert!(!player::wants_token(Client::WebMusic, true, true));

        // zwykły plik wczytany z wyprzedzeniem gra raz, a nie przez trzy godziny
        let file = |itag: u32| format!("https://x.googlevideo.com/v?expire=99999&itag={itag}");
        let kept = |itag, tier, premium, age: u64| {
            assert!(cache_fresh(&file(itag), 50_000, 50_000 + age));
            !second_best(&file(itag), tier, premium, 50_000, 50_000 + age)
        };
        assert!(kept(251, Tier::High, true, 500));
        assert!(!kept(251, Tier::High, true, 600));
        assert!(kept(774, Tier::High, true, 9000) && kept(141, Tier::High, true, 9000));
        assert!(
            kept(251, Tier::High, false, 9000),
            "no Premium, nothing better to get"
        );
        assert!(
            kept(250, Tier::Low, true, 9000),
            "lower quality was asked for"
        );
    }

    /// Teledyski 18+ bez konta: co gra samo, a co dopiero jako piosenka z YouTube Music.
    #[tokio::test]
    #[ignore = "talks to youtube"]
    async fn live_age_restricted_songs() {
        super::stream_proxy::ensure_ready().await.unwrap();
        let songs = [
            (
                "HtVdAasjOgU",
                "The Sword Of Destiny Trailer",
                "The Witcher",
                true,
            ),
            (
                "6kLq3WMV1nU",
                "Dedication To My Ex (Miss That)",
                "Lloyd",
                false,
            ),
            ("Tq92D6wQ1mg", "Adios", "EVERGLOW", false),
        ];
        for (id, title, artist, itself) in songs {
            let t = std::time::Instant::now();
            let got = super::get_stream_url(id.into(), None).await.unwrap();
            let why = super::player::failure_of(id);
            println!("{id} itself: {} {why:?} {:?}", got.is_some(), t.elapsed());
            assert_eq!(got.is_some(), itself, "{id}");
            if itself {
                continue;
            }
            assert_eq!(why, Some("age"));
            let (name, by) = (title.to_string(), artist.to_string());
            let twins = crate::innertube::other_versions_native(id.into(), name, by).await;
            println!("{id} songs: {twins:?} {:?}", t.elapsed());
            let query = format!("{title} {artist}");
            let title = Some(title.to_string());
            let got =
                super::resolve_alternate_stream(id.into(), query, title, None, None, Some(twins));
            let got = got.await.unwrap();
            println!("{id} song: {got:?} {:?}", t.elapsed());
            assert!(got.is_some(), "{id}");
        }
    }

    #[test]
    fn waiting_follows_what_was_measured() {
        let ms = std::time::Duration::from_millis;
        let t = super::Took::new(2500, 500, 6000);
        (0..4).for_each(|_| t.add(ms(400)));
        assert_eq!(t.wait(), ms(2500), "za mało pomiarów");
        t.add(ms(800));
        assert_eq!(t.wait(), ms(1000));
        (0..40).for_each(|_| t.add(ms(100)));
        assert_eq!(t.wait(), ms(500), "nigdy krócej");
        (0..3).for_each(|_| t.add(ms(60_000)));
        assert_eq!(t.wait(), ms(6000), "nigdy dłużej");
    }

    #[tokio::test(start_paused = true)]
    async fn premium_and_guest_start_together() {
        use std::time::Duration;
        async fn after(ms: u64, what: Option<&str>) -> Option<&str> {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            what
        }
        // (Premium, gość, co gra, czy Premium się spóźniło, po ilu ms)
        let cases = [
            (
                (300, Some("256")),
                (200, Some("251")),
                Some("256"),
                false,
                300,
            ),
            (
                (900, Some("256")),
                (200, Some("251")),
                Some("251"),
                true,
                500,
            ),
            (
                (900, Some("256")),
                (700, Some("251")),
                Some("251"),
                true,
                700,
            ),
            ((400, None), (200, Some("251")), Some("251"), false, 400),
            ((0, None), (200, Some("251")), Some("251"), false, 200),
            ((900, Some("256")), (100, None), Some("256"), false, 900),
            ((100, None), (300, None), None, false, 300),
        ];
        for (better, usual, plays, late, took) in cases {
            let t = tokio::time::Instant::now();
            let got = super::better_or_ready(
                after(better.0, better.1),
                after(usual.0, usual.1),
                Duration::from_millis(500),
            );
            assert_eq!(got.await, (plays, late));
            assert_eq!(t.elapsed().as_millis(), took, "{plays:?}");
        }
    }

    #[test]
    fn premium_state_survives_cookie_rotation() {
        let auth = |cookie: &str, page: &str| super::Auth {
            cookie: cookie.into(),
            data_sync_id: None,
            who: crate::auth_store::Identity {
                page_id: page.into(),
                ..Default::default()
            },
        };
        let key = |cookie: &str| super::account_key(&auth(cookie, ""));
        let a = key("SID=1; __Secure-1PSIDTS=old; SAPISID=abc");
        let b = key("SAPISID=abc; __Secure-1PSIDTS=new; SID=1");
        assert!(a.is_some() && a == b);
        assert_ne!(a, key("SAPISID=other"));
        assert_ne!(a, super::account_key(&auth("SAPISID=abc", "10203")));
        assert_eq!(key("SID=1"), None);
    }

    #[test]
    fn alternates_match_length_and_prefer_topic() {
        let found = vec![
            (
                "aaaaaaaaaaa".to_string(),
                Some(200.0),
                "Some Channel".to_string(),
            ),
            (
                "bbbbbbbbbbb".to_string(),
                Some(203.0),
                "Artist - Topic".to_string(),
            ),
            (
                "ccccccccccc".to_string(),
                Some(260.0),
                "Artist - Topic".to_string(),
            ),
            (
                "orig0000000".to_string(),
                Some(200.0),
                "Artist - Topic".to_string(),
            ),
        ];
        let p = super::pick_alternates("orig0000000", Some(200.0), found);
        assert_eq!(
            p,
            vec!["bbbbbbbbbbb".to_string(), "aaaaaaaaaaa".to_string()]
        );
    }

    #[test]
    fn no_video_expires_after_ttl() {
        let mut m = std::collections::HashMap::new();
        m.insert("aaaaaaaaaaa".to_string(), 1000);
        assert!(super::no_video_known(&mut m, "aaaaaaaaaaa", 1000 + 60));
        assert!(!super::no_video_known(&mut m, "bbbbbbbbbbb", 1000 + 60));
        assert!(!super::no_video_known(
            &mut m,
            "aaaaaaaaaaa",
            1000 + super::NO_VIDEO_TTL
        ));
        assert!(m.is_empty());
    }

    #[test]
    fn expiry_drives_cache() {
        let u = "https://rr1---sn-x.googlevideo.com/videoplayback?expire=20000&ei=a&itag=251";
        assert_eq!(super::url_expiry(u), Some(20000));
        let list = "https://manifest.googlevideo.com/api/manifest/hls_playlist/expire/20000/ei/a/itag/234/playlist/index.m3u8";
        assert_eq!(super::url_expiry(list), Some(20000));
        assert!(super::cache_fresh(u, 10000, 10500));
        assert!(!super::cache_fresh(u, 10000, 19500));
        assert!(!super::cache_fresh(
            "https://x.googlevideo.com/v?itag=1",
            0,
            300
        ));
        assert!(super::cache_fresh(
            "https://x.googlevideo.com/v?itag=1",
            0,
            100
        ));
    }

    #[test]
    fn lengths_and_search_results() {
        assert_eq!(super::parse_length("3:45"), Some(225.0));
        assert_eq!(super::parse_length("1:02:03"), Some(3723.0));
        assert_eq!(super::parse_length("LIVE"), None);
        let data = serde_json::json!({
            "contents": { "x": [ { "itemSectionRenderer": { "contents": [
                { "videoRenderer": {
                    "videoId": "dQw4w9WgXcQ",
                    "title": { "runs": [ { "text": "Never Gonna" } ] },
                    "ownerText": { "runs": [ { "text": "Rick Astley - Topic" } ] },
                    "lengthText": { "simpleText": "3:33" }
                } },
                { "videoRenderer": { "videoId": "bad" } },
                { "shelfRenderer": {} }
            ] } } ] }
        });
        let f = super::parse_search(&data);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].channel, "Rick Astley - Topic");
        assert_eq!(f[0].duration, Some(213.0));
    }

    #[test]
    fn reads_data_sync_id() {
        let page = r#"ytcfg.set({"DATASYNC_ID":"1234567890||","X":1})"#;
        assert_eq!(
            super::parse_data_sync_id(page).as_deref(),
            Some("1234567890")
        );
        assert_eq!(super::parse_data_sync_id("nothing"), None);
    }

    #[test]
    fn a_youtube_verdict_beats_an_old_network_error() {
        use super::reported_failure;
        assert_eq!(
            reported_failure(Some("age"), false, 1000, 1010),
            Some("age")
        );
        assert_eq!(
            reported_failure(Some("ratelimit"), false, 1000, 1010),
            Some("ratelimit")
        );
        assert_eq!(
            reported_failure(Some("blocked"), false, 1000, 1010),
            Some("network")
        );
        assert_eq!(reported_failure(None, false, 1000, 1010), Some("network"));
        assert_eq!(
            reported_failure(Some("blocked"), false, 1000, 1100),
            Some("blocked")
        );
        assert_eq!(reported_failure(None, false, 0, 1100), None);
        assert_eq!(reported_failure(Some("gone"), false, 0, 1), Some("gone"));
        assert_eq!(
            reported_failure(Some("gone"), true, 0, 1),
            Some("restricted")
        );
    }

    #[test]
    fn video_ids_are_checked() {
        assert!(super::validate_video_id("dQw4w9WgXcQ").is_ok());
        assert!(super::validate_video_id("../../etc").is_err());
    }
}

#[cfg(test)]
mod search_live {
    #[tokio::test]
    #[ignore = "talks to youtube"]
    async fn finds_a_known_song() {
        let hits = super::yt_search("psy gangnam style", 5).await.unwrap();
        println!(
            "{:?}",
            hits.iter()
                .map(|h| (&h.id, &h.title, h.duration))
                .collect::<Vec<_>>()
        );
        assert!(hits.iter().any(|h| h.id == "9bZkp7q19f0"));
    }
}
