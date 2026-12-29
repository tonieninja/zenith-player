//! Plex: logowanie kontem plex.tv, dalej token w nagłówku; bez nazwy użytkownika hasłem jest sam token.
use super::{card, http, json_of, list, send, text, Conn, Kind, Song, API_SECS, PAGE_LEN};
use serde_json::Value;

const ACCOUNT: &str = "https://plex.tv/api/v2";
const ALBUM: &str = "9";
const ARTIST: &str = "8";
const TRACK: &str = "10";

fn signed(device: &str, token: &str, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    let req = req
        .header("Accept", "application/json")
        .header("X-Plex-Client-Identifier", device)
        .header("X-Plex-Product", "Zenith")
        .header("X-Plex-Version", env!("CARGO_PKG_VERSION"));
    let mut t = match reqwest::header::HeaderValue::from_str(token) {
        Ok(t) if !token.is_empty() => t,
        _ => return req,
    };
    t.set_sensitive(true);
    req.header("X-Plex-Token", t)
}

fn get(c: &Conn, path: &str, q: &[(&str, &str)]) -> Result<reqwest::RequestBuilder, String> {
    let req = http(&c.url)?.get(format!("{}{path}", c.url)).query(q);
    Ok(signed(&c.salt, &c.token, req))
}

/// Numer i wersja serwera, gdy pod adresem stoi Plex; pytanie nie wymaga logowania.
pub(super) async fn here(url: &str) -> Option<(String, String)> {
    let req = http(url).ok()?.get(format!("{url}/identity"));
    let v = json_of(req.header("Accept", "application/json"), 8).await;
    let v = v.ok()?["MediaContainer"].take();
    let id = v["machineIdentifier"].as_str()?.to_string();
    Some((id, v["version"].as_str().unwrap_or("").to_string()))
}

pub(super) async fn login(
    url: &str,
    user: &str,
    pass: &str,
    (machine, version): (String, String),
) -> Result<Conn, String> {
    let version = version.split('-').next().unwrap_or("");
    let mut c = Conn {
        kind: Kind::Plex,
        url: url.into(),
        user: user.into(),
        salt: crate::remote::random_hex(16).ok_or("no randomness")?,
        token: pass.into(),
        user_id: String::new(),
        name: format!("Plex {version}").trim().to_string(),
        extra: false,
    };
    if !user.is_empty() {
        c.token = account_token(&c.salt, user, pass, &machine).await?;
    }
    ping(&c).await?;
    Ok(c)
}

/// Cudzy, udostępniony serwer nie przyjmuje tokenu konta, tylko swój własny z listy urządzeń.
async fn account_token(dev: &str, user: &str, pass: &str, machine: &str) -> Result<String, String> {
    let net = http(ACCOUNT)?;
    let form = [("login", user), ("password", pass), ("rememberMe", "true")];
    let req = net.post(format!("{ACCOUNT}/users/signin")).form(&form);
    let me = json_of(signed(dev, "", req), 15).await?;
    let token = text(&me["authToken"]);
    if token.is_empty() {
        return Err("login".into());
    }
    let q = [("includeHttps", "1"), ("includeRelay", "1")];
    let req = net.get(format!("{ACCOUNT}/resources")).query(&q);
    let all = json_of(signed(dev, &token, req), 15).await?;
    let own = list(&all)
        .iter()
        .find(|r| r["clientIdentifier"] == machine)
        .map(|r| text(&r["accessToken"]));
    Ok(own.filter(|t| !t.is_empty()).unwrap_or(token))
}

pub(super) async fn ping(c: &Conn) -> Result<(), String> {
    json_of(get(c, "/library/sections", &[])?, 12)
        .await
        .map(drop)
}

async fn items(c: &Conn, path: &str, q: &[(&str, &str)], secs: u64) -> Result<Vec<Value>, String> {
    let mut v = json_of(get(c, path, q)?, secs).await?["MediaContainer"].take();
    if !v.is_object() {
        return Err("unsupported".into());
    }
    Ok(match v["Metadata"].take() {
        Value::Array(a) => a,
        _ => Vec::new(),
    })
}

fn first(v: &Value, keys: &[&str]) -> String {
    keys.iter()
        .map(|k| text(&v[*k]))
        .find(|t| !t.is_empty())
        .unwrap_or_default()
}

pub(super) fn song(v: &Value) -> Song {
    let media = &v["Media"][0];
    let part = &media["Part"][0];
    let audio = list(&part["Stream"]).iter().find(|s| s["streamType"] == 2);
    let n = |k: &str| audio.and_then(|a| a[k].as_u64()).unwrap_or(0) as u32;
    Song {
        sid: text(&v["ratingKey"]),
        title: text(&v["title"]),
        artist: first(v, &["originalTitle", "grandparentTitle"]),
        album: text(&v["parentTitle"]),
        album_id: text(&v["parentRatingKey"]),
        artist_id: text(&v["grandparentRatingKey"]),
        cover: first(v, &["thumb", "parentThumb", "grandparentThumb"]),
        secs: v["duration"].as_f64().unwrap_or(0.0) / 1000.0,
        // ALAC siedzi w mp4 i sam kontener ukryłby, że to wersja bezstratna
        suffix: match media["audioCodec"].as_str() {
            Some("alac") => "alac".into(),
            _ => first(media, &["container", "audioCodec"]).to_lowercase(),
        },
        kbps: media["bitrate"].as_u64().unwrap_or(0) as u32,
        bits: n("bitDepth"),
        rate: n("samplingRate"),
        part: text(&part["key"]),
    }
}

fn page(kind: &str, v: &Value) -> Value {
    let artist = if kind == "album" { "parentTitle" } else { "" };
    let cover = first(v, &["thumb", "composite"]);
    let (id, title) = (text(&v["ratingKey"]), text(&v["title"]));
    card(kind, &id, &title, &text(&v[artist]), &cover)
}

pub(super) async fn browse(c: &Conn, what: &str, offset: usize) -> Result<Vec<Value>, String> {
    let (start, size) = (offset.to_string(), PAGE_LEN.to_string());
    let (kind, path, q) = match what {
        "albums" => {
            let q = vec![
                ("type", ALBUM),
                ("sort", "addedAt:desc"),
                ("X-Plex-Container-Start", start.as_str()),
                ("X-Plex-Container-Size", size.as_str()),
            ];
            ("album", "/library/all", q)
        }
        "artists" => {
            let q = vec![("type", ARTIST), ("sort", "titleSort:asc")];
            ("artist", "/library/all", q)
        }
        _ => ("playlist", "/playlists", vec![("playlistType", "audio")]),
    };
    let all = items(c, path, &q, API_SECS).await?;
    Ok(all.iter().map(|v| page(kind, v)).collect())
}

fn only_songs(all: &[Value]) -> Vec<Song> {
    let audio = all.iter().filter(|v| v["type"] == "track");
    audio.map(song).collect()
}

/// Serduszko w Plexie to pięć gwiazdek, zapisane jako 10; cztery też znaczą „lubię”.
pub(super) async fn starred(c: &Conn) -> Result<Vec<Song>, String> {
    let q = [("type", TRACK), ("userRating>>", "7")];
    Ok(only_songs(&items(c, "/library/all", &q, API_SECS).await?))
}

pub(super) async fn songs(c: &Conn, kind: &str, id: &str) -> Result<Vec<Song>, String> {
    let id = number(id)?;
    let path = match kind {
        "playlist" => format!("/playlists/{id}/items"),
        "album" => format!("/library/metadata/{id}/children"),
        _ => format!("/library/metadata/{id}/allLeaves"),
    };
    Ok(only_songs(&items(c, &path, &[], 30).await?))
}

/// Id wchodzi do ścieżki adresu, a kolekcja mogła przyjść z cudzej kopii zapasowej.
fn number(id: &str) -> Result<&str, String> {
    let ok = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
    ok.then_some(id).ok_or_else(|| "bad id".into())
}

/// Ścieżka pliku albo okładki z odpowiedzi serwera; pełny adres kazałby mu pytać obcą stronę.
fn inside(path: &str) -> Result<&str, String> {
    let known = ["/library/", "/playlists/"]
        .iter()
        .any(|p| path.starts_with(p));
    let ok = known && !path.contains("..") && !path.contains(['?', '#', '\\', '%']);
    ok.then_some(path).ok_or_else(|| "bad id".into())
}

pub(super) async fn search(
    c: &Conn,
    query: &str,
    songs: usize,
    secs: u64,
) -> Result<(Vec<Song>, Vec<Value>), String> {
    let n = songs.to_string();
    let req = get(c, "/hubs/search", &[("query", query), ("limit", &n)])?;
    let v = json_of(req, secs).await?;
    let hubs = list(&v["MediaContainer"]["Hub"]);
    let of = |kind: &'static str| {
        let hubs = hubs.iter().filter(move |h| h["type"] == kind);
        hubs.flat_map(|h| list(&h["Metadata"]))
    };
    let albums = of("album").map(|a| page("album", a));
    let cards = albums.chain(of("artist").map(|a| page("artist", a)));
    Ok((of("track").map(song).collect(), cards.collect()))
}

pub(super) fn cover(c: &Conn, path: &str, px: u32) -> Result<reqwest::RequestBuilder, String> {
    let px = px.to_string();
    let q = [
        ("url", inside(path)?),
        ("width", &px),
        ("height", &px),
        ("minSize", "1"),
    ];
    get(c, "/photo/:/transcode", &q)
}

pub(super) fn stream(c: &Conn, s: &Song) -> Result<reqwest::RequestBuilder, String> {
    if s.playable() {
        return get(c, inside(&s.part)?, &[]);
    }
    let path = format!("/library/metadata/{}", number(&s.sid)?);
    let q = [
        ("path", path.as_str()),
        ("mediaIndex", "0"),
        ("partIndex", "0"),
        ("protocol", "http"),
        ("directPlay", "0"),
        ("musicBitrate", "320"),
    ];
    get(c, "/music/:/transcode/universal/start.mp3", &q)
}

pub(super) async fn report(c: &Conn, s: &Song, done: bool) -> Result<(), String> {
    let id = number(&s.sid)?;
    let (key, ms) = (
        format!("/library/metadata/{id}"),
        ((s.secs * 1000.0) as u64).to_string(),
    );
    let library = ("identifier", "com.plexapp.plugins.library");
    let req = match done {
        true => get(c, "/:/scrobble", &[("key", id), library]),
        false => {
            let q = [
                ("ratingKey", id),
                ("key", key.as_str()),
                library,
                ("state", "playing"),
                ("time", "0"),
                ("duration", ms.as_str()),
            ];
            get(c, "/:/timeline", &q)
        }
    }?;
    send(req.timeout(std::time::Duration::from_secs(API_SECS)))
        .await
        .map(drop)
}
