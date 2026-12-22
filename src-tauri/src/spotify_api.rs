// Spotify Web API i dopasowanie utworów: przenoszenie muzyki i eksport playlist.
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use base64::Engine;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::innertube::similarity;

pub const REDIRECT_PORT: u16 = 8766;
pub const REDIRECT_URI: &str = "http://127.0.0.1:8766/callback";
const SCOPES: &str = "playlist-modify-private playlist-modify-public playlist-read-private \
    playlist-read-collaborative user-library-read";
const CLIENT_KEY: &str = "zenith_spotify_client_id";
const API: &str = "https://api.spotify.com/v1";
const ACCOUNTS: &str = "https://accounts.spotify.com/api/token";
// dłuższej kary nie ma co przeczekiwać: okno mówi o limicie od razu
const MAX_WAIT: u64 = 30;
pub const MATCH_THRESHOLD: f64 = 0.62;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Token {
    access: String,
    refresh: String,
    /// Milisekundy od epoki, z minutą zapasu.
    expires: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<String>,
}

#[derive(Default)]
struct Memo {
    token: Option<Token>,
    read: bool,
    unreadable: Option<String>,
}

static MEMO: Mutex<Memo> = Mutex::new(Memo {
    token: None,
    read: false,
    unreadable: None,
});

/// Adres udawanego serwera Spotify; w wydaniu nie istnieje.
fn fake() -> Option<String> {
    #[cfg(any(test, debug_assertions))]
    return std::env::var("ZENITH_SPOTIFY_API").ok();
    #[cfg(not(any(test, debug_assertions)))]
    None
}

fn base() -> String {
    fake().map_or_else(|| API.into(), |f| format!("{f}/v1"))
}

fn memo() -> std::sync::MutexGuard<'static, Memo> {
    MEMO.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_ms() -> f64 {
    crate::db::now_ms() as f64
}

// plik szyfrowany czyta się raz; nieczytelny (antywirus trzyma plik) próbuje się znowu przy następnym pytaniu
fn token() -> Option<Token> {
    let mut m = memo();
    if !m.read && fake().is_some() {
        m.read = true;
        m.token = Some(Token {
            access: "old".into(),
            refresh: "refresh".into(),
            expires: now_ms() + 3_600_000.0,
            scope: Some(SCOPES.into()),
        });
    }
    if !m.read {
        match crate::spotify_auth::token_read() {
            Ok(raw) => {
                m.read = true;
                m.unreadable = None;
                m.token = raw
                    .and_then(|r| serde_json::from_str::<Token>(&r).ok())
                    .filter(|t| !t.access.is_empty());
            }
            Err(e) => m.unreadable = Some(e),
        }
    }
    m.token.clone()
}

fn store(t: Option<Token>) {
    let body = t.as_ref().and_then(|t| serde_json::to_string(t).ok());
    {
        let mut m = memo();
        m.token = t;
        m.read = true;
    }
    if fake().is_some() {
        return;
    }
    if let Err(e) = crate::spotify_auth::token_write(body) {
        crate::diag::warn(format!("[spotify] token not saved: {e}"));
    }
}

/// Błąd odczytu zapisanego połączenia, gdy plik jest, ale nie da się go przeczytać.
pub fn unreadable() -> Option<String> {
    if token().is_some() {
        return None;
    }
    memo().unreadable.clone()
}

pub fn client_id() -> String {
    crate::prefs::value(CLIENT_KEY)
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .or_else(|| option_env!("VITE_SPOTIFY_CLIENT_ID").map(|v| v.trim().to_string()))
        .unwrap_or_default()
}

/// Inny klient nie przyjmie tokenu poprzedniego, więc zmiana id kasuje połączenie.
pub fn set_client_id(id: &str) {
    let v = id.trim();
    if v.is_empty() {
        crate::prefs::clear(CLIENT_KEY);
    } else {
        crate::prefs::put(CLIENT_KEY, v);
    }
    store(None);
}

pub fn connected() -> bool {
    token().is_some()
}

fn scoped(scope: &str) -> bool {
    token()
        .and_then(|t| t.scope)
        .is_some_and(|s| s.split(' ').any(|x| x == scope))
}

/// Czy katalog jest do użycia, bez czytania pliku; None, dopóki nikt go jeszcze nie przeczytał.
pub fn ready_now() -> Option<bool> {
    let read = memo().read;
    read.then(can_read_library)
}

/// Tokeny sprzed importu mają tylko prawa zapisu, więc pełnej playlisty z linku nie przeczytają.
pub fn can_read_playlists() -> bool {
    scoped("playlist-read-private")
}

/// Połączenia sprzed przenoszenia biblioteki nie mogą czytać playlist ani polubionych.
pub fn can_read_library() -> bool {
    scoped("playlist-read-private") && scoped("user-library-read")
}

pub fn disconnect() {
    store(None);
}

pub(crate) fn random(len: usize) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let mut bytes = vec![0u8; len];
    // bez losowości PKCE i state nic nie chronią, więc brak źródła to błąd, a nie zera
    getrandom::getrandom(&mut bytes).expect("system random source");
    bytes
        .iter()
        .map(|b| CHARS[*b as usize % CHARS.len()] as char)
        .collect()
}

pub(crate) fn challenge(verifier: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub(crate) fn authorize_url(
    client: &str,
    redirect: &str,
    scopes: &str,
    challenge: &str,
    state: &str,
) -> String {
    let q = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", client)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", redirect)
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", challenge)
        .append_pair("scope", scopes)
        .append_pair("state", state)
        .finish();
    format!("https://accounts.spotify.com/authorize?{q}")
}

/// Przeglądarka z logowaniem Spotify, kod z przekierowania na 127.0.0.1 i token.
pub async fn connect(open: impl FnOnce(&str)) -> Result<(), String> {
    let client = client_id();
    if client.is_empty() {
        return Err("no client id".into());
    }
    let verifier = random(64);
    let state = random(24);
    // nasłuch rusza przed przeglądarką, żeby szybkie przekierowanie nie trafiło w zamknięty port
    let wait = crate::rt::spawn(crate::spotify_auth::spotify_wait_for_code(
        REDIRECT_PORT,
        state.clone(),
        300,
    ));
    let check = challenge(&verifier);
    open(&authorize_url(
        &client,
        REDIRECT_URI,
        SCOPES,
        &check,
        &state,
    ));
    let code = wait.await.map_err(|e| e.to_string())??;
    token_request(&[
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", REDIRECT_URI),
        ("client_id", &client),
        ("code_verifier", &verifier),
    ])
    .await
    .map(drop)
}

fn http() -> Result<crate::player::Http, String> {
    crate::player::client("", 20, false).ok_or_else(|| "network".into())
}

/// Odpowiedź serwera logowania i jej status.
pub(crate) async fn token_answer(form: &[(&str, &str)]) -> Result<(u16, Value), String> {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form)
        .finish();
    let res = http()?
        .post(fake().map_or_else(|| ACCOUNTS.into(), |f| format!("{f}/api/token")))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    Ok((
        res.status().as_u16(),
        res.json().await.unwrap_or(Value::Null),
    ))
}

async fn token_request(form: &[(&str, &str)]) -> Result<Token, String> {
    let (status, data) = token_answer(form).await?;
    let access = data["access_token"].as_str().unwrap_or_default();
    if !(200..300).contains(&status) || access.is_empty() {
        let msg = data["error_description"]
            .as_str()
            .or(data["error"].as_str())
            .map(String::from)
            .unwrap_or_else(|| format!("token HTTP {status}"));
        // odwołany token już nie ożyje, więc okno ma od razu poprosić o połączenie
        if data["error"] == "invalid_grant" && form.contains(&("grant_type", "refresh_token")) {
            store(None);
            return Err(NOT_CONNECTED.into());
        }
        return Err(msg);
    }
    let prev = token();
    let t = Token {
        access: access.into(),
        refresh: data["refresh_token"]
            .as_str()
            .map(String::from)
            .or_else(|| prev.as_ref().map(|p| p.refresh.clone()))
            .unwrap_or_default(),
        expires: now_ms() + data["expires_in"].as_f64().unwrap_or(3600.0) * 1000.0 - 60_000.0,
        scope: data["scope"]
            .as_str()
            .map(String::from)
            .or(prev.and_then(|p| p.scope)),
    };
    store(Some(t.clone()));
    Ok(t)
}

const NOT_CONNECTED: &str = "not connected";

// token odświeżania bywa jednorazowy, więc dwa równoległe odświeżenia rozłączyłyby konto
static REFRESH: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn access_token() -> Result<String, String> {
    let live = |t: &Token| now_ms() < t.expires;
    let t = token().ok_or(NOT_CONNECTED)?;
    if live(&t) {
        return Ok(t.access);
    }
    let _one = REFRESH.lock().await;
    let t = token().ok_or(NOT_CONNECTED)?;
    if live(&t) {
        return Ok(t.access);
    }
    if t.refresh.is_empty() {
        return Err(NOT_CONNECTED.into());
    }
    let client = client_id();
    let fresh = token_request(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", &t.refresh),
        ("client_id", &client),
    ])
    .await?;
    Ok(fresh.access)
}

/// Błąd API ze statusem: 401 przerywa eksport, 404 przełącza na starszy adres.
#[derive(Debug)]
pub struct ApiError {
    pub status: u16,
    pub message: String,
}

impl ApiError {
    /// Powód dla okna: "connect" (brak albo koniec połączenia), "forbidden", "limit" albo "failed".
    pub fn code(&self) -> &'static str {
        match self.status {
            401 => "connect",
            0 if self.message == NOT_CONNECTED => "connect",
            403 => "forbidden",
            429 => "limit",
            _ => "failed",
        }
    }
}

impl From<String> for ApiError {
    fn from(message: String) -> Self {
        ApiError { status: 0, message }
    }
}

impl From<ApiError> for String {
    fn from(e: ApiError) -> Self {
        e.message
    }
}

pub(crate) async fn api(path: &str, post: Option<&Value>) -> Result<Value, ApiError> {
    let url = format!("{}{path}", base());
    let (mut attempt, mut renewed) = (0, false);
    loop {
        let access = access_token().await?;
        let bearer = format!("Bearer {access}");
        let req = match post {
            Some(b) => http()?.post(&url).body(b.to_string()),
            None => http()?.get(&url),
        };
        let res = req
            .header("Authorization", bearer)
            .header("Content-Type", "application/json")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = res.status().as_u16();
        let wait = res
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(2);
        if status == 429 && attempt < 4 && wait <= MAX_WAIT {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            attempt += 1;
            continue;
        }
        // token wygasł wcześniej, niż mówił zapis: jedno odświeżenie i druga próba
        if status == 401 && !renewed {
            if let Some(t) = memo().token.as_mut().filter(|t| t.access == access) {
                t.expires = 0.0;
            }
            renewed = true;
            continue;
        }
        let text = res.text().await.unwrap_or_default();
        let data: Value = if text.is_empty() {
            json!({})
        } else {
            serde_json::from_str(&text).unwrap_or(Value::Null)
        };
        if !(200..300).contains(&status) {
            let message = data["error"]["message"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| format!("spotify HTTP {status}"));
            return Err(ApiError { status, message });
        }
        return Ok(data);
    }
}

/// Kolejne strony listy; `on` dostaje pozycje każdej i zwraca false, gdy ma już dość.
pub(crate) async fn each_page(
    first: &str,
    mut on: impl FnMut(&[Value]) -> bool,
) -> Result<(), ApiError> {
    let mut path = Some(first.to_string());
    while let Some(p) = path.take() {
        let data = api(&p, None).await?;
        if !on(data["items"].as_array().map_or(&[], Vec::as_slice)) {
            return Ok(());
        }
        path = next_path(&data);
    }
    Ok(())
}

pub(crate) fn next_path(page: &Value) -> Option<String> {
    page["next"].as_str().map(|n| n.replace(&base(), ""))
}

async fn pages(first: &str, fallback: Option<&str>) -> Result<Vec<Value>, ApiError> {
    let mut out: Vec<Value> = Vec::new();
    let mut take = |items: &[Value]| {
        out.extend_from_slice(items);
        true
    };
    match (each_page(first, &mut take).await, fallback) {
        (Err(e), Some(f)) if e.status == 404 => {
            out.clear();
            each_page(f, |items| {
                out.extend_from_slice(items);
                true
            })
            .await?
        }
        (got, _) => got?,
    }
    Ok(out)
}

/// Utwór z innego serwisu: tytuł, wykonawcy i długość w sekundach.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Song {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub duration_sec: Option<f64>,
}

fn tracks_of(items: &[Value]) -> Vec<Song> {
    items
        .iter()
        .map(|it| {
            if it["item"].is_object() {
                &it["item"]
            } else {
                &it["track"]
            }
        })
        .filter(|t| {
            t["type"] == "track"
                && t["is_local"] != true
                && !t["name"].as_str().unwrap_or("").is_empty()
        })
        .map(|t| Song {
            title: t["name"].as_str().unwrap_or_default().into(),
            artist: t["artists"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x["name"].as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default(),
            duration_sec: t["duration_ms"]
                .as_f64()
                .filter(|d| *d > 0.0)
                .map(|d| (d / 1000.0).round()),
        })
        .collect()
}

/// Playlisty połączonego konta: `(id, nazwa, liczba utworów)`.
pub async fn playlists() -> Result<Vec<(String, String, u64)>, String> {
    Ok(pages("/me/playlists?limit=50", None)
        .await?
        .iter()
        .filter(|p| p["id"].as_str().is_some_and(|i| !i.is_empty()))
        .map(|p| {
            let total = p["items"]["total"]
                .as_u64()
                .or(p["tracks"]["total"].as_u64())
                .unwrap_or(0);
            (
                p["id"].as_str().unwrap_or_default().into(),
                p["name"].as_str().unwrap_or_default().into(),
                total,
            )
        })
        .collect())
}

pub async fn playlist_tracks(id: &str) -> Result<Vec<Song>, String> {
    let q = format!("/playlists/{}", urlencoding(id));
    let items = pages(
        &format!("{q}/items?limit=100"),
        Some(&format!("{q}/tracks?limit=100")),
    )
    .await?;
    Ok(tracks_of(&items))
}

/// Polubione utwory połączonego konta, od najnowszego.
pub async fn liked_tracks() -> Result<Vec<Song>, String> {
    Ok(tracks_of(&pages("/me/tracks?limit=50", None).await?))
}

pub(crate) fn urlencoding(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

static FEAT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*[(\[](feat\.?|ft\.?|with|prod\.?)[^)\]]*[)\]]").expect("feat")
});
static NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*[(\[](official( music)? video|official audio|lyrics?( video)?|audio|visuali[sz]er|hd|4k|remaster(ed)?( \d{4})?)[)\]]",
    )
    .expect("noise")
});
static TAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s+-\s+(remaster(ed)?( \d{4})?|single version|radio edit)$").expect("tail")
});
static SPLIT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*(?:,|&|•|\band\b|\bx\b|\bfeat\.?|\bft\.?)\s*").expect("split")
});

/// Tytuł bez dopisków o gościach, wersji i teledysku.
pub(crate) fn bare_title(s: &str) -> String {
    let s = FEAT.replace_all(s, "");
    let s = NOISE.replace_all(&s, "");
    TAIL.replace(&s, "").trim().to_string()
}

/// Bez dopisków o gościach, wersji i teledysku, małymi literami, bez akcentów i znaków.
pub fn normalize_title(s: &str) -> String {
    use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};
    let s = bare_title(s).to_lowercase();
    let mut out = String::new();
    for c in s.nfkd().filter(|c| !is_combining_mark(*c)) {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_string()
}

pub fn split_artists(s: &str) -> Vec<String> {
    SPLIT
        .split(s)
        .map(normalize_title)
        .filter(|a| !a.is_empty())
        .collect()
}

/// Tytuł 55%, wykonawca 35%, długość 10%.
pub fn score_match(song: &Song, name: &str, artists: &[String], duration_ms: f64) -> f64 {
    let title = similarity(&normalize_title(&song.title), &normalize_title(name));
    let ours = split_artists(&song.artist);
    let mut artist = 0.0f64;
    for a in &ours {
        for b in artists {
            artist = artist.max(similarity(a, &normalize_title(b)));
        }
    }
    if ours.is_empty() {
        artist = 0.5;
    }
    let dur = match song.duration_sec.filter(|d| *d > 0.0) {
        Some(d) => {
            let diff = (d - duration_ms / 1000.0).abs();
            if diff <= 3.0 {
                1.0
            } else if diff <= 10.0 {
                0.7
            } else if diff <= 30.0 {
                0.3
            } else {
                0.0
            }
        }
        None => 0.5,
    };
    title * 0.55 + artist * 0.35 + dur * 0.1
}

struct Candidate {
    uri: String,
    name: String,
    artists: Vec<String>,
    duration_ms: f64,
}

fn pick_best<'a>(song: &Song, list: &'a [Candidate]) -> Option<&'a Candidate> {
    let mut best: Option<(&Candidate, f64)> = None;
    for c in list {
        let score = score_match(song, &c.name, &c.artists, c.duration_ms);
        if best.is_none_or(|(_, b)| score > b) {
            best = Some((c, score));
        }
    }
    best.filter(|(_, s)| *s >= MATCH_THRESHOLD).map(|(c, _)| c)
}

async fn candidates(song: &Song) -> Result<Vec<Candidate>, ApiError> {
    let artist = split_artists(&song.artist)
        .into_iter()
        .next()
        .unwrap_or_default();
    let title = normalize_title(&song.title);
    let first = if artist.is_empty() {
        format!("track:{title}")
    } else {
        format!("track:{title} artist:{artist}")
    };
    let mut out = Vec::new();
    for q in [first, format!("{title} {artist}").trim().to_string()] {
        let data = api(
            &format!("/search?type=track&limit=8&q={}", urlencoding(&q)),
            None,
        )
        .await?;
        for t in data["tracks"]["items"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            out.push(Candidate {
                uri: t["uri"].as_str().unwrap_or_default().into(),
                name: t["name"].as_str().unwrap_or_default().into(),
                artists: t["artists"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x["name"].as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default(),
                duration_ms: t["duration_ms"].as_f64().unwrap_or(0.0),
            });
        }
        if !out.is_empty() && pick_best(song, &out).is_some() {
            break;
        }
    }
    Ok(out)
}

/// Nowa prywatna playlista z dopasowanymi utworami; `(adres, dopasowane, indeksy brakujących)`.
pub async fn export(
    name: &str,
    description: &str,
    songs: &[Song],
    mut progress: impl FnMut(usize, usize),
) -> Result<(String, usize, Vec<usize>), String> {
    let mut uris: Vec<String> = Vec::new();
    let mut missing = Vec::new();
    for (i, song) in songs.iter().enumerate() {
        match candidates(song).await {
            Ok(list) => match pick_best(song, &list) {
                Some(c) => uris.push(c.uri.clone()),
                None => missing.push(i),
            },
            Err(e) if matches!(e.code(), "connect" | "limit") => return Err(e.message),
            Err(_) => missing.push(i),
        }
        progress(i + 1, songs.len());
    }
    let body = json!({
        "name": name.chars().take(100).collect::<String>(),
        "description": description.chars().take(300).collect::<String>(),
        "public": false,
    });
    // nowe aplikacje mają tylko adres /me, starsze mogą go jeszcze nie znać
    let pl = match api("/me/playlists", Some(&body)).await {
        Err(e) if matches!(e.status, 404 | 405) => {
            let me = api("/me", None).await?;
            let user = urlencoding(me["id"].as_str().unwrap_or_default());
            api(&format!("/users/{user}/playlists"), Some(&body)).await?
        }
        got => got?,
    };
    let id = pl["id"].as_str().unwrap_or_default().to_string();
    for chunk in uris.chunks(100) {
        let body = json!({ "uris": chunk });
        if let Err(e) = api(&format!("/playlists/{id}/items"), Some(&body)).await {
            if e.status != 404 {
                return Err(e.message);
            }
            api(&format!("/playlists/{id}/tracks"), Some(&body)).await?;
        }
    }
    let url = pl["external_urls"]["spotify"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| format!("https://open.spotify.com/playlist/{id}"));
    Ok((url, uris.len(), missing))
}

static SEP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+[-–—]\s+|\t").expect("sep"));
static NUM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(\d+) ").expect("num"));
static NUMBERED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\d+[.)]?\s+").expect("numbered"));
static DOTTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\d+(?:[.)]\s+|\t)").expect("dotted"));
static TIME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+\(?\d{1,2}:\d{2}(:\d{2})?\)?\s*$").expect("time"));
static LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(https?://|spotify:|[\w-]+(\.[\w-]+)+/)\S*$").expect("link")
});

/// „Wykonawca – Tytuł” po jednym w linii, bez numeracji i czasu na końcu, najwyżej 5000.
pub fn parse_track_list(text: &str) -> Vec<Song> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    // liczba bez kropki to numeracja tylko przy kolejnych 1, 2, 3…; inaczej to „50 Cent” albo „21 Savage”
    let bare: Vec<Option<u64>> = lines
        .iter()
        .map(|l| NUM.captures(l).and_then(|c| c[1].parse().ok()))
        .collect();
    let numbered = lines.len() > 1
        && bare.iter().enumerate().all(|(i, n)| match (n, bare[0]) {
            (Some(n), Some(first)) => *n == first + i as u64,
            _ => false,
        });
    let lead: &Regex = if numbered { &NUMBERED } else { &DOTTED };
    lines
        .iter()
        .map(|l| TIME.replace(&lead.replace(l, ""), "").trim().to_string())
        .filter(|l| !l.is_empty())
        .map(|l| {
            let parts: Vec<&str> = SEP.split(&l).collect();
            if parts.len() < 2 {
                return Song {
                    title: l.clone(),
                    ..Song::default()
                };
            }
            Song {
                artist: parts[0].trim().into(),
                title: parts[1..].join(" - ").trim().into(),
                duration_sec: None,
            }
        })
        .filter(|t| !t.title.is_empty())
        .take(5000)
        .collect()
}

/// Link to jedna linia wyglądająca jak adres; wszystko inne to wklejona lista utworów.
pub fn is_track_list_text(text: &str) -> bool {
    !LINK.is_match(text.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, artist: &str, dur: Option<f64>) -> Song {
        Song {
            title: title.into(),
            artist: artist.into(),
            duration_sec: dur,
        }
    }

    #[test]
    fn titles_lose_guests_versions_and_accents() {
        assert_eq!(normalize_title("Café (feat. Ana) [Official Video]"), "cafe");
        assert_eq!(normalize_title("Song - Remastered 2011"), "song");
        assert_eq!(normalize_title("Hello,   World!"), "hello world");
        assert_eq!(split_artists("Ana & Bob feat. Cy"), ["ana", "bob", "cy"]);
    }

    #[test]
    fn the_same_song_scores_above_the_threshold() {
        let s = song("Hello", "Adele", Some(295.0));
        let hit = score_match(&s, "Hello", &["Adele".into()], 295_000.0);
        let miss = score_match(&s, "Rolling in the Deep", &["Adele".into()], 228_000.0);
        assert!(
            hit >= MATCH_THRESHOLD && miss < MATCH_THRESHOLD,
            "{hit} {miss}"
        );
    }

    #[test]
    fn pkce_challenge_is_url_safe_sha256() {
        // wartość policzona niezależnie: base64.urlsafe_b64encode(hashlib.sha256(v).digest()) bez „=”
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFrWW-gFM"),
            "goDf1mMZfAwoYdbNJh_Ff4ZU1dkBZVXdNprUmqUVuiM"
        );
        assert_eq!(random(64).len(), 64);
    }

    #[test]
    fn pasted_lists_drop_numbering_but_keep_numeric_artists() {
        let got = parse_track_list("1. Adele - Hello 4:55\n2. Muse – Uprising");
        assert_eq!(
            got,
            [song("Hello", "Adele", None), song("Uprising", "Muse", None)]
        );
        let got = parse_track_list("50 Cent - In da Club\n21 Savage - a lot");
        assert_eq!(got[0].artist, "50 Cent");
        assert!(
            is_track_list_text("Adele - Hello")
                && !is_track_list_text(" https://open.spotify.com/x ")
        );
    }

    #[test]
    fn library_items_keep_only_real_tracks() {
        let items = json!([
            { "track": { "type": "track", "name": "A", "artists": [{ "name": "X" }, { "name": "Y" }], "duration_ms": 61_400 } },
            { "item": { "type": "episode", "name": "B" } },
            { "track": { "type": "track", "name": "C", "is_local": true } }
        ]);
        let got = tracks_of(items.as_array().unwrap());
        assert_eq!(got, [song("A", "X, Y", Some(61.0))]);
    }
}
