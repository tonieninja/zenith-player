//! OpenSubsonic: Navidrome, Gonic, Ampache, Airsonic i reszta z adresem /rest.
use super::{card, http, json_of, list, text, Conn, Kind, Song, API_SECS, PAGE_LEN};
use futures_util::StreamExt;
use md5::{Digest, Md5};
use serde_json::Value;

// tyle albumów wykonawcy dociąga jego strona; każdy to osobne zapytanie
const ARTIST_ALBUMS: usize = 100;

fn token(pass: &str, salt: &str) -> String {
    let sum = Md5::new().chain_update(pass).chain_update(salt).finalize();
    sum.iter().map(|b| format!("{b:02x}")).collect()
}

fn request(c: &Conn, method: &str, q: &[(&str, &str)]) -> Result<reqwest::RequestBuilder, String> {
    let req = http(&c.url)?.get(format!("{}/rest/{method}.view", c.url));
    // z kluczem API nazwa użytkownika jest błędem (43)
    let auth: &[(&str, &str)] = match c.salt.is_empty() {
        true => &[("apiKey", &c.token)],
        false => &[("u", &c.user), ("t", &c.token), ("s", &c.salt)],
    };
    Ok(req
        .query(auth)
        .query(&[("v", "1.16.1"), ("c", "Zenith"), ("f", "json")])
        .query(q))
}

async fn call(c: &Conn, method: &str, q: &[(&str, &str)], secs: u64) -> Result<Value, String> {
    body(json_of(request(c, method, q)?, secs).await?)
}

fn body(mut v: Value) -> Result<Value, String> {
    let r = v["subsonic-response"].take();
    if !r.is_object() {
        return Err("unsupported".into());
    }
    if r["status"] == "ok" {
        return Ok(r);
    }
    Err(match r["error"]["code"].as_i64() {
        Some(40 | 44) => "login".into(),
        // serwer nie przyjmuje hasła w tej postaci (np. konta LDAP), zostaje klucz API
        Some(41..=43) => "token".into(),
        _ => match r["error"]["message"].as_str() {
            Some(m) => m.chars().take(200).collect(),
            None => "unsupported".into(),
        },
    })
}

pub(super) async fn login(url: &str, user: &str, pass: &str) -> Result<Conn, String> {
    let salt = match user.is_empty() {
        true => String::new(),
        false => crate::remote::random_hex(8).ok_or("no randomness")?,
    };
    let mut c = Conn {
        kind: Kind::Subsonic,
        url: url.into(),
        user: user.into(),
        token: match user.is_empty() {
            true => pass.into(),
            false => token(pass, &salt),
        },
        salt,
        user_id: String::new(),
        name: String::new(),
        extra: false,
    };
    c.name = ping(&c).await?;
    Ok(c)
}

/// Nazwa i wersja serwera, np. „Navidrome 0.55.2”.
pub(super) async fn ping(c: &Conn) -> Result<String, String> {
    let r = call(c, "ping", &[], 12).await?;
    let kind = r["type"].as_str().unwrap_or("Subsonic");
    if kind == "BandcampServer" {
        // Bandcamp odpowiada na ping także bez konta, a zły login zdradza dopiero błędem 500
        let q = [("type", "newest"), ("size", "1")];
        let r = call(c, "getAlbumList2", &q, API_SECS).await;
        r.map_err(|e| if e == "http 500" { "login".into() } else { e })?;
        return Ok("Bandcamp".into());
    }
    let version = r["serverVersion"].as_str().unwrap_or("");
    let version = version.split([' ', '(']).next().unwrap_or("");
    let mut name: String = kind.chars().take(1).flat_map(char::to_uppercase).collect();
    name.extend(kind.chars().skip(1));
    Ok(format!("{name} {version}").trim().to_string())
}

pub(super) fn song(v: &Value) -> Song {
    let n = |k: &str| v[k].as_u64().unwrap_or(0) as u32;
    Song {
        sid: text(&v["id"]),
        title: text(&v["title"]),
        // „A, B” z OpenSubsonic; `artist` bywa samym głównym wykonawcą
        artist: match v["displayArtist"].as_str().filter(|a| !a.is_empty()) {
            Some(a) => a.into(),
            None => text(&v["artist"]),
        },
        album: text(&v["album"]),
        album_id: text(&v["albumId"]),
        artist_id: text(&v["artistId"]),
        cover: text(&v["coverArt"]),
        secs: v["duration"].as_f64().unwrap_or(0.0),
        suffix: text(&v["suffix"]).to_lowercase(),
        kbps: n("bitRate"),
        bits: n("bitDepth"),
        rate: n("samplingRate"),
        part: String::new(),
    }
}

fn songs_of(v: &Value) -> Vec<Song> {
    let playable = |v: &&Value| v["isDir"] != true && v["isVideo"] != true;
    list(v).iter().filter(playable).map(song).collect()
}

fn album(v: &Value) -> Value {
    let name = match text(&v["name"]) {
        n if n.is_empty() => text(&v["title"]),
        n => n,
    };
    card(
        "album",
        &text(&v["id"]),
        &name,
        &text(&v["artist"]),
        &text(&v["coverArt"]),
    )
}

fn artist(v: &Value) -> Value {
    card(
        "artist",
        &text(&v["id"]),
        &text(&v["name"]),
        "",
        &text(&v["coverArt"]),
    )
}

pub(super) async fn browse(c: &Conn, what: &str, offset: usize) -> Result<Vec<Value>, String> {
    Ok(match what {
        "albums" => {
            let (size, offset) = (PAGE_LEN.to_string(), offset.to_string());
            let q = [("type", "newest"), ("size", &size), ("offset", &offset)];
            let r = call(c, "getAlbumList2", &q, API_SECS).await?;
            list(&r["albumList2"]["album"]).iter().map(album).collect()
        }
        "artists" => {
            let r = call(c, "getArtists", &[], API_SECS).await?;
            let all = list(&r["artists"]["index"]).iter();
            all.flat_map(|i| list(&i["artist"])).map(artist).collect()
        }
        _ => {
            let r = call(c, "getPlaylists", &[], API_SECS).await?;
            let all = list(&r["playlists"]["playlist"]).iter();
            all.map(|p| {
                let cover = text(&p["coverArt"]);
                card("playlist", &text(&p["id"]), &text(&p["name"]), "", &cover)
            })
            .collect()
        }
    })
}

pub(super) async fn starred(c: &Conn) -> Result<Vec<Song>, String> {
    let r = call(c, "getStarred2", &[], API_SECS).await?;
    Ok(songs_of(&r["starred2"]["song"]))
}

async fn album_songs(c: &Conn, id: &str) -> Result<Vec<Song>, String> {
    let r = call(c, "getAlbum", &[("id", id)], API_SECS).await?;
    Ok(songs_of(&r["album"]["song"]))
}

pub(super) async fn songs(c: &Conn, kind: &str, id: &str) -> Result<Vec<Song>, String> {
    match kind {
        "album" => album_songs(c, id).await,
        "playlist" => {
            let r = call(c, "getPlaylist", &[("id", id)], API_SECS).await?;
            Ok(songs_of(&r["playlist"]["entry"]))
        }
        _ => {
            let r = call(c, "getArtist", &[("id", id)], API_SECS).await?;
            let albums = list(&r["artist"]["album"]).iter().take(ARTIST_ALBUMS);
            let asks: Vec<_> = albums
                .map(|a| text(&a["id"]))
                .map(|id| async move { album_songs(c, &id).await })
                .collect();
            let got: Vec<_> = futures_util::stream::iter(asks).buffered(6).collect().await;
            Ok(got.into_iter().flatten().flatten().collect())
        }
    }
}

/// Utwory oraz karty albumów i wykonawców.
pub(super) async fn search(
    c: &Conn,
    query: &str,
    songs: usize,
    secs: u64,
) -> Result<(Vec<Song>, Vec<Value>), String> {
    let n = songs.to_string();
    let q = [
        ("query", query),
        ("songCount", &n),
        ("albumCount", "20"),
        ("artistCount", "10"),
    ];
    let r = call(c, "search3", &q, secs).await?;
    let r = &r["searchResult3"];
    let mut cards: Vec<Value> = list(&r["album"]).iter().map(album).collect();
    cards.extend(list(&r["artist"]).iter().map(artist));
    Ok((songs_of(&r["song"]), cards))
}

pub(super) fn cover(c: &Conn, id: &str, px: u32) -> Result<reqwest::RequestBuilder, String> {
    request(c, "getCoverArt", &[("id", id), ("size", &px.to_string())])
}

pub(super) fn stream(c: &Conn, s: &Song) -> Result<reqwest::RequestBuilder, String> {
    let q: &[(&str, &str)] = match s.playable() {
        true => &[("id", &s.sid), ("format", "raw")],
        false => &[("id", &s.sid), ("format", "mp3"), ("maxBitRate", "320")],
    };
    request(c, "stream", q)
}

pub(super) async fn report(c: &Conn, id: &str, done: bool, started_ms: u64) -> Result<(), String> {
    let at = started_ms.to_string();
    let done = done.to_string();
    let q = [("id", id), ("submission", &done), ("time", &at)];
    call(c, "scrobble", &q, API_SECS).await.map(drop)
}
