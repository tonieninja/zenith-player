use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;
use url::Url;

use crate::lyrics::http::Http;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
// dopasowanie w YouTube Music idzie po ~0,5 s na utwór, więc dłuższa lista i tak nie ma sensu
const MAX_TRACKS: usize = 5000;
// osadzony odtwarzacz Spotify oddaje najwyżej tyle utworów
const SPOTIFY_EMBED_LIMIT: usize = 100;

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkTrack {
    title: String,
    artist: String,
    duration_sec: Option<u32>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LinkList {
    service: &'static str,
    kind: &'static str,
    id: String,
    name: String,
    tracks: Vec<LinkTrack>,
    total: Option<u32>,
    partial: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Link {
    Spotify(&'static str, String),
    /// Utwór albo wykonawca: import list ich nie przyjmuje, wyszukiwarka szuka ich na YouTube Music.
    SpotifyOne(&'static str, String),
    Deezer(&'static str, String),
    Apple(&'static str, String),
    Tidal(String),
    Amazon,
    Short(Url),
}

fn kind_of(s: &str) -> Option<&'static str> {
    match s {
        "playlist" => Some("playlist"),
        "album" => Some("album"),
        _ => None,
    }
}

fn spotify_link(kind: &str, id: &str) -> Result<Link, String> {
    if !is_spotify_id(id) {
        return Err("unsupported".into());
    }
    match kind {
        "track" => Ok(Link::SpotifyOne("track", id.into())),
        "artist" => Ok(Link::SpotifyOne("artist", id.into())),
        k => kind_of(k)
            .map(|k| Link::Spotify(k, id.into()))
            .ok_or_else(|| "unsupported".into()),
    }
}

fn is_spotify_id(s: &str) -> bool {
    s.len() == 22 && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

fn web_url(raw: &str) -> Option<Url> {
    let raw = raw.trim();
    let url = match raw.contains("://") {
        true => Url::parse(raw),
        false => Url::parse(&format!("https://{raw}")),
    };
    url.ok().filter(|u| matches!(u.scheme(), "https" | "http"))
}

/// Jedna pozycja z innego serwisu, której wyszukiwarka szuka na YouTube Music.
#[derive(Debug, PartialEq)]
enum One {
    /// Id w katalogu Apple i kraj sklepu; tego samego katalogu używa Shazam.
    Apple(String, String),
    /// Starszy link Shazama: id Apple jest dopiero na stronie.
    Shazam(String),
    Deezer(&'static str, String),
    Tidal(&'static str, String),
}

fn one_of(url: &Url) -> Option<One> {
    let host = url.host_str()?.to_ascii_lowercase();
    let segs: Vec<&str> = url.path_segments()?.filter(|p| !p.is_empty()).collect();
    let number = |s: &str| {
        (!s.is_empty() && s.len() < 20 && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.to_string())
    };
    let kind = |s: &str| ["track", "album", "artist"].into_iter().find(|k| *k == s);
    // przed rodzajem stoi język („/pl/track/…”) albo „browse”
    let pair = || {
        let at = segs.iter().position(|s| kind(s).is_some())?;
        // w adresie TIDAL-a między rodzajem a id bywa nazwa
        let id = segs[at + 1..].iter().take(2).find_map(|s| number(s))?;
        Some((kind(segs[at])?, id))
    };
    match host.strip_prefix("www.").unwrap_or(&host) {
        "music.apple.com" => {
            let country = segs.first().filter(|s| s.len() == 2)?;
            let song = url.query_pairs().find(|(k, _)| k == "i").map(|p| p.1);
            let known = ["album", "song", "artist"].contains(segs.get(1)?);
            let id = number(song.as_deref().unwrap_or(segs.last()?)).filter(|_| known)?;
            Some(One::Apple(id, country.to_string()))
        }
        "shazam.com" => {
            let at = segs.iter().position(|s| matches!(*s, "song" | "track"))?;
            let id = number(segs.get(at + 1)?)?;
            Some(match segs[at] {
                "song" => One::Apple(id, "us".into()),
                _ => One::Shazam(id),
            })
        }
        "deezer.com" => pair().map(|(k, id)| One::Deezer(k, id)),
        "tidal.com" | "listen.tidal.com" => pair().map(|(k, id)| One::Tidal(k, id)),
        _ => None,
    }
}

/// Serwis linku wklejonego do wyszukiwarki i czy to pojedynczy utwór; Spotify i YouTube okno poznaje samo.
pub fn other_link(raw: &str) -> Option<(&'static str, bool)> {
    let url = web_url(raw)?;
    let host = url.host_str()?.to_ascii_lowercase();
    let service = [
        ("shazam.", "Shazam"),
        ("apple.", "Apple Music"),
        ("deezer.", "Deezer"),
        ("tidal.", "TIDAL"),
    ]
    .into_iter()
    .find(|(h, _)| host.contains(h))?
    .1;
    if one_of(&url).is_some() {
        let song = url.path().contains("/track/")
            || url.path().contains("/song/")
            || url.query_pairs().any(|(k, _)| k == "i");
        return Some((service, song));
    }
    classify(raw).ok().map(|_| (service, false))
}

fn parse_apple_one(json: &str) -> Result<LinkMeta, String> {
    let v: Value = serde_json::from_str(json).map_err(|_| "network")?;
    let r = v.pointer("/results/0").ok_or("not_found")?;
    let (kind, name) = match r["wrapperType"].as_str() {
        Some("track") => ("track", "/trackName"),
        Some("collection") => ("album", "/collectionName"),
        Some("artist") => ("artist", "/artistName"),
        _ => return Err("not_found".into()),
    };
    let artist = match kind {
        "artist" => String::new(),
        _ => text(r, "/artistName"),
    };
    Ok(LinkMeta {
        kind,
        title: text(r, name),
        artist,
        duration_sec: secs(r["trackTimeMillis"].as_u64()),
    })
}

fn parse_deezer_one(kind: &'static str, json: &str) -> Result<LinkMeta, String> {
    let v: Value = serde_json::from_str(json).map_err(|_| "network")?;
    let name = if kind == "artist" { "/name" } else { "/title" };
    let title = text(&v, name);
    if title.is_empty() {
        return Err("not_found".into());
    }
    Ok(LinkMeta {
        kind,
        title,
        artist: text(&v, "/artist/name"),
        duration_sec: v["duration"].as_u64().map(|s| s as u32).filter(|&s| s > 0),
    })
}

fn parse_tidal_one(kind: &'static str, html: &str) -> Result<LinkMeta, String> {
    let raw = json_after(html, "type=\"application/ld+json\"").ok_or("not_found")?;
    let v: Value = serde_json::from_str(raw).map_err(|_| "not_found")?;
    let title = text(&v, "/name");
    if title.is_empty() {
        return Err("not_found".into());
    }
    // „PT3M20S”, przy długich nagraniach także „PT1H2M3S”
    let (mut secs, mut n) = (0, 0);
    for c in v["duration"].as_str().unwrap_or("").chars() {
        match c {
            '0'..='9' => n = (n * 10 + c as u32 - '0' as u32).min(9999),
            'H' | 'M' | 'S' => {
                let unit = [3600, 60, 1]["HMS".find(c).unwrap_or(2)];
                secs = u32::saturating_add(secs, std::mem::take(&mut n) * unit);
            }
            _ => {}
        }
    }
    Ok(LinkMeta {
        kind,
        title,
        artist: text(&v, "/byArtist/0/name"),
        duration_sec: Some(secs).filter(|&s| s > 0),
    })
}

async fn meta_of(http: &Http, one: One) -> Result<LinkMeta, String> {
    let (id, country) = match one {
        One::Deezer(kind, id) => {
            let url = format!("https://api.deezer.com/{kind}/{id}");
            return parse_deezer_one(kind, &get(http, &url).await?);
        }
        One::Tidal(kind, id) => {
            let url = format!("https://tidal.com/{kind}/{id}");
            return parse_tidal_one(kind, &get(http, &url).await?);
        }
        One::Shazam(id) => {
            let page = get(http, &format!("https://www.shazam.com/track/{id}")).await?;
            let own = page
                .split("https://www.shazam.com/song/")
                .nth(1)
                .and_then(|s| s.split(|c: char| !c.is_ascii_digit()).next())
                .filter(|id| !id.is_empty())
                .ok_or("not_found")?;
            (own.to_string(), "us".to_string())
        }
        One::Apple(id, country) => (id, country),
    };
    let url = format!("https://itunes.apple.com/lookup?id={id}&country={country}");
    parse_apple_one(&get(http, &url).await?)
}

pub(crate) fn classify(raw: &str) -> Result<Link, String> {
    let raw = raw.trim();
    if let Some(rest) = raw.strip_prefix("spotify:") {
        let (kind, id) = rest.split_once(':').ok_or("unsupported")?;
        return spotify_link(kind, id);
    }
    let url = web_url(raw).ok_or("unsupported")?;
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let segs: Vec<&str> = url
        .path_segments()
        .map(|s| s.filter(|p| !p.is_empty()).collect())
        .unwrap_or_default();
    let unsupported = || Err("unsupported".to_string());
    match host {
        "open.spotify.com" | "play.spotify.com" => {
            let segs: Vec<&str> = segs
                .into_iter()
                .filter(|s| !s.starts_with("intl-") && *s != "embed")
                .collect();
            match (segs.first(), segs.get(1)) {
                (Some(k), Some(id)) => spotify_link(k, id),
                _ => unsupported(),
            }
        }
        "spotify.link" | "link.deezer.com" | "deezer.page.link" | "tidal.link" => {
            Ok(Link::Short(url))
        }
        "deezer.com" => {
            let segs: Vec<&str> = segs
                .into_iter()
                .skip_while(|s| kind_of(s).is_none())
                .collect();
            match (segs.first().and_then(|k| kind_of(k)), segs.get(1)) {
                (Some(k), Some(id)) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => {
                    Ok(Link::Deezer(k, (*id).into()))
                }
                _ => unsupported(),
            }
        }
        "music.apple.com" => {
            let k = segs.get(1).and_then(|k| kind_of(k));
            let id = segs.last().copied().unwrap_or("");
            let ok = match k {
                Some("playlist") => id.starts_with("pl.") && id.len() > 3,
                Some(_) => id.bytes().all(|b| b.is_ascii_digit()),
                None => false,
            };
            match k {
                Some(k) if ok && segs[0].len() == 2 => Ok(Link::Apple(
                    k,
                    format!("https://music.apple.com{}", url.path()),
                )),
                _ => unsupported(),
            }
        }
        "tidal.com" | "listen.tidal.com" => {
            let segs: Vec<&str> = segs.into_iter().filter(|s| *s != "browse").collect();
            match (segs.first(), segs.get(1)) {
                (Some(&"playlist"), Some(id)) if is_uuid(id) => {
                    Ok(Link::Tidal((*id).to_ascii_lowercase()))
                }
                _ => unsupported(),
            }
        }
        h if h.starts_with("music.amazon.") => Ok(Link::Amazon),
        _ => unsupported(),
    }
}

/// Krótkie linki z aplikacji mobilnych przekierowują; każdy krok musi prowadzić do znanego serwisu.
async fn resolve_short(mut url: Url) -> Result<Url, String> {
    let c = crate::player::client(UA, 15, false).ok_or("network")?;
    for _ in 0..5 {
        let res = c.get(url.clone()).send().await.map_err(|_| "network")?;
        let to = res
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|l| url.join(l).ok())
            .ok_or("unsupported")?;
        match classify(to.as_str()) {
            Ok(Link::Short(next)) => url = next,
            Err(e) if one_of(&to).is_none() => return Err(e),
            _ => return Ok(to),
        }
    }
    Err("unsupported".into())
}

fn json_after<'a>(html: &'a str, marker: &str) -> Option<&'a str> {
    let start = html.find(marker)? + marker.len();
    let rest = &html[start..];
    let rest = &rest[rest.find('>')? + 1..];
    Some(&rest[..rest.find("</script>")?])
}

fn text(v: &Value, ptr: &str) -> String {
    v.pointer(ptr)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .replace('\u{a0}', " ")
}

fn secs(ms: Option<u64>) -> Option<u32> {
    ms.filter(|&m| m > 0)
        .map(|m| (m.saturating_add(500) / 1000) as u32)
}

fn entity_of(html: &str) -> Result<Value, String> {
    let raw = json_after(html, "id=\"__NEXT_DATA__\"").ok_or("not_found")?;
    let mut v: Value = serde_json::from_str(raw).map_err(|_| "not_found")?;
    let e = v
        .pointer_mut("/props/pageProps/state/data/entity")
        .ok_or("not_found")?;
    Ok(e.take())
}

/// Dane publicznego odtwarzacza Spotify; `trackList` ma identyfikatory utworów, których import nie potrzebuje.
pub(crate) async fn spotify_entity(kind: &str, id: &str) -> Result<Value, String> {
    let http = Http::net().ok_or("network")?;
    entity_of(
        &get(
            &http,
            &format!("https://open.spotify.com/embed/{kind}/{id}"),
        )
        .await?,
    )
}

pub(crate) fn parse_spotify(html: &str) -> Result<(String, Vec<LinkTrack>), String> {
    let e = &entity_of(html)?;
    let tracks = e
        .get("trackList")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|t| LinkTrack {
                    title: text(t, "/title"),
                    artist: text(t, "/subtitle"),
                    duration_sec: secs(t.get("duration").and_then(Value::as_u64)),
                })
                .filter(|t| !t.title.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok((text(e, "/name"), tracks))
}

pub(crate) fn parse_apple(html: &str) -> Result<(String, Vec<LinkTrack>, Option<u32>), String> {
    let raw = json_after(html, "id=\"serialized-server-data\"").ok_or("not_found")?;
    let v: Value = serde_json::from_str(raw).map_err(|_| "not_found")?;
    let sections = v
        .pointer("/data/0/data/sections")
        .and_then(Value::as_array)
        .ok_or("not_found")?;
    let of_kind = |k: &'static str| {
        sections
            .iter()
            .filter(move |s| s.get("itemKind").and_then(Value::as_str) == Some(k))
    };
    let header = of_kind("containerDetailHeaderLockup")
        .next()
        .and_then(|s| s.pointer("/items/0"));
    let links = |it: &Value| -> String {
        it.get("subtitleLinks")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|l| text(l, "/title"))
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default()
    };
    let album_artist = header.map(links).unwrap_or_default();
    let tracks = of_kind("trackLockup")
        .filter_map(|s| s.get("items").and_then(Value::as_array))
        .flatten()
        .map(|it| {
            let mut artist = text(it, "/artistName");
            if artist.is_empty() {
                artist = links(it);
            }
            if artist.is_empty() {
                artist = album_artist.clone();
            }
            LinkTrack {
                title: text(it, "/title"),
                artist,
                duration_sec: secs(it.get("duration").and_then(Value::as_u64)),
            }
        })
        .filter(|t| !t.title.is_empty())
        .collect();
    let name = header.map(|h| text(h, "/title")).unwrap_or_default();
    let total = header
        .and_then(|h| h.get("trackCount"))
        .and_then(Value::as_u64)
        .map(|n| n as u32);
    Ok((name, tracks, total))
}

fn parse_deezer_page(v: &Value) -> Vec<LinkTrack> {
    v.get("data")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|t| LinkTrack {
                    title: text(t, "/title"),
                    artist: text(t, "/artist/name"),
                    duration_sec: t
                        .get("duration")
                        .and_then(Value::as_u64)
                        .filter(|&d| d > 0)
                        .map(|d| d as u32),
                })
                .filter(|t| !t.title.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn mmss(s: &str) -> Option<u32> {
    s.trim().split(':').try_fold(0u32, |acc, p| {
        acc.checked_mul(60)?.checked_add(p.parse().ok()?)
    })
}

static TIDAL_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"product-id="(\d+)""#).expect("id"));
static TIDAL_TIME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<time slot="duration">([\d:]+)</time>"#).expect("time"));

pub(crate) fn parse_tidal_embed(html: &str) -> Vec<LinkTrack> {
    let marker = "window.tidalMediaSessionMetadata=";
    let meta: Value = html
        .find(marker)
        .and_then(|i| {
            serde_json::Deserializer::from_str(&html[i + marker.len()..])
                .into_iter::<Value>()
                .next()?
                .ok()
        })
        .unwrap_or(Value::Null);
    html.split("<list-item")
        .skip(1)
        .filter(|item| item.contains("product-type=\"track\""))
        .filter_map(|item| {
            let id = TIDAL_ID.captures(item)?.get(1)?.as_str();
            let m = meta.get(id)?;
            Some(LinkTrack {
                title: text(m, "/title"),
                artist: text(m, "/artist"),
                duration_sec: TIDAL_TIME
                    .captures(item)
                    .and_then(|c| mmss(c.get(1)?.as_str())),
            })
        })
        .filter(|t| !t.title.is_empty())
        .collect()
}

async fn get(http: &Http, url: &str) -> Result<String, String> {
    let r = http
        .get(url, &[("User-Agent", UA), ("Accept-Language", "en")])
        .await
        .map_err(|_| "network")?;
    match r.status {
        200..=299 => Ok(r.body),
        400 | 404 | 410 => Err("not_found".into()),
        _ => Err("network".into()),
    }
}

/// Gatunek i rok albumu z Deezera (wyszukiwanie po wykonawcy i tytule), „” i 0, gdy ich nie ma;
/// Err tylko przy braku sieci, żeby nie zapamiętać pustki.
pub async fn deezer_album(artist: &str, title: &str) -> Result<(String, u32), String> {
    let http = Http::net().ok_or("network")?;
    let q = format!(
        "artist:\"{}\" track:\"{}\"",
        crate::scrobble_clean::credited_artist(artist).replace('"', ""),
        title.replace('"', "")
    );
    let url = Url::parse_with_params(
        "https://api.deezer.com/search",
        &[("q", q.as_str()), ("limit", "1")],
    )
    .map_err(|_| "network")?;
    let found: Value =
        serde_json::from_str(&get(&http, url.as_str()).await?).map_err(|_| "network")?;
    let Some(album) = found["data"][0]["album"]["id"].as_u64() else {
        return Ok(Default::default());
    };
    let album: Value =
        serde_json::from_str(&get(&http, &format!("https://api.deezer.com/album/{album}")).await?)
            .map_err(|_| "network")?;
    Ok(genre_and_year(&album))
}

fn genre_and_year(album: &Value) -> (String, u32) {
    let genre = album["genres"]["data"][0]["name"].as_str().unwrap_or("");
    let date = album["release_date"].as_str().unwrap_or("");
    let year = date.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0);
    (genre.trim().to_string(), year)
}

async fn deezer(http: &Http, kind: &'static str, id: &str) -> Result<LinkList, String> {
    let head: Value =
        serde_json::from_str(&get(http, &format!("https://api.deezer.com/{kind}/{id}")).await?)
            .map_err(|_| "network")?;
    if head.get("error").is_some() {
        return Err("not_found".into());
    }
    let total = head
        .get("nb_tracks")
        .and_then(Value::as_u64)
        .map(|n| n as u32);
    // index liczy pozycje Deezera, także te bez tytułu, które parser pomija
    let (mut tracks, mut index) = (Vec::new(), 0);
    while tracks.len() < MAX_TRACKS {
        let url = format!("https://api.deezer.com/{kind}/{id}/tracks?limit=100&index={index}");
        let page: Value = serde_json::from_str(&get(http, &url).await?).map_err(|_| "network")?;
        let got = page["data"].as_array().map_or(0, Vec::len);
        index += got;
        tracks.extend(parse_deezer_page(&page));
        let more = page.get("next").is_some() && got > 0;
        if !more || total.is_some_and(|t| index >= t as usize) {
            break;
        }
    }
    Ok(LinkList {
        service: "deezer",
        kind,
        id: id.into(),
        name: text(&head, "/title"),
        tracks,
        total,
        partial: false,
    })
}

async fn fetch(http: &Http, link: Link) -> Result<LinkList, String> {
    let mut list = match link {
        Link::Spotify(kind, id) => {
            let (name, tracks) = parse_spotify(
                &get(http, &format!("https://open.spotify.com/embed/{kind}/{id}")).await?,
            )?;
            let partial = kind == "playlist" && tracks.len() >= SPOTIFY_EMBED_LIMIT;
            LinkList {
                service: "spotify",
                kind,
                id,
                name,
                tracks,
                total: None,
                partial,
            }
        }
        Link::Deezer(kind, id) => deezer(http, kind, &id).await?,
        Link::Apple(kind, url) => {
            let (name, tracks, total) = parse_apple(&get(http, &url).await?)?;
            LinkList {
                service: "apple",
                kind,
                id: url,
                name,
                tracks,
                total,
                partial: false,
            }
        }
        Link::Tidal(id) => {
            let tracks = parse_tidal_embed(
                &get(http, &format!("https://embed.tidal.com/playlists/{id}")).await?,
            );
            // nazwa i liczba utworów są tylko na stronie playlisty; bez nich import i tak działa
            let page = get(http, &format!("https://tidal.com/playlist/{id}"))
                .await
                .unwrap_or_default();
            let ld: Value = json_after(&page, "type=\"application/ld+json\"")
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);
            let total = ld
                .get("numTracks")
                .and_then(Value::as_u64)
                .map(|n| n as u32);
            LinkList {
                service: "tidal",
                kind: "playlist",
                id,
                name: text(&ld, "/name"),
                tracks,
                total,
                partial: false,
            }
        }
        Link::Amazon => return Err("amazon".into()),
        Link::Short(_) | Link::SpotifyOne(..) => return Err("unsupported".into()),
    };
    list.tracks.truncate(MAX_TRACKS);
    if list.tracks.is_empty() {
        return Err("empty".into());
    }
    if list.total.is_some_and(|t| t as usize > list.tracks.len()) {
        list.partial = true;
    }
    Ok(list)
}

/// Playlista z linku: `{service, kind, id, name, tracks, total, partial}`.
pub async fn playlist_import_link_native(url: String) -> Result<Value, String> {
    if url.len() > 2048 {
        return Err("unsupported".into());
    }
    let link = match classify(&url)? {
        Link::Short(u) => classify(resolve_short(u).await?.as_str())?,
        link => link,
    };
    let list = fetch(&Http::net().ok_or("network")?, link).await?;
    serde_json::to_value(list).map_err(|e| e.to_string())
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LinkMeta {
    kind: &'static str,
    title: String,
    artist: String,
    duration_sec: Option<u32>,
}

fn parse_spotify_one(kind: &'static str, html: &str) -> Result<LinkMeta, String> {
    let raw = json_after(html, "id=\"__NEXT_DATA__\"").ok_or("not_found")?;
    let v: Value = serde_json::from_str(raw).map_err(|_| "not_found")?;
    let e = v
        .pointer("/props/pageProps/state/data/entity")
        .ok_or("not_found")?;
    let artist = e
        .get("artists")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|x| text(x, "/name"))
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|a| !a.is_empty())
        // album ma wykonawcę tylko w podtytule
        .unwrap_or_else(|| text(e, "/subtitle"));
    let title = text(e, "/name");
    if title.is_empty() {
        return Err("not_found".into());
    }
    Ok(LinkMeta {
        kind,
        title,
        artist,
        duration_sec: secs(e.get("duration").and_then(Value::as_u64)),
    })
}

/// Link z innego serwisu w wyszukiwarce: utwór, wykonawca i album z nazwą do szukania, playlista tylko z rodzajem.
pub async fn link_meta_native(url: String) -> Result<LinkMeta, String> {
    if url.len() > 2048 {
        return Err("unsupported".into());
    }
    let url = match classify(&url) {
        Ok(Link::Short(u)) => resolve_short(u).await?.to_string(),
        _ => url,
    };
    if let Some(one) = web_url(&url).and_then(|u| one_of(&u)) {
        return meta_of(&Http::net().ok_or("network")?, one).await;
    }
    match classify(&url)? {
        Link::SpotifyOne(kind, id) => {
            let http = Http::net().ok_or("network")?;
            let html = get(
                &http,
                &format!("https://open.spotify.com/embed/{kind}/{id}"),
            )
            .await?;
            parse_spotify_one(kind, &html)
        }
        Link::Spotify("album", id) => {
            let http = Http::net().ok_or("network")?;
            let url = format!("https://open.spotify.com/embed/album/{id}");
            parse_spotify_one("album", &get(&http, &url).await?)
        }
        Link::Spotify(kind, _) | Link::Deezer(kind, _) | Link::Apple(kind, _) => Ok(LinkMeta {
            kind,
            title: String::new(),
            artist: String::new(),
            duration_sec: None,
        }),
        Link::Tidal(_) => Ok(LinkMeta {
            kind: "playlist",
            title: String::new(),
            artist: String::new(),
            duration_sec: None,
        }),
        _ => Err("unsupported".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::http::fake;
    use serde_json::json;

    #[test]
    fn a_song_link_from_another_service_names_its_song() {
        let one = |s: &str| one_of(&web_url(s).unwrap());
        let apple = |id: &str, c: &str| Some(One::Apple(id.into(), c.into()));
        let song = "https://music.apple.com/pl/album/loser/1836226516?i=1836226731&uo=4";
        assert_eq!(one(song), apple("1836226731", "pl"));
        assert_eq!(
            one("music.apple.com/us/artist/x/290242959"),
            apple("290242959", "us")
        );
        assert_eq!(
            one("https://www.shazam.com/pl-pl/song/1787023936/dtmf"),
            apple("1787023936", "us")
        );
        assert_eq!(
            one("https://www.shazam.com/track/497082990/x"),
            Some(One::Shazam("497082990".into()))
        );
        assert_eq!(
            one("https://www.deezer.com/pl/track/908604612?a=1"),
            Some(One::Deezer("track", "908604612".into()))
        );
        assert_eq!(
            one("https://tidal.com/browse/track/134858527"),
            Some(One::Tidal("track", "134858527".into()))
        );
        assert_eq!(
            one("https://tidal.com/album/after-hours/134858516"),
            Some(One::Tidal("album", "134858516".into()))
        );
        for bad in [
            "https://music.apple.com/us/playlist/x/pl.f4d1",
            "https://deezer.com.evil.com/track/1",
            "https://www.shazam.com/charts/top-200",
            "https://tidal.com/track/abc",
        ] {
            assert_eq!(one(bad), None, "{bad}");
        }
        assert_eq!(other_link(song), Some(("Apple Music", true)));
        assert_eq!(
            other_link("https://www.deezer.com/pl/playlist/3155776842"),
            Some(("Deezer", false))
        );
        assert_eq!(
            other_link("https://link.deezer.com/s/30abc"),
            Some(("Deezer", false))
        );
        assert_eq!(other_link("https://example.com/track/1"), None);
        let meta = |kind, artist: &str, secs| LinkMeta {
            kind,
            title: "Name".into(),
            artist: artist.into(),
            duration_sec: secs,
        };
        let got = parse_apple_one(
            &json!({ "results": [{ "wrapperType": "track", "trackName": "Name",
            "artistName": "Band", "trackTimeMillis": 223_070 }] })
            .to_string(),
        );
        assert_eq!(got, Ok(meta("track", "Band", Some(223))));
        assert!(parse_apple_one(r#"{"resultCount":0,"results":[]}"#).is_err());
        let got = parse_deezer_one("artist", r#"{"name":"Name"}"#);
        assert_eq!(got, Ok(meta("artist", "", None)));
        assert!(parse_deezer_one("track", r#"{"error":{"code":800}}"#).is_err());
        let page = r#"<script type="application/ld+json">{"name":"Name","duration":"PT1H3M20S","byArtist":[{"name":"Band"}]}</script>"#;
        assert_eq!(
            parse_tidal_one("track", page),
            Ok(meta("track", "Band", Some(3800)))
        );
    }

    #[test]
    fn links_from_every_service_are_recognised() {
        let sp = "37i9dQZF1DXcBWIGoYBM5M";
        assert_eq!(
            classify(&format!("https://open.spotify.com/playlist/{sp}?si=abc")),
            Ok(Link::Spotify("playlist", sp.into()))
        );
        assert_eq!(
            classify(&format!("open.spotify.com/intl-pl/album/{sp}")),
            Ok(Link::Spotify("album", sp.into()))
        );
        assert_eq!(
            classify(&format!("spotify:playlist:{sp}")),
            Ok(Link::Spotify("playlist", sp.into()))
        );
        assert_eq!(
            classify("https://www.deezer.com/pl/playlist/3155776842"),
            Ok(Link::Deezer("playlist", "3155776842".into()))
        );
        assert_eq!(
            classify("https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb?l=pl"),
            Ok(Link::Apple("playlist", "https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb".into()))
        );
        let uuid = "1b418bb8-90a7-4f87-901d-707993838346";
        assert_eq!(
            classify(&format!("https://listen.tidal.com/browse/playlist/{uuid}")),
            Ok(Link::Tidal(uuid.into()))
        );
        assert_eq!(
            classify("https://music.amazon.de/playlists/B07H8MW4ZB"),
            Ok(Link::Amazon)
        );
        assert!(matches!(
            classify("https://spotify.link/AbCdEf"),
            Ok(Link::Short(_))
        ));
        assert_eq!(
            classify(&format!("https://open.spotify.com/intl-de/track/{sp}?si=x")),
            Ok(Link::SpotifyOne("track", sp.into()))
        );
        assert_eq!(
            classify(&format!("spotify:artist:{sp}")),
            Ok(Link::SpotifyOne("artist", sp.into()))
        );
        for bad in [
            "https://open.spotify.com/show/37i9dQZF1DXcBWIGoYBM5M",
            "https://open.spotify.com/track/short",
            "https://example.com/playlist/1",
            "file:///C:/x",
            "https://music.apple.com/us/playlist/x/123",
            "https://open.spotify.com.evil.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
        ] {
            assert!(classify(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn spotify_embed_gives_titles_artists_and_seconds() {
        let data = json!({"props": {"pageProps": {"state": {"data": {"entity": {
        "name": "Mix", "trackList": [
            {"title": "Song One", "subtitle": "Band,\u{a0}Guest", "duration": 201_600},
            {"title": "", "subtitle": "x", "duration": 1}
        ]}}}}}});
        let html = format!(
            r#"<html><script id="__NEXT_DATA__" type="application/json">{data}</script></html>"#
        );
        let (name, tracks) = parse_spotify(&html).unwrap();
        assert_eq!(name, "Mix");
        assert_eq!(
            tracks,
            vec![LinkTrack {
                title: "Song One".into(),
                artist: "Band, Guest".into(),
                duration_sec: Some(202)
            }]
        );
    }

    #[test]
    fn apple_takes_track_artist_then_links_then_album_artist() {
        let data = json!({"data": [{"data": {"sections": [
            {"itemKind": "containerDetailHeaderLockup", "items": [{"title": "Record", "trackCount": 3, "subtitleLinks": [{"title": "Band"}]}]},
            {"itemKind": "trackLockup", "items": [
                {"title": "A", "artistName": "Solo", "duration": 60_000},
                {"title": "B", "subtitleLinks": [{"title": "X"}, {"title": "Y"}]},
                {"title": "C"}
            ]}
        ]}}]});
        let html = format!(
            r#"<script type="application/json" id="serialized-server-data">{data}</script>"#
        );
        let (name, tracks, total) = parse_apple(&html).unwrap();
        assert_eq!((name.as_str(), total), ("Record", Some(3)));
        let artists: Vec<&str> = tracks.iter().map(|t| t.artist.as_str()).collect();
        assert_eq!(artists, ["Solo", "X, Y", "Band"]);
        assert_eq!(tracks[0].duration_sec, Some(60));
    }

    #[test]
    fn tidal_embed_keeps_page_order_and_durations() {
        let html = r#"<script>window.tidalCountryCode='PL';
            window.tidalMediaSessionMetadata={"2":{"title":"Second","artist":"B"},"1":{"title":"First","artist":"A, C"}};
            </script>
            <list-item tabindex="1" product-id="1" product-type="track"><span slot="title">First</span><time slot="duration">2:55</time></list-item>
            <list-item tabindex="1" product-id="9" product-type="video"><time slot="duration">1:00</time></list-item>
            <list-item tabindex="1" product-id="2" product-type="track"><time slot="duration">1:02:03</time></list-item>"#;
        let t = parse_tidal_embed(html);
        assert_eq!(
            t.iter().map(|x| x.title.as_str()).collect::<Vec<_>>(),
            ["First", "Second"]
        );
        assert_eq!(
            (t[0].duration_sec, t[1].duration_sec),
            (Some(175), Some(3723))
        );
        assert_eq!(t[0].artist, "A, C");
    }

    #[tokio::test]
    async fn deezer_follows_pages_until_the_whole_playlist_is_read() {
        let (http, log) = fake::serve(|r| {
            // utwór 7 stracił tytuł, jak pozycje wycofane z Deezera
            let track = |n: usize| json!({"title": if n == 7 { String::new() } else { format!("T{n}") }, "artist": {"name": "A"}, "duration": 100});
            if !r.url.contains("/tracks") {
                return fake::json(200, json!({"title": "Big", "nb_tracks": 150}));
            }
            let from: usize = r.param("index").unwrap().parse().unwrap();
            let n = 150usize.saturating_sub(from).min(100);
            let mut page = json!({"data": (from..from + n).map(track).collect::<Vec<_>>()});
            if from + n < 150 {
                page["next"] = json!("https://api.deezer.com/next");
            }
            fake::json(200, page)
        });
        let list = fetch(&http, Link::Deezer("playlist", "42".into()))
            .await
            .unwrap();
        assert_eq!(
            (list.name.as_str(), list.tracks.len(), list.partial),
            ("Big", 149, true)
        );
        let around: Vec<_> = list.tracks[98..101].iter().map(|t| &t.title).collect();
        assert_eq!(around, ["T99", "T100", "T101"]);
        assert_eq!(log.lock().unwrap().len(), 3);
        let (gone, _) = fake::serve(|_| fake::json(200, json!({"error": {"code": 800}})));
        assert_eq!(
            fetch(&gone, Link::Deezer("album", "1".into()))
                .await
                .unwrap_err(),
            "not_found"
        );
    }

    #[test]
    fn a_spotify_song_or_artist_link_gives_a_name_to_search() {
        let page = |entity: serde_json::Value| {
            let data = json!({"props": {"pageProps": {"state": {"data": {"entity": entity}}}}});
            format!("<script id=\"__NEXT_DATA__\" type=\"application/json\">{data}</script>")
        };
        let song = page(
            json!({"name": "Never Gonna Give You Up", "duration": 213_560,
            "artists": [{"name": "Rick Astley"}, {"name": ""}, {"name": "Guest"}]}),
        );
        assert_eq!(
            parse_spotify_one("track", &song),
            Ok(LinkMeta {
                kind: "track",
                title: "Never Gonna Give You Up".into(),
                artist: "Rick Astley, Guest".into(),
                duration_sec: Some(214),
            })
        );
        let artist =
            parse_spotify_one("artist", &page(json!({"name": "Daft Punk", "duration": 0})));
        assert_eq!(
            artist.map(|m| (m.title, m.artist, m.duration_sec)),
            Ok(("Daft Punk".into(), String::new(), None))
        );
        assert!(parse_spotify_one("track", &page(json!({"name": ""}))).is_err());
        assert!(parse_spotify_one("track", "<html></html>").is_err());
    }
}
