use crate::library::TrackIn;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
enum Loc {
    Youtube(String),
    File(PathBuf),
}

#[derive(Debug, PartialEq)]
pub(crate) struct Entry {
    loc: Loc,
    artist: String,
    title: String,
    duration: Option<f64>,
}

pub fn youtube_id(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.starts_with("http") {
        return None;
    }
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let id = if host.ends_with("youtu.be") {
        path.split(['?', '#', '/']).next().map(str::to_string)
    } else if host.ends_with("youtube.com") {
        let query = path.split_once('?').map_or("", |(_, q)| q);
        query
            .split('&')
            .find_map(|kv| kv.strip_prefix("v="))
            .map(str::to_string)
    } else {
        None
    };
    id.filter(|i| crate::downloads::valid_id(i))
}

pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match hex
            .filter(|_| b[i] == b'%')
            .and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ścieżki w M3U bywają względne do pliku listy albo zapisane jako file:///C:/...
pub(crate) fn file_path(line: &str, base: &Path) -> PathBuf {
    let raw = match line.strip_prefix("file://") {
        Some(rest) => {
            let rest = percent_decode(rest);
            let drive = rest.as_bytes().get(2) == Some(&b':') && rest.starts_with('/');
            if drive {
                rest[1..].to_string()
            } else {
                rest
            }
        }
        None => line.to_string(),
    };
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else {
        base.join(p)
    }
}

/// Tytuł listy z #PLAYLIST i pozycje; inne adresy niż YouTube są pomijane.
pub(crate) fn parse(text: &str, base: &Path) -> (Option<String>, Vec<Entry>) {
    let mut title = None;
    let mut info: Option<(Option<f64>, String, String)> = None;
    let mut out = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.is_empty() {
            continue;
        }
        if let Some(t) = line.strip_prefix("#PLAYLIST:") {
            title = Some(t.trim().to_string()).filter(|t| !t.is_empty());
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (dur, name) = rest.split_once(',').unwrap_or((rest, ""));
            let d = dur
                .split_whitespace()
                .next()
                .and_then(|d| d.parse::<f64>().ok())
                .filter(|d| *d > 0.0);
            let (a, t) = name.split_once(" - ").unwrap_or(("", name));
            info = Some((d, a.trim().to_string(), t.trim().to_string()));
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let (duration, artist, title_) = info.take().unwrap_or_default();
        let loc = match youtube_id(line) {
            Some(id) => Loc::Youtube(id),
            None if line.contains("://") && !line.starts_with("file://") => continue,
            None => Loc::File(file_path(line, base)),
        };
        out.push(Entry {
            loc,
            artist,
            title: title_,
            duration,
        });
    }
    (title, out)
}

fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

pub(crate) fn write(name: &str, tracks: &[TrackIn]) -> String {
    let mut s = format!("#EXTM3U\n#PLAYLIST:{}\n", one_line(name));
    for t in tracks {
        let loc = if crate::local_files::is_local_id(&t.id) {
            match crate::local_files::path_of(&t.id) {
                Some(p) => p.display().to_string(),
                None => continue,
            }
        } else {
            format!("https://music.youtube.com/watch?v={}", t.id)
        };
        let dur = t.duration_sec.map_or(-1, |d| d.round() as i64);
        let who = match one_line(&t.artist) {
            a if a.is_empty() => one_line(&t.title),
            a => format!("{a} - {}", one_line(&t.title)),
        };
        s.push_str(&format!("#EXTINF:{dur},{who}\n{loc}\n"));
    }
    s
}

#[derive(Serialize)]
pub struct Imported {
    pub id: Option<i64>,
    pub name: String,
    pub added: usize,
    pub total: usize,
}

// lista to sam tekst, więc większy plik nią nie jest, a wczytany w całości zająłby całą pamięć
const MAX_BYTES: u64 = 20 << 20;

fn read(path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_BYTES {
        return Err("playlist too big".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    // Winamp i foobar zapisywały listy w kodowaniu systemu
    Ok(crate::lyrics::own_file::decode(&bytes))
}

/// Samo zajrzenie do pliku na serwerze wysyła mu skrót hasła Windows, więc cudza lista nie może takiego podsunąć.
#[cfg(windows)]
fn foreign_server(file: &Path, list_dir: &Path) -> bool {
    use std::path::{Component, Prefix};
    let server = |p: &Path| match p.components().next() {
        Some(Component::Prefix(x)) => match x.kind() {
            Prefix::UNC(s, _) | Prefix::VerbatimUNC(s, _) => Some(s.to_ascii_lowercase()),
            Prefix::DeviceNS(s) | Prefix::Verbatim(s) => Some(s.to_ascii_lowercase()),
            _ => None,
        },
        _ => None,
    };
    server(file).is_some_and(|s| server(list_dir) != Some(s))
}

#[cfg(not(windows))]
fn foreign_server(_: &Path, _: &Path) -> bool {
    false
}

fn tracks_of(entries: Vec<Entry>, list_dir: &Path) -> Vec<TrackIn> {
    entries
        .into_iter()
        .filter_map(|e| match e.loc {
            Loc::Youtube(id) => Some(TrackIn {
                title: if e.title.is_empty() {
                    id.clone()
                } else {
                    e.title
                },
                id,
                artist: e.artist,
                album: None,
                duration_sec: e.duration,
                cover: None,
                explicit: None,
            }),
            Loc::File(p) if foreign_server(&p, list_dir) && !crate::local_files::scanned(&p) => {
                None
            }
            Loc::File(p) => crate::local_files::open_file(&p).map(|t| TrackIn {
                id: t.id,
                title: t.title,
                artist: t.artist,
                album: t.album,
                duration_sec: t.duration,
                cover: None,
                explicit: None,
            }),
        })
        .collect()
}

/// Lista otwarta z systemu albo upuszczona gra od razu i nie zostaje zapisana jako kolekcja.
pub(crate) fn open_list(path: &Path) -> Vec<crate::local_files::LocalTrack> {
    let Ok(text) = read(path) else {
        return Vec::new();
    };
    let dir = path.parent().unwrap_or(Path::new(""));
    tracks_of(parse(&text, dir).1, dir)
        .into_iter()
        .map(|t| crate::local_files::LocalTrack {
            id: t.id,
            title: t.title,
            artist: t.artist,
            album: t.album,
            duration: t.duration_sec,
        })
        .collect()
}

/// Nowa kolekcja z listy M3U; bez id, gdy nie ma w niej żadnego znanego utworu.
pub fn import(path: &Path) -> Result<Imported, String> {
    let dir = path.parent().unwrap_or(Path::new(""));
    let (title, entries) = parse(&read(path)?, dir);
    let name = title
        .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "M3U".into());
    let total = entries.len();
    let tracks = tracks_of(entries, dir);
    if tracks.is_empty() {
        return Ok(Imported {
            id: None,
            name,
            added: 0,
            total,
        });
    }
    let id = crate::library::lib_collection_save(None, name.clone(), None)?;
    for t in &tracks {
        crate::library::lib_collection_add(id, t.clone())?;
    }
    Ok(Imported {
        id: Some(id),
        name,
        added: tracks.len(),
        total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_links_of_every_shape_give_the_video_id() {
        let id = Some("dQw4w9WgXcQ".to_string());
        assert_eq!(
            youtube_id("https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=RD"),
            id
        );
        assert_eq!(
            youtube_id("https://www.youtube.com/watch?feature=x&v=dQw4w9WgXcQ"),
            id
        );
        assert_eq!(youtube_id("https://youtu.be/dQw4w9WgXcQ?t=3"), id);
        assert_eq!(youtube_id("https://example.com/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(youtube_id("https://youtube.com/watch?v=short"), None);
    }

    #[test]
    fn a_playlist_keeps_names_durations_and_resolves_paths() {
        let base = if cfg!(windows) {
            Path::new(r"D:\Lists")
        } else {
            Path::new("/lists")
        };
        let (uri, want) = if cfg!(windows) {
            ("file:///C:/My%20Music/a.flac", "C:/My Music/a.flac")
        } else {
            (
                "file:///home/me/My%20Music/a.flac",
                "/home/me/My Music/a.flac",
            )
        };
        let text = format!(
            "\u{feff}#EXTM3U\n#PLAYLIST:Road trip\n#EXTINF:213,Daft Punk - One More Time\nhttps://youtu.be/FGBhQbmPwH8\n\n#EXTINF:-1,Intro\nmusic/intro.mp3\nhttps://radio.example/stream\n{uri}\n"
        );
        let (title, e) = parse(&text, base);
        assert_eq!(title.as_deref(), Some("Road trip"));
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].loc, Loc::Youtube("FGBhQbmPwH8".into()));
        assert_eq!(
            (e[0].artist.as_str(), e[0].title.as_str(), e[0].duration),
            ("Daft Punk", "One More Time", Some(213.0))
        );
        assert_eq!(e[1].loc, Loc::File(base.join("music/intro.mp3")));
        assert_eq!(
            (e[1].artist.as_str(), e[1].title.as_str(), e[1].duration),
            ("", "Intro", None)
        );
        assert_eq!(e[2].loc, Loc::File(PathBuf::from(want)));
    }

    #[cfg(windows)]
    #[test]
    fn a_list_from_disk_cannot_point_at_a_server() {
        let foreign = |file: &str, dir: &str| foreign_server(Path::new(file), Path::new(dir));
        for file in [
            r"\\evil\share\a.mp3",
            "//evil/share/a.mp3",
            r"\\?\UNC\evil\share\a.mp3",
            r"\\.\UNC\evil\share\a.mp3",
        ] {
            assert!(foreign(file, r"C:\Lists"), "{file}");
            assert!(foreign(file, r"\\nas\music"), "{file}");
        }
        assert!(!foreign(r"\\NAS\music\a.mp3", r"\\nas\lists"));
        assert!(!foreign(r"D:\Music\a.mp3", r"C:\Lists"));
    }

    #[test]
    fn export_writes_links_and_skips_local_files_it_cannot_find() {
        let t = |id: &str, artist: &str| TrackIn {
            id: id.into(),
            title: "Song\nTwo".into(),
            artist: artist.into(),
            album: None,
            duration_sec: Some(200.4),
            cover: None,
            explicit: None,
        };
        let out = write(
            "Mix",
            &[
                t("FGBhQbmPwH8", "Artist"),
                t("AAAAAAAAAAL", "Gone"),
                t("dQw4w9WgXcQ", ""),
            ],
        );
        assert_eq!(
            out,
            "#EXTM3U\n#PLAYLIST:Mix\n#EXTINF:200,Artist - Song Two\nhttps://music.youtube.com/watch?v=FGBhQbmPwH8\n#EXTINF:200,Song Two\nhttps://music.youtube.com/watch?v=dQw4w9WgXcQ\n"
        );
    }

    #[test]
    fn an_opened_list_plays_its_links_and_skips_missing_files() {
        let dir = std::env::temp_dir().join(format!("zenith-m3u-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let list = dir.join("mix.m3u8");
        std::fs::write(
            &list,
            "#EXTM3U\n#EXTINF:200,Artist - Song\nhttps://music.youtube.com/watch?v=FGBhQbmPwH8\nmissing.mp3\n",
        )
        .unwrap();
        let got = open_list(&list);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(
            (
                got[0].id.as_str(),
                got[0].artist.as_str(),
                got[0].title.as_str()
            ),
            ("FGBhQbmPwH8", "Artist", "Song")
        );
        assert_eq!(got[0].duration, Some(200.0));
        assert!(open_list(&dir.join("gone.m3u")).is_empty());
    }
}
