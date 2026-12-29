//! Jellyfin: logowanie hasłem, dalej token sesji w nagłówku.
use super::{card, http, json_of, list, send, text, Conn, Kind, Song, API_SECS, PAGE_LEN};
use serde_json::{json, Value};

fn authorization(device: &str, token: &str) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let mut h = format!(
        "MediaBrowser Client=\"Zenith\", Device=\"Zenith\", DeviceId=\"{device}\", Version=\"{version}\""
    );
    if !token.is_empty() {
        h += &format!(", Token=\"{token}\"");
    }
    h
}

fn signed(c: &Conn, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    let mut h = reqwest::header::HeaderValue::from_str(&authorization(&c.salt, &c.token))
        .unwrap_or_else(|_| reqwest::header::HeaderValue::from_static(""));
    // bez tego nagłówek z tokenem byłby widoczny w śladach reqwest
    h.set_sensitive(true);
    req.header(reqwest::header::AUTHORIZATION, h)
}

fn get(c: &Conn, path: &str, q: &[(&str, &str)]) -> Result<reqwest::RequestBuilder, String> {
    let req = http(&c.url)?.get(format!("{}{path}", c.url)).query(q);
    Ok(signed(c, req))
}

fn post(c: &Conn, path: &str, body: &Value) -> Result<reqwest::RequestBuilder, String> {
    let req = http(&c.url)?.post(format!("{}{path}", c.url)).json(body);
    Ok(signed(c, req))
}

pub(super) async fn login(url: &str, user: &str, pass: &str) -> Result<Conn, String> {
    let mut c = Conn {
        kind: Kind::Jellyfin,
        url: url.into(),
        user: user.into(),
        salt: crate::remote::random_hex(16).ok_or("no randomness")?,
        token: String::new(),
        user_id: String::new(),
        name: String::new(),
        extra: false,
    };
    let about = get(&c, "/System/Info/Public", &[])?;
    let about = match json_of(about, 12).await {
        Err(e) if e.starts_with("http ") => return Err("unsupported".into()),
        r => r?,
    };
    let product = about["ProductName"].as_str().unwrap_or("");
    if about["Id"].as_str().is_none() {
        return Err("unsupported".into());
    }
    let name = product.trim_end_matches(" Server");
    c.name = format!("{name} {}", about["Version"].as_str().unwrap_or(""));
    c.name = c.name.trim().to_string();
    let body = json!({ "Username": user, "Pw": pass });
    let r = json_of(post(&c, "/Users/AuthenticateByName", &body)?, 12).await?;
    c.token = text(&r["AccessToken"]);
    c.user_id = text(&r["User"]["Id"]);
    if c.token.is_empty() || c.user_id.is_empty() {
        return Err("login".into());
    }
    Ok(c)
}

pub(super) async fn ping(c: &Conn) -> Result<(), String> {
    // Emby nie zna /Users/Me
    let me = format!("/Users/{}", c.user_id);
    json_of(get(c, &me, &[])?, 12).await.map(drop)
}

pub(super) async fn logout(c: &Conn) {
    if let Ok(r) = post(c, "/Sessions/Logout", &json!({})) {
        let _ = send(r.timeout(std::time::Duration::from_secs(8))).await;
    }
}

/// Okładka utworu bez własnej to okładka albumu.
fn cover_id(v: &Value) -> String {
    if v["ImageTags"]["Primary"].is_string() {
        return text(&v["Id"]);
    }
    match v["AlbumPrimaryImageTag"].is_string() {
        true => text(&v["AlbumId"]),
        false => String::new(),
    }
}

pub(super) fn song(v: &Value) -> Song {
    let source = &v["MediaSources"][0];
    let streams = list(&source["MediaStreams"]).iter();
    let audio = streams
        .filter(|s| s["Type"] == "Audio")
        .find(|s| s.is_object());
    let n = |k: &str| audio.and_then(|a| a[k].as_u64()).unwrap_or(0) as u32;
    let artists: Vec<&str> = list(&v["Artists"])
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let codec = audio.and_then(|a| a["Codec"].as_str()).unwrap_or("");
    Song {
        sid: text(&v["Id"]),
        title: text(&v["Name"]),
        artist: match artists.is_empty() {
            true => text(&v["AlbumArtist"]),
            false => artists.join(", "),
        },
        album: text(&v["Album"]),
        album_id: text(&v["AlbumId"]),
        artist_id: text(&v["ArtistItems"][0]["Id"]),
        cover: cover_id(v),
        secs: v["RunTimeTicks"].as_f64().unwrap_or(0.0) / 1e7,
        // ALAC siedzi w m4a i sam kontener ukryłby, że to wersja bezstratna
        suffix: match codec {
            "alac" => "alac".into(),
            _ => {
                let c = text(&source["Container"]).to_lowercase();
                c.split(',').next().unwrap_or("").to_string()
            }
        },
        kbps: (source["Bitrate"].as_u64().unwrap_or(0) / 1000) as u32,
        bits: n("BitDepth"),
        rate: n("SampleRate"),
        part: String::new(),
    }
}

async fn items(c: &Conn, path: &str, q: &[(&str, &str)], secs: u64) -> Result<Vec<Value>, String> {
    let req = get(c, path, &[("userId", &c.user_id)])?.query(q);
    match json_of(req, secs).await?["Items"].take() {
        Value::Array(a) => Ok(a),
        _ => Err("unsupported".into()),
    }
}

fn album(v: &Value) -> Value {
    let artist = text(&v["AlbumArtist"]);
    card(
        "album",
        &text(&v["Id"]),
        &text(&v["Name"]),
        &artist,
        &cover_id(v),
    )
}

fn plain(kind: &str, v: &Value) -> Value {
    card(kind, &text(&v["Id"]), &text(&v["Name"]), "", &cover_id(v))
}

pub(super) async fn browse(c: &Conn, what: &str, offset: usize) -> Result<Vec<Value>, String> {
    let (start, limit) = (offset.to_string(), PAGE_LEN.to_string());
    Ok(match what {
        "albums" => {
            let q = [
                ("includeItemTypes", "MusicAlbum"),
                ("recursive", "true"),
                ("sortBy", "DateCreated"),
                ("sortOrder", "Descending"),
                ("startIndex", &start),
                ("limit", &limit),
            ];
            let all = items(c, "/Items", &q, API_SECS).await?;
            all.iter().map(album).collect()
        }
        "artists" => {
            let q = [("sortBy", "SortName")];
            let all = items(c, "/Artists/AlbumArtists", &q, API_SECS).await?;
            all.iter().map(|a| plain("artist", a)).collect()
        }
        _ => {
            let q = [
                ("includeItemTypes", "Playlist"),
                ("mediaTypes", "Audio"),
                ("recursive", "true"),
            ];
            let all = items(c, "/Items", &q, API_SECS).await?;
            all.iter().map(|p| plain("playlist", p)).collect()
        }
    })
}

const SONGS: [(&str, &str); 2] = [("includeItemTypes", "Audio"), ("fields", "MediaSources")];

fn only_songs(all: &[Value]) -> Vec<Song> {
    let audio = all.iter().filter(|v| v["Type"] == "Audio");
    audio.map(song).collect()
}

pub(super) async fn starred(c: &Conn) -> Result<Vec<Song>, String> {
    let mut q = SONGS.to_vec();
    q.extend([("recursive", "true"), ("isFavorite", "true")]);
    Ok(only_songs(&items(c, "/Items", &q, API_SECS).await?))
}

pub(super) async fn songs(c: &Conn, kind: &str, id: &str) -> Result<Vec<Song>, String> {
    let mut q = SONGS.to_vec();
    let all = match kind {
        "playlist" => items(c, &format!("/Playlists/{}/Items", safe(id)?), &q[1..], 30).await?,
        "album" => {
            q.extend([
                ("parentId", id),
                ("recursive", "true"),
                ("sortBy", "ParentIndexNumber,IndexNumber,SortName"),
            ]);
            items(c, "/Items", &q, API_SECS).await?
        }
        _ => {
            q.extend([
                ("artistIds", id),
                ("recursive", "true"),
                ("sortBy", "Album,ParentIndexNumber,IndexNumber"),
                ("limit", "2000"),
            ]);
            items(c, "/Items", &q, 30).await?
        }
    };
    Ok(only_songs(&all))
}

/// Id wchodzi do ścieżki adresu, a kolekcja mogła przyjść z cudzej kopii zapasowej.
fn safe(id: &str) -> Result<&str, String> {
    let ok = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    ok.then_some(id).ok_or_else(|| "bad id".into())
}

pub(super) async fn search(
    c: &Conn,
    query: &str,
    songs: usize,
    secs: u64,
) -> Result<(Vec<Song>, Vec<Value>), String> {
    let n = songs.to_string();
    let q = [
        ("searchTerm", query),
        ("includeItemTypes", "Audio,MusicAlbum,MusicArtist"),
        ("fields", "MediaSources"),
        ("recursive", "true"),
        ("limit", &n),
    ];
    let all = items(c, "/Items", &q, secs).await?;
    let albums = all.iter().filter(|v| v["Type"] == "MusicAlbum").map(album);
    let artists = all.iter().filter(|v| v["Type"] == "MusicArtist");
    let cards = albums.chain(artists.map(|a| plain("artist", a))).collect();
    Ok((only_songs(&all), cards))
}

pub(super) fn cover(c: &Conn, id: &str, px: u32) -> Result<reqwest::RequestBuilder, String> {
    let q = [("maxWidth", px.to_string()), ("quality", "90".into())];
    let q = q.each_ref().map(|(k, v)| (*k, v.as_str()));
    get(c, &format!("/Items/{}/Images/Primary", safe(id)?), &q)
}

pub(super) fn stream(c: &Conn, s: &Song) -> Result<reqwest::RequestBuilder, String> {
    let id = safe(&s.sid)?;
    if s.playable() {
        return get(c, &format!("/Audio/{id}/stream"), &[("static", "true")]);
    }
    let q = [("audioCodec", "mp3"), ("audioBitRate", "320000")];
    get(c, &format!("/Audio/{id}/stream.mp3"), &q)
}

pub(super) async fn report(c: &Conn, s: &Song, done: bool) -> Result<(), String> {
    let mut body = json!({ "ItemId": s.sid, "PlayMethod": "DirectStream", "CanSeek": true });
    let path = match done {
        true => {
            // licznik odtworzeń rośnie dopiero przy pozycji blisko końca
            body["PositionTicks"] = json!((s.secs * 1e7) as u64);
            "/Sessions/Playing/Stopped"
        }
        false => "/Sessions/Playing",
    };
    let req = post(c, path, &body)?.timeout(std::time::Duration::from_secs(API_SECS));
    send(req).await.map(drop)
}
