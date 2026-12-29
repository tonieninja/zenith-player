//! Własne serwery muzyki użytkownika: OpenSubsonic (Navidrome, Gonic, Ampache, Bandcamp), Jellyfin albo Plex.
//! Utwory grają oryginalnym plikiem przez lokalne proxy, więc hasło nie trafia do adresów w silniku ani w oknie.
mod archive;
mod jellyfin;
pub mod lossless;
mod plex;
mod subsonic;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Okładka z serwera: `server:<id okładki>` zamiast adresu, bo w adresie byłby klucz do konta.
pub const COVER: &str = "server:";
/// Strona albumu, wykonawcy albo playlisty z serwera: `srv:<rodzaj>:<id>`.
pub const PAGE: &str = "srv:";
const BANDCAMP: &str = "https://bandcamp.com/api/subsonic";
const API_SECS: u64 = 20;
const MAX_JSON: usize = 64 << 20;
const MAX_COVER: usize = 16 << 20;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Subsonic,
    Jellyfin,
    Plex,
}

/// Zapis logowania. Samego hasła tu nie ma: Subsonic dostaje md5 hasła z solą, a Jellyfin i Plex token.
#[derive(Serialize, Deserialize, Clone)]
struct Conn {
    kind: Kind,
    url: String,
    user: String,
    /// Sól tokenu; pusta przy kluczu API. Dla Jellyfin i Plex numer tego komputera, bo wspólny wylogowałby drugi.
    salt: String,
    token: String,
    #[serde(default)]
    user_id: String,
    name: String,
    /// Dołożony obok pierwszego: jego id mają z przodu `@<klucz>:`, a pierwszego zostały takie jak zawsze.
    #[serde(default)]
    extra: bool,
}

impl Conn {
    /// Ten sam adres i użytkownik dają ten sam klucz, więc po ponownym połączeniu utwory dalej grają.
    fn key(&self) -> String {
        crate::local_files::hash_id(&format!("{}|{}", self.url, self.user), 'S')
    }

    fn mark(&self, sid: &str) -> String {
        match self.extra && !sid.is_empty() {
            true => format!("@{}:{sid}", self.key()),
            false => sid.to_string(),
        }
    }

    fn mark_song(&self, mut s: Song) -> Song {
        for id in [&mut s.sid, &mut s.album_id, &mut s.artist_id, &mut s.cover] {
            *id = self.mark(id);
        }
        if self.url == BANDCAMP {
            // to API oddaje samo MP3, także na prośbę o oryginał
            (s.suffix, s.bits) = ("mp3".into(), 0);
        }
        s
    }

    fn mark_card(&self, mut v: Value) -> Value {
        let page = v["id"].as_str().and_then(|i| i.strip_prefix(PAGE));
        if let Some((kind, sid)) = page.and_then(|p| p.split_once(':')) {
            v["id"] = format!("{PAGE}{kind}:{}", self.mark(sid)).into();
        }
        if let Some(c) = v["cover"].as_str().and_then(|c| c.strip_prefix(COVER)) {
            v["cover"] = format!("{COVER}{}", self.mark(c)).into();
        }
        v
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Song {
    pub sid: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: String,
    pub artist_id: String,
    pub cover: String,
    pub secs: f64,
    /// Rozszerzenie oryginalnego pliku małymi literami.
    pub suffix: String,
    pub kbps: u32,
    pub bits: u32,
    pub rate: u32,
    /// Ścieżka pliku; tylko Plex podaje ją osobno od id.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub part: String,
}

impl Song {
    pub fn id(&self) -> String {
        crate::local_files::hash_id(&self.sid, 'S')
    }

    fn lossless(&self) -> bool {
        match self.suffix.as_str() {
            "flac" | "wav" | "wave" | "alac" => true,
            // AAC rzadko przekracza 320 kb/s, a głębię w bitach serwery wpisują mu tak samo jak ALAC
            "m4a" | "mp4" | "m4b" => self.kbps > 400,
            _ => false,
        }
    }

    /// Dekoder nie ma APE, WMA ani DSD; takie pliki serwer oddaje w mp3, bo inaczej by nie zagrały.
    fn playable(&self) -> bool {
        self.lossless()
            || matches!(
                self.suffix.as_str(),
                "m4a" | "mp4" | "m4b" | "mp3" | "ogg" | "oga" | "opus" | "aac" | "webm" | ""
            )
    }

    fn mime(&self) -> &'static str {
        match self.suffix.as_str() {
            _ if !self.playable() => "audio/mpeg",
            "flac" => "audio/flac",
            "wav" | "wave" => "audio/wav",
            "ogg" | "oga" | "opus" => "audio/ogg",
            "webm" => "audio/webm",
            "aac" => "audio/aac",
            "alac" | "m4a" | "mp4" | "m4b" => "audio/mp4",
            _ => "audio/mpeg",
        }
    }

    fn track(&self) -> Value {
        let mut t = json!({
            "id": self.id(), "type": "track", "title": self.title, "artist": self.artist, "cover": "",
        });
        let mut put = |k: &str, v: &str, page: &str| {
            if !v.is_empty() {
                t[k] = format!("{page}{v}").into();
            }
        };
        put("album", &self.album, "");
        put("albumId", &self.album_id, "srv:album:");
        put("artistId", &self.artist_id, "srv:artist:");
        if self.secs > 0.0 {
            t["durationSec"] = self.secs.round().into();
        }
        t
    }
}

/// Album, wykonawca albo playlista jako karta; `kind` to też rodzaj strony.
fn card(kind: &str, sid: &str, title: &str, sub: &str, cover: &str) -> Value {
    let cover = match cover {
        "" => String::new(),
        c => format!("{COVER}{c}"),
    };
    json!({ "id": format!("{PAGE}{kind}:{sid}"), "type": kind, "title": title, "artist": sub, "cover": cover })
}

/// 10 znaków skrótu i „S”: 11 jak id z YouTube, które nigdy nie kończy się na „S” (zob. `local_files`).
pub fn is_server_id(id: &str) -> bool {
    crate::downloads::valid_id(id) && id.ends_with('S')
}

pub fn migrate(c: &Connection) {
    // kolejka, kolekcje i historia trzymają samo id, a plik na serwerze ma swoje
    let _ = c.execute_batch(
        "CREATE TABLE IF NOT EXISTS server_tracks(id TEXT PRIMARY KEY, song TEXT NOT NULL)",
    );
}

fn remember_in(c: &Connection, songs: &[Song]) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    {
        let mut q = tx.prepare("INSERT OR REPLACE INTO server_tracks(id, song) VALUES(?1, ?2)")?;
        for s in songs {
            q.execute(params![
                s.id(),
                serde_json::to_string(s).unwrap_or_default()
            ])?;
        }
    }
    tx.commit()
}

fn recall_in(c: &Connection, id: &str) -> rusqlite::Result<Option<Song>> {
    let raw: Option<String> = c
        .query_row("SELECT song FROM server_tracks WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(raw.and_then(|r| serde_json::from_str(&r).ok()))
}

/// Zapamiętuje utwory i oddaje je jako pozycje list aplikacji.
async fn tracks(songs: Vec<Song>) -> Vec<Value> {
    let work = move || {
        if let Err(e) = crate::db::with(|c| remember_in(c, &songs)) {
            crate::diag::warn(format!("[server] songs not remembered: {e}"));
        }
        songs.iter().map(Song::track).collect()
    };
    crate::rt::spawn_blocking(work).await.unwrap_or_default()
}

/// Utwór z serwera po naszym id; czyta bazę, więc tylko poza wątkiem okna.
fn song_of(id: &str) -> Option<Song> {
    if is_server_id(id) {
        return crate::db::with_read(|c| recall_in(c, id)).ok().flatten();
    }
    lossless::song(id)
}

static CONNS: Mutex<Vec<Arc<Conn>>> = Mutex::new(Vec::new());

fn conns() -> Vec<Arc<Conn>> {
    CONNS.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn set_conns(all: Vec<Arc<Conn>>) {
    *CONNS.lock().unwrap_or_else(|p| p.into_inner()) = all;
    lossless::clear();
}

/// Serwer, z którego pochodzi id, i samo id bez jego klucza.
fn owner(sid: &str) -> Option<(Arc<Conn>, &str)> {
    owner_in(&conns(), sid)
}

fn owner_in<'a>(all: &[Arc<Conn>], sid: &'a str) -> Option<(Arc<Conn>, &'a str)> {
    let marked = sid.strip_prefix('@').and_then(|r| r.split_once(':'));
    let mine = |c: &&Arc<Conn>| match marked {
        Some((key, _)) => c.key() == key,
        // jedyny serwer mógł przyjść na miejsce odłączonego, z tymi samymi utworami pod nowym adresem
        None => !c.extra || all.len() == 1,
    };
    let c = all.iter().find(mine)?.clone();
    Some((c, marked.map_or(sid, |(_, id)| id)))
}

/// Serwer utworu i utwór z takim id, jakie ten serwer zna.
fn at_owner(song: &Song) -> Option<(Arc<Conn>, Song)> {
    let (c, sid) = owner(&song.sid)?;
    let sid = sid.to_string();
    Some((
        c,
        Song {
            sid,
            ..song.clone()
        },
    ))
}

fn path() -> Option<PathBuf> {
    let dir = crate::host::data_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("server.bin"))
}

// zamyka się, gdy zapisane logowanie jest wczytane; do tego czasu czeka utwór wznowiony przy starcie
static READY: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(0);

// jeden serwer zapisuje się jak przed 5.2, żeby starsza wersja też go wczytała
#[derive(Deserialize)]
#[serde(untagged)]
enum Saved {
    One(Conn),
    Many(Vec<Conn>),
}

fn save(all: &[Arc<Conn>]) -> Result<(), String> {
    let path = path().ok_or("no app data dir")?;
    let all: Vec<&Conn> = all.iter().map(|c| &**c).collect();
    let body = match all[..] {
        [] => return std::fs::remove_file(path).map_err(|e| e.to_string()),
        [one] => serde_json::to_string(one),
        _ => serde_json::to_string(&all),
    };
    crate::secret_store::write_session(&path, &body.map_err(|e| e.to_string())?)
}

/// Czyta zapisane logowanie; odszyfrowanie i dysk, więc w tle przy starcie.
pub fn init() {
    if let Some(p) = path().filter(|p| p.is_file()) {
        match crate::secret_store::load_json(&p) {
            Ok(Some(Saved::Many(all))) => set_conns(all.into_iter().map(Arc::new).collect()),
            Ok(Some(Saved::One(c))) => set_conns(vec![Arc::new(c)]),
            Ok(None) => {}
            Err(e) => crate::diag::warn(format!("[server] saved login unreadable: {e}")),
        }
    }
    READY.close();
}

async fn loaded() {
    let _ = tokio::time::timeout(Duration::from_secs(10), READY.acquire()).await;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub key: String,
    pub url: String,
    pub user: String,
    pub name: String,
    /// Zwykłe http poza siecią domową: hasło i muzyka idą otwartym tekstem.
    pub exposed: bool,
}

pub fn status() -> Vec<Status> {
    let of = |c: &Arc<Conn>| Status {
        key: c.key(),
        url: c.url.clone(),
        user: c.user.clone(),
        name: c.name.clone(),
        exposed: exposed(&c.url),
    };
    conns().iter().map(of).collect()
}

/// To samo co `status`, ale przy starcie czeka na wczytanie zapisanych logowań.
pub async fn servers() -> Vec<Status> {
    loaded().await;
    status()
}

pub fn connected() -> bool {
    !conns().is_empty()
}

/// Adres, pod którym hasło i muzyka szłyby przez internet otwartym tekstem.
pub fn risky(raw: &str) -> bool {
    address(raw).is_some_and(|u| exposed(&u))
}

fn at_home(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|u| crate::in_home_network(&u))
}

fn exposed(url: &str) -> bool {
    url.starts_with("http://") && !at_home(url)
}

/// Adres z pola: bez protokołu w domu zwykłe http, dalej https; bez ukośnika, zapytania i loginu w adresie.
fn address(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let full = if raw.contains("://") {
        raw.to_string()
    } else if at_home(&format!("http://{raw}")) {
        format!("http://{raw}")
    } else {
        format!("https://{raw}")
    };
    let u = url::Url::parse(&full).ok()?;
    let plain = u.username().is_empty() && u.password().is_none();
    if !matches!(u.scheme(), "http" | "https") || !plain || u.host_str().is_none() {
        return None;
    }
    if matches!(u.host_str(), Some("bandcamp.com" | "www.bandcamp.com")) {
        return Some(BANDCAMP.into());
    }
    let path = u.path().trim_end_matches('/');
    let path = path.strip_suffix("/rest").unwrap_or(path);
    Some(format!("{}{path}", u.origin().ascii_serialization()))
}

/// Sprawdza login i zapisuje go w sejfie obok pozostałych serwerów. Bez użytkownika `pass` to klucz API serwera OpenSubsonic.
/// Błąd: `address`, `login`, `connect`, `token`, `unsupported` albo treść od serwera.
pub async fn connect(raw: &str, user: &str, pass: &str) -> Result<(), String> {
    let url = address(raw).ok_or("address")?;
    let (user, pass) = (user.trim(), pass.trim());
    if pass.is_empty() && user.is_empty() {
        return Err("login".into());
    }
    // Plex na /rest odpowiada 401 jak przy złym haśle, więc rozpoznajemy go wcześniej
    let mut c = match plex::here(&url).await {
        Some(server) => plex::login(&url, user, pass, server).await?,
        None => match subsonic::login(&url, user, pass).await {
            // Jellyfin nie zna /rest i oddaje tam 404 albo swoją stronę
            Err(e) if e == "unsupported" || e.starts_with("http ") => {
                jellyfin::login(&url, user, pass).await?
            }
            r => r?,
        },
    };
    let mut all = conns();
    match all.iter().position(|o| o.key() == c.key()) {
        Some(i) => {
            c.extra = all[i].extra;
            all[i] = Arc::new(c);
        }
        None => {
            c.extra = all.iter().any(|o| !o.extra);
            all.push(Arc::new(c));
        }
    }
    let saved = all.clone();
    crate::rt::spawn_blocking(move || save(&saved))
        .await
        .map_err(|e| e.to_string())??;
    set_conns(all);
    Ok(())
}

/// Czy zapisany login do tego serwera dalej działa.
pub async fn check(key: &str) -> Result<(), String> {
    let c = conns().into_iter().find(|c| c.key() == key);
    ping(&*c.ok_or("login")?).await
}

async fn ping(c: &Conn) -> Result<(), String> {
    match c.kind {
        Kind::Subsonic => subsonic::ping(c).await.map(drop),
        Kind::Jellyfin => jellyfin::ping(c).await,
        Kind::Plex => plex::ping(c).await,
    }
}

pub fn disconnect(key: &str) {
    let (gone, left): (Vec<_>, Vec<_>) = conns().into_iter().partition(|c| c.key() == key);
    for c in gone.into_iter().filter(|c| c.kind == Kind::Jellyfin) {
        crate::rt::spawn(async move { jellyfin::logout(&c).await });
    }
    set_conns(left.clone());
    crate::rt::spawn_blocking(move || {
        if let Err(e) = save(&left) {
            crate::diag::warn(format!("[server] logins not saved: {e}"));
        }
    });
}

fn http(url: &str) -> Result<&'static reqwest::Client, String> {
    static HOME: OnceLock<reqwest::Client> = OnceLock::new();
    static NET: OnceLock<reqwest::Client> = OnceLock::new();
    let home = at_home(url);
    crate::stream_proxy::cached_client(if home { &HOME } else { &NET }, || {
        crate::win_proxy::wait();
        let b = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .read_timeout(Duration::from_secs(30))
            .user_agent("Zenith");
        // proxy z ustawień nie zna komputerów w domu
        if home { b.no_proxy() } else { b }.build()
    })
    .ok_or_else(|| "connect".into())
}

/// Odpowiedź JSON z limitem czasu; 401 i 403 to zły login.
async fn json_of(req: reqwest::RequestBuilder, secs: u64) -> Result<Value, String> {
    let r = send(req.timeout(Duration::from_secs(secs))).await?;
    let b = crate::rules::body(r, MAX_JSON).await;
    b.and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
        .map_err(|_| "unsupported".to_string())
}

async fn send(req: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
    let r = req.send().await.map_err(|e| {
        // adres zapytania niesie token, więc do dziennika idzie sam powód
        crate::diag::debug(format!("[server] {}", e.without_url()));
        "connect".to_string()
    })?;
    match r.status().as_u16() {
        401 | 403 => Err("login".into()),
        _ if r.status().is_success() => Ok(r),
        n => Err(format!("http {n}")),
    }
}

/// Lista z odpowiedzi; część serwerów jedną pozycję podaje bez tablicy.
fn list(v: &Value) -> &[Value] {
    match v {
        Value::Array(a) => a,
        Value::Object(_) => std::slice::from_ref(v),
        _ => &[],
    }
}

/// Tekst albo liczba: Gonic i starsze serwery podają id liczbą.
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

pub const PAGE_LEN: usize = 500;

/// Zakładka biblioteki: `albums`, `artists`, `playlists` albo `starred`; tylko albumy przychodzą stronami.
pub async fn browse(key: &str, what: &str, offset: usize) -> Result<Vec<Value>, String> {
    let c = conns().into_iter().find(|c| c.key() == key);
    let c = c.ok_or("login")?;
    if what == "starred" {
        let songs = match c.kind {
            Kind::Subsonic => subsonic::starred(&c).await?,
            Kind::Jellyfin => jellyfin::starred(&c).await?,
            Kind::Plex => plex::starred(&c).await?,
        };
        return Ok(tracks(songs.into_iter().map(|s| c.mark_song(s)).collect()).await);
    }
    let cards = match c.kind {
        Kind::Subsonic => subsonic::browse(&c, what, offset).await,
        Kind::Jellyfin => jellyfin::browse(&c, what, offset).await,
        Kind::Plex => plex::browse(&c, what, offset).await,
    }?;
    Ok(cards.into_iter().map(|v| c.mark_card(v)).collect())
}

/// Utwory strony `srv:…` w kształcie odpowiedzi `collection_native`.
pub async fn collection(id: &str) -> Result<Value, String> {
    let (kind, sid) = id
        .strip_prefix(PAGE)
        .and_then(|r| r.split_once(':'))
        .ok_or("bad id")?;
    let songs = if kind == archive::KIND {
        archive::songs(sid).await?
    } else {
        loaded().await;
        let (c, sid) = owner(sid).ok_or("login")?;
        let songs = match c.kind {
            Kind::Subsonic => subsonic::songs(&c, kind, sid).await?,
            Kind::Jellyfin => jellyfin::songs(&c, kind, sid).await?,
            Kind::Plex => plex::songs(&c, kind, sid).await?,
        };
        songs.into_iter().map(|s| c.mark_song(s)).collect()
    };
    let items = tracks(songs).await;
    Ok(json!({ "status": if items.is_empty() { "empty" } else { "ok" }, "items": items }))
}

/// Koncerty z archive.org jako karty albumów; link do koncertu daje ten jeden.
pub async fn concerts(query: &str) -> Result<Vec<Value>, String> {
    archive::search(query).await
}

/// Czy to link do nagrania z archive.org.
pub fn is_concert_link(text: &str) -> bool {
    archive::item_of(text).is_some()
}

/// Wyniki ze wszystkich serwerów naraz: najpierw utwory, za nimi albumy i wykonawcy.
/// Błąd dopiero, gdy nie odpowiedział żaden.
pub async fn search(query: &str) -> Result<Vec<Value>, String> {
    let asks = conns().into_iter().map(|c| async move {
        let got = find(&c, query, 60, API_SECS).await;
        got.inspect_err(|e| crate::diag::warn(format!("[server] {} not searched: {e}", c.name)))
    });
    let (mut songs, mut cards, mut answered) = (Vec::new(), Vec::new(), false);
    let mut why = String::from("login");
    for got in futures_util::future::join_all(asks).await {
        match got {
            Ok((s, c)) => {
                songs.extend(s);
                cards.extend(c);
                answered = true;
            }
            Err(e) => why = e,
        }
    }
    if !answered {
        return Err(why);
    }
    let mut out = tracks(songs).await;
    out.extend(cards);
    Ok(out)
}

async fn find(
    c: &Conn,
    query: &str,
    n: usize,
    secs: u64,
) -> Result<(Vec<Song>, Vec<Value>), String> {
    let (songs, cards) = match c.kind {
        Kind::Subsonic => subsonic::search(c, query, n, secs).await?,
        Kind::Jellyfin => jellyfin::search(c, query, n, secs).await?,
        Kind::Plex => plex::search(c, query, n, secs).await?,
    };
    Ok((
        songs.into_iter().map(|s| c.mark_song(s)).collect(),
        cards.into_iter().map(|v| c.mark_card(v)).collect(),
    ))
}

/// Oryginalny obrazek okładki `server:…` albo utworu z serwera.
pub async fn cover(sid: &str, px: u32) -> Option<Vec<u8>> {
    // strona albumu prosi o tę samą okładkę dla każdego wiersza naraz
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let _slot = SLOTS.acquire().await;
    let req = if let Some(item) = sid.strip_prefix(archive::TAG) {
        archive::cover(item)
    } else {
        loaded().await;
        let (c, sid) = owner(sid)?;
        match c.kind {
            Kind::Subsonic => subsonic::cover(&c, sid, px),
            Kind::Jellyfin => jellyfin::cover(&c, sid, px),
            Kind::Plex => plex::cover(&c, sid, px),
        }
    };
    let r = send(req.ok()?.timeout(Duration::from_secs(API_SECS)))
        .await
        .ok()?;
    crate::rules::body(r, MAX_COVER).await.ok()
}

/// Rodzaj pliku, który odda `open`; czyta bazę.
pub fn mime(id: &str) -> Option<&'static str> {
    song_of(id).map(|s| s.mime())
}

/// Rodzaj pliku jak `mime` i czy jest bezstratny; czyta bazę.
pub fn kind_of(id: &str) -> Option<(&'static str, bool)> {
    let s = song_of(id)?;
    Some((s.mime(), s.lossless()))
}

/// Id okładki utworu z serwera; czyta bazę.
pub fn cover_of(id: &str) -> Option<String> {
    song_of(id).map(|s| s.cover).filter(|c| !c.is_empty())
}

/// Adres utworu z serwera w lokalnym proxy.
pub async fn stream_url(id: &str) -> Option<String> {
    if !is_server_id(id) {
        return None;
    }
    let own = id.to_string();
    let song = crate::rt::spawn_blocking(move || song_of(&own)).await;
    let song = song.ok().flatten()?;
    if !song.sid.starts_with(archive::TAG) {
        loaded().await;
        owner(&song.sid)?;
    }
    crate::stream_proxy::ensure_ready().await.ok()?;
    crate::stream_proxy::server_url(id)
}

/// Plik utworu z serwera, od podanego zakresu; woła to tylko lokalne proxy.
pub async fn open(id: &str, range: Option<&str>) -> Result<reqwest::Response, String> {
    let id = id.to_string();
    let song = crate::rt::spawn_blocking(move || song_of(&id)).await;
    let song = song.ok().flatten().ok_or("http 404")?;
    if song.sid.starts_with(archive::TAG) {
        return fetch(archive::stream(&song)?, range).await;
    }
    let (c, song) = at_owner(&song).ok_or("login")?;
    open_song(&c, &song, range).await
}

async fn open_song(
    c: &Conn,
    song: &Song,
    range: Option<&str>,
) -> Result<reqwest::Response, String> {
    let req = match c.kind {
        Kind::Subsonic => subsonic::stream(c, song),
        Kind::Jellyfin => jellyfin::stream(c, song),
        Kind::Plex => plex::stream(c, song),
    }?;
    fetch(req, range).await
}

async fn fetch(
    req: reqwest::RequestBuilder,
    range: Option<&str>,
) -> Result<reqwest::Response, String> {
    // skompresowana odpowiedź nie miałaby Content-Length, z którego silnik liczy rozmiar pliku
    let mut req = req.header(reqwest::header::ACCEPT_ENCODING, "identity");
    if let Some(r) = range {
        req = req.header(reqwest::header::RANGE, r);
    }
    let r = send(req).await?;
    // Subsonic odmawia kodem 200 z JSON-em, a ten zapisałby się na dysku jako utwór
    let kind = r.headers().get(reqwest::header::CONTENT_TYPE);
    let kind = kind.and_then(|v| v.to_str().ok()).unwrap_or("");
    if ["json", "xml", "html"].iter().any(|k| kind.contains(k)) {
        return Err("unsupported".into());
    }
    Ok(r)
}

/// Zgłasza serwerowi start (`done` false) albo pełne odsłuchanie; utwory spoza serwera pomija.
pub fn report(id: &str, done: bool, started_ms: u64) {
    if !connected() {
        return;
    }
    let id = id.to_string();
    crate::rt::spawn(async move {
        let song = crate::rt::spawn_blocking(move || song_of(&id)).await;
        let song = song.ok().flatten();
        let song = song.filter(|s| !s.sid.starts_with(archive::TAG));
        let Some((c, s)) = song.and_then(|s| at_owner(&s)) else {
            return;
        };
        // beta Bandcampa nie opisuje zgłoszeń, więc ich nie dostaje; włączyć, gdy je opisze
        if c.url == BANDCAMP {
            return;
        }
        let sent = match c.kind {
            Kind::Subsonic => subsonic::report(&c, &s.sid, done, started_ms).await,
            Kind::Jellyfin => jellyfin::report(&c, &s, done).await,
            Kind::Plex => plex::report(&c, &s, done).await,
        };
        if let Err(e) = sent {
            crate::diag::warn(format!("[server] play not reported: {e}"));
        }
    });
}
