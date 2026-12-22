//! Płyta w jednym pliku z listą utworów w CUE. Utwór ma ścieżkę `album.flac/cue=03.OD-DO` (ramki po 1/75 s),
//! więc cały program widzi zwykły plik, a wycina go dopiero `pcm_file`.
use std::path::{Path, PathBuf};

const MARK: &str = "cue=";
// lista utworów to kilka kB tekstu; większy plik jest czymś innym
const MAX: u64 = 1024 * 1024;

/// Wycinek nagrania w ramkach CD; bez końca trwa do końca pliku.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Cut {
    pub from: u64,
    pub to: Option<u64>,
}

/// Plik z nagraniem i wycinek, gdy ścieżka wskazuje utwór z płyty.
pub fn split(p: &Path) -> Option<(&Path, Cut)> {
    let name = p.file_name()?.to_str()?.strip_prefix(MARK)?;
    let (from, to) = name.split_once('.')?.1.split_once('-')?;
    let cut = Cut {
        from: from.parse().ok()?,
        to: match to {
            "" => None,
            t => Some(t.parse().ok()?),
        },
    };
    Some((p.parent()?, cut))
}

/// Plik na dysku, w którym leży ten utwór.
pub fn real(p: &Path) -> &Path {
    split(p).map_or(p, |s| s.0)
}

pub fn is_sheet(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cue"))
}

#[derive(Debug, PartialEq, Default, Clone)]
struct Track {
    no: u32,
    title: Option<String>,
    artist: Option<String>,
    from: Option<u64>,
}

#[derive(Debug, PartialEq, Default)]
struct Sheet {
    album: Option<String>,
    artist: Option<String>,
    files: Vec<(String, Vec<Track>)>,
}

/// Utwór z płyty, gotowy do wpisania do biblioteki.
#[derive(Debug, PartialEq)]
pub struct Song {
    pub path: PathBuf,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
}

// tekst w cudzysłowie, a bez niego do końca wiersza
fn text(s: &str) -> Option<String> {
    let s = s.trim();
    let s = match (s.find('"'), s.rfind('"')) {
        (Some(a), Some(b)) if b > a => &s[a + 1..b],
        _ => s,
    };
    Some(s.trim().to_string()).filter(|s| !s.is_empty())
}

// mm:ss:ff, a minut bywa ponad 99
fn frames(s: &str) -> Option<u64> {
    let mut n = s.trim().splitn(3, ':').map(|v| v.parse::<u64>().ok());
    let (m, s, f) = (n.next()??, n.next()??, n.next()??);
    (m < 10_000 && s < 60 && f < 75).then(|| (m * 60 + s) * 75 + f)
}

fn parse(raw: &str) -> Sheet {
    let mut sheet = Sheet::default();
    for line in raw.lines() {
        let (word, rest) = line
            .trim()
            .split_once(char::is_whitespace)
            .unwrap_or(("", ""));
        let track = sheet.files.last_mut().and_then(|f| f.1.last_mut());
        match (word.to_ascii_uppercase().as_str(), track) {
            ("FILE", _) => {
                let quoted = rest.contains('"');
                // bez cudzysłowu na końcu stoi jeszcze typ pliku
                let bare = rest.rsplit_once(char::is_whitespace).map_or(rest, |r| r.0);
                if let Some(name) = text(if quoted { rest } else { bare }) {
                    sheet.files.push((name, Vec::new()));
                }
            }
            ("TRACK", _) => {
                let (no, kind) = rest
                    .trim()
                    .split_once(char::is_whitespace)
                    .unwrap_or(("", ""));
                if let (Ok(no), Some(f)) = (no.parse(), sheet.files.last_mut()) {
                    if kind.trim().eq_ignore_ascii_case("audio") {
                        f.1.push(Track {
                            no,
                            ..Track::default()
                        });
                    }
                }
            }
            ("TITLE", Some(t)) => t.title = text(rest),
            ("TITLE", None) => sheet.album = text(rest),
            ("PERFORMER", Some(t)) => t.artist = text(rest),
            ("PERFORMER", None) => sheet.artist = text(rest),
            // INDEX 00 to przerwa przed utworem i należy do końca poprzedniego
            ("INDEX", Some(t)) => {
                if let Some(at) = rest.trim().strip_prefix("01") {
                    t.from = frames(at);
                }
            }
            _ => {}
        }
    }
    sheet
}

/// Plik z nagraniem obok listy; CUE często zna go sprzed kompresji (`album.wav`), więc liczy się też sam rdzeń nazwy.
fn sound(cue: &Path, name: &str, audio: &[PathBuf]) -> Option<PathBuf> {
    let low = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().to_lowercase());
    // sama nazwa: ścieżka z cudzej listy mogłaby wskazać plik na obcym serwerze
    let name = Path::new(name.rsplit(['\\', '/']).next()?);
    let by = |want: Option<String>, part: fn(&Path) -> Option<&std::ffi::OsStr>| {
        let want = want?;
        audio.iter().find(|p| low(part(p)).as_ref() == Some(&want))
    };
    by(low(name.file_name()), Path::file_name)
        .or_else(|| by(low(name.file_stem()), Path::file_stem))
        .or_else(|| by(low(cue.file_stem()), Path::file_stem))
        .cloned()
}

/// Utwory z listy leżącej obok nagrania. Plik na każdy utwór to zwykła biblioteka, więc taka lista nic nie wnosi.
pub fn songs(cue: &Path, is_audio: fn(&Path) -> bool) -> Vec<Song> {
    let small = std::fs::metadata(cue).is_ok_and(|m| m.is_file() && m.len() <= MAX);
    let Some(raw) = small.then(|| std::fs::read(cue).ok()).flatten() else {
        return Vec::new();
    };
    let sheet = parse(&crate::lyrics::own_file::decode(&raw));
    if sheet.files.iter().all(|f| f.1.len() < 2) {
        return Vec::new();
    }
    let beside = cue.parent().and_then(|d| std::fs::read_dir(d).ok());
    let audio: Vec<PathBuf> = beside
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_audio(p) && p.is_file())
        .collect();
    let mut out = Vec::new();
    for (name, tracks) in sheet.files.iter().filter(|f| f.1.len() > 1) {
        let Some(file) = sound(cue, name, &audio) else {
            continue;
        };
        for (i, t) in tracks.iter().enumerate() {
            let next = tracks.get(i + 1);
            let (Some(from), to) = (t.from, next.and_then(|n| n.from)) else {
                continue;
            };
            // lista z czasami nie po kolei jest zepsuta; taki utwór nie miałby długości
            if next.is_some() && to.is_none_or(|to| to <= from) {
                continue;
            }
            let to = to.map(|t| t.to_string()).unwrap_or_default();
            out.push(Song {
                path: file.join(format!("{MARK}{:02}.{from}-{to}", t.no)),
                title: t.title.clone().unwrap_or_else(|| format!("{:02}", t.no)),
                artist: t.artist.clone().or_else(|| sheet.artist.clone()),
                album: sheet.album.clone(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_sheet_never_panics() {
        let sheet = "TITLE \"P\"\nFILE \"a.wav\" WAVE\nTRACK 01 AUDIO\nTITLE \"ż\"\nINDEX 01 03:12:37\nFILE b.wav WAVE";
        crate::mangled::bytes(&[sheet.into()], |b| {
            parse(&String::from_utf8_lossy(b));
        });
        assert_eq!(frames("9999999999999999999:00:00"), None);
    }

    #[test]
    fn a_sheet_cuts_one_file_into_songs() {
        let dir = std::env::temp_dir().join(format!("zenith-cue-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cue = dir.join("Album.cue");
        let sheet = "REM DATE 1999\r\nPERFORMER \"Zespół\"\r\nTITLE \"Płyta\"\r\nFILE \"..\\\\gdzie indziej\\\\Album.wav\" WAVE\r\n  \
            TRACK 01 AUDIO\r\n    TITLE \"Pierwszy \"\"żywy\"\"\"\r\n    INDEX 01 00:00:00\r\n  \
            TRACK 02 AUDIO\r\n    TITLE Drugi\r\n    PERFORMER \"Gość\"\r\n    INDEX 00 03:10:00\r\n    INDEX 01 03:12:37\r\n  \
            TRACK 03 AUDIO\r\n    INDEX 01 101:00:74\r\n";
        std::fs::write(&cue, sheet).unwrap();
        let ok = |p: &Path| p.extension().is_some_and(|e| e == "FLAC");
        assert_eq!(
            songs(&cue, ok),
            Vec::new(),
            "bez nagrania obok nie ma czego grać"
        );
        let file = dir.join("album.FLAC");
        std::fs::write(&file, b"x").unwrap();
        let got = songs(&cue, ok);
        let at = |s: &Song| split(&s.path).map(|(p, c)| (p.to_path_buf(), c.from, c.to));
        let second = (3 * 60 + 12) * 75 + 37;
        let third = 101 * 60 * 75 + 74;
        assert_eq!(at(&got[0]), Some((file.clone(), 0, Some(second))));
        assert_eq!(at(&got[1]), Some((file.clone(), second, Some(third))));
        assert_eq!(at(&got[2]), Some((file.clone(), third, None)));
        assert_eq!(got[0].artist.as_deref(), Some("Zespół"));
        assert_eq!(
            (got[1].title.as_str(), got[1].artist.as_deref()),
            ("Drugi", Some("Gość"))
        );
        assert_eq!((got[2].title.as_str(), got.len()), ("03", 3));
        assert_eq!(got[2].album.as_deref(), Some("Płyta"));
        assert_eq!(real(&got[2].path), file);
        assert_eq!((real(&file), split(&file)), (file.as_path(), None));

        let one_each = "FILE \"1.flac\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nFILE \"2.flac\" WAVE\nTRACK 02 AUDIO\nINDEX 01 00:00:00\n";
        std::fs::write(&cue, one_each).unwrap();
        assert_eq!(songs(&cue, ok), Vec::new());
        let _ = std::fs::remove_dir_all(dir);
    }
}
