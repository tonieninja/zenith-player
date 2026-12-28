use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use axum::{
    body::Body,
    extract::Path,
    http::{header, HeaderMap, StatusCode},
    response::Response,
    routing::get,
    Router,
};
use futures_util::StreamExt;
use reqwest::Client;

// to też limit STREAM_CACHE, który usuwa najstarsze razem z tą mapą; usuwanie tutaj trafiało w losowy wpis
pub(crate) const MAX_DIRECT_URLS: usize = 64;

#[derive(Clone)]
pub struct Upstream {
    pub url: String,
    pub user_agent: String,
}

static DIRECT_URLS: OnceLock<Mutex<HashMap<String, Upstream>>> = OnceLock::new();
// teledysk ma osobną mapę: wpis obrazu pod tym samym id nadpisałby albo wyrzucił adres dźwięku
static VIDEO_URLS: OnceLock<Mutex<HashMap<String, (Upstream, u64)>>> = OnceLock::new();
const MAX_VIDEO_URLS: usize = 4;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Audio,
    Video,
}
static PROXY_PORT: OnceLock<u16> = OnceLock::new();
static PROXY_TOKEN: OnceLock<String> = OnceLock::new();
static HTTP: OnceLock<Client> = OnceLock::new();

// limit dotyczy przerwy w danych, nie całego kawałka: na wolnym łączu 10 MiB nie mieściło się w 45 s
fn http_client() -> Option<&'static Client> {
    cached_client(&HTTP, || {
        crate::win_proxy::wait();
        Client::builder()
            .pool_max_idle_per_host(8)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            // bajty idą do silnika 1:1, z oryginalnym Content-Length i zakresami
            .no_gzip()
            .no_brotli()
            .build()
    })
}

// Client::new() pada z tego samego powodu co build() (np. pusty magazyn certyfikatów), więc zamiast paniki jest błąd
pub(crate) fn cached_client(
    cell: &'static OnceLock<Client>,
    build: impl FnOnce() -> reqwest::Result<Client>,
) -> Option<&'static Client> {
    if let Some(c) = cell.get() {
        return Some(c);
    }
    match build() {
        Ok(c) => Some(cell.get_or_init(|| c)),
        Err(e) => {
            // przy zepsutym magazynie certyfikatów nie uda się żaden build, a próbuje każde żądanie
            static LOGGED: std::sync::atomic::AtomicBool =
                std::sync::atomic::AtomicBool::new(false);
            if !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                crate::diag::error(format!("[Zenith] http client build failed: {e}"));
            }
            None
        }
    }
}

static HTTP_DIRECT: OnceLock<Client> = OnceLock::new();
// klient tej trasy, którą pójdzie pierwszy kawałek audio, żeby sonda zostawiła mu ciepłe połączenie
pub(crate) fn preferred_client() -> Option<&'static Client> {
    if PREFER_DIRECT.load(std::sync::atomic::Ordering::Relaxed) {
        direct_client()
    } else {
        http_client()
    }
}

static PREFER_DIRECT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// własne proxy ktoś włączył, żeby nie łączyć się wprost, więc tam druga droga to tylko nowe połączenie przez nie
fn past_system_proxy(b: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    if crate::proxy::url().is_some() {
        b
    } else {
        b.no_proxy()
    }
}

fn direct_client() -> Option<&'static Client> {
    cached_client(&HTTP_DIRECT, || {
        let b = Client::builder()
            .pool_max_idle_per_host(8)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .no_gzip()
            .no_brotli();
        past_system_proxy(b).build()
    })
}

static HTTP_HEDGE: OnceLock<Client> = OnceLock::new();
static HTTP_HEDGE_DIRECT: OnceLock<Client> = OnceLock::new();

fn hedge_client(direct: bool) -> Option<&'static Client> {
    let cell = if direct {
        &HTTP_HEDGE_DIRECT
    } else {
        &HTTP_HEDGE
    };
    cached_client(cell, || {
        crate::win_proxy::wait();
        let mut b = Client::builder()
            .pool_max_idle_per_host(2)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(30))
            .no_gzip()
            .no_brotli();
        if direct {
            b = past_system_proxy(b);
        }
        b.build()
    })
}

/// Drugi serwer z tego samego adresu: węzeł z `mn`, którego nie ma w hoście, pod numerem z `fvip`.
pub(crate) fn other_host(url: &str) -> Option<String> {
    let mut u = url::Url::parse(url).ok()?;
    let node = u.host_str()?.strip_suffix(".googlevideo.com")?;
    let (_, node) = node.split_once("---")?;
    let value = |k: &str| {
        let mut query = u.query_pairs();
        let found = query.find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
        // kawałki HLS mają te same pola w ścieżce
        found.or_else(|| crate::hls::param(url, k))
    };
    let number: u8 = value("fvip")?.parse().ok()?;
    let nodes = value("mn")?;
    let plain =
        |n: &&str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let next = nodes.split(',').filter(plain).find(|n| *n != node)?;
    let host = format!("rr{number}---{next}.googlevideo.com");
    u.set_host(Some(&host)).ok()?;
    Some(u.into())
}

fn same_host(url: &str, got: &url::Url) -> bool {
    url::Url::parse(url).is_ok_and(|u| u.host_str() == got.host_str())
}

/// Dalsze części pliku idą już z serwera, który odpowiedział.
fn keep_host(kind: Kind, id: &str, old: &str, new: &str) {
    let swap = |u: &mut Upstream| {
        if u.url == old {
            u.url = new.to_string();
        }
    };
    if kind == Kind::Video {
        let mut m = video_map().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((u, _)) = m.get_mut(id) {
            swap(u);
        }
    } else {
        let mut m = url_map().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(u) = m.get_mut(id) {
            swap(u);
        }
    }
    crate::diag::log(format!(
        "[Zenith] googlevideo: the other server answers for {id}"
    ));
}

pub(crate) async fn send_upstream(
    url: &str,
    ua: &str,
    range: Option<&str>,
) -> Result<reqwest::Response, String> {
    use std::sync::atomic::Ordering;
    let build = |c: &Client, url: &str| {
        let mut r = c
            .get(url)
            .header(header::USER_AGENT, ua)
            .header(header::REFERER, "https://www.youtube.com/")
            .header(header::ORIGIN, "https://www.youtube.com");
        if let Some(v) = range {
            r = r.header(header::RANGE, v);
        }
        r
    };
    let direct_first = PREFER_DIRECT.load(Ordering::Relaxed);
    let pair = if direct_first {
        direct_client().zip(http_client())
    } else {
        http_client().zip(direct_client())
    };
    let Some((first, second)) = pair else {
        return Err("no http client".to_string());
    };
    let first_try = async {
        let one = build(first, url).send();
        tokio::pin!(one);
        tokio::select! {
            r = &mut one => r,
            _ = tokio::time::sleep(Duration::from_millis(1200)) => {
                let Some(hedge) = hedge_client(direct_first) else {
                    return one.await;
                };
                crate::mark("proxy hedge: no headers after 1.2 s, second connection".to_string());
                let other = other_host(url);
                let two = build(hedge, other.as_deref().unwrap_or(url)).send();
                tokio::pin!(two);
                tokio::select! {
                    r = &mut one => match r { Ok(x) => Ok(x), Err(_) => two.await },
                    r = &mut two => match r {
                        // odmowa zapasowego serwera nic nie mówi o pierwszym
                        Ok(x) if other.is_none() || x.status().is_success() => {
                            crate::mark("proxy hedge won".to_string());
                            Ok(x)
                        }
                        _ => one.await,
                    },
                }
            }
        }
    };
    match first_try.await {
        Ok(r) => Ok(r),
        Err(e) => {
            crate::diag::warn(format!(
                "[Zenith] upstream route failed ({}), trying the other one",
                e
            ));
            match build(second, url).send().await {
                Ok(r) => {
                    PREFER_DIRECT.store(!direct_first, Ordering::Relaxed);
                    Ok(r)
                }
                Err(e2) => {
                    crate::stream::note_network_failure();
                    Err(e2.to_string())
                }
            }
        }
    }
}

pub(crate) fn allowed_upstream(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url) else {
        return false;
    };
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return false;
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    host == "googlevideo.com"
        || host.ends_with(".googlevideo.com")
        || host == "youtube.com"
        || host.ends_with(".youtube.com")
}

fn url_map() -> &'static Mutex<HashMap<String, Upstream>> {
    DIRECT_URLS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(crate) fn token_if_set() -> Option<&'static str> {
    PROXY_TOKEN.get().map(String::as_str)
}

fn proxy_token() -> &'static str {
    PROXY_TOKEN.get_or_init(|| {
        let mut bytes = [0u8; 16];
        if getrandom::getrandom(&mut bytes).is_err() {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            bytes[..8].copy_from_slice(&seed.to_le_bytes());
        }
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    })
}

fn evict_oldest(map: &mut HashMap<String, Upstream>) {
    while map.len() > MAX_DIRECT_URLS {
        if let Some(key) = map.keys().next().cloned() {
            map.remove(&key);
        } else {
            break;
        }
    }
}

pub fn store_upstream(video_id: &str, upstream: Upstream) {
    if let Ok(mut map) = url_map().lock() {
        map.insert(video_id.to_string(), upstream);
        evict_oldest(&mut map);
    }
}

fn video_map() -> &'static Mutex<HashMap<String, (Upstream, u64)>> {
    VIDEO_URLS.get_or_init(Default::default)
}

/// Jakość w kluczu i w adresie: stary odtwarzacz może jeszcze czytać, gdy nowy dostaje już inny format.
pub fn video_key(video_id: &str, max_h: u32) -> String {
    format!("{video_id}/{max_h}")
}

pub fn store_video(key: &str, upstream: Upstream, fetched_at: u64) {
    let mut map = video_map().lock().unwrap_or_else(|e| e.into_inner());
    map.insert(key.to_string(), (upstream, fetched_at));
    while map.len() > MAX_VIDEO_URLS {
        let Some(k) = map
            .iter()
            .min_by_key(|(_, (_, at))| *at)
            .map(|(k, _)| k.clone())
        else {
            break;
        };
        map.remove(&k);
    }
}

pub fn video_upstream(key: &str) -> Option<(Upstream, u64)> {
    video_map().lock().ok()?.get(key).cloned()
}

pub fn video_url(key: &str) -> Option<String> {
    let port = PROXY_PORT.get().copied()?;
    Some(format!(
        "http://127.0.0.1:{}/zvideo/{}/{}",
        port,
        proxy_token(),
        key
    ))
}

pub fn remove_direct_url(video_id: &str) {
    if let Ok(mut map) = url_map().lock() {
        map.remove(video_id);
    }
}

pub fn clear_all_direct_urls() {
    if let Ok(mut map) = url_map().lock() {
        map.clear();
    }
}

async fn proxy_cover(Path((token, px, url)): Path<(String, String, String)>) -> Response {
    let status = |c: u16| {
        Response::builder()
            .status(StatusCode::from_u16(c).unwrap_or(StatusCode::BAD_GATEWAY))
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(Body::empty())
            .unwrap_or_default()
    };
    if !crate::remote::ct_eq(&token, proxy_token()) {
        return status(403);
    }
    let Some((px, url)) = crate::cover_cache::parse_path(&format!("/{px}/{url}")) else {
        return status(400);
    };
    // tagi pliku z dysku można zmienić, a adres okładki zostaje ten sam
    let local = url.starts_with(crate::cover_cache::LOCAL);
    let keep = if local {
        "max-age=600"
    } else {
        "max-age=604800, immutable"
    };
    let jpeg = |bytes: Vec<u8>| {
        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "image/jpeg")
            .header(header::CACHE_CONTROL, keep)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(Body::from(bytes))
            .unwrap_or_default()
    };
    if let Some(bytes) = crate::cover_cache::cached(px, &url).await {
        return jpeg(bytes);
    }
    // duża okładka stoi na ekranie sama: CDN dałby szarą zaślepkę, gdy brak hq720, a tu działa zamiana rozmiarów
    if px == 544 || px == crate::cover_cache::BACKDROP_PX || local {
        return crate::cover_cache::get(px, url)
            .await
            .map_or_else(status, jpeg);
    }
    if crate::cover_cache::missing(&url) {
        return status(404);
    }
    crate::cover_cache::fill_later(px, url.clone());
    cover_redirect(&url)
}

// lokalny serwer mówi HTTP/1.1 (6 połączeń naraz), więc nową okładkę szybciej da CDN po HTTP/2;
// bez no-store przeglądarka pamiętałaby przekierowanie i nie sięgnęła po przeskalowany plik z dysku
fn cover_redirect(url: &str) -> Response {
    // nagłówek przyjmie tylko ASCII, a adres po dekodowaniu może mieć inne znaki
    let location = url::Url::parse(url).map_or_else(|_| url.to_string(), String::from);
    Response::builder()
        .status(StatusCode::TEMPORARY_REDIRECT)
        .header(header::LOCATION, location)
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(Body::empty())
        .unwrap_or_default()
}

pub fn offline_url(video_id: &str) -> Option<String> {
    let port = PROXY_PORT.get().copied()?;
    Some(format!(
        "http://127.0.0.1:{}/offline/{}/{}",
        port,
        proxy_token(),
        video_id
    ))
}

/// Adres pliku bezstratnego z dysku w miejsce utworu z YouTube. Osobny od `/offline/`, bo dwa pliki pod jednym
/// adresem silnik uznałby za ten sam i drugi deck grałby starą kopię.
pub fn lossless_url(id: &str) -> Option<String> {
    let port = PROXY_PORT.get().copied()?;
    Some(format!(
        "http://127.0.0.1:{port}/lossless/{}/{id}",
        proxy_token()
    ))
}

async fn serve_offline(
    Path((token, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    slice_response(token, headers, move |r| {
        crate::downloads::read_slice(&id, r)
    })
    .await
}

async fn serve_lossless(
    Path((token, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    slice_response(token, headers, move |r| {
        crate::downloads::slice_of(&crate::media_server::lossless::file(&id)?, r)
    })
    .await
}

async fn slice_response(
    token: String,
    headers: HeaderMap,
    read: impl FnOnce(Option<&str>) -> Option<crate::downloads::Slice> + Send + 'static,
) -> Result<Response, StatusCode> {
    if !crate::remote::ct_eq(&token, proxy_token()) {
        return Err(StatusCode::FORBIDDEN);
    }
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_string());
    let slice = crate::rt::spawn_blocking(move || read(range.as_deref()))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let (status, buf, start, end, len, mime) = slice;
    let mut b = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, buf.len().to_string())
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    if status == 206 {
        b = b.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"));
    }
    b.body(Body::from(buf))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// Adres utworu, który gra z własnego serwera użytkownika.
pub fn server_url(id: &str) -> Option<String> {
    let port = PROXY_PORT.get().copied()?;
    Some(format!(
        "http://127.0.0.1:{port}/server/{}/{id}",
        proxy_token()
    ))
}

/// Adres stacji radiowej.
pub fn live_url(id: &str) -> Option<String> {
    let port = PROXY_PORT.get().copied()?;
    Some(format!(
        "http://127.0.0.1:{port}/live/{}/{id}",
        proxy_token()
    ))
}

// grana stacja trafia do pliku tymczasowego (128 kb/s to 57 MB na godzinę), który znika razem z nią;
// okno przesuwne w source.rs dopiero, gdy ktoś słucha jednej stacji całymi dniami
async fn serve_live(Path((token, id)): Path<(String, String)>) -> Result<Response, StatusCode> {
    check_path(&token, &id)?;
    if let Some(video) = crate::live::video(&id) {
        let body = crate::hls::live(&video).await.ok_or_else(|| {
            crate::diag::warn(format!("[live] {video} not played"));
            StatusCode::BAD_GATEWAY
        })?;
        return Response::builder()
            .header(header::CONTENT_TYPE, "audio/aac")
            .body(Body::from_stream(body))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
    }
    let (r, mut strip) = crate::live::open(&id).await.map_err(|e| {
        crate::diag::warn(format!("[live] {id} not played: {e}"));
        StatusCode::BAD_GATEWAY
    })?;
    let mut b = Response::builder().status(200);
    if let Some(v) = r.headers().get(header::CONTENT_TYPE) {
        b = b.header(header::CONTENT_TYPE, v);
    }
    let body = r.bytes_stream().map(move |part| {
        part.map(|data| match &mut strip {
            None => data,
            Some(s) => {
                let (sound, title) = s.feed(&data);
                if let Some(t) = title {
                    crate::native_audio::headless::live_title(&id, &t);
                }
                sound.into()
            }
        })
    });
    b.body(Body::from_stream(body))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

// bajty idą 1:1 z serwera, z jego kodem i zakresem; adresu z kluczem do konta nie widzi nikt poza tym miejscem
async fn serve_server(
    Path((token, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    check_path(&token, &id)?;
    from_server(&id, &headers).await
}

pub(crate) async fn from_server(id: &str, headers: &HeaderMap) -> Result<Response, StatusCode> {
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let r = crate::media_server::open(id, range).await.map_err(|e| {
        crate::diag::warn(format!("[server] {id} not played: {e}"));
        match e.as_str() {
            "http 404" => StatusCode::NOT_FOUND,
            _ => StatusCode::BAD_GATEWAY,
        }
    })?;
    let mut b = Response::builder()
        .status(r.status())
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    for k in [
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
    ] {
        if let Some(v) = r.headers().get(&k) {
            b = b.header(k, v);
        }
    }
    b.body(Body::from_stream(r.bytes_stream()))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub fn proxy_url(video_id: &str) -> Option<String> {
    let port = PROXY_PORT.get().copied()?;
    Some(format!(
        "http://127.0.0.1:{}/zenith/{}/{}",
        port,
        proxy_token(),
        video_id
    ))
}

pub async fn ensure_ready() -> Result<u16, String> {
    if let Some(port) = PROXY_PORT.get().copied() {
        return Ok(port);
    }
    start_background().await;
    for _ in 0..80 {
        if let Some(port) = PROXY_PORT.get().copied() {
            return Ok(port);
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    Err("stream proxy not ready".into())
}

pub async fn start_background() {
    if PROXY_PORT.get().is_some() {
        return;
    }

    let mut last_err = "bind failed".to_string();
    for attempt in 0..8u64 {
        match tokio::net::TcpListener::bind("127.0.0.1:0").await {
            Ok(listener) => {
                let port = match listener.local_addr() {
                    Ok(addr) => addr.port(),
                    Err(e) => {
                        last_err = e.to_string();
                        tokio::time::sleep(std::time::Duration::from_millis(40 * (attempt + 1)))
                            .await;
                        continue;
                    }
                };
                if PROXY_PORT.set(port).is_err() {
                    return;
                }

                let app = Router::new()
                    .route("/zenith/{token}/{id}", get(proxy_stream))
                    .route("/zvideo/{token}/{id}/{max_h}", get(proxy_video))
                    .route("/cover/{token}/{px}/{*url}", get(proxy_cover))
                    .route("/offline/{token}/{id}", get(serve_offline))
                    .route("/lossless/{token}/{id}", get(serve_lossless))
                    .route("/server/{token}/{id}", get(serve_server))
                    .route("/live/{token}/{id}", get(serve_live))
                    .with_state(());

                println!("[Zenith] stream proxy on 127.0.0.1:{}", port);

                tokio::spawn(async move {
                    if let Err(e) = axum::serve(listener, app).await {
                        crate::diag::warn(format!("[Zenith] stream proxy error: {}", e));
                    }
                });
                return;
            }
            Err(e) => {
                last_err = e.to_string();
                tokio::time::sleep(std::time::Duration::from_millis(40 * (attempt + 1))).await;
            }
        }
    }
    crate::diag::error(format!("[Zenith] stream proxy bind failed: {last_err}"));
}

async fn proxy_stream(
    Path((token, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    check_path(&token, &id)?;
    // adres /zenith/ z prefetchu żyje dłużej niż moment pobrania utworu; bez sieci musi grać z dysku
    if crate::downloads::has_file(&id) {
        return serve_offline(Path((token, id)), headers).await;
    }

    let known = url_map()
        .lock()
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .get(&id)
        .cloned();
    let upstream = match known {
        Some(u) => u,
        None => crate::stream::upstream_on_demand(id.clone())
            .await
            .ok_or(StatusCode::NOT_FOUND)?,
    };
    if !allowed_upstream(&upstream.url) {
        crate::diag::warn(format!("[Zenith] refused non-YouTube upstream for {}", id));
        remove_direct_url(&id);
        return Err(StatusCode::BAD_GATEWAY);
    }
    serve(id, upstream, headers, Kind::Audio).await
}

fn check_path(token: &str, id: &str) -> Result<(), StatusCode> {
    if !crate::remote::ct_eq(token, proxy_token()) {
        return Err(StatusCode::FORBIDDEN);
    }
    if id.len() != 11
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(())
}

// bez plików offline i bez rozwiązywania na żądanie: obraz istnieje tylko po zvideo_stream
async fn proxy_video(
    Path((token, id, max_h)): Path<(String, String, u32)>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    check_path(&token, &id)?;
    let key = video_key(&id, max_h);
    let (upstream, _) = video_upstream(&key).ok_or(StatusCode::NOT_FOUND)?;
    if !allowed_upstream(&upstream.url) {
        return Err(StatusCode::BAD_GATEWAY);
    }
    serve(key, upstream, headers, Kind::Video).await
}

async fn serve(
    id: String,
    upstream: Upstream,
    headers: HeaderMap,
    kind: Kind,
) -> Result<Response, StatusCode> {
    crate::mark(format!(
        "proxy request {id} range={:?}",
        headers.get(header::RANGE).and_then(|v| v.to_str().ok())
    ));
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_string());
    if crate::sabr::is(&upstream.url) {
        let (url, ua) = (&upstream.url, &upstream.user_agent);
        return crate::sabr::respond(&id, url, ua, range.as_deref()).await;
    }
    if crate::hls::is(&upstream.url) {
        let (url, ua) = (&upstream.url, &upstream.user_agent);
        return crate::hls::respond(&id, url, ua, range.as_deref()).await;
    }
    let mut upstream = upstream;
    let mut attempt = 0usize;
    // Media Foundation czyta od zera bez Range, a googlevideo urywa taką odpowiedź; cały plik idzie kawałkami z kodem 200
    let whole = range.is_none();
    let want = range
        .as_deref()
        .and_then(parse_range)
        .or(whole.then_some((0, None)));
    if let Some(head) = want
        .filter(|w| *w == (0, None))
        .and_then(|_| crate::stream_head::get(&upstream.url))
    {
        crate::mark(format!("proxy head from memory {id}"));
        let mut builder = Response::builder().header(header::ACCEPT_RANGES, "bytes");
        if let Some(v) = &head.content_type {
            builder = builder.header(header::CONTENT_TYPE, v);
        }
        let span = (0, head.last, head.total - 1, head.total);
        return chunked(builder, kind, (id, upstream, 0, whole), span, head.stream());
    }
    let first = want.map(|(s, e)| format!("bytes={s}-{}", chunk_last(s, e)));
    let upstream_res = fetch_upstream(
        kind,
        &id,
        &mut upstream,
        &mut attempt,
        first.as_deref().or(range.as_deref()),
    )
    .await?;
    let status = upstream_res.status();
    crate::mark(format!("proxy upstream headers {id} {}", status.as_u16()));
    let mut builder =
        Response::builder().status(if whole && status == StatusCode::PARTIAL_CONTENT {
            StatusCode::OK
        } else {
            status
        });

    let span = want
        .zip(content_range(&upstream_res))
        .and_then(|((start, end), (a, b, total))| {
            let last = end.unwrap_or(u64::MAX).min(total.saturating_sub(1));
            (status == StatusCode::PARTIAL_CONTENT && a == start && b < last)
                .then_some((start, b, last, total))
        });
    let copied: &[header::HeaderName] = if span.is_some() {
        &[
            header::CONTENT_TYPE,
            header::ACCEPT_RANGES,
            header::CACHE_CONTROL,
        ]
    } else {
        &[
            header::CONTENT_TYPE,
            header::CONTENT_LENGTH,
            header::ACCEPT_RANGES,
            header::CONTENT_RANGE,
            header::CACHE_CONTROL,
        ]
    };
    for key in copied
        .iter()
        .filter(|k| !whole || **k != header::CONTENT_RANGE)
    {
        if let Some(v) = upstream_res.headers().get(key) {
            builder = builder.header(key, v);
        }
    }

    let first = upstream_res
        .bytes_stream()
        .map(|chunk| chunk.map_err(std::io::Error::other));
    let Some(span) = span else {
        return builder
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .body(Body::from_stream(first))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR);
    };
    chunked(builder, kind, (id, upstream, attempt, whole), span, first)
}

/// Odpowiedź `start..=last`, z której `first` ma bajty do `got`, a resztę dobiera kawałkami.
fn chunked(
    builder: axum::http::response::Builder,
    kind: Kind,
    (id, upstream, attempt, whole): (String, Upstream, usize, bool),
    (start, got, last, total): (u64, u64, u64, u64),
    first: impl futures_util::Stream<Item = std::io::Result<axum::body::Bytes>> + Send + 'static,
) -> Result<Response, StatusCode> {
    crate::mark(format!("proxy chunked {id} {start}-{last}/{total}"));
    let rest = futures_util::stream::unfold(
        Some((id, upstream, attempt, got + 1)),
        move |state| async move {
            let (id, mut upstream, mut attempt, next) = state?;
            if next > last {
                return None;
            }
            let range = format!("bytes={next}-{}", chunk_last(next, Some(last)));
            let res = fetch_upstream(kind, &id, &mut upstream, &mut attempt, Some(&range)).await;
            let piece = res.ok().and_then(|r| {
                let (a, b, t) = content_range(&r)?;
                // odświeżony link może wskazać inny format; inny rozmiar to błąd, nie cichy zlepek
                (r.status() == StatusCode::PARTIAL_CONTENT && a == next && t == total)
                    .then_some((r, b))
            });
            match piece {
                Some((r, b)) => {
                    let body = r.bytes_stream().map(|c| c.map_err(std::io::Error::other));
                    Some((body.boxed(), Some((id, upstream, attempt, b + 1))))
                }
                None => {
                    let err = std::io::Error::other(format!("upstream chunk at {next} failed"));
                    Some((futures_util::stream::once(async { Err(err) }).boxed(), None))
                }
            }
        },
    )
    .flatten();
    let builder = if whole {
        builder.status(StatusCode::OK)
    } else {
        builder.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{last}/{total}"),
        )
    };
    builder
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::CONTENT_LENGTH, last - start + 1)
        .body(Body::from_stream(first.chain(rest)))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

// googlevideo dławi długie odpowiedzi do tempa odtwarzania; kawałki po 10 MiB jak w yt-dlp tego unikają
const CHUNK: u64 = 10 * 1024 * 1024;

fn chunk_last(start: u64, end: Option<u64>) -> u64 {
    (start + CHUNK - 1).min(end.unwrap_or(u64::MAX))
}

pub(crate) fn parse_range(v: &str) -> Option<(u64, Option<u64>)> {
    let (a, b) = v.trim().strip_prefix("bytes=")?.split_once('-')?;
    let start = a.trim().parse().ok()?;
    let end = match b.trim() {
        "" => None,
        e => Some(e.parse().ok().filter(|e| *e >= start)?),
    };
    Some((start, end))
}

fn content_range(r: &reqwest::Response) -> Option<(u64, u64, u64)> {
    parse_content_range(r.headers().get(header::CONTENT_RANGE)?.to_str().ok()?)
}

pub(crate) fn parse_content_range(v: &str) -> Option<(u64, u64, u64)> {
    let (span, total) = v.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (a, b) = span.split_once('-')?;
    Some((a.parse().ok()?, b.parse().ok()?, total.parse().ok()?))
}

async fn fetch_upstream(
    kind: Kind,
    id: &str,
    upstream: &mut Upstream,
    attempt: &mut usize,
    range: Option<&str>,
) -> Result<reqwest::Response, StatusCode> {
    // wygasły link (403/410) odświeżamy; 429 oddajemy od razu, bo kolejne rozwiązania tylko pogłębiają limit IP
    loop {
        // w trakcie odnawiania utwór przeszedł na HLS albo SABR, a to inny plik: silnik otworzy go od nowa
        if crate::hls::is(&upstream.url) || crate::sabr::is(&upstream.url) {
            return Err(StatusCode::BAD_GATEWAY);
        }
        let mut res = send_upstream(&upstream.url, &upstream.user_agent, range).await;
        // zerwane połączenie to sieć, nie wygasły link: ten sam adres jeszcze dwa razy, bez nowego /player
        let other = other_host(&upstream.url);
        for (i, wait) in TRANSPORT_RETRY_MS.into_iter().enumerate() {
            if res.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(wait)).await;
            let url = other.as_ref().filter(|_| i == 0).unwrap_or(&upstream.url);
            res = send_upstream(url, &upstream.user_agent, range).await;
        }
        if let (Ok(r), Some(o)) = (&res, other) {
            if r.status().is_success() && same_host(&o, r.url()) {
                keep_host(kind, id, &upstream.url, &o);
                upstream.url = o;
            }
        }
        let refused = match &res {
            Ok(r) => matches!(r.status().as_u16(), 403 | 410),
            Err(_) => false,
        };
        if !refused {
            if let Err(e) = &res {
                crate::diag::warn(format!("[Zenith] proxy upstream error ({}): {}", id, e));
            }
            return res.map_err(|_| StatusCode::BAD_GATEWAY);
        }
        if let Ok(r) = &res {
            crate::pace::count(r.status().as_u16());
            crate::diag::log(format!(
                "[Zenith] proxy {} from googlevideo for {}",
                r.status().as_u16(),
                id
            ));
        }
        let failed_url = upstream.url.clone();
        // obraz odświeża tylko siebie i najwyżej raz: ścieżka dźwięku ani jego pamięć podręczna nie są ruszane
        if kind == Kind::Video {
            let next = if *attempt == 0 {
                *attempt = 1;
                crate::stream::recover_video(id, &failed_url).await
            } else {
                None
            };
            match next.filter(|u| allowed_upstream(&u.url)) {
                Some(u) => {
                    *upstream = u;
                    continue;
                }
                None => {
                    video_map()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(id);
                    return res.map_err(|_| StatusCode::BAD_GATEWAY);
                }
            }
        }
        remove_direct_url(id);
        crate::stream::evict_cached_url(id);
        let mut recovered = None;
        while *attempt < crate::stream::RECOVERY_ATTEMPTS && recovered.is_none() {
            if *attempt > 0 {
                continue_recovery_delay(*attempt).await;
            }
            recovered = crate::stream::recover_upstream(id, *attempt, &failed_url)
                .await
                .filter(|u| allowed_upstream(&u.url));
            *attempt += 1;
        }
        if let Some(next) = recovered {
            *upstream = next;
            continue;
        }
        match res {
            Ok(r) => return Ok(r),
            Err(_) => return Err(StatusCode::BAD_GATEWAY),
        }
    }
}

const TRANSPORT_RETRY_MS: [u64; 2] = [500, 1500];

async fn continue_recovery_delay(attempt: usize) {
    tokio::time::sleep(Duration::from_millis(400 * attempt as u64)).await;
}

pub fn current_upstream(id: &str) -> Option<Upstream> {
    url_map().lock().ok()?.get(id).cloned()
}

/// Adres pobieranego pliku: ten sam co grany albo osobny, gdy jakość jest inna.
pub fn file_upstream(id: &str) -> Option<Upstream> {
    current_upstream(id).or_else(|| Some(video_upstream(&video_key(id, 0))?.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_map_keeps_every_cached_track() {
        let mut map = HashMap::new();
        for i in 0..MAX_DIRECT_URLS {
            map.insert(
                format!("id{i}"),
                Upstream {
                    url: format!("https://a.googlevideo.com/{i}"),
                    user_agent: "ua".into(),
                },
            );
            evict_oldest(&mut map);
        }
        assert_eq!(map.len(), MAX_DIRECT_URLS);
        assert!((0..MAX_DIRECT_URLS).all(|i| map.contains_key(&format!("id{i}"))));
    }

    #[test]
    fn the_second_server_comes_from_the_address_itself() {
        let url = "https://rr5---sn-4g5e6nz7.googlevideo.com/videoplayback?mn=sn-4g5e6nz7%2Csn-4g5lznek&fvip=3&sig=a%3D";
        let other = super::other_host(url).unwrap();
        assert_eq!(other, url.replace("rr5---sn-4g5e6nz7", "rr3---sn-4g5lznek"));
        let piece = "https://rr5---sn-4g5e6nz7.googlevideo.com/videoplayback/id/1/mn/sn-4g5e6nz7,sn-4g5lznek/fvip/3/file/seg.ts";
        let to = piece.replace("rr5---sn-4g5e6nz7", "rr3---sn-4g5lznek");
        assert_eq!(super::other_host(piece), Some(to));
        let back = super::other_host(&other).unwrap();
        assert!(back.starts_with("https://rr3---sn-4g5e6nz7.googlevideo.com/"));
        for bad in [
            url.replace("%2Csn-4g5lznek", ""),
            url.replace("fvip=3", "fvip=x"),
            url.replace("4g5lznek", "a.evil.com/"),
            "https://music.example/a.mp3?mn=a,b&fvip=1".to_string(),
        ] {
            assert_eq!(super::other_host(&bad), None, "{bad}");
        }
    }

    #[test]
    fn video_map_leaves_audio_alone() {
        let up = |u: &str| Upstream {
            url: u.into(),
            user_agent: "ua".into(),
        };
        store_upstream("aaaaaaaaaaa", up("https://a.googlevideo.com/audio"));
        for (i, id) in [
            "aaaaaaaaaaa",
            "bbbbbbbbbbb",
            "ccccccccccc",
            "ddddddddddd",
            "eeeeeeeeeee",
        ]
        .iter()
        .enumerate()
        {
            store_video(id, up("https://a.googlevideo.com/video"), i as u64);
        }
        let audio = current_upstream("aaaaaaaaaaa").map(|u| u.url);
        assert_eq!(audio.as_deref(), Some("https://a.googlevideo.com/audio"));
        assert!(
            video_upstream("aaaaaaaaaaa").is_none(),
            "oldest video evicted"
        );
        assert_eq!(video_upstream("eeeeeeeeeee").map(|v| v.1), Some(4));
        assert_eq!(video_map().lock().unwrap().len(), MAX_VIDEO_URLS);
    }

    #[test]
    fn cover_miss_redirects_to_the_cdn_without_caching_the_redirect() {
        let url = "https://i.ytimg.com/vi/abc/hqdefault.jpg";
        let r = cover_redirect(url);
        assert_eq!(r.status(), StatusCode::TEMPORARY_REDIRECT);
        let h = |k| r.headers().get(k).and_then(|v| v.to_str().ok());
        assert_eq!(h(header::LOCATION), Some(url));
        assert_eq!(h(header::CACHE_CONTROL), Some("no-store"));
        assert_eq!(h(header::ACCESS_CONTROL_ALLOW_ORIGIN), Some("*"));
        let r = cover_redirect("https://lh3.googleusercontent.com/zażółć=w120");
        assert_eq!(r.status(), StatusCode::TEMPORARY_REDIRECT);
        assert!(r.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .ends_with("/za%C5%BC%C3%B3%C5%82%C4%87=w120"));
    }

    #[tokio::test]
    async fn the_start_of_a_song_comes_from_the_probe() {
        let up = Upstream {
            url: "https://a.googlevideo.com/headed".into(),
            user_agent: "ua".into(),
        };
        let (tx, res) = crate::stream_head::tests::response("bytes 0-5/6");
        crate::stream_head::keep(&up.url, res);
        tx.send(Ok(b"abcdef".to_vec())).unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, "bytes=0-".parse().unwrap());
        let r = serve("aaaaaaaaaaa".into(), up, headers, Kind::Audio)
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
        let h = |k| r.headers().get(k).and_then(|v| v.to_str().ok());
        assert_eq!(h(header::CONTENT_RANGE), Some("bytes 0-5/6"));
        assert_eq!(h(header::CONTENT_LENGTH), Some("6"));
        assert_eq!(h(header::CONTENT_TYPE), Some("audio/webm"));
        assert_eq!(h(header::ACCESS_CONTROL_ALLOW_ORIGIN), Some("*"));
        let body = axum::body::to_bytes(r.into_body(), 100).await.unwrap();
        assert_eq!(body, "abcdef");
        // bez Range: cały plik z kodem 200, bez Content-Range
        let up = Upstream {
            url: "https://a.googlevideo.com/whole".into(),
            user_agent: "ua".into(),
        };
        let (tx, res) = crate::stream_head::tests::response("bytes 0-5/6");
        crate::stream_head::keep(&up.url, res);
        tx.send(Ok(b"abcdef".to_vec())).unwrap();
        let r = serve("aaaaaaaaaaa".into(), up, HeaderMap::new(), Kind::Audio)
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        assert!(r.headers().get(header::CONTENT_RANGE).is_none());
        assert_eq!(r.headers()[header::CONTENT_LENGTH], "6");
    }

    #[test]
    fn ranges_split_into_chunks() {
        assert_eq!(parse_range("bytes=0-"), Some((0, None)));
        assert_eq!(parse_range("bytes=100-199"), Some((100, Some(199))));
        assert_eq!(parse_range("bytes=5-1"), None);
        assert_eq!(parse_range("bytes=0-1,5-9"), None);
        assert_eq!(parse_range("bytes=-500"), None);
        assert_eq!(chunk_last(0, None), CHUNK - 1);
        assert_eq!(chunk_last(CHUNK, Some(CHUNK + 9)), CHUNK + 9);
        assert_eq!(parse_content_range("bytes 0-99/4000"), Some((0, 99, 4000)));
        assert_eq!(parse_content_range("bytes */4000"), None);
    }
}
