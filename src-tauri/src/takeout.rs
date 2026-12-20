// Import historii oglądania z Google Takeout do bazy odsłuchów.

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

// całe archiwum bywa wielkie, ale sama historia to najwyżej setki megabajtów
const MAX_JSON: u64 = 1 << 30;
// plik podaje tylko początki: utwór gra do następnego wpisu, a przed przerwą najwyżej tyle, co typowa piosenka
const MAX_LISTENED: f64 = 240.0;
const SKIPPED_BEFORE: f64 = 30.0;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Entry {
    title: String,
    title_url: String,
    subtitles: Vec<Channel>,
    time: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Channel {
    name: String,
}

#[derive(Debug, PartialEq)]
struct Play {
    id: String,
    title: String,
    artist: String,
    at: i64,
    listened: f64,
    skipped: bool,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Imported {
    pub found: usize,
    pub added: usize,
    pub from: Option<i64>,
    pub to: Option<i64>,
}

/// Początek, który mają prawie wszystkie tytuły, ucięty do pełnych słów.
fn shared_start(titles: &[Vec<char>]) -> String {
    let mut same: Vec<&Vec<char>> = titles.iter().collect();
    let mut n = 0;
    loop {
        let mut seen: HashMap<char, usize> = HashMap::new();
        for c in same.iter().filter_map(|t| t.get(n)) {
            *seen.entry(*c).or_default() += 1;
        }
        // pojedyncze wpisy bywają bez czasownika, więc wystarczy dziewięć na dziesięć
        match seen.into_iter().max_by_key(|(_, k)| *k) {
            Some((c, k)) if k * 10 >= titles.len() * 9 => {
                same.retain(|t| t.get(n) == Some(&c));
                n += 1;
            }
            _ => break,
        }
    }
    let head: String = same.first().map_or(&[][..], |t| &t[..n]).iter().collect();
    // pismo bez odstępów nie ma granicy słowa, więc zostaje cały wspólny kawałek
    match head.rfind(char::is_whitespace) {
        Some(_) => head.trim_end_matches(|c: char| !c.is_whitespace()).into(),
        None => head,
    }
}

/// Google dokleja do tytułu czasownik w języku konta („Watched …” albo „… angesehen”), więc poznajemy go po tym,
/// że powtarza się w całym pliku.
fn verb(titles: &HashSet<&str>) -> (String, String) {
    if titles.len() < 8 {
        return ("Watched ".into(), String::new());
    }
    let start: Vec<Vec<char>> = titles.iter().map(|t| t.chars().collect()).collect();
    let before = shared_start(&start);
    if !before.is_empty() {
        return (before, String::new());
    }
    let end: Vec<Vec<char>> = titles.iter().map(|t| t.chars().rev().collect()).collect();
    (before, shared_start(&end).chars().rev().collect())
}

/// „Queen - Topic” bywa przetłumaczone („Queen - Thema”); dopisek zdradza to, że ma go wielu wykonawców.
fn topic_words(names: &HashSet<&str>) -> HashSet<String> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for n in names {
        if let Some((_, last)) = n.rsplit_once(" - ") {
            *count.entry(last).or_default() += 1;
        }
    }
    count
        .into_iter()
        .filter(|(w, n)| *w == "Topic" || (*n >= 5 && !w.contains(' ')))
        .map(|(w, _)| w.to_string())
        .collect()
}

fn plays_of(mut entries: Vec<Entry>) -> Vec<Play> {
    // reklamy, wpisy i odwiedziny nie mają adresu filmu, a skasowane filmy nie mają kanału
    entries.retain(|e| crate::m3u::youtube_id(&e.title_url).is_some());
    let (before, after) = verb(&entries.iter().map(|e| e.title.as_str()).collect());
    let channels: HashSet<&str> = entries
        .iter()
        .filter_map(|e| e.subtitles.first())
        .map(|c| c.name.as_str())
        .collect();
    let topics = topic_words(&channels);
    let mut timed: Vec<(i64, &Entry)> = entries
        .iter()
        .filter_map(|e| {
            let t = OffsetDateTime::parse(&e.time, &Rfc3339).ok()?;
            Some(((t.unix_timestamp_nanos() / 1_000_000) as i64, e))
        })
        .collect();
    timed.sort_by_key(|(at, _)| *at);
    let mut out = Vec::new();
    for (i, (at, e)) in timed.iter().enumerate() {
        let Some(channel) = e.subtitles.first().map(|c| c.name.trim()) else {
            continue;
        };
        let topic = channel
            .rsplit_once(" - ")
            .filter(|(_, w)| topics.contains(*w))
            .map(|(name, _)| name);
        // zwykły YouTube to nie tylko muzyka; pewne są kanały wykonawców założone przez YouTube
        if topic.is_none() && !e.title_url.contains("://music.youtube.com/") {
            continue;
        }
        let title = e.title.strip_prefix(&before).unwrap_or(&e.title);
        let title = title.strip_suffix(&after).unwrap_or(title).trim();
        let artist = crate::scrobble_clean::tidy(topic.unwrap_or(channel), "").0;
        let Some(id) = crate::m3u::youtube_id(&e.title_url) else {
            continue;
        };
        if title.is_empty() || artist.is_empty() {
            continue;
        }
        let gap = timed
            .get(i + 1)
            .map_or(f64::MAX, |(next, _)| (next - at) as f64 / 1000.0);
        out.push(Play {
            id,
            title: title.into(),
            artist,
            at: *at,
            listened: gap.min(MAX_LISTENED),
            skipped: gap < SKIPPED_BEFORE,
        });
    }
    out
}

fn read_json(r: impl Read) -> Result<Vec<Entry>, serde_json::Error> {
    serde_json::from_reader(BufReader::new(r.take(MAX_JSON)))
}

/// Sam plik JSON albo całe archiwum z Takeout; nazwy folderów i plików są w nim przetłumaczone.
fn read(path: &Path) -> Result<Vec<Entry>, String> {
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut head = [0u8; 2];
    let zipped = file.read_exact(&mut head).is_ok() && &head == b"PK";
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    if !zipped {
        return Ok(read_json(file).unwrap_or_default());
    }
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    let mut all = Vec::new();
    for i in 0..zip.len() {
        let Ok(f) = zip.by_index(i) else { continue };
        if f.name().is_ok_and(|n| n.to_lowercase().ends_with(".json")) {
            all.extend(read_json(f).unwrap_or_default());
        }
    }
    Ok(all)
}

fn save(c: &Connection, plays: &[Play]) -> rusqlite::Result<usize> {
    let tx = c.unchecked_transaction()?;
    let count = || tx.query_row("SELECT COUNT(*) FROM plays", [], |r| r.get::<_, i64>(0));
    let had = count()?;
    {
        let mut q = tx.prepare(
            "INSERT OR IGNORE INTO plays(video_id,title,artist,listened,at,source,skipped,artist_key,title_key)
             VALUES(?1,?2,?3,?4,?5,'takeout',?6,?7,?8)",
        )?;
        for p in plays {
            q.execute(params![
                p.id,
                p.title,
                p.artist,
                p.listened,
                p.at,
                p.skipped,
                crate::db::artist_key(&p.artist),
                crate::db::title_key(&p.title)
            ])?;
        }
    }
    crate::db::drop_import_dupes(&tx)?;
    let added = count()? - had;
    tx.commit()?;
    Ok(added.max(0) as usize)
}

/// Wybrany plik z Takeout trafia do historii słuchania; None, gdy okno wyboru zamknięto.
#[tauri::command]
pub async fn takeout_import(window: tauri::WebviewWindow) -> Result<Option<Imported>, String> {
    crate::auth_store::main_window_only(window.as_ref())?;
    let Some(path) =
        crate::local_files::pick_file(&window, "Google Takeout", &["json", "zip"]).await?
    else {
        return Ok(None);
    };
    let work = crate::rt::spawn_blocking(move || import_file(&path).map(Some));
    work.await.map_err(|e| e.to_string())?
}

/// Import bez okna WebView; plik wybiera okno natywne.
pub fn import_file(path: &std::path::Path) -> Result<Imported, String> {
    let plays = plays_of(read(path)?);
    Ok(Imported {
        found: plays.len(),
        added: crate::db::with(|c| save(c, &plays))?,
        from: plays.first().map(|p| p.at),
        to: plays.last().map(|p| p.at),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::io::Write;

    const START: i64 = 1_700_000_000_000;
    const SONGS: [&str; 10] = [
        "First song",
        "Blue",
        "Night drive",
        "One more",
        "Stay",
        "Glow (Live)",
        "Home",
        "Rain",
        "Echoes",
        "Kids",
    ];

    fn entry(title: &str, host: &str, id: &str, channel: Option<&str>, secs: i64) -> Value {
        let at = OffsetDateTime::from_unix_timestamp(START / 1000 + secs).unwrap();
        let mut e = json!({
            "header": "YouTube Music",
            "title": title,
            "titleUrl": format!("https://{host}/watch?v={id}"),
            "time": at.format(&Rfc3339).unwrap(),
            "products": ["YouTube"],
        });
        if let Some(name) = channel {
            e["subtitles"] =
                json!([{ "name": name, "url": "https://www.youtube.com/channel/UCx" }]);
        }
        e
    }

    fn history(before: &str, after: &str, topic: &str) -> Vec<Value> {
        let ytm = "music.youtube.com";
        // Takeout zaczyna od najnowszych
        let mut all: Vec<Value> = (0..10)
            .map(|i| {
                let title = format!("{before}{}{after}", SONGS[i]);
                let channel = format!("Band {i} - {topic}");
                entry(
                    &title,
                    ytm,
                    &format!("song000000{i}"),
                    Some(&channel),
                    i as i64 * 200,
                )
            })
            .rev()
            .collect();
        all.push(json!({ "header": "YouTube", "title": "Visited YouTube Music", "time": "2023-01-01T00:00:00Z" }));
        all
    }

    fn parsed(v: Vec<Value>) -> Vec<Play> {
        plays_of(serde_json::from_value(Value::Array(v)).unwrap())
    }

    #[test]
    fn the_verb_and_topic_are_dropped_in_any_language() {
        for (before, after, topic) in [
            ("Watched ", "", "Topic"),
            ("Vous avez regardé\u{a0}", "", "Topic"),
            ("", " angesehen", "Thema"),
            ("", "", "Topic"),
        ] {
            let got = parsed(history(before, after, topic));
            assert_eq!(got.len(), 10);
            assert_eq!(
                (got[0].title.as_str(), got[0].artist.as_str()),
                ("First song", "Band 0")
            );
            assert_eq!(got[9].title, SONGS[9], "{before}{after}");
        }
        // wpis bez czasownika, który zaczyna się podobnie, nie skraca go reszcie
        let mut many = history("Watched ", "", "Topic");
        many.extend(history("Watched ", "", "Topic"));
        many.push(entry(
            "Wat is love",
            "music.youtube.com",
            "odd00000000",
            Some("Odd"),
            9000,
        ));
        let got = parsed(many);
        assert_eq!(
            (got[0].title.as_str(), got[20].title.as_str()),
            ("First song", "Wat is love")
        );
    }

    #[test]
    fn only_music_counts_and_the_gap_to_the_next_entry_tells_how_long_it_played() {
        let (ytm, yt) = ("music.youtube.com", "www.youtube.com");
        let got = parsed(vec![
            entry("Watched Cats", yt, "cats0000000", Some("Cat Channel"), 400),
            entry("Watched Gone", ytm, "gone0000000", None, 390),
            entry(
                "Watched Skipped",
                ytm,
                "skip0000000",
                Some("DaftPunkVEVO"),
                380,
            ),
            entry(
                "Watched Full",
                yt,
                "full0000000",
                Some("Queen - Topic"),
                180,
            ),
            entry("Watched Long", ytm, "long0000000", Some("Solo"), -900),
        ]);
        let rows: Vec<_> = got
            .iter()
            .map(|p| (p.title.as_str(), p.artist.as_str(), p.listened, p.skipped))
            .collect();
        assert_eq!(
            rows,
            [
                ("Long", "Solo", 240.0, false),
                ("Full", "Queen", 200.0, false),
                ("Skipped", "Daft Punk", 10.0, true),
            ]
        );
        assert_eq!(got[1].at, START + 180_000);
    }

    #[test]
    fn importing_twice_adds_nothing_and_own_plays_are_not_doubled() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        // Zenith sam zgłasza odtworzenia do YouTube, więc ten utwór jest też w pliku
        c.execute(
            "INSERT INTO plays(video_id,title,artist,at,artist_key,title_key) VALUES('x','First song','Band 0',?1,'band 0','first song')",
            [START - 5000],
        )
        .unwrap();
        let plays = parsed(history("Watched ", "", "Topic"));
        assert_eq!(save(&c, &plays).unwrap(), 9);
        assert_eq!(save(&c, &plays).unwrap(), 0);
    }

    #[test]
    fn a_whole_archive_works_and_a_wrong_file_is_just_empty() {
        let dir = std::env::temp_dir().join("zenith-takeout-test");
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("takeout.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        let opts = zip::write::SimpleFileOptions::default();
        for (name, body) in [
            ("Takeout/archive_browser.html", "<html>".to_string()),
            ("Takeout/YouTube/historia/inne.json", "{\"a\":1}".into()),
            (
                "Takeout/YouTube/historia/historia oglądania.json",
                Value::Array(history("Watched ", "", "Topic")).to_string(),
            ),
        ] {
            zip.start_file(name, opts).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        assert_eq!(plays_of(read(&archive).unwrap()).len(), 10);
        let html = dir.join("watch-history.html");
        std::fs::write(&html, "<html>").unwrap();
        assert!(read(&html).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
