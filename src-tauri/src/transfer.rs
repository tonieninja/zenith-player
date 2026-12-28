//! Przenoszenie muzyki: listy z pliku (dane konta Spotify albo CSV) i zapisany postęp.

use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

// biblioteka z dziesiątkami tysięcy utworów to kilkanaście megabajtów
const MAX_FILE: u64 = 256 << 20;

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FileTrack {
    title: String,
    artist: String,
    duration_sec: Option<f64>,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct FileList {
    name: String,
    /// Polubione utwory, a nie zwykła playlista.
    liked: bool,
    tracks: Vec<FileTrack>,
    /// Same id filmów (Google Takeout); tytuły dociąga okno.
    ids: Vec<String>,
}

fn track(title: &Value, artist: &Value) -> Option<FileTrack> {
    Some(FileTrack {
        title: title.as_str().filter(|t| !t.is_empty())?.into(),
        artist: artist.as_str().unwrap_or_default().into(),
        duration_sec: None,
    })
}

fn from_json(v: &Value) -> Vec<FileList> {
    let rows = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let liked = rows(&v["tracks"])
        .iter()
        .filter_map(|t| track(&t["track"], &t["artist"]))
        .collect();
    let mut lists = vec![FileList {
        name: String::new(),
        liked: true,
        tracks: liked,
        ids: Vec::new(),
    }];
    // odcinki podcastów i pliki z dysku mają w tym miejscu null
    lists.extend(rows(&v["playlists"]).iter().map(|p| {
        FileList {
            name: p["name"].as_str().unwrap_or_default().into(),
            liked: false,
            tracks: rows(&p["items"])
                .iter()
                .filter_map(|i| track(&i["track"]["trackName"], &i["track"]["artistName"]))
                .collect(),
            ids: Vec::new(),
        }
    }));
    lists
}

/// Wiersze CSV z polami w cudzysłowach, także z przecinkiem i końcem linii w środku.
fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

/// Tabela z Exportify, TuneMyMusic, Soundiiz albo z eksportu Zenitha.
fn from_csv(name: &str, text: &str) -> Vec<FileList> {
    // eksport Zenitha zaczyna się wierszem „# nazwa listy”, a nagłówki ma dopiero pod nim
    let text = text.trim_start_matches('\u{feff}');
    let text = match text.strip_prefix("# ") {
        Some(rest) => rest.split_once('\n').map_or("", |r| r.1),
        None => text,
    };
    let mut rows = csv_rows(text).into_iter();
    // każdy eksporter pisze nagłówki po swojemu: „Artist Name(s)”, „artist_name”, „Artist”
    let plain = |h: &String| -> String {
        let letters = h.chars().filter(|c| c.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    let head: Vec<String> = rows.next().unwrap_or_default().iter().map(plain).collect();
    let col = |names: &[&str]| names.iter().find_map(|n| head.iter().position(|h| h == n));
    let (Some(title), Some(artist)) = (
        col(&["trackname", "title", "songname", "track", "song", "name"]),
        col(&["artistnames", "artistname", "artists", "artist"]),
    ) else {
        return from_takeout(name, rows);
    };
    let ms = col(&["durationms", "trackdurationms"]);
    let secs = col(&["duration", "durations", "durationsec", "durationseconds"]);
    let playlist = col(&["playlistname", "playlist"]);
    let stem = Path::new(name).file_stem().unwrap_or_default();
    let stem = stem.to_string_lossy().replace('_', " ");
    let cell = |r: &[String], i: Option<usize>| Some(r.get(i?)?.trim().to_string());
    let number = |r: &[String], i| cell(r, i)?.parse::<f64>().ok();
    let mut lists: Vec<FileList> = Vec::new();
    for r in rows {
        let Some(title) = cell(&r, Some(title)).filter(|t| !t.is_empty()) else {
            continue;
        };
        // jeden plik może mieć wiele playlist, a bez tej kolumny nazwą jest nazwa pliku
        let of = cell(&r, playlist).filter(|p| !p.is_empty());
        let name = of.unwrap_or_else(|| stem.clone());
        let at = lists
            .iter()
            .position(|l| l.name == name)
            .unwrap_or_else(|| {
                lists.push(FileList {
                    liked: name.to_lowercase().starts_with("liked"),
                    name,
                    tracks: Vec::new(),
                    ids: Vec::new(),
                });
                lists.len() - 1
            });
        lists[at].tracks.push(FileTrack {
            title,
            artist: cell(&r, Some(artist))
                .unwrap_or_default()
                .replace(';', ", "),
            duration_sec: number(&r, ms)
                .map(|v| (v / 1000.0).round())
                .or_else(|| number(&r, secs)),
        });
    }
    lists
}

/// Playlista z Google Takeout: nagłówki są w języku konta, więc poznaje się ją po id w pierwszej kolumnie.
fn from_takeout(name: &str, rows: impl Iterator<Item = Vec<String>>) -> Vec<FileList> {
    let first = rows.filter_map(|r| r.into_iter().next());
    let ids: Vec<String> = first.filter(|c| !c.trim().is_empty()).collect();
    if ids.is_empty() || !ids.iter().all(|id| crate::innertube::is_video_id(id)) {
        return Vec::new();
    }
    let stem = Path::new(name).file_stem().unwrap_or_default();
    let stem = stem.to_string_lossy();
    let name = stem.strip_suffix("-videos").unwrap_or(&stem).to_string();
    vec![FileList {
        liked: ["liked videos", "liked music", "liked songs"]
            .contains(&name.to_lowercase().as_str()),
        name,
        tracks: Vec::new(),
        ids,
    }]
}

fn one(name: &str, r: impl Read) -> Vec<FileList> {
    let mut raw = Vec::new();
    if r.take(MAX_FILE).read_to_end(&mut raw).is_err() {
        return Vec::new();
    }
    if name.to_lowercase().ends_with(".csv") {
        return from_csv(name, &crate::lyrics::own_file::decode(&raw));
    }
    serde_json::from_slice(&raw)
        .map(|v| from_json(&v))
        .unwrap_or_default()
}

fn read(path: &Path) -> Result<Vec<FileList>, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let name = path.to_string_lossy();
    let mut lists = Vec::new();
    if name.to_lowercase().ends_with(".zip") {
        let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(|e| e.to_string())?;
        let mut names: Vec<(usize, String, usize)> = (0..zip.len())
            .filter_map(|i| {
                let name = zip.by_index(i).ok()?.name().ok()?.to_string();
                Some((name.len(), name, i))
            })
            .collect();
        // Playlist10.json ma stać po Playlist9.json
        names.sort();
        for (_, name, i) in names {
            // historia słuchania w tym samym archiwum bywa wielka, a list w niej nie ma
            let low = name.to_lowercase();
            if low.ends_with(".csv") || low.contains("yourlibrary") || low.contains("playlist") {
                if let Ok(f) = zip.by_index(i) {
                    lists.extend(one(&name, f));
                }
            }
        }
    } else {
        lists = one(&name, file);
    }
    lists.retain(|l| !l.tracks.is_empty() || !l.ids.is_empty());
    lists.sort_by_key(|l| !l.liked);
    Ok(lists)
}

/// Listy z pliku wybranego w oknie (eksport danych Spotify: zip, json albo csv).
pub fn file_lists_native(path: PathBuf) -> Result<Value, String> {
    serde_json::to_value(read(&path)?).map_err(|e| e.to_string())
}

fn progress_file() -> Result<PathBuf, String> {
    let dir = crate::host::local_data_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("transfer.json"))
}

/// Niedokończone przenoszenie; None, gdy nic nie czeka.
pub fn transfer_load() -> Result<Option<String>, String> {
    match std::fs::read_to_string(progress_file()?) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Zapis postępu; pusta wartość kasuje plik.
pub fn transfer_save(body: Option<String>) -> Result<(), String> {
    let path = progress_file()?;
    let done = match body {
        Some(b) => crate::fsx::write_atomic(&path, b.as_bytes()),
        None => std::fs::remove_file(&path).or_else(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Ok(()),
            _ => Err(e),
        }),
    };
    done.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn names(l: &FileList) -> Vec<(&str, &str)> {
        let t = l.tracks.iter();
        t.map(|t| (t.artist.as_str(), t.title.as_str())).collect()
    }

    #[test]
    fn the_account_archive_gives_liked_songs_first_and_then_playlists() {
        let dir = std::env::temp_dir().join(format!("zenith-spotify-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("my_spotify_data.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let playlists = r#"{"playlists":[{"name":"Run","items":[
            {"track":{"trackName":"One","artistName":"Ann"}},{"track":null,"episode":{}}]},
            {"name":"Empty","items":[]}]}"#;
        let library = r#"{"tracks":[{"artist":"Bob","album":"X","track":"Two"}],"albums":[]}"#;
        for (name, text) in [
            ("Spotify Account Data/Playlist1.json", playlists),
            ("Spotify Account Data/YourLibrary.json", library),
            ("Spotify Account Data/StreamingHistory_music_0.json", "[{}]"),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        let lists = read(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(lists.len(), 2);
        assert_eq!(
            (lists[0].liked, names(&lists[0])),
            (true, vec![("Bob", "Two")])
        );
        assert_eq!(
            (lists[1].name.as_str(), names(&lists[1])),
            ("Run", vec![("Ann", "One")])
        );
    }

    #[test]
    fn a_table_keeps_the_order_quotes_and_lengths() {
        let text = "\u{feff}Track URI,Track Name,Artist Name(s),Duration (ms)\r\n\
                    u,\"Say \"\"Hi\"\", you\",Ann;Bob,215400\r\nu,,Nobody,1\r\nu,Last,Cleo,";
        let l = &from_csv("x/Liked_Songs.csv", text)[0];
        assert_eq!((l.name.as_str(), l.liked), ("Liked Songs", true));
        assert_eq!(
            names(l),
            [("Ann, Bob", "Say \"Hi\", you"), ("Cleo", "Last")]
        );
        assert_eq!(l.tracks[0].duration_sec, Some(215.0));
        assert_eq!(l.tracks[1].duration_sec, None);
        assert!(from_csv("a.csv", "a,b\n1,2").is_empty());
        // Takeout: polskie nagłówki, pusty wiersz na końcu; spis playlist obok nie jest listą utworów
        let text = "Identyfikator filmu,Sygnatura\ndQw4w9WgXcQ,2024\n-_a1b2c3d4E,2025\n\n";
        let l = &from_csv("Takeout/YT/playlisty/Do biegania-videos.csv", text)[0];
        assert_eq!((l.name.as_str(), l.liked), ("Do biegania", false));
        let liked = |name: &str| from_csv(name, text)[0].liked;
        assert!(liked("Liked videos.csv") && !liked("Liked by Ola-videos.csv"));
        assert_eq!(l.ids, ["dQw4w9WgXcQ", "-_a1b2c3d4E"]);
        assert!(from_csv("playlists.csv", "Playlist ID,Opis\nPL0123456789abcdef,x").is_empty());
        let row = serde_json::json!({ "title": "One", "artist": "Ann", "durationSec": 61 });
        let own = crate::export_file::playlist_csv("My \"best\"", &[row]);
        let l = &from_csv("My best.csv", &own)[0];
        assert_eq!(
            (names(l), l.tracks[0].duration_sec),
            (vec![("Ann", "One")], Some(61.0))
        );
    }

    #[test]
    fn one_table_may_hold_many_playlists() {
        let text = "Track name,Artist name,Album,Playlist name,Type\n\
                    A,Ann,,Run,Playlist\nB,Bob,,Liked Songs,Favorite\nC,Cleo,,Run,Playlist\n";
        let lists = from_csv("My Spotify Library.csv", text);
        assert_eq!(lists.len(), 2);
        assert_eq!(names(&lists[0]), [("Ann", "A"), ("Cleo", "C")]);
        assert_eq!((lists[0].liked, lists[1].liked), (false, true));
    }
}
