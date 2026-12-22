// Katalog Spotify: listy i wyniki jako pozycje Zenith oraz ich odpowiedniki w YouTube Music.
use std::collections::HashSet;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::spotify_api::{api, each_page, next_path, urlencoding, ApiError, Song};

const TRACK: &str = "spotify:track:";
/// Polubione utwory konta jako zwykła lista.
pub const LIKED: &str = "spotify:liked";
/// Rodzaje wyników w kolejności chipów okna.
pub const KINDS: [&str; 4] = ["track", "album", "artist", "playlist"];
// nowe aplikacje dostają od Spotify najwyżej 10 wyników na zapytanie, a dalej niż 1000 nie wolno pytać
const PAGE: u32 = 10;
const LAST: u32 = 1000;
const MAX_TRACKS: usize = 5000;
// po tylu dniach dopasowanie szuka się od nowa: utwór mógł zniknąć z YouTube Music albo doszła lepsza wersja
const MATCH_DAYS: i64 = 90;

pub fn is_track(id: &str) -> bool {
    id.starts_with(TRACK)
}

pub fn is_id(id: &str) -> bool {
    id.starts_with("spotify:")
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn names(v: &Value) -> String {
    let all: Vec<&str> = list(&v["artists"])
        .iter()
        .map(|a| s(a, "name"))
        .filter(|n| !n.is_empty())
        .collect();
    all.join(", ")
}

/// Okładka na wiersz (najmniejsza od 120 px) i na nagłówek; playlisty nie podają wymiarów.
fn covers(images: &Value) -> (&str, &str) {
    let all: Vec<(u64, &str)> = list(images)
        .iter()
        .map(|i| (i["width"].as_u64().unwrap_or(640), s(i, "url")))
        .filter(|i| i.1.starts_with("https://"))
        .collect();
    let large = all.iter().max_by_key(|i| i.0).map_or("", |i| i.1);
    let small = all.iter().filter(|i| i.0 >= 120).min_by_key(|i| i.0);
    (small.map_or(large, |i| i.1), large)
}

fn item(kind: &str, id: &str, title: &str, artist: String, images: &Value) -> Option<Value> {
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let (small, large) = covers(images);
    Some(
        json!({ "id": format!("spotify:{kind}:{id}"), "type": kind, "title": title, "artist": artist,
        "cover": small, "coverSmall": small, "coverLarge": large }),
    )
}

/// Utwór z odpowiedzi API; `album` podaje strona albumu, bo jej utwory same go nie mają.
fn track(t: &Value, album: &Value) -> Option<Value> {
    if t["type"].as_str().unwrap_or("track") != "track" || t["is_local"] == true {
        return None;
    }
    let album = if t["album"].is_object() {
        &t["album"]
    } else {
        album
    };
    let mut out = item(
        "track",
        s(t, "id"),
        s(t, "name"),
        names(t),
        &album["images"],
    )?;
    let secs = (t["duration_ms"].as_f64().unwrap_or(0.0) / 1000.0).round();
    if secs > 0.0 {
        out["durationSec"] = json!(secs);
    }
    if !s(album, "name").is_empty() {
        out["album"] = json!(s(album, "name"));
    }
    out["explicit"] = json!(t["explicit"] == true);
    Some(out)
}

/// Pozycja wyników; Spotify wstawia null w miejsce list, których nie chce pokazać.
fn card(kind: &str, v: &Value) -> Option<Value> {
    let (id, name) = (s(v, "id"), s(v, "name"));
    let join = |parts: [&str; 2]| parts.map(str::trim).join(" • ");
    let trim = |t: String| t.trim_matches([' ', '•']).to_string();
    match kind {
        "track" => track(v, &Value::Null),
        "album" => {
            let year = s(v, "release_date").get(..4).unwrap_or("");
            item(kind, id, name, trim(join([&names(v), year])), &v["images"])
        }
        "artist" => item(kind, id, name, String::new(), &v["images"]),
        _ => item(
            "playlist",
            id,
            name,
            s(&v["owner"], "display_name").to_string(),
            &v["images"],
        ),
    }
}

/// Wyniki jednego rodzaju ze stronami albo po trochu wszystkich; `next` to przesunięcie następnej strony.
pub async fn search(
    query: String,
    kind: Option<&'static str>,
    offset: u32,
) -> Result<Value, String> {
    let types = kind.map_or_else(|| KINDS.join(","), String::from);
    let q = urlencoding(query.trim());
    let path = format!("/search?type={types}&limit={PAGE}&offset={offset}&q={q}");
    let data = api(&path, None).await.map_err(|e| failed("search", &e))?;
    Ok(results(&data, kind, offset))
}

fn results(data: &Value, kind: Option<&str>, offset: u32) -> Value {
    let page = |k: &str| &data[format!("{k}s")];
    let of = |k: &'static str, n: usize| {
        list(&page(k)["items"])
            .iter()
            .filter_map(move |v| card(k, v))
            .take(n)
    };
    let Some(k) = kind.and_then(|k| KINDS.into_iter().find(|x| *x == k)) else {
        let items: Vec<Value> = of("artist", 1)
            .chain(of("track", 10))
            .chain(of("album", 5))
            .chain(of("artist", 4).skip(1))
            .chain(of("playlist", 5))
            .collect();
        return json!({ "items": items, "next": null });
    };
    let next = Some(offset + PAGE).filter(|n| page(k)["next"].is_string() && *n < LAST);
    json!({ "items": of(k, PAGE as usize).collect::<Vec<_>>(), "next": next.map(|n| n.to_string()) })
}

// powód jako kod, bo zdanie dla człowieka składa okno
fn failed(what: &str, e: &ApiError) -> String {
    if e.code() != "connect" {
        crate::diag::warn(format!("[spotify] {what}: {} {}", e.status, e.message));
    }
    e.code().into()
}

/// Strona listy: utwory albumu, playlisty albo polubionych; `on_page` dostaje to, co doszło do tej pory.
pub async fn collection(id: &str, mut on_page: impl FnMut(Value) + Send) -> Result<Value, String> {
    let (kind, raw) = id
        .strip_prefix("spotify:")
        .and_then(|r| r.split_once(':'))
        .unwrap_or(("liked", ""));
    let raw = urlencoding(raw);
    let mut items: Vec<Value> = Vec::new();
    let mut sent = 0;
    let mut title = Value::Null;
    let mut add = |items: &mut Vec<Value>, title: &Value, more: Vec<Value>| {
        items.extend(more);
        // każda porcja niesie całą listę, więc długa idzie do okna coraz rzadziej
        if items.len() >= (sent * 2).max(1) {
            sent = items.len();
            on_page(json!({ "title": title, "items": items }));
        }
        items.len() < MAX_TRACKS
    };
    // playlista podaje utwór w `item`, dawniej w `track`
    let saved = |page: &[Value]| -> Vec<Value> {
        let own = |i: &Value| {
            let inner = if i["item"].is_object() {
                &i["item"]
            } else {
                &i["track"]
            };
            track(inner, &Value::Null)
        };
        page.iter().filter_map(own).collect()
    };
    let got = match kind {
        "album" => {
            async {
                let head = api(&format!("/albums/{raw}"), None).await?;
                title = head["name"].clone();
                let own = |page: &[Value]| -> Vec<Value> {
                    page.iter().filter_map(|t| track(t, &head)).collect()
                };
                let more = add(&mut items, &title, own(list(&head["tracks"]["items"])));
                match next_path(&head["tracks"]).filter(|_| more) {
                    Some(next) => each_page(&next, |p| add(&mut items, &title, own(p))).await,
                    None => Ok(()),
                }
            }
            .await
        }
        "playlist" => {
            let mut got = Err(ApiError::from(String::new()));
            // starsze aplikacje mają listę pod dawnym adresem
            for part in ["items", "tracks"] {
                let path = format!("/playlists/{raw}/{part}?limit=100");
                got = each_page(&path, |p| add(&mut items, &title, saved(p))).await;
                if !matches!(&got, Err(e) if e.status == 404 && items.is_empty()) {
                    break;
                }
            }
            got
        }
        _ => each_page("/me/tracks?limit=50", |p| add(&mut items, &title, saved(p))).await,
    };
    if let Err(e) = got {
        // cudzą playlistę API oddaje tylko właścicielowi, ale publiczną pokazuje osadzony odtwarzacz
        let public = matches!(kind, "playlist" | "album") && matches!(e.status, 403 | 404);
        let page = match public && items.is_empty() {
            true => embedded(kind, &raw).await,
            false => None,
        };
        return page.ok_or_else(|| failed(kind, &e));
    }
    let cut = items.len() >= MAX_TRACKS;
    let status = if items.is_empty() { "empty" } else { "ok" };
    Ok(json!({ "status": status, "title": title, "items": items, "cut": cut }))
}

/// Lista z publicznego odtwarzacza Spotify: do 100 utworów, bez okładek i albumów.
async fn embedded(kind: &str, id: &str) -> Option<Value> {
    let e = crate::link_import::spotify_entity(kind, id).await.ok()?;
    let one = |t: &Value| {
        let id = s(t, "uri").strip_prefix(TRACK)?;
        let artist = s(t, "subtitle").replace('\u{a0}', " ");
        let mut out = item("track", id, s(t, "title"), artist, &Value::Null)?;
        out["durationSec"] = json!((t["duration"].as_f64()? / 1000.0).round());
        out["explicit"] = json!(t["isExplicit"] == true);
        Some(out)
    };
    let items: Vec<Value> = list(&e["trackList"]).iter().filter_map(one).collect();
    (!items.is_empty()).then(|| json!({ "status": "ok", "title": e["name"], "items": items }))
}

/// Strona wykonawcy w układzie stron YouTube Music: najpopularniejsze utwory i albumy.
pub async fn artist(id: &str) -> Result<Value, String> {
    let raw = id.strip_prefix("spotify:artist:").unwrap_or(id);
    let path = format!("/artists/{}", urlencoding(raw));
    let head = api(&path, None).await.map_err(|e| failed("artist", &e))?;
    let name = s(&head, "name");
    let (top, albums) = tokio::join!(top_tracks(&path, raw, name), async {
        api(&format!("{path}/albums?include_groups=album,single"), None).await
    });
    // bez albumów strona dalej ma sens, a bez utworów nie ma czego grać
    let top = top.map_err(|e| failed("artist tracks", &e))?;
    let albums = albums.unwrap_or_default();
    let albums: Vec<Value> = list(&albums["items"])
        .iter()
        .filter_map(|a| card("album", a))
        .collect();
    let t = crate::i18n::current();
    let songs = t.get("recapTopTracks");
    let mut sections = vec![json!({ "title": songs, "items": top })];
    if !albums.is_empty() {
        sections.push(json!({ "title": t.get("libAlbums"), "items": albums }));
    }
    Ok(json!({ "header": { "name": name, "songsTitle": songs }, "sections": sections }))
}

/// Nowe aplikacje nie mają już top-tracks, więc najtrafniejsze utwory wykonawcy daje wyszukiwarka.
async fn top_tracks(path: &str, id: &str, name: &str) -> Result<Vec<Value>, ApiError> {
    match api(&format!("{path}/top-tracks"), None).await {
        Ok(d) => {
            return Ok(list(&d["tracks"])
                .iter()
                .filter_map(|t| track(t, &Value::Null))
                .collect())
        }
        Err(e) if !matches!(e.status, 400 | 403 | 404 | 410) => return Err(e),
        Err(_) => {}
    }
    let q = urlencoding(&format!("artist:\"{}\"", name.replace('"', "")));
    let mut out: Vec<Value> = Vec::new();
    for offset in [0, PAGE] {
        let path = format!("/search?type=track&limit={PAGE}&offset={offset}&q={q}");
        let page = match api(&path, None).await {
            Ok(p) => p,
            Err(e) if out.is_empty() => return Err(e),
            Err(_) => break,
        };
        let own = |t: &&Value| list(&t["artists"]).iter().any(|a| s(a, "id") == id);
        out.extend(
            list(&page["tracks"]["items"])
                .iter()
                .filter(own)
                .filter_map(|t| track(t, &Value::Null)),
        );
    }
    let mut seen = HashSet::new();
    out.retain(|t| seen.insert(s(t, "id").to_string()));
    Ok(out)
}

/// Biblioteka połączonego konta: polubione i playlisty jako karty.
pub async fn mine() -> Result<Vec<Value>, String> {
    let liked = crate::i18n::current().get("moveLiked").to_string();
    let mut out = vec![
        json!({ "id": LIKED, "type": "playlist", "title": liked, "artist": "Spotify", "cover": "" }),
    ];
    each_page("/me/playlists?limit=50", |page| {
        out.extend(page.iter().filter_map(|p| card("playlist", p)));
        out.len() < MAX_TRACKS
    })
    .await
    .map_err(|e| failed("library", &e))?;
    Ok(out)
}

// utwory bez pewnego odpowiednika; do zamknięcia programu nikt o nie znowu nie pyta
static MISSES: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn misses<R>(f: impl FnOnce(&mut HashSet<String>) -> R) -> R {
    let mut m = MISSES.lock().unwrap_or_else(|e| e.into_inner());
    f(m.get_or_insert_with(HashSet::new))
}

/// Wiadomo już, że tego utworu nie ma w YouTube Music.
pub fn missing(id: &str) -> bool {
    misses(|m| m.contains(id))
}

fn since() -> i64 {
    crate::db::now_ms() - MATCH_DAYS * 86_400_000
}

fn match_get(c: &Connection, id: &str) -> rusqlite::Result<Option<String>> {
    c.query_row(
        "SELECT track FROM spotify_matches WHERE spotify_id=?1 AND at>?2",
        params![id, since()],
        |r| r.get(0),
    )
    .optional()
}

pub(crate) fn drop_old(c: &Connection) -> rusqlite::Result<usize> {
    c.execute("DELETE FROM spotify_matches WHERE at<=?1", [since()])
}

fn match_put(c: &Connection, id: &str, track: &str) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO spotify_matches(spotify_id, track, at) VALUES(?1, ?2, ?3)",
        params![id, track, crate::db::now_ms()],
    )
    .map(|_| ())
}

/// Utwór YouTube Music w miejsce tego ze Spotify, zapamiętany w bazie; None, gdy nie ma pewnego odpowiednika.
/// Zostaje w nim `spotify` z dawnym id, bo po nim lista poznaje grający wiersz.
pub async fn youtube(track: &Value) -> Result<Option<Value>, String> {
    let id = s(track, "id").to_string();
    if missing(&id) {
        return Ok(None);
    }
    let key = id.clone();
    let saved = crate::rt::spawn_blocking(move || crate::db::with_read(|c| match_get(c, &key)))
        .await
        .ok()
        .and_then(Result::ok)
        .flatten();
    if let Some(t) = saved.and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        return Ok(Some(t));
    }
    let song: Song = serde_json::from_value(track.clone()).map_err(|e| e.to_string())?;
    let (sure, _) = crate::innertube::find_on_youtube_native(song).await?;
    let Some(mut found) = sure else {
        misses(|m| m.insert(id));
        return Ok(None);
    };
    found["spotify"] = id.clone().into();
    let body = found.to_string();
    let saved = crate::rt::spawn_blocking(move || crate::db::with(|c| match_put(c, &id, &body)));
    if let Ok(Err(e)) = saved.await {
        crate::diag::warn(format!("[spotify] match not saved: {e}"));
    }
    Ok(Some(found))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spotify_api as api;
    use std::io::{BufRead, BufReader, Read, Write};

    fn ids(v: &Value) -> Vec<&str> {
        list(&v["items"]).iter().map(|t| s(t, "id")).collect()
    }

    /// Udawany serwer Spotify: odpowiedź i nagłówki dla ścieżki; zwraca adres.
    fn serve(answer: impl Fn(&str, &str) -> (u16, &'static str, Value) + Send + 'static) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in l.incoming() {
                let mut stream = stream.unwrap();
                let mut r = BufReader::new(stream.try_clone().unwrap());
                let (mut first, mut auth, mut len) = (String::new(), String::new(), 0usize);
                r.read_line(&mut first).unwrap();
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    let low = h.trim().to_lowercase();
                    if low.is_empty() {
                        break;
                    }
                    if let Some(v) = low.strip_prefix("content-length: ") {
                        len = v.parse().unwrap();
                    }
                    if let Some(v) = low.strip_prefix("authorization: bearer ") {
                        auth = v.to_string();
                    }
                }
                let _ = r.read_exact(&mut vec![0; len]);
                let path = first.split(' ').nth(1).unwrap_or("").to_string();
                let (status, head, body) = answer(&path, &auth);
                let body = body.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        at
    }

    fn song(id: &str, by: &str) -> Value {
        json!({ "type": "track", "id": id, "name": format!("T{id}"), "duration_ms": 61_400, "explicit": true,
            "artists": [{ "id": by, "name": "Ann" }, { "name": null }],
            "album": { "name": "LP", "images": [{ "url": "https://i.scdn.co/64", "width": 64 },
                { "url": "https://i.scdn.co/300", "width": 300 }, { "url": "https://i.scdn.co/640", "width": 640 }] } })
    }

    // jeden test na cały serwer, bo jego adres jest zmienną procesu
    #[test]
    fn the_catalog_survives_expiry_limits_refusals_and_missing_fields() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let renewed = std::sync::Arc::new(AtomicU32::new(0));
        let (seen, limited) = (renewed.clone(), AtomicU32::new(0));
        let next = std::sync::Arc::new(Mutex::new(String::new()));
        let host = next.clone();
        let at = serve(move |path, auth| {
            let host = host.lock().unwrap().clone();
            let more = |p: &str| json!(format!("{host}/v1{p}"));
            if path == "/api/token" {
                seen.fetch_add(1, Ordering::SeqCst);
                return (
                    200,
                    "",
                    json!({ "access_token": "new", "expires_in": 3600 }),
                );
            }
            if auth != "new" {
                return (401, "", json!({ "error": { "message": "expired" } }));
            }
            let ok = |v: Value| (200, "", v);
            match path.trim_start_matches("/v1") {
                p if p.starts_with("/search?type=track,album") => ok(json!({
                    "tracks": { "items": [song("1", "a"), null, { "id": null, "name": "local" }], "next": "x" },
                    "albums": { "items": [{ "id": "al", "name": "LP", "release_date": null, "images": null }] },
                    "artists": { "items": [{ "id": "a", "name": "Ann" }, { "id": "b", "name": "Bo" }] },
                    "playlists": { "items": [null, { "id": "p", "name": "Mix", "owner": null }] } })),
                p if p.starts_with("/search?type=track&limit=10&offset=10&q=ann") => {
                    ok(json!({ "tracks": { "items": [song("2", "a")], "next": null } }))
                }
                p if p.contains("q=slow") && limited.fetch_add(1, Ordering::SeqCst) == 0 => {
                    (429, "Retry-After: 0\r\n", json!({}))
                }
                p if p.contains("q=slow") => {
                    ok(json!({ "tracks": { "items": [song("3", "a")], "next": "x" } }))
                }
                p if p.contains("q=banned") => (429, "Retry-After: 7200\r\n", json!({})),
                p if p.contains("q=private") => (403, "", json!({ "error": { "message": "no" } })),
                "/albums/al" => ok(
                    json!({ "name": "LP", "images": [{ "url": "https://i.scdn.co/1", "width": null }],
                    "tracks": { "items": [{ "id": "1", "name": "One", "artists": null }], "next": more("/albums/al/tracks?offset=1") } }),
                ),
                "/albums/al/tracks?offset=1" => {
                    ok(json!({ "items": [{ "id": "2", "name": "Two" }], "next": null }))
                }
                "/playlists/p/items?limit=100" => (404, "", json!({})),
                "/playlists/p/tracks?limit=100" => ok(
                    json!({ "items": [{ "track": song("5", "a") }, { "track": null }, { "item": song("6", "a") }] }),
                ),
                "/me/tracks?limit=50" => {
                    ok(json!({ "items": [{ "track": song("7", "a") }], "next": null }))
                }
                "/me/playlists?limit=50" => {
                    ok(json!({ "items": [{ "id": "p", "name": "Mine" }, null] }))
                }
                "/artists/a" => ok(json!({ "name": "Ann" })),
                p if p.starts_with("/artists/a/albums") => ok(
                    json!({ "items": [{ "id": "al", "name": "LP", "release_date": "2019-01-01" }] }),
                ),
                "/artists/a/top-tracks" => (403, "", json!({})),
                p if p.contains("offset=0&q=artist") => {
                    ok(json!({ "tracks": { "items": [song("8", "a"), song("9", "other")] } }))
                }
                p if p.contains("offset=10&q=artist") => {
                    ok(json!({ "tracks": { "items": [song("8", "a")] } }))
                }
                _ => (500, "", json!({})),
            }
        });
        *next.lock().unwrap() = at.clone();
        std::env::set_var("ZENITH_SPOTIFY_API", &at);
        crate::rt::block_on(async {
            // wygasły token odświeża się raz, choć pytają o niego dwa zapytania naraz
            let find = |q: &str, k, at| search(q.to_string(), k, at);
            let (all, second) = tokio::join!(find("ann", None, 0), find("ann", Some("track"), 10));
            let (all, second) = (all.unwrap(), second.unwrap());
            assert_eq!(renewed.load(Ordering::SeqCst), 1);
            assert_eq!(
                ids(&all),
                [
                    "spotify:artist:a",
                    "spotify:track:1",
                    "spotify:album:al",
                    "spotify:artist:b",
                    "spotify:playlist:p"
                ]
            );
            let t = &all["items"][1];
            assert_eq!(
                (s(t, "artist"), s(t, "album"), t["durationSec"].as_f64()),
                ("Ann", "LP", Some(61.0))
            );
            assert_eq!(
                (s(t, "coverSmall"), s(t, "coverLarge")),
                ("https://i.scdn.co/300", "https://i.scdn.co/640")
            );
            assert_eq!(
                (ids(&second), &second["next"]),
                (vec!["spotify:track:2"], &Value::Null)
            );
            // krótki limit mija sam, długi i odmowa mówią oknu, co się stało
            let slow = find("slow", Some("track"), 0).await.unwrap();
            assert_eq!(slow["next"], "10");
            assert_eq!(find("banned", Some("track"), 0).await.unwrap_err(), "limit");
            assert_eq!(
                find("private", Some("track"), 0).await.unwrap_err(),
                "forbidden"
            );
            assert_eq!(
                find("broken", Some("track"), 0).await.unwrap_err(),
                "failed"
            );
            let mut pages = Vec::new();
            let album = collection("spotify:album:al", |p| pages.push(ids(&p).len()))
                .await
                .unwrap();
            assert_eq!(
                (ids(&album), pages),
                (vec!["spotify:track:1", "spotify:track:2"], vec![1, 2])
            );
            assert_eq!(
                (s(&album, "title"), s(&album["items"][1], "cover")),
                ("LP", "https://i.scdn.co/1")
            );
            let old = collection("spotify:playlist:p", |_| {}).await.unwrap();
            assert_eq!(ids(&old), ["spotify:track:5", "spotify:track:6"]);
            assert_eq!(
                ids(&collection(LIKED, |_| {}).await.unwrap()),
                ["spotify:track:7"]
            );
            let mine = mine().await.unwrap();
            assert_eq!(
                (s(&mine[0], "id"), s(&mine[1], "title"), mine.len()),
                (LIKED, "Mine", 2)
            );
            // bez top-tracks utwory wykonawcy przychodzą z wyszukiwarki, bez obcych i powtórek
            let page = artist("spotify:artist:a").await.unwrap();
            assert_eq!(ids(&page["sections"][0]), ["spotify:track:8"]);
            assert_eq!(s(&page["sections"][1]["items"][0], "artist"), "2019");
        });
        assert_eq!(api::ready_now(), Some(true));
        std::env::remove_var("ZENITH_SPOTIFY_API");
    }

    #[test]
    fn a_match_comes_back_from_the_database_until_it_is_old() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        assert_eq!(match_get(&c, "spotify:track:1").unwrap(), None);
        match_put(&c, "spotify:track:1", "{}").unwrap();
        assert_eq!(
            match_get(&c, "spotify:track:1").unwrap().as_deref(),
            Some("{}")
        );
        c.execute("UPDATE spotify_matches SET at=1", []).unwrap();
        assert_eq!(match_get(&c, "spotify:track:1").unwrap(), None);
        assert_eq!(drop_old(&c).unwrap(), 1);
    }

    // tytuły w zapisie Spotify, z dopiskami o gościach, remasterach i remiksach
    const KNOWN: [(&str, &str, f64); 48] = [
        ("Blinding Lights", "The Weeknd", 200.0),
        ("Shape of You", "Ed Sheeran", 234.0),
        ("Bohemian Rhapsody - Remastered 2011", "Queen", 354.0),
        ("Someone Like You", "Adele", 285.0),
        ("Smells Like Teen Spirit", "Nirvana", 301.0),
        ("Billie Jean", "Michael Jackson", 294.0),
        ("Hotel California - 2013 Remaster", "Eagles", 391.0),
        ("Imagine - Remastered 2010", "John Lennon", 188.0),
        ("Rolling in the Deep", "Adele", 228.0),
        (
            "Uptown Funk (feat. Bruno Mars)",
            "Mark Ronson, Bruno Mars",
            270.0,
        ),
        (
            "Get Lucky (Radio Edit) [feat. Pharrell Williams and Nile Rodgers]",
            "Daft Punk, Pharrell Williams, Nile Rodgers",
            248.0,
        ),
        ("Take on Me", "a-ha", 225.0),
        ("Africa", "TOTO", 295.0),
        ("Don't Stop Believin'", "Journey", 251.0),
        ("Sweet Child O' Mine", "Guns N' Roses", 356.0),
        ("Wonderwall - Remastered", "Oasis", 259.0),
        ("Mr. Brightside", "The Killers", 223.0),
        ("Lose Yourself", "Eminem", 326.0),
        ("bad guy", "Billie Eilish", 194.0),
        ("Levitating (feat. DaBaby)", "Dua Lipa, DaBaby", 203.0),
        ("As It Was", "Harry Styles", 167.0),
        ("Flowers", "Miley Cyrus", 200.0),
        ("Anti-Hero", "Taylor Swift", 201.0),
        ("Cruel Summer", "Taylor Swift", 178.0),
        ("One Dance", "Drake, Wizkid, Kyla", 174.0),
        (
            "Sunflower - Spider-Man: Into the Spider-Verse",
            "Post Malone, Swae Lee",
            158.0,
        ),
        ("Heat Waves", "Glass Animals", 239.0),
        ("Stairway to Heaven - Remaster", "Led Zeppelin", 483.0),
        (
            "Comfortably Numb - 2011 Remastered Version",
            "Pink Floyd",
            382.0,
        ),
        ("Paranoid Android", "Radiohead", 387.0),
        ("Małomiasteczkowy", "Dawid Podsiadło", 206.0),
        ("Dni, których nie znamy", "Marek Grechuta", 241.0),
        ("Gangnam Style (강남스타일)", "PSY", 219.0),
        ("Dynamite", "BTS", 199.0),
        ("夜に駆ける", "YOASOBI", 261.0),
        ("アイドル", "YOASOBI", 213.0),
        ("Despacito", "Luis Fonsi, Daddy Yankee", 229.0),
        ("Tití Me Preguntó", "Bad Bunny", 244.0),
        ("Alors on danse - Radio Edit", "Stromae", 206.0),
        ("Du hast", "Rammstein", 235.0),
        ("Numb", "Linkin Park", 186.0),
        ("In the End", "Linkin Park", 217.0),
        ("HUMBLE.", "Kendrick Lamar", 177.0),
        ("SICKO MODE", "Travis Scott", 313.0),
        ("Nightcall", "Kavinsky", 258.0),
        ("Roses - Imanbek Remix", "SAINt JHN, Imanbek", 176.0),
        ("Titanium (feat. Sia)", "David Guetta, Sia", 245.0),
        (
            "Wellerman - Sea Shanty / 220 KID x Billen Ted Remix",
            "Nathan Evans, 220 KID, Billen Ted",
            116.0,
        ),
    ];

    /// Trafność na znanych utworach: `cargo test --lib known_songs -- --ignored --nocapture`.
    #[test]
    #[ignore = "pyta YouTube Music"]
    fn known_songs_find_their_youtube_version() {
        let mut hits = 0;
        for (title, artist, secs) in KNOWN {
            let song = Song {
                title: title.into(),
                artist: artist.into(),
                duration_sec: Some(secs),
            };
            let got = crate::rt::block_on(crate::innertube::find_on_youtube_native(song)).unwrap();
            let show = |t: &Value| {
                format!(
                    "{} | {} | {}",
                    s(t, "title"),
                    s(t, "artist"),
                    t["durationSec"]
                )
            };
            hits += usize::from(got.0.is_some());
            match &got.0 {
                Some(t) => println!("OK   {title} | {artist} | {secs} -> {}", show(t)),
                None => println!(
                    "BRAK {title} | {artist} | {secs}; blisko: {:?}",
                    got.1.iter().map(show).collect::<Vec<_>>()
                ),
            }
        }
        println!("{hits}/{}", KNOWN.len());
        assert!(hits * 10 >= KNOWN.len() * 9);
    }
}
