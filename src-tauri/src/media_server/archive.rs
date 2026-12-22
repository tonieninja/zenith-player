//! Koncerty z archive.org (zbiór Live Music Archive): nagrania, na których rozdawanie zgodzili się wykonawcy.
//! Bez konta i bez kluczy; utwory idą tą samą drogą co z własnego serwera.

use super::{card, http, json_of, text, Song, API_SECS};
use serde_json::Value;
use std::collections::BTreeMap;

/// Początek `Song::sid` i id okładki.
pub(super) const TAG: &str = "ia:";
/// Rodzaj strony w `srv:ia:<koncert>`.
pub(super) const KIND: &str = "ia";
const ROWS: usize = 60;

/// Nazwa koncertu trafia do adresu, więc tylko znaki, których używa archive.org.
fn valid(item: &str) -> bool {
    let ok = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-');
    !item.is_empty() && item.len() <= 120 && item.bytes().all(ok) && !item.starts_with('.')
}

/// Koncert z wklejonego linku `archive.org/details/<koncert>`.
pub(super) fn item_of(link: &str) -> Option<&str> {
    let rest = link.trim().split_once("archive.org/")?.1;
    let rest = rest
        .strip_prefix("details/")
        .or_else(|| rest.strip_prefix("download/"))?;
    rest.split(['/', '?', '#']).next().filter(|i| valid(i))
}

/// Same słowa: dwukropki i nawiasy to składnia wyszukiwarki archive.org.
fn question(query: &str) -> Option<String> {
    let words: Vec<&str> = query
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty() && !matches!(*w, "AND" | "OR" | "NOT" | "TO"))
        .take(12)
        .collect();
    let q = words.join(" ");
    (!q.is_empty())
        .then(|| format!("mediatype:(etree) AND (creator:({q}) OR title:({q}) OR coverage:({q}))"))
}

fn first(v: &Value) -> String {
    text(if v.is_array() { &v[0] } else { v })
}

pub(super) async fn search(query: &str) -> Result<Vec<Value>, String> {
    if let Some(item) = item_of(query) {
        let v = about(item).await?;
        return Ok(vec![concert(&v["metadata"])]);
    }
    let Some(q) = question(query) else {
        return Ok(Vec::new());
    };
    let rows = ROWS.to_string();
    let mut ask = vec![("q", q.as_str()), ("rows", &rows), ("output", "json")];
    ask.push(("sort[]", "downloads desc"));
    ask.extend(["identifier", "title", "creator", "date", "venue"].map(|f| ("fl[]", f)));
    let url = "https://archive.org/advancedsearch.php";
    let v = json_of(http(url)?.get(url).query(&ask), API_SECS).await?;
    let docs = v["response"]["docs"].as_array().ok_or("unsupported")?;
    let known = docs.iter().filter(|d| valid(&text(&d["identifier"])));
    Ok(known.map(concert).collect())
}

fn concert(d: &Value) -> Value {
    let item = text(&d["identifier"]);
    let day = text(&d["date"]).chars().take(10).collect::<String>();
    let sub: Vec<String> = [first(&d["creator"]), day, first(&d["venue"])]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    let title = Some(first(&d["title"])).filter(|t| !t.is_empty());
    let title = title.unwrap_or_else(|| item.clone());
    let mut c = card(
        KIND,
        &item,
        &title,
        &sub.join(" • "),
        &format!("{TAG}{item}"),
    );
    c["type"] = "album".into();
    c
}

async fn about(item: &str) -> Result<Value, String> {
    let url = format!("https://archive.org/metadata/{item}");
    let v = json_of(http(&url)?.get(&url), API_SECS).await?;
    if v["metadata"].is_object() {
        Ok(v)
    } else {
        Err("http 404".into())
    }
}

pub(super) async fn songs(item: &str) -> Result<Vec<Song>, String> {
    if !valid(item) {
        return Err("bad id".into());
    }
    Ok(songs_in(item, &about(item).await?))
}

/// „06:21”, „1:02:03” albo „273.44”.
fn secs(v: &Value) -> f64 {
    let part = |s: &str| s.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    let all: Option<Vec<f64>> = text(v).split(':').map(part).collect();
    all.map_or(0.0, |p| p.into_iter().fold(0.0, |a, n| a * 60.0 + n))
}

/// Im niżej, tym lepiej; None to plik, którego Zenith nie zagra (Shorten, ALAC w starym formacie, tekst).
fn rank(name: &str) -> Option<(u8, String)> {
    let ext = name.rsplit_once('.')?.1.to_ascii_lowercase();
    let n = match ext.as_str() {
        "flac" => 0,
        "wav" => 1,
        "mp3" => 2,
        "ogg" => 3,
        _ => return None,
    };
    Some((n, ext))
}

fn songs_in(item: &str, v: &Value) -> Vec<Song> {
    let meta = &v["metadata"];
    let (album, artist) = (first(&meta["title"]), first(&meta["creator"]));
    // ten sam utwór leży w kilku formatach pod jedną nazwą; kolejność nazw to kolejność koncertu
    let mut best: BTreeMap<String, (u8, String, &Value)> = BTreeMap::new();
    for f in v["files"].as_array().into_iter().flatten() {
        let name = text(&f["name"]);
        let Some((n, ext)) = rank(&name) else {
            continue;
        };
        // nagrania tylko do słuchania oddają same pochodne, a oryginał odmawia
        if text(&f["private"]) == "true" || name.contains("..") {
            continue;
        }
        let base = name[..name.len() - ext.len() - 1]
            .trim_end_matches("_vbr")
            .trim_end_matches("_64kb");
        if best.get(base).is_none_or(|(m, _, _)| n < *m) {
            best.insert(base.to_string(), (n, ext, f));
        }
    }
    let song = |(base, (_, suffix, f)): (String, (u8, String, &Value))| {
        let secs = secs(&f["length"]);
        let size = text(&f["size"]).parse::<f64>().unwrap_or(0.0);
        let name = text(&f["name"]);
        let title = Some(first(&f["title"])).filter(|t| !t.is_empty());
        Song {
            sid: format!("{TAG}{item}/{name}"),
            title: title.unwrap_or_else(|| base.rsplit('/').next().unwrap_or(&base).to_string()),
            artist: Some(first(&f["artist"]))
                .filter(|a| !a.is_empty())
                .unwrap_or_else(|| artist.clone()),
            album: album.clone(),
            cover: format!("{TAG}{item}"),
            secs,
            kbps: if secs > 0.0 {
                (size * 8.0 / secs / 1000.0) as u32
            } else {
                0
            },
            bits: match text(&f["format"]).as_str() {
                "24bit Flac" => 24,
                "Flac" => 16,
                _ => 0,
            },
            suffix,
            ..Song::default()
        }
    };
    best.into_iter().map(song).collect()
}

pub(super) fn stream(song: &Song) -> Result<reqwest::RequestBuilder, String> {
    let (item, name) = song
        .sid
        .strip_prefix(TAG)
        .and_then(|s| s.split_once('/'))
        .filter(|(item, _)| valid(item))
        .ok_or("bad id")?;
    let mut url = url::Url::parse("https://archive.org/download/").map_err(|e| e.to_string())?;
    url.path_segments_mut()
        .map_err(|()| "bad id")?
        .pop_if_empty()
        .push(item)
        .extend(name.split('/'));
    Ok(http(url.as_str())?.get(url))
}

pub(super) fn cover(item: &str) -> Result<reqwest::RequestBuilder, String> {
    if !valid(item) {
        return Err("bad id".into());
    }
    let url = format!("https://archive.org/services/img/{item}");
    Ok(http(&url)?.get(url))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_concert_plays_the_best_format_of_each_song_in_order() {
        let v = json!({
            "metadata": { "title": "Live", "creator": ["Band", "Other"] },
            "files": [
                { "name": "x-t02.mp3", "format": "VBR MP3", "length": "06:21", "size": "8838656", "title": "Two" },
                { "name": "x-t02.shn", "format": "Shorten", "length": "232.58" },
                { "name": "x-t01.mp3", "format": "VBR MP3", "length": "10", "title": "One" },
                { "name": "x-t01.flac", "format": "24bit Flac", "length": "10.5", "size": "2000000", "title": "One" },
                { "name": "x-t03.flac", "format": "Flac", "private": "true" },
                { "name": "x-t03_vbr.mp3", "format": "VBR MP3" },
                { "name": "x.ffp", "format": "Flac FingerPrint" },
            ],
        });
        let s = songs_in("gd77", &v);
        let got: Vec<_> = s
            .iter()
            .map(|s| (s.title.as_str(), s.suffix.as_str(), s.secs))
            .collect();
        assert_eq!(
            got,
            [
                ("One", "flac", 10.5),
                ("Two", "mp3", 381.0),
                ("x-t03", "mp3", 0.0)
            ]
        );
        assert_eq!(
            (s[0].bits, s[0].artist.as_str(), s[0].album.as_str()),
            (24, "Band", "Live")
        );
        assert_eq!(s[0].sid, "ia:gd77/x-t01.flac");
    }

    #[test]
    fn links_and_questions_are_cleaned() {
        assert_eq!(
            item_of("https://archive.org/details/gd77-05-08.sbd/x.mp3?a=1"),
            Some("gd77-05-08.sbd")
        );
        assert_eq!(item_of("https://archive.org/details/../x"), None);
        assert_eq!(item_of("grateful dead"), None);
        let q = question("Guns N' Roses) OR mediatype:(movies").unwrap();
        assert!(
            q.contains("creator:(Guns N' Roses mediatype movies)"),
            "{q}"
        );
        assert_eq!(question(" :() "), None);
        assert!(valid("sp1997-10-19.ccm4.flac16") && !valid("a/b") && !valid("..") && !valid(""));
    }

    #[test]
    fn a_file_name_cannot_leave_its_concert() {
        let of = |sid: &str| {
            stream(&Song {
                sid: sid.into(),
                ..Song::default()
            })
        };
        let url = |sid: &str| of(sid).unwrap().build().unwrap().url().to_string();
        assert_eq!(
            url("ia:gd77/d1/a b#1.flac"),
            "https://archive.org/download/gd77/d1/a%20b%231.flac"
        );
        assert!(of("ia:../x/y").is_err() && of("ia:gd77").is_err());
    }
}
