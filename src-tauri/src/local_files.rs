use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf, MAIN_SEPARATOR};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTagKey, StandardVisualKey, Visual};
use symphonia::core::probe::Hint;

use crate::cue;
use crate::db::{artist_key, title_key, with, with_idle};
use crate::native_audio::last_frame;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS local_files(
  path TEXT PRIMARY KEY,
  artist TEXT NOT NULL,
  title TEXT NOT NULL,
  album TEXT,
  duration REAL,
  mtime INTEGER NOT NULL,
  artist_key TEXT NOT NULL,
  title_key TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS local_files_keys ON local_files(artist_key, title_key);
CREATE TABLE IF NOT EXISTS local_tries(path TEXT PRIMARY KEY, mtime INTEGER NOT NULL, n INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS local_dropped(at INTEGER PRIMARY KEY AUTOINCREMENT, path TEXT NOT NULL UNIQUE);
DELETE FROM local_dropped WHERE at <= (SELECT max(at) FROM local_dropped) - 5000;
";
// bez pierwszego indeksu każda strona listy sortowałaby od nowa całą bibliotekę
const INDEXES: &str = "
DROP INDEX IF EXISTS local_files_order;
CREATE INDEX IF NOT EXISTS local_files_sorted ON local_files(artist_key, album COLLATE NOCASE, disc, track_no, path);
CREATE INDEX IF NOT EXISTS local_files_albums ON local_files(album_key, album COLLATE NOCASE, disc, track_no, path);
";
/// Strona albumu albo wykonawcy z plików na dysku: `file:album:<klucz wykonawcy>\u{1f}<album>`, `file:artist:<klucz>`.
pub const PAGE: &str = "file:";
/// Strona folderu z dysku, dalej pełna ścieżka.
pub const FOLDER: &str = "file:folder:";
// większy obrazek niż na okładkę to pomyłka w tagach, a dekoder wziąłby na niego setki MB
const MAX_COVER: usize = 16 * 1024 * 1024;
const EXTS: [&str; 11] = [
    "flac", "mp3", "opus", "ogg", "m4a", "wav", "aac", "wv", "ape", "dsf", "dff",
];
// wpis z niższą wersją skan czyta ponownie, bo nie ma jeszcze numeru, płyty, roku ani gatunku
const PARSER: i64 = 3;

static SCANNING: AtomicBool = AtomicBool::new(false);

// zdejmuje flagę także przy panice w wątku skanu, inaczej każdy następny skan dostałby „scan already running”
struct ScanDone;

impl Drop for ScanDone {
    fn drop(&mut self) {
        SCANNING.store(false, Ordering::SeqCst);
        crate::media_server::lossless::files_changed();
    }
}
// pliki bez wykonawcy lub tytułu z ostatniego skanu; ustawienia pokazują je też po skanie przy starcie
static SKIPPED: AtomicUsize = AtomicUsize::new(0);
// id z YouTube Music -> lokalny plik tego samego utworu, ustalane przy starcie odtwarzania
static BOUND: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

pub fn migrate(c: &Connection) {
    let _ = c.execute_batch(SCHEMA);
    let _ = c.execute_batch("ALTER TABLE local_files ADD COLUMN parser INTEGER NOT NULL DEFAULT 0");
    // 0 to brak numeru, a rok i gatunek zostają puste; pliki ze starej bazy uzupełnia najbliższy skan
    for col in [
        "disc INTEGER NOT NULL DEFAULT 0",
        "track_no INTEGER NOT NULL DEFAULT 0",
        "year INTEGER",
        "genre TEXT",
        "album_artist TEXT",
    ] {
        let _ = c.execute_batch(&format!("ALTER TABLE local_files ADD COLUMN {col}"));
    }
    let _ = c.execute_batch(
        "ALTER TABLE local_files ADD COLUMN album_key TEXT NOT NULL DEFAULT '';
         UPDATE local_files SET album_key=artist_key;",
    );
    let _ = c.execute_batch(INDEXES);
}

#[derive(Debug, PartialEq, Default)]
pub struct Tags {
    pub artist: Option<String>,
    pub title: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub album_artist: Option<String>,
    pub genre: Option<String>,
    pub track: Option<u32>,
    pub disc: Option<u32>,
    pub year: Option<u32>,
}

impl Tags {
    /// Reszta pól z drugiego odczytu tego samego pliku; to, co już jest, zostaje.
    fn fill(&mut self, more: Tags) {
        self.artist = self.artist.take().or(more.artist);
        self.title = self.title.take().or(more.title);
        self.duration = self.duration.or(more.duration);
        self.album = self.album.take().or(more.album);
        self.album_artist = self.album_artist.take().or(more.album_artist);
        self.genre = self.genre.take().or(more.genre);
        self.track = self.track.or(more.track);
        self.disc = self.disc.or(more.disc);
        self.year = self.year.or(more.year);
    }
}

/// Pierwsza liczba wpisu: „3/12” to utwór 3, a „2004-05-01” rok 2004.
fn leading(v: &str) -> Option<u32> {
    let digits = v.trim().split(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse().ok().filter(|n| (1..=9999).contains(n))
}

/// Stare ID3 trzymają gatunek jako sam numer z listy, a „(17)” nic nikomu nie mówi.
fn genre_name(v: String) -> Option<String> {
    v.chars().any(char::is_alphabetic).then_some(v)
}

/// Pakiet komentarzy (drugi) strumienia Ogg złożony ze stron; z okładką ma nieraz kilka MB.
fn ogg_comments(mut r: impl Read) -> Option<Vec<u8>> {
    let (mut packet, mut done) = (Vec::new(), 0);
    while packet.len() < MAX_COVER * 2 {
        let mut head = [0u8; 27];
        r.read_exact(&mut head).ok()?;
        if !head.starts_with(b"OggS") {
            return None;
        }
        let mut lens = vec![0u8; head[26] as usize];
        r.read_exact(&mut lens).ok()?;
        for len in lens {
            let at = packet.len();
            packet.resize(at + len as usize, 0);
            r.read_exact(&mut packet[at..]).ok()?;
            if len < 255 {
                if done == 1 {
                    return Some(packet);
                }
                done = 1;
                packet.clear();
            }
        }
    }
    None
}

/// Pary z komentarzy Vorbis (Opus albo Vorbis w Ogg): symphonia nie czyta ich dla Opusa.
fn vorbis_comments(packet: &[u8], mut each: impl FnMut(&str, &str)) {
    let Some(mut i) = [&b"OpusTags"[..], b"\x03vorbis"]
        .iter()
        .find_map(|m| packet.starts_with(m).then_some(m.len()))
    else {
        return;
    };
    let u32_at = |i: usize| -> Option<usize> {
        Some(u32::from_le_bytes(packet.get(i..i + 4)?.try_into().ok()?) as usize)
    };
    let Some(vendor) = u32_at(i) else { return };
    i += 4 + vendor;
    let Some(n) = u32_at(i) else { return };
    i += 4;
    for _ in 0..n.min(200) {
        let Some(len) = u32_at(i) else { break };
        let Some(raw) = packet.get(i + 4..i + 4 + len) else {
            break;
        };
        i += 4 + len;
        if let Some((k, v)) = String::from_utf8_lossy(raw).split_once('=') {
            each(&k.to_ascii_uppercase(), v.trim());
        }
    }
}

fn ogg_tags(path: &Path) -> Tags {
    let mut t = Tags::default();
    let file = std::fs::File::open(path).map(std::io::BufReader::new);
    let packet = file.ok().and_then(ogg_comments).unwrap_or_default();
    vorbis_comments(&packet, |k, v| {
        let v = Some(v.to_string()).filter(|v| !v.is_empty());
        match k {
            "ARTIST" if t.artist.is_none() => t.artist = v,
            "TITLE" => t.title = v,
            "ALBUM" => t.album = v,
            "ALBUMARTIST" | "ALBUM ARTIST" => t.album_artist = v,
            "GENRE" if t.genre.is_none() => t.genre = v.and_then(genre_name),
            "TRACKNUMBER" => t.track = v.as_deref().and_then(leading),
            "DISCNUMBER" => t.disc = v.as_deref().and_then(leading),
            "DATE" | "YEAR" if t.year.is_none() => t.year = v.as_deref().and_then(leading),
            _ => {}
        }
    });
    t
}

/// Rodzaj i dane obrazka z bloku PICTURE formatu FLAC; w Ogg ten sam blok siedzi w komentarzu jako base64.
fn flac_picture(b: &[u8]) -> Option<(usize, &[u8])> {
    let u32_at = |i: usize| -> Option<usize> {
        Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
    };
    let mime_end = 8 + u32_at(4)?;
    // po opisie idą jeszcze szerokość, wysokość, głębia i liczba kolorów, po 4 bajty
    let len_at = mime_end + 4 + u32_at(mime_end)? + 16;
    Some((u32_at(0)?, b.get(len_at + 4..len_at + 4 + u32_at(len_at)?)?))
}

fn ogg_cover(path: &Path) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let packet = ogg_comments(file)?;
    let mut found: Option<(bool, Vec<u8>)> = None;
    vorbis_comments(&packet, |k, v| {
        if k != "METADATA_BLOCK_PICTURE" {
            return;
        }
        let Ok(block) = base64::engine::general_purpose::STANDARD.decode(v) else {
            return;
        };
        if let Some((kind, data)) = flac_picture(&block) {
            let front = kind == 3;
            if found.as_ref().is_none_or(|f| front && !f.0) {
                found = Some((front, data.to_vec()));
            }
        }
    });
    found.map(|f| f.1)
}

fn folder_cover(path: &Path) -> Option<Vec<u8>> {
    const NAMES: [&str; 3] = ["cover", "folder", "front"];
    let lower = |x: Option<&std::ffi::OsStr>| x.map(|x| x.to_string_lossy().to_lowercase());
    let best = std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            matches!(
                lower(p.extension()).as_deref(),
                Some("jpg" | "jpeg" | "png" | "webp")
            )
        })
        .filter_map(|p| {
            let stem = lower(p.file_stem())?;
            Some((NAMES.iter().position(|n| *n == stem)?, p))
        })
        .min()?
        .1;
    let small = std::fs::metadata(&best).is_ok_and(|m| m.len() <= MAX_COVER as u64);
    small.then(|| std::fs::read(best).ok()).flatten()
}

/// Okładka z tagów, a bez niej obrazek z folderu albumu, jak w innych odtwarzaczach.
pub(crate) fn cover(path: &Path) -> Option<Vec<u8>> {
    let path = cue::real(path);
    // panika symphonii na uszkodzonym pliku nie może zabrać wątku, który podaje okładki
    std::panic::catch_unwind(|| {
        symphonia_cover(path)
            .or_else(|| ogg_cover(path))
            .or_else(|| crate::local_tags::picture(path))
            .filter(|b| !b.is_empty() && b.len() <= MAX_COVER)
    })
    .ok()
    .flatten()
    .or_else(|| folder_cover(path))
}

fn probe(path: &Path) -> Option<symphonia::core::probe::ProbeResult> {
    let mut hint = Hint::new();
    let f: Box<dyn symphonia::core::io::MediaSource> = match crate::pcm_file::dsf_tags(path) {
        Some(b) => {
            hint.with_extension("mp3");
            Box::new(std::io::Cursor::new(b))
        }
        None => {
            if let Some(e) = path.extension().and_then(|e| e.to_str()) {
                hint.with_extension(e);
            }
            let aac = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("aac"));
            Box::new(crate::probe::Adts::new(
                std::fs::File::open(path).ok()?,
                aac,
            ))
        }
    };
    crate::probe::get()
        .format(
            &hint,
            MediaSourceStream::new(f, Default::default()),
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .ok()
}

fn symphonia_cover(path: &Path) -> Option<Vec<u8>> {
    let mut probed = probe(path)?;
    let pick = |rev: &symphonia::core::meta::MetadataRevision| {
        let front = |v: &&Visual| v.usage == Some(StandardVisualKey::FrontCover);
        let all = rev.visuals();
        let v = all.iter().find(front).or_else(|| all.first())?;
        Some(v.data.to_vec())
    };
    let early = probed.metadata.get().and_then(|m| pick(m.current()?));
    early.or_else(|| pick(probed.format.metadata().current()?))
}

fn symphonia_tags(path: &Path) -> Tags {
    let mut t = Tags::default();
    let Some(mut probed) = probe(path) else {
        return t;
    };
    let mut take = |rev: &symphonia::core::meta::MetadataRevision| {
        for tag in rev.tags() {
            // RIFF INFO z WAV kończy tekst znakiem NUL, a on psułby klucze dopasowania do YouTube
            let v = tag.value.to_string();
            let v = Some(
                v.trim_matches(|c: char| c == '\0' || c.is_whitespace())
                    .to_string(),
            )
            .filter(|v| !v.is_empty());
            match tag.std_key {
                Some(StandardTagKey::Artist) if t.artist.is_none() => t.artist = v,
                Some(StandardTagKey::TrackTitle) if t.title.is_none() => t.title = v,
                Some(StandardTagKey::Album) if t.album.is_none() => t.album = v,
                Some(StandardTagKey::AlbumArtist) if t.album_artist.is_none() => t.album_artist = v,
                Some(StandardTagKey::Genre) if t.genre.is_none() => {
                    t.genre = v.and_then(genre_name)
                }
                Some(StandardTagKey::TrackNumber) if t.track.is_none() => {
                    t.track = v.as_deref().and_then(leading)
                }
                Some(StandardTagKey::DiscNumber) if t.disc.is_none() => {
                    t.disc = v.as_deref().and_then(leading)
                }
                Some(StandardTagKey::Date | StandardTagKey::ReleaseDate) if t.year.is_none() => {
                    t.year = v.as_deref().and_then(leading)
                }
                _ => {}
            }
        }
    };
    // ID3 siedzi przed strumieniem (probe), Vorbis/MP4 w samym kontenerze (format)
    if let Some(rev) = probed.metadata.get().as_ref().and_then(|m| m.current()) {
        take(rev);
    }
    if let Some(rev) = probed.format.metadata().current() {
        take(rev);
    }
    let track = probed
        .format
        .default_track()
        .map(|t| (t.id, t.codec_params.n_frames, t.codec_params.time_base));
    if let Some((id, n, Some(tb))) = track {
        let n = n
            .filter(|n| *n > 0)
            .or_else(|| last_frame(&mut *probed.format, id));
        t.duration = n
            .map(|n| tb.calc_time(n))
            .map(|tm| tm.seconds as f64 + tm.frac);
    }
    t
}

/// Nazwy folderów i tagów, które nie mówią, kto gra: składanki, playlisty, ogólne katalogi.
fn generic(name: &str) -> bool {
    const NAMES: [&str; 20] = [
        "various artists",
        "various",
        "va",
        "v.a.",
        "unknown artist",
        "unknown",
        "compilations",
        "compilation",
        "soundtracks",
        "soundtrack",
        "playlists",
        "playlist",
        "music",
        "my music",
        "muzyka",
        "różni wykonawcy",
        "nieznany wykonawca",
        "składanki",
        "playlisty",
        "singles",
    ];
    NAMES.contains(&name.trim().to_lowercase().as_str())
}

/// Numer z CD1, „Disc 2”: foldery płyt wewnątrz albumu nie są ani albumem, ani wykonawcą.
fn disc_folder(name: &str) -> Option<u32> {
    let n = name.to_ascii_lowercase();
    let r = ["cd", "disc", "disk"]
        .iter()
        .find_map(|p| n.strip_prefix(p))
        .map(str::trim)?;
    let digits = !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| r.parse().unwrap_or(0))
}

/// Zdejmuje numer ścieżki („03 ”, „1-01. ”, „07_”); gołą spację po liczbie bez zera
/// przyjmuje tylko w tytule, bo „50 Cent” to wykonawca.
fn strip_track_no(mut s: &str, bare_space: bool) -> &str {
    for _ in 0..2 {
        let n = s.bytes().take_while(u8::is_ascii_digit).count();
        let rest = &s[n..];
        let sep = rest.starts_with(['.', '-', '_', ')'])
            || (rest.starts_with(' ') && (bare_space || s.starts_with('0')));
        if n == 0
            || n > 3
            || !sep
            || rest
                .trim_start_matches(['.', '-', '_', ')', ' '])
                .is_empty()
        {
            break;
        }
        s = rest.trim_start_matches(['.', '-', '_', ')', ' ']);
    }
    s
}

/// Wykonawca i tytuł z nazwy pliku („Wykonawca - Tytuł”, „01 - Wykonawca - Tytuł”), a gdy jej brak,
/// z folderów pod wskazanym korzeniem: płaski folder, Wykonawca/utwór, [Gatunek/]Wykonawca/Album/utwór.
pub fn from_name(path: &Path, root: &Path) -> Tags {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .replace(" – ", " - ");
    let parts: Vec<&str> = stem
        .split(" - ")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let parts = match parts.as_slice() {
        [n, rest @ ..] if !rest.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => rest,
        p => p,
    };
    let (artist, title) = match parts {
        [] => (None, String::new()),
        [title] => (None, strip_track_no(title, true).to_string()),
        [artist, title @ ..] => (
            Some(strip_track_no(artist, false).to_string()),
            title.join(" - "),
        ),
    };
    let mut dirs: Vec<&str> = path
        .parent()
        .and_then(|p| p.strip_prefix(root).ok())
        .map(|rel| rel.iter().rev().filter_map(|s| s.to_str()).collect())
        .unwrap_or_default();
    dirs.retain(|d| disc_folder(d).is_none());
    // plik leżący wprost w dodanym folderze: sam ten folder bywa folderem wykonawcy
    if dirs.is_empty() {
        dirs.extend(root.file_name().and_then(|s| s.to_str()));
    }
    let from_dirs = match dirs.as_slice() {
        [d, ..] if d.contains(" - ") => d.split(" - ").next(),
        [artist] | [_, artist, ..] => Some(*artist),
        [] => None,
    };
    let known = |a: &&str| !a.is_empty() && !generic(a);
    Tags {
        artist: artist
            .filter(|a| known(&a.as_str()))
            .or_else(|| from_dirs.map(str::trim).filter(known).map(String::from)),
        title: Some(title).filter(|t| !t.is_empty()),
        ..Default::default()
    }
}

pub(crate) fn read_tags(path: &Path, root: &Path) -> Tags {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    // panika symphonii na uszkodzonym pliku zamknęłaby aplikację przy każdym starcie (skan rusza sam)
    let mut t = std::panic::catch_unwind(|| symphonia_tags(path)).unwrap_or_default();
    if (t.artist.is_none() || t.title.is_none()) && (ext == "opus" || ext == "ogg") {
        t.fill(ogg_tags(path));
    }
    let foreign = crate::pcm_file::EXTS.contains(&ext.as_str());
    if foreign {
        t.duration = crate::pcm_file::secs(path);
    }
    // symphonia widzi w WAV tylko INFO przed danymi, a edycja tagów zostawia ID3 i INFO za nimi
    if ext == "wav" || foreign {
        if let Ok(Some(v)) = std::panic::catch_unwind(|| crate::local_tags::scanned(path)) {
            let old = std::mem::replace(&mut t, v);
            t.fill(old);
        }
    }
    // tytuł z podziałem wiersza zachodziłby na listach na sąsiedni wiersz
    for v in [
        &mut t.title,
        &mut t.artist,
        &mut t.album,
        &mut t.album_artist,
    ] {
        *v = v
            .take()
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|s| !s.is_empty());
    }
    // składanki bywają otagowane „Various Artists” zamiast wykonawcy utworu
    t.artist = t.artist.filter(|a| !generic(a));
    if t.artist.is_none() || t.title.is_none() {
        t.fill(from_name(path, root));
    }
    // bez numeru płyty w tagach utwory z CD1 i CD2 przeplatałyby się w albumie
    let folder = path.parent().and_then(Path::file_name);
    t.disc = t
        .disc
        .or_else(|| disc_folder(&folder?.to_string_lossy()))
        .filter(|d| *d > 0);
    t
}

/// symphonia rezerwuje tyle pamięci, ile wpisano w plik, a nieudana rezerwacja kończy program bez paniki. Skan rusza
/// sam, więc plik, na którym program padł dwa razy, czeka na nową wersję.
fn may_read(c: &Connection, path: &str, mtime: i64) -> rusqlite::Result<bool> {
    let n: i64 = c.query_row(
        "INSERT INTO local_tries VALUES(?1,?2,1) ON CONFLICT(path) DO UPDATE
         SET n=CASE WHEN mtime=excluded.mtime THEN n+1 ELSE 1 END, mtime=excluded.mtime RETURNING n",
        params![path, mtime],
        |r| r.get(0),
    )?;
    Ok(n <= 2)
}

fn was_read(c: &Connection, path: &str) -> rusqlite::Result<usize> {
    c.execute("DELETE FROM local_tries WHERE path=?1", [path])
}

/// Zapisuje plik w bibliotece albo podmienia jego wpis.
fn save(
    c: &Connection,
    path: &str,
    artist: &str,
    title: &str,
    t: &Tags,
    mtime: i64,
) -> rusqlite::Result<usize> {
    let album_artist = t.album_artist.as_deref().unwrap_or(artist);
    c.execute(
        "INSERT OR REPLACE INTO local_files(path,artist,title,album,duration,mtime,artist_key,title_key,parser,
                                            disc,track_no,year,genre,album_artist,album_key)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        params![
            path,
            artist,
            title,
            t.album,
            t.duration,
            mtime,
            artist_key(artist),
            title_key(title),
            PARSER,
            t.disc.unwrap_or(0),
            t.track.unwrap_or(0),
            t.year,
            t.genre,
            t.album_artist,
            artist_key(album_artist),
        ],
    )
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 12 || out.len() > 200_000 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        // dowiązania pomijamy, bo pętla w drzewie skanowałaby bez końca
        if ft.is_dir() {
            walk(&p, out, depth + 1);
        } else if ft.is_file() && (is_audio(&p) || cue::is_sheet(&p)) {
            out.push(p);
        }
    }
}

fn is_audio(p: &Path) -> bool {
    p.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| EXTS.contains(&x.to_ascii_lowercase().as_str()))
}

/// Czy jest na dysku; utwór z płyty jest tam, gdzie jej plik.
pub(crate) fn there(p: &Path) -> bool {
    cue::real(p).is_file()
}

/// Plik OneDrive albo Dropboxa bez kopii na dysku; samo otwarcie pobiera go w całości.
fn in_cloud(p: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem as f;
        let away = f::FILE_ATTRIBUTE_OFFLINE
            | f::FILE_ATTRIBUTE_RECALL_ON_OPEN
            | f::FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
        std::fs::metadata(p).is_ok_and(|m| m.file_attributes() & away != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = p;
        false
    }
}

pub(crate) fn mtime(p: &Path) -> i64 {
    std::fs::metadata(cue::real(p))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn expand(folders: &[String]) -> Vec<PathBuf> {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    folders
        .iter()
        .map(|f| match f.trim().strip_prefix('~') {
            Some(rest) if !home.is_empty() => PathBuf::from(format!("{home}{rest}")),
            _ => PathBuf::from(f.trim()),
        })
        .collect()
}

/// Tagi utworu z płyty; wykonawcę, którego nie ma na liście, podpowiada nazwa pliku i folderu.
fn song_tags(s: &cue::Song, root: &Path) -> Tags {
    let artist = s.artist.clone().filter(|a| !generic(a));
    Tags {
        artist: artist.or_else(|| from_name(cue::real(&s.path), root).artist),
        title: Some(s.title.clone()),
        album: s.album.clone(),
        duration: crate::pcm_file::secs(&s.path),
        ..Default::default()
    }
}

/// Utwory z list CUE z datą ich ostatniej zmiany; pliki, które te listy dzielą, znikają z `files`.
fn split_albums(files: &mut Vec<PathBuf>) -> HashMap<PathBuf, (cue::Song, i64)> {
    let all = std::mem::take(files);
    let (sheets, audio): (Vec<_>, Vec<_>) = all.into_iter().partition(|p| cue::is_sheet(p));
    *files = audio;
    let (mut songs, mut whole) = (HashMap::new(), HashSet::new());
    for sheet in sheets {
        let got = cue::songs(&sheet, is_audio);
        // druga lista do tego samego nagrania powtórzyłaby całą płytę
        if got.iter().any(|s| whole.contains(cue::real(&s.path))) {
            continue;
        }
        whole.extend(got.iter().map(|s| cue::real(&s.path).to_path_buf()));
        for s in got {
            let at = mtime(&sheet).max(mtime(&s.path));
            songs.insert(s.path.clone(), (s, at));
        }
    }
    files.retain(|p| !whole.contains(p));
    files.extend(songs.keys().cloned());
    songs
}

/// Czy zapisane dane pliku zostają: `was` to data z bazy (0 = zgadnięte z nazwy) i czy czytała je ta wersja programu.
fn stays(was: (i64, bool), m: i64, away: bool) -> bool {
    // plik zwolniony z dysku ma już prawdziwe znaczniki, a nazwa zna tylko tytuł i wykonawcę
    (away && was.0 != 0) || was == (m, true)
}

/// Skanuje foldery w tle; niezmienione pliki (ta sama data) nie są czytane drugi raz.
pub fn local_scan(folders: Vec<String>) -> Result<(), String> {
    if SCANNING.swap(true, Ordering::SeqCst) {
        return Err("scan already running".into());
    }
    let done = ScanDone;
    let folders = expand(&folders);
    std::thread::spawn(move || {
        let _done = done;
        let mut files = Vec::new();
        for f in folders.iter().filter(|p| p.is_dir()) {
            walk(f, &mut files, 0);
        }
        let songs = split_albums(&mut files);
        let known: HashMap<String, (i64, bool)> = with(|c| {
            let mut q = c.prepare("SELECT path, mtime, parser=?1 FROM local_files")?;
            let rows = q.query_map([PARSER], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();
        let total = files.len();
        let (mut added, mut skipped) = (0, 0);
        for (i, p) in files.iter().enumerate() {
            let key = p.to_string_lossy().to_string();
            let song = songs.get(p);
            let away = song.is_none() && in_cloud(p);
            // pobranie nie zmienia daty pliku, a jego znaczniki trzeba wtedy przeczytać
            let m = if away {
                0
            } else {
                song.map_or_else(|| mtime(p), |s| s.1)
            };
            if known.get(&key).is_some_and(|was| stays(*was, m, away)) {
                continue;
            }
            let root = folders.iter().find(|r| p.starts_with(r));
            let root = root.map_or(Path::new(""), |r| r.as_path());
            if !with(|c| may_read(c, &key, m)).unwrap_or(true) {
                skipped += 1;
                crate::diag::warn(
                    "[files] a song was skipped, reading it ended the app twice".into(),
                );
                continue;
            }
            let mut t = match song {
                Some(s) => song_tags(&s.0, root),
                None if away => from_name(p, root),
                None => read_tags(p, root),
            };
            let _ = with(|c| was_read(c, &key));
            let (Some(artist), Some(title)) = (t.artist.take(), t.title.take()) else {
                skipped += 1;
                // wpis zgadnięty starszą wersją nie może zostać, skoro dziś pliku nie da się rozpoznać
                if known.contains_key(&key) {
                    let _ = with(|c| c.execute("DELETE FROM local_files WHERE path=?1", [&key]));
                    files_changed();
                }
                continue;
            };
            let ok = with(|c| save(c, &key, &artist, &title, &t, m));
            added += usize::from(ok.is_ok());
            files_changed();
            if i % 50 == 0 {
                crate::host::emit(
                    "local-scan",
                    serde_json::json!({ "done": false, "seen": i, "total": total }),
                );
            }
        }
        // pliki usunięte z dysku albo spoza wybranych folderów nie mogą wygrywać ze streamem;
        // stat każdego pliku idzie poza blokadą bazy, bo przy 30 tys. plików trwa ponad sekundę
        let albums: HashSet<&Path> = songs.keys().map(|p| cue::real(p)).collect();
        // odłączony dysk albo niezamontowany udział wróci, więc jego wpisy zostają; dźwięk idzie wtedy z sieci
        let away: Vec<&PathBuf> = folders
            .iter()
            .filter(|r| !std::fs::read_dir(r).is_ok_and(|mut d| d.next().is_some()))
            .collect();
        let gone: Vec<&String> = known
            .keys()
            .filter(|p| {
                let p = Path::new(p);
                // po dopisaniu albo zmianie listy CUE stare wpisy tej samej płyty grałyby obok nowych
                let recut = albums.contains(cue::real(p)) || cue::split(p).is_some();
                (!there(p) && !away.iter().any(|r| p.starts_with(r)))
                    || !folders.iter().any(|r| p.starts_with(r))
                    || (recut && !songs.contains_key(p))
            })
            .collect();
        if !gone.is_empty() {
            let _ = with(|c| {
                let tx = c.unchecked_transaction()?;
                for p in gone {
                    tx.execute("DELETE FROM local_files WHERE path=?1", params![p])?;
                }
                tx.commit()
            });
            files_changed();
        }
        if let Ok(mut b) = BOUND.lock() {
            *b = None;
        }
        let count = with(|c| {
            c.query_row("SELECT COUNT(*) FROM local_files", [], |r| {
                r.get::<_, i64>(0)
            })
        })
        .unwrap_or(0);
        SKIPPED.store(skipped, Ordering::SeqCst);
        crate::host::emit(
            "local-scan",
            serde_json::json!({ "done": true, "seen": total, "total": total, "added": added, "skipped": skipped, "count": count }),
        );
    });
    Ok(())
}

#[derive(Serialize)]
pub struct LocalStatus {
    pub count: usize,
    pub folders: Vec<usize>,
    pub skipped: usize,
}

/// Okno: systemowy wybór pliku z rozszerzeniem `ext` (kopia zapasowa, M3U).
pub fn pick_file_blocking(name: &str, ext: &[&str]) -> Option<std::path::PathBuf> {
    let mut ask = rfd::FileDialog::new().add_filter(name, ext);
    // codzienne kopie leżą głęboko w danych aplikacji, więc przywracanie zaczyna od nich
    if name.contains("backup") {
        ask = ask.set_directory(crate::backup::auto_dir().unwrap_or_default());
    }
    ask.pick_file()
}

/// Systemowy wybór folderu; woła się poza wątkiem okna, bo czeka na użytkownika.
pub fn pick_folder_blocking() -> Option<String> {
    rfd::FileDialog::new()
        .pick_folder()
        .map(|p| p.to_string_lossy().into_owned())
}

/// Pliki pod każdym folderem po całych członach ścieżki, żeby D:\Music nie liczył D:\Music2.
fn count_under(paths: &[String], roots: &[PathBuf]) -> Vec<usize> {
    roots
        .iter()
        .map(|r| paths.iter().filter(|p| Path::new(p).starts_with(r)).count())
        .collect()
}

pub fn local_status(folders: Vec<String>) -> LocalStatus {
    let paths: Vec<String> = with_idle(|c| {
        let mut q = c.prepare("SELECT path FROM local_files")?;
        let rows = q.query_map([], |r| r.get(0))?;
        Ok(rows.flatten().collect())
    })
    .unwrap_or_default();
    LocalStatus {
        count: paths.len(),
        skipped: SKIPPED.load(Ordering::SeqCst),
        folders: count_under(&paths, &expand(&folders)),
    }
}

/// Plik dla utworu po wykonawcy i tytule; przy znanej długości różnica ponad 6 s znaczy inną wersję.
pub fn find(
    c: &Connection,
    artist: &str,
    title: &str,
    duration: Option<f64>,
) -> rusqlite::Result<Option<PathBuf>> {
    let (ak, tk) = (artist_key(artist), title_key(title));
    if ak.is_empty() || tk.is_empty() || crate::db::is_variant(title) {
        return Ok(None);
    }
    let row: Option<(String, Option<f64>)> = c
        .query_row(
            "SELECT path, duration FROM local_files WHERE artist_key=?1 AND title_key=?2
             ORDER BY CASE WHEN ?3 IS NULL OR duration IS NULL THEN 0 ELSE ABS(duration - ?3) END LIMIT 1",
            params![ak, tk, duration],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row
        .filter(|(_, d)| match (d, duration) {
            (Some(a), Some(b)) if b > 0.0 => (a - b).abs() <= 6.0,
            _ => true,
        })
        .map(|(p, _)| PathBuf::from(p)))
}

/// 11 znaków jak id z YouTube (kolejka i proxy działają bez zmian), z „L” na końcu, którego YouTube nie daje:
/// tam ostatni znak niesie 4 z 64 bitów, więc zawsze jest jednym z AEIMQUYcgkosw048.
pub fn local_id(path: &str) -> String {
    hash_id(path, 'L')
}

pub(crate) fn hash_id(text: &str, end: char) -> String {
    const ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let h = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    let mut id: String = (0..10)
        .map(|i| ALPHA[((h >> (i * 6)) & 63) as usize] as char)
        .collect();
    id.push(end);
    id
}

/// Utwór spoza YouTube: plik z dysku („L”), pozycja z własnego serwera („S”) albo stacja radiowa („R”, zob. `live`).
pub fn is_local_id(id: &str) -> bool {
    crate::downloads::valid_id(id) && id.ends_with(['L', 'S', 'R'])
}

// id pliku -> ścieżka z numerem zmiany tabeli; brak id czyta bazę od nowa tylko po zmianie, np. w trakcie skanu
static IDS: Mutex<Option<Ids>> = Mutex::new(None);
static FILES_GEN: AtomicU64 = AtomicU64::new(0);

fn files_changed() {
    FILES_GEN.fetch_add(1, Ordering::SeqCst);
}

type Ids = (u64, HashMap<String, PathBuf>);

fn stale(cached: Option<&Ids>, id: &str, generation: u64) -> bool {
    cached.is_none_or(|(at, m)| !m.contains_key(id) && *at != generation)
}

// upuszczone pliki grają też po restarcie (local_dropped), a do biblioteki trafiają tylko upuszczone foldery
static DROPPED: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

fn local_path(id: &str) -> Option<PathBuf> {
    if crate::media_server::is_server_id(id) {
        return None;
    }
    let dropped = DROPPED
        .lock()
        .ok()
        .and_then(|d| d.as_ref()?.get(id).cloned());
    if dropped.is_some() {
        return dropped.filter(|p| there(p));
    }
    let mut g = IDS.lock().ok()?;
    let generation = FILES_GEN.load(Ordering::SeqCst);
    if stale(g.as_ref(), id, generation) {
        let paths: Vec<String> = with_idle(|c| {
            let mut q =
                c.prepare("SELECT path FROM local_files UNION SELECT path FROM local_dropped")?;
            let rows = q.query_map([], |r| r.get(0))?;
            Ok(rows.flatten().collect())
        })
        .ok()?;
        *g = Some((
            generation,
            paths
                .into_iter()
                .map(|p| (local_id(&p), PathBuf::from(p)))
                .collect(),
        ));
    }
    let found = g.as_ref()?.1.get(id).cloned();
    // uśpiony dysk albo folder sieciowy odpowiada sekundami, a na tę blokadę czekają też okładki
    drop(g);
    found.filter(|p| there(p))
}

#[derive(Serialize)]
pub struct LocalTrack {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) album: Option<String>,
    pub(crate) duration: Option<f64>,
}

#[derive(Serialize, Default)]
pub struct Dropped {
    pub tracks: Vec<LocalTrack>,
    pub folders: Vec<String>,
}

/// Ścieżki upuszczone na okno albo otwarte z systemu: pliki audio i listy M3U grają od razu, foldery się dopisują.
pub fn local_open_dropped(paths: Vec<String>) -> Dropped {
    let mut out = Dropped::default();
    for p in paths.iter().map(PathBuf::from).take(1000) {
        let list = p
            .extension()
            .and_then(|x| x.to_str())
            .map(str::to_ascii_lowercase);
        if p.is_dir() {
            out.folders.push(p.to_string_lossy().to_string());
        } else if matches!(list.as_deref(), Some("m3u" | "m3u8")) {
            out.tracks.extend(crate::m3u::open_list(&p));
        } else if cue::is_sheet(&p) {
            let songs = cue::songs(&p, is_audio);
            out.tracks.extend(songs.iter().map(|s| {
                let root = p.parent().unwrap_or(Path::new(""));
                keep_dropped(&s.path, song_tags(s, root))
            }));
        } else if let Some(t) = open_file(&p) {
            out.tracks.push(t);
        }
    }
    out
}

/// Czy skan biblioteki zna ten plik; sprawdzane bez dotykania dysku, dopóki odpowiedź nie brzmi „tak”.
pub(crate) fn scanned(p: &Path) -> bool {
    let p: PathBuf = p.components().collect();
    local_path(&local_id(&p.to_string_lossy())).is_some()
}

/// Plik audio spoza biblioteki: gra pod tym samym id, jakie dostałby ze skanu.
pub(crate) fn open_file(p: &Path) -> Option<LocalTrack> {
    // „/” z listy M3U albo innego programu dawałby temu samemu plikowi drugie id; skaner zapisuje ścieżki systemowe
    let p: &Path = &p.components().collect::<PathBuf>();
    // utwór z płyty zapisany w M3U; jego nazwy zna tylko biblioteka
    if cue::split(p).is_some() {
        return with(|c| one(c, &p.to_string_lossy())).ok();
    }
    if !p.is_file() || !is_audio(p) {
        return None;
    }
    Some(keep_dropped(
        p,
        read_tags(p, p.parent().unwrap_or(Path::new(""))),
    ))
}

fn keep_dropped(p: &Path, t: Tags) -> LocalTrack {
    let id = local_id(&p.to_string_lossy());
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string());
    let mut d = DROPPED.lock().unwrap_or_else(|e| e.into_inner());
    let known = d
        .get_or_insert_with(HashMap::new)
        .insert(id.clone(), p.to_path_buf());
    drop(d);
    if known.is_none() {
        let _ = with(|c| {
            c.execute(
                "INSERT OR IGNORE INTO local_dropped(path) VALUES(?1)",
                [p.to_string_lossy()],
            )
        });
    }
    LocalTrack {
        id,
        title: t.title.or(stem).unwrap_or_default(),
        artist: t.artist.unwrap_or_default(),
        album: t.album,
        duration: t.duration,
    }
}

/// Plik po zmianie tagów: poprawia wpis w bibliotece (o ile tam jest) i oddaje utwór z nowymi danymi.
pub(crate) fn reread(p: &Path) -> Option<LocalTrack> {
    let t = reread_file(p)?;
    let copies = with(|c| crate::library::retag(c, &t.id, &t.title, &t.artist, t.album.as_deref()));
    if let Err(e) = copies {
        crate::diag::warn(format!("tags saved, but the library copies stay old: {e}"));
    }
    Some(t)
}

fn reread_file(p: &Path) -> Option<LocalTrack> {
    let key = p.to_string_lossy().to_string();
    let listed = with(|c| {
        c.query_row(
            "SELECT 1 FROM local_files WHERE path=?1",
            [&key],
            |_| Ok(()),
        )
        .optional()
    })
    .ok()
    .flatten()
    .is_some();
    if !listed {
        return open_file(p);
    }
    let mut t = read_tags(p, p.parent().unwrap_or(Path::new("")));
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string());
    let artist = t.artist.take().unwrap_or_default();
    let title = t.title.take().or(stem).unwrap_or_default();
    with(|c| save(c, &key, &artist, &title, &t, mtime(p))).ok()?;
    files_changed();
    // inny tytuł może teraz pasować do innego utworu z YouTube Music
    if let Ok(mut b) = BOUND.lock() {
        *b = None;
    }
    Some(LocalTrack {
        id: local_id(&key),
        title,
        artist,
        album: t.album,
        duration: t.duration,
    })
}

pub(crate) fn path_of(id: &str) -> Option<PathBuf> {
    local_path(id)
}

pub fn local_list(offset: u32, limit: u32) -> Result<Vec<LocalTrack>, String> {
    with_idle(|c| list(c, offset, limit)).map_err(|e| e.to_string())
}

const SORTED: &str = "ORDER BY artist_key, album COLLATE NOCASE, disc, track_no, path";

fn list(c: &Connection, offset: u32, limit: u32) -> rusqlite::Result<Vec<LocalTrack>> {
    tracks(
        c,
        &format!("{SORTED} LIMIT ?1 OFFSET ?2"),
        params![limit, offset],
    )
}

fn tracks(
    c: &Connection,
    tail: &str,
    args: impl rusqlite::Params,
) -> rusqlite::Result<Vec<LocalTrack>> {
    let mut q = c.prepare(&format!(
        "SELECT path, title, artist, album, duration FROM local_files {tail}"
    ))?;
    let rows = q.query_map(args, row)?;
    Ok(rows.flatten().collect())
}

fn row(r: &rusqlite::Row) -> rusqlite::Result<LocalTrack> {
    Ok(LocalTrack {
        id: local_id(&r.get::<_, String>(0)?),
        title: r.get(1)?,
        artist: r.get(2)?,
        album: r.get(3)?,
        duration: r.get(4)?,
    })
}

fn one(c: &Connection, path: &str) -> rusqlite::Result<LocalTrack> {
    c.query_row(
        "SELECT path, title, artist, album, duration FROM local_files WHERE path=?1",
        [path],
        row,
    )
}

/// Karty zakładki „Na tym komputerze”: `albums`, `artists` albo `folders` (dwie ostatnie z liczbą utworów w `count`).
pub fn local_browse(what: &str) -> Result<Vec<Value>, String> {
    with_idle(|c| match what {
        "albums" => albums(c),
        "folders" => folders(c),
        _ => artists(c),
    })
}

fn card(kind: &str, key: &str, title: &str, sub: &str, path: &str) -> Value {
    json!({ "id": format!("{PAGE}{kind}:{key}"), "type": kind, "title": title, "artist": sub,
            "cover": format!("{}{}", crate::cover_cache::LOCAL, local_id(path)) })
}

fn albums(c: &Connection) -> rusqlite::Result<Vec<Value>> {
    // gołe kolumny obok MIN pochodzą z tego samego wiersza, więc okładkę i nazwę daje pierwszy utwór płyty
    // składanka bez „album artist” w tagach dzieli się na wykonawców; grupować też po folderze, gdy ktoś zgłosi
    let mut q = c.prepare(
        "SELECT album_key, album, COALESCE(album_artist, artist), MAX(year), path, MIN(disc * 10000 + track_no)
         FROM local_files WHERE album <> '' GROUP BY album_key, album COLLATE NOCASE
         ORDER BY album COLLATE NOCASE, album_key",
    )?;
    let rows = q.query_map([], |r| {
        let (key, album): (String, String) = (r.get(0)?, r.get(1)?);
        let year: Option<u32> = r.get(3)?;
        let sub = [Some(r.get(2)?), year.map(|y| y.to_string())];
        let sub = sub
            .into_iter()
            .flatten()
            .collect::<Vec<String>>()
            .join(" • ");
        Ok(card(
            "album",
            &format!("{key}\u{1f}{album}"),
            &album,
            &sub,
            &r.get::<_, String>(4)?,
        ))
    })?;
    rows.collect()
}

fn artists(c: &Connection) -> rusqlite::Result<Vec<Value>> {
    // najkrótszy zapis to ten bez „feat.”; klucz jest wspólny dla wszystkich
    let mut q = c.prepare(
        "SELECT artist_key, artist, path, COUNT(*), MIN(LENGTH(artist)) FROM local_files
         WHERE artist_key <> '' GROUP BY artist_key ORDER BY artist_key",
    )?;
    let rows = q.query_map([], |r| {
        let (key, name, path): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let mut v = card("artist", &key, &name, "", &path);
        v["count"] = r.get::<_, i64>(3)?.into();
        Ok(v)
    })?;
    rows.collect()
}

/// Foldery z plikami wprost w nich; podpisem jest folder nadrzędny, bo „CD1” ma wiele płyt.
fn folders(c: &Connection) -> rusqlite::Result<Vec<Value>> {
    let mut q = c.prepare("SELECT path FROM local_files ORDER BY path COLLATE NOCASE")?;
    let mut all: std::collections::BTreeMap<String, (String, u32)> = Default::default();
    for path in q.query_map([], |r| r.get::<_, String>(0))?.flatten() {
        let Some((dir, _)) = path.rsplit_once(MAIN_SEPARATOR) else {
            continue;
        };
        match all.get_mut(dir) {
            Some(d) => d.1 += 1,
            None => drop(all.insert(dir.to_string(), (path, 1))),
        }
    }
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string());
    let cards = all.into_iter().map(|(dir, (first, n))| {
        let p = Path::new(&dir);
        let title = name(p).unwrap_or_else(|| dir.clone());
        let above = p.parent().and_then(name).unwrap_or_default();
        let mut v = card("playlist", &dir, &title, &above, &first);
        v["id"] = format!("{FOLDER}{dir}").into();
        v["count"] = n.into();
        v
    });
    Ok(cards.collect())
}

/// Utwory strony `file:…`: album po płytach i numerach, wykonawca album po albumie, folder po nazwach plików.
pub fn local_page(id: &str) -> Result<Vec<LocalTrack>, String> {
    with_idle(|c| page(c, id))
}

fn page(c: &Connection, id: &str) -> rusqlite::Result<Vec<LocalTrack>> {
    let part = |kind: &str| id.strip_prefix(PAGE)?.strip_prefix(kind);
    if let Some((key, album)) = part("album:").and_then(|r| r.split_once('\u{1f}')) {
        let tail = "WHERE album_key=?1 AND album=?2 COLLATE NOCASE ORDER BY disc, track_no, path";
        return tracks(c, tail, [key, album]);
    }
    if let Some(dir) = id.strip_prefix(FOLDER) {
        // LIKE wziąłby znaki % i _ z nazwy folderu za wzorzec
        let tail =
            "WHERE substr(path, 1, length(?1)) = ?1 AND instr(substr(path, length(?1) + 1), ?2) = 0
             ORDER BY path COLLATE NOCASE";
        let sep = MAIN_SEPARATOR.to_string();
        return tracks(c, tail, [format!("{dir}{sep}"), sep]);
    }
    let key = part("artist:").unwrap_or_default();
    tracks(c, &format!("WHERE artist_key=?1 {SORTED}"), [key])
}

/// Wiąże id z YouTube Music z lokalnym plikiem; zwraca true, gdy utwór zagra z dysku.
pub fn bind(id: &str, artist: &str, title: &str, duration: Option<f64>) -> bool {
    if is_local_id(id) {
        return local_path(id).is_some();
    }
    if !crate::downloads::valid_id(id) {
        return false;
    }
    let found = with_idle(|c| find(c, artist, title, duration))
        .ok()
        .flatten()
        .filter(|p| there(p));
    let Ok(mut g) = BOUND.lock() else {
        return false;
    };
    let map = g.get_or_insert_with(HashMap::new);
    match found {
        Some(p) => {
            if map.len() > 5000 {
                map.clear();
            }
            map.insert(id.to_string(), p);
            true
        }
        None => {
            map.remove(id);
            false
        }
    }
}

fn lossless_quality(path: &Path) -> Option<(u32, u32)> {
    let file = cue::real(path);
    let ext = file.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(ext.as_str(), "m4a" | "flac" | "wav") {
        crate::pcm_file::name(file)?;
        let pcm = crate::pcm_file::Pcm::open(path).ok()?;
        return Some((u32::from(pcm.bits), pcm.rate));
    }
    let audio = probe(file)?;
    let p = &audio.format.default_track()?.codec_params;
    use symphonia::core::codecs::*;
    let bits = match p.codec {
        CODEC_TYPE_ALAC => u32::from(*p.extra_data.as_deref()?.get(5)?),
        CODEC_TYPE_FLAC | CODEC_TYPE_PCM_U8 | CODEC_TYPE_PCM_S16LE | CODEC_TYPE_PCM_S24LE
        | CODEC_TYPE_PCM_S32LE => p.bits_per_sample?,
        CODEC_TYPE_PCM_F32LE => 32,
        CODEC_TYPE_PCM_F64LE => 64,
        _ => return None,
    };
    Some((bits, p.sample_rate?))
}

/// To samo nagranie bezstratne z biblioteki na dysku.
pub(crate) fn lossless_copy(want: &crate::spotify_api::Song) -> Option<PathBuf> {
    with_idle(|c| find_lossless(c, want)).ok().flatten()
}

fn find_lossless(
    c: &Connection,
    want: &crate::spotify_api::Song,
) -> rusqlite::Result<Option<PathBuf>> {
    let mut q = c.prepare(
        "SELECT path, artist, title, duration FROM local_files WHERE artist_key=?1 AND title_key=?2",
    )?;
    let rows = q.query_map([artist_key(&want.artist), title_key(&want.title)], |r| {
        Ok((
            PathBuf::from(r.get::<_, String>(0)?),
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<f64>>(3)?.unwrap_or(0.0),
        ))
    })?;
    let fits = |(p, artist, title, secs): &(PathBuf, String, String, f64)| {
        crate::media_server::lossless::same(want, title, artist, *secs)
            && there(p)
            && !in_cloud(cue::real(p))
    };
    Ok(rows
        .flatten()
        .filter(fits)
        .filter_map(|(path, ..)| lossless_quality(&path).map(|quality| (quality, path)))
        .max()
        .map(|(_, path)| path))
}

pub fn bound(id: &str) -> Option<PathBuf> {
    if is_local_id(id) {
        return local_path(id);
    }
    BOUND
        .lock()
        .ok()?
        .as_ref()?
        .get(id)
        .cloned()
        .filter(|p| there(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_moved_to_the_cloud_keeps_its_tags() {
        // także wpis starszej wersji programu
        assert!(stays((5, true), 0, true) && stays((5, false), 0, true));
        assert!(stays((0, true), 0, true) && !stays((0, false), 0, true));
        assert!(stays((5, true), 5, false));
        assert!(!stays((0, true), 5, false) && !stays((5, false), 5, false));
    }

    #[test]
    fn a_file_that_ended_the_app_twice_waits_for_a_new_version() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c);
        let read = |mtime| may_read(&c, "a.flac", mtime).unwrap();
        assert_eq!(
            [read(1), read(1), read(1), read(1)],
            [true, true, false, false]
        );
        assert_eq!([read(2), read(2), read(2)], [true, true, false]);
        was_read(&c, "a.flac").unwrap();
        assert!(read(2));
    }

    #[test]
    fn a_dropped_file_plays_without_joining_the_library() {
        let dir = std::env::temp_dir().join(format!("zenith-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let song = dir.join("Artist - Song.mp3");
        std::fs::write(&song, b"not really audio").unwrap();
        std::fs::write(dir.join("cover.jpg"), b"x").unwrap();
        let paths = [&song, &dir.join("cover.jpg"), &dir].map(|p| p.to_string_lossy().to_string());
        let got = local_open_dropped(paths.to_vec());
        assert_eq!(got.folders, vec![dir.to_string_lossy().to_string()]);
        assert_eq!(got.tracks.len(), 1);
        assert_eq!(local_path(&got.tracks[0].id), Some(song.clone()));
        let slashes = song.to_string_lossy().replace('\\', "/");
        let again = local_open_dropped(vec![slashes]);
        assert_eq!(again.tracks[0].id, got.tracks[0].id);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(local_path(&got.tracks[0].id), None);
    }

    #[test]
    fn a_disc_in_one_file_joins_the_library_as_its_songs() {
        let dir = std::env::temp_dir().join(format!("zenith-disc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (disc, single) = (dir.join("Disc.wav"), dir.join("Single.mp3"));
        let (a, b) = (dir.join("Disc.cue"), dir.join("Disc.wav.cue"));
        let mut wav =
            b"RIFF\x54\x13\x08\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x44\xac\0\0\x10\xb1\x02\0\x04\0\x10\0data"
                .to_vec();
        wav.extend((44_100u32 * 4 * 3).to_le_bytes());
        wav.resize(wav.len() + 44_100 * 4 * 3, 1);
        std::fs::write(&disc, wav).unwrap();
        std::fs::write(&single, b"x").unwrap();
        let sheet = "PERFORMER \"Adele\"\nTITLE \"25\"\nFILE \"Disc.wav\" WAVE\nTRACK 01 AUDIO\nTITLE \"Hello\"\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nTITLE \"Remedy\"\nINDEX 01 00:01:00\n";
        std::fs::write(&a, sheet).unwrap();
        std::fs::write(&b, sheet).unwrap();
        let mut files = vec![disc.clone(), a, single.clone(), b];
        let songs = split_albums(&mut files);
        assert_eq!((songs.len(), files.len()), (2, 3));
        assert!(files.contains(&single) && !files.contains(&disc));
        assert!(files.iter().all(|p| there(p)));
        let remedy = songs.values().find(|s| s.0.title == "Remedy").unwrap();
        let t = song_tags(&remedy.0, &dir);
        assert_eq!(
            (t.artist.as_deref(), t.album.as_deref()),
            (Some("Adele"), Some("25"))
        );
        assert_eq!(t.duration, Some(2.0));
        let got = local_open_dropped(vec![dir.join("Disc.cue").to_string_lossy().to_string()]);
        let names: Vec<_> = got.tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(names, ["Hello", "Remedy"]);
        assert_eq!(path_of(&got.tracks[1].id).as_ref(), Some(&remedy.0.path));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_lossless_copy_must_be_the_same_recording() {
        let dir = std::env::temp_dir().join(format!("zenith-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        let put = |name: &str, secs: f64| {
            let p = dir.join(name);
            std::fs::write(&p, b"x").unwrap();
            c.execute(
                "INSERT INTO local_files(path,artist,title,duration,mtime,artist_key,title_key)
                 VALUES(?1,'Adele','Hello',?2,0,?3,?4)",
                params![
                    p.to_string_lossy(),
                    secs,
                    artist_key("Adele"),
                    title_key("Hello")
                ],
            )
            .unwrap();
            p
        };
        let want = crate::spotify_api::Song {
            title: "Hello".into(),
            artist: "Adele".into(),
            duration_sec: Some(296.0),
        };
        put("a.mp3", 296.0);
        put("long.flac", 310.0);
        assert_eq!(find_lossless(&c, &want).unwrap(), None);
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let aac = put("a.m4a", 296.0);
        std::fs::copy(fixtures.join("tone.m4a"), &aac).unwrap();
        assert_eq!(find_lossless(&c, &want).unwrap(), None);
        let good = put("b.M4A", 295.4);
        std::fs::copy(fixtures.join("tone_alac.m4a"), &good).unwrap();
        assert_eq!(lossless_quality(&good), Some((16, 44100)));
        assert_eq!(find_lossless(&c, &want).unwrap(), Some(good.clone()));
        let better = put("c.FLAC", 296.0);
        std::fs::copy(fixtures.join("surround51.flac"), &better).unwrap();
        assert_eq!(lossless_quality(&better), Some((16, 48000)));
        assert_eq!(find_lossless(&c, &want).unwrap(), Some(better.clone()));
        std::fs::remove_file(better).unwrap();
        assert_eq!(find_lossless(&c, &want).unwrap(), Some(good));
        assert!(lossless_quality(&fixtures.join("tone.wav")).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_ids_are_stable_and_never_youtube_ids() {
        let a = local_id(r"D:\Music\Artist\01 Song.flac");
        assert_eq!(a, local_id(r"D:\Music\Artist\01 Song.flac"));
        assert_ne!(a, local_id(r"D:\Music\Artist\02 Song.flac"));
        assert!(crate::downloads::valid_id(&a) && is_local_id(&a));
        let server = hash_id("song-1", 'S');
        assert!(is_local_id(&server) && crate::media_server::is_server_id(&server));
        assert!(!crate::media_server::is_server_id(&a));
        for yt in ["dQw4w9WgXcQ", "HyHNuVaZJ-k", "StZcUAPRRac", "4NRXx6U8ABQ"] {
            assert!(!is_local_id(yt), "{yt}");
        }
    }

    #[test]
    fn a_file_in_pieces_shows_its_length_on_the_list() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pieces.m4a");
        assert!(symphonia_tags(&p).duration.unwrap() > 0.1);
    }

    #[test]
    #[ignore = "needs ZENITH_TEST_WEBM pointing at a downloaded track"]
    fn reads_tags_from_a_real_ogg_opus() {
        let src = std::env::var("ZENITH_TEST_WEBM").unwrap();
        let dst = std::env::temp_dir().join(format!("zenith-local-{}.opus", std::process::id()));
        let t = crate::opus_tags::Tags {
            title: "Feel Good Inc",
            artist: "Gorillaz",
            album: "Demon Days",
            cover_jpeg: None,
            lyrics: None,
        };
        crate::opus_tags::webm_to_ogg(Path::new(&src), &dst, &t).unwrap();
        let got = read_tags(&dst, &std::env::temp_dir());
        let _ = std::fs::remove_file(&dst);
        assert_eq!(got.artist.as_deref(), Some("Gorillaz"));
        assert_eq!(got.title.as_deref(), Some("Feel Good Inc"));
    }

    #[test]
    fn names_and_vorbis_comments() {
        let t = from_name(
            Path::new("/m/Daft Punk - One More Time.flac"),
            Path::new("/m"),
        );
        assert_eq!(
            (t.artist.as_deref(), t.title.as_deref()),
            (Some("Daft Punk"), Some("One More Time"))
        );
        let t = from_name(
            Path::new("/m/Justice/Cross/03 Genesis.mp3"),
            Path::new("/m"),
        );
        assert_eq!(
            (t.artist.as_deref(), t.title.as_deref()),
            (Some("Justice"), Some("Genesis"))
        );

        let mut packet = b"OpusTags".to_vec();
        packet.extend(3u32.to_le_bytes());
        packet.extend(b"lib");
        packet.extend(2u32.to_le_bytes());
        for c in ["ARTIST=Air", "title=La femme d'argent"] {
            packet.extend((c.len() as u32).to_le_bytes());
            packet.extend(c.as_bytes());
        }
        let mut got = Vec::new();
        vorbis_comments(&packet, |k, v| got.push(format!("{k}={v}")));
        assert_eq!(got, ["ARTIST=Air", "TITLE=La femme d'argent"]);
    }

    #[test]
    fn covers_come_from_tags_and_then_from_the_folder() {
        use crate::audio_export::{export, Format};
        let dir = std::env::temp_dir().join(format!("zenith-covers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let noise = |px: u32| {
            let img = image::RgbImage::from_fn(px, px, |x, y| {
                image::Rgb([(x * 7) as u8, (y * 13) as u8, (x * y) as u8])
            });
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
            out.into_inner()
        };
        // duża zajmuje w Ogg kilka stron po 64 KB, a eksport do MP3 bierze najwyżej 128 KB
        let (big, small) = (noise(900), noise(120));
        assert!(big.len() > 256 * 1024, "{}", big.len());
        let webm = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.webm");
        let tags = |cover| crate::opus_tags::Tags {
            title: "Z Tagu",
            artist: "Kapela",
            album: "Album",
            cover_jpeg: cover,
            lyrics: None,
        };
        let opus = dir.join("a.opus");
        crate::opus_tags::webm_to_ogg(&webm, &opus, &tags(Some(&big))).unwrap();
        assert!(cover(&opus).as_deref() == Some(&big[..]));
        assert_eq!(read_tags(&opus, &dir).artist.as_deref(), Some("Kapela"));
        for f in [Format::Mp3, Format::Flac] {
            let out = export(&webm, &dir, "c", f, &tags(Some(&small))).unwrap();
            assert!(cover(&out).as_deref() == Some(&small[..]), "{f:?}");
        }
        let plain = dir.join("b.opus");
        crate::opus_tags::webm_to_ogg(&webm, &plain, &tags(None)).unwrap();
        assert_eq!(cover(&plain), None);
        std::fs::write(dir.join("Folder.JPG"), b"folder").unwrap();
        std::fs::write(dir.join("back.jpg"), b"back").unwrap();
        assert_eq!(cover(&plain).as_deref(), Some(&b"folder"[..]));
        std::fs::write(dir.join("cover.png"), b"cover").unwrap();
        assert_eq!(cover(&plain).as_deref(), Some(&b"cover"[..]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn truncated_webm_named_opus_falls_back_to_the_file_name() {
        let mut b =
            std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.webm"))
                .unwrap();
        b.truncate(b.len() / 2);
        let p = std::env::temp_dir().join(format!("Air - Kyoto {}.opus", std::process::id()));
        std::fs::write(&p, b).unwrap();
        let t = read_tags(&p, &std::env::temp_dir());
        let _ = std::fs::remove_file(&p);
        assert_eq!(t.artist.as_deref(), Some("Air"));
    }

    #[test]
    fn track_numbers_and_disc_folders() {
        assert_eq!(strip_track_no("03 Genesis", true), "Genesis");
        assert_eq!(strip_track_no("1-01. Intro", true), "Intro");
        assert_eq!(strip_track_no("07_Intro", false), "Intro");
        assert_eq!(strip_track_no("01 Band", false), "Band");
        assert_eq!(strip_track_no("50 Cent", false), "50 Cent");
        assert_eq!(strip_track_no("10cc", false), "10cc");
        assert_eq!(strip_track_no("1999", true), "1999");
        assert_eq!(strip_track_no("01", true), "01");
        assert_eq!(
            (
                disc_folder("CD1"),
                disc_folder("Disc 2"),
                disc_folder("Cdelta")
            ),
            (Some(1), Some(2), None)
        );
        assert!(generic("Various Artists") && generic(" VA ") && !generic("Vanessa"));
    }

    #[cfg(windows)]
    #[test]
    fn a_file_kept_only_in_the_cloud_is_recognized() {
        let p = std::env::temp_dir().join(format!("zenith-cloud-{}.mp3", std::process::id()));
        std::fs::write(&p, b"x").unwrap();
        assert!(!in_cloud(&p));
        let set = |flag: &str| {
            std::process::Command::new("attrib")
                .arg(flag)
                .arg(&p)
                .status()
        };
        assert!(set("+O").unwrap().success());
        assert!(in_cloud(&p));
        let _ = std::fs::remove_file(&p);
    }

    /// Prawdziwe drzewo katalogów: puste pliki nie mają tagów, więc zostają nazwy plików i folderów.
    #[test]
    fn scans_common_folder_layouts() {
        let base = std::env::temp_dir().join(format!("zenith-layouts-{}", std::process::id()));
        let root = base.join("Muzyka");
        let _ = std::fs::remove_dir_all(&base);
        let untagged = [
            "Wykonawca Plaski - Utwor Jeden.mp3",
            "07 Bez Wykonawcy.flac",
            "Rock/Kapela Testowa/Album Probny/01 - Utwor Dwa.flac",
            "Kapela Testowa/Album Probny/CD2/03 Utwor Trzy.mp3",
            "Solista/Utwor Cztery.ogg",
            "Various Artists/Lato Mix/04 - Zespol Inny - Utwor Piec.mp3",
            "Various Artists/Lato Mix/05 Utwor Szesc.mp3",
            "Playlisty/Na Silownie/Duet Testowy - Utwor Siedem.m4a",
            "Playlisty/Na Silownie/Utwor Osiem.wav",
            "Kapela Testowa - Album Probny/02. Utwor Dziewiec.mp3",
            "50 Procent - Utwor Dziesiec.aac",
            "okladka.jpg",
        ];
        for f in untagged {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        let webm = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.webm");
        for (f, artist) in [
            (
                "Various Artists/Lato Mix/06 - Zespol Inny - Utwor Jedenascie.opus",
                "Various Artists",
            ),
            ("Kapela Testowa/sciezka01.opus", "Otagowany Wykonawca"),
        ] {
            let tags = crate::opus_tags::Tags {
                title: "Z Tagu",
                artist,
                album: "Lato Mix",
                cover_jpeg: None,
                lyrics: None,
            };
            crate::opus_tags::webm_to_ogg(&webm, &root.join(f), &tags).unwrap();
        }

        let mut files = Vec::new();
        walk(&root, &mut files, 0);
        let mut got: Vec<(String, Option<String>, Option<String>)> = files
            .iter()
            .map(|p| {
                let t = read_tags(p, &root);
                let rel = p
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                (rel, t.artist, t.title)
            })
            .collect();
        got.sort();
        let paths: Vec<String> = files.iter().map(|p| p.to_string_lossy().into()).collect();
        let counts = count_under(&paths, &[root.join("Kapela Testowa"), base.join("Muz")]);
        let _ = std::fs::remove_dir_all(&base);

        let s = |v: &str| Some(v.to_string());
        let want = [
            ("07 Bez Wykonawcy.flac", None, s("Bez Wykonawcy")),
            (
                "50 Procent - Utwor Dziesiec.aac",
                s("50 Procent"),
                s("Utwor Dziesiec"),
            ),
            (
                "Kapela Testowa - Album Probny/02. Utwor Dziewiec.mp3",
                s("Kapela Testowa"),
                s("Utwor Dziewiec"),
            ),
            (
                "Kapela Testowa/Album Probny/CD2/03 Utwor Trzy.mp3",
                s("Kapela Testowa"),
                s("Utwor Trzy"),
            ),
            (
                "Kapela Testowa/sciezka01.opus",
                s("Otagowany Wykonawca"),
                s("Z Tagu"),
            ),
            (
                "Playlisty/Na Silownie/Duet Testowy - Utwor Siedem.m4a",
                s("Duet Testowy"),
                s("Utwor Siedem"),
            ),
            (
                "Playlisty/Na Silownie/Utwor Osiem.wav",
                None,
                s("Utwor Osiem"),
            ),
            (
                "Rock/Kapela Testowa/Album Probny/01 - Utwor Dwa.flac",
                s("Kapela Testowa"),
                s("Utwor Dwa"),
            ),
            ("Solista/Utwor Cztery.ogg", s("Solista"), s("Utwor Cztery")),
            (
                "Various Artists/Lato Mix/04 - Zespol Inny - Utwor Piec.mp3",
                s("Zespol Inny"),
                s("Utwor Piec"),
            ),
            (
                "Various Artists/Lato Mix/05 Utwor Szesc.mp3",
                None,
                s("Utwor Szesc"),
            ),
            (
                "Various Artists/Lato Mix/06 - Zespol Inny - Utwor Jedenascie.opus",
                s("Zespol Inny"),
                s("Z Tagu"),
            ),
            (
                "Wykonawca Plaski - Utwor Jeden.mp3",
                s("Wykonawca Plaski"),
                s("Utwor Jeden"),
            ),
        ]
        .map(|(p, a, t)| (p.to_string(), a, t));
        assert_eq!(got, want);
        assert_eq!(counts, [2, 0]);
    }

    #[test]
    fn a_panicking_scan_releases_the_scan_flag() {
        SCANNING.store(true, Ordering::SeqCst);
        let done = ScanDone;
        let _ = std::thread::spawn(move || {
            let _done = done;
            panic!("tag reader");
        })
        .join();
        assert!(!SCANNING.load(Ordering::SeqCst));
    }

    #[test]
    fn a_missing_id_rereads_the_table_only_after_it_changed() {
        let ids: Ids = (
            3,
            HashMap::from([("abcdefghijL".into(), PathBuf::from("a.flac"))]),
        );
        assert!(stale(None, "abcdefghijL", 3));
        assert!(!stale(Some(&ids), "abcdefghijL", 4));
        assert!(!stale(Some(&ids), "zzzzzzzzzzL", 3));
        assert!(stale(Some(&ids), "zzzzzzzzzzL", 4));
    }

    #[test]
    fn pages_follow_one_order_straight_from_the_index() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c);
        for i in 0..50 {
            c.execute(
                "INSERT INTO local_files(path,artist,title,album,duration,mtime,artist_key,title_key)
                 VALUES(?1,?2,'Song',?3,200,0,?2,'song')",
                params![
                    format!("/m/{i}.mp3"),
                    format!("band {}", i % 3),
                    ["lp", "LP", "Ep"][i % 3]
                ],
            )
            .unwrap();
        }
        let ids = |o, l| {
            let page = list(&c, o, l).unwrap();
            page.into_iter().map(|t| t.id).collect::<Vec<_>>()
        };
        let all = ids(0, 5000);
        assert_eq!(all.len(), 50);
        assert_eq!([ids(0, 20), ids(20, 20), ids(40, 20)].concat(), all);
        let plan: String = c
            .query_row(
                &format!("EXPLAIN QUERY PLAN SELECT title FROM local_files {SORTED} LIMIT 5"),
                [],
                |r| r.get(3),
            )
            .unwrap();
        assert!(plan.contains("local_files_sorted"), "{plan}");
    }

    #[test]
    fn an_old_table_keeps_its_files_and_gets_the_new_columns() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c.execute_batch(
            "ALTER TABLE local_files ADD COLUMN parser INTEGER NOT NULL DEFAULT 0;
             CREATE INDEX local_files_order ON local_files(artist_key, album COLLATE NOCASE, path);
             INSERT INTO local_files VALUES('/m/b.mp3','Air','B','Moon',100,7,'air','b',1);
             INSERT INTO local_files VALUES('/m/a.mp3','Air','A','Moon',100,7,'air','a',1);",
        )
        .unwrap();
        migrate(&c);
        migrate(&c);
        let names = |v: Vec<LocalTrack>| v.into_iter().map(|t| t.title).collect::<Vec<_>>();
        assert_eq!(names(list(&c, 0, 10).unwrap()), ["A", "B"]);
        let row: (i64, i64, String, i64) = c
            .query_row(
                "SELECT disc, track_no, album_key, parser FROM local_files LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            row,
            (0, 0, "air".into(), 1),
            "stary numer wersji każe skanowi przeczytać plik jeszcze raz"
        );
        assert_eq!(
            names(page(&c, albums(&c).unwrap()[0]["id"].as_str().unwrap()).unwrap()),
            ["A", "B"]
        );
    }

    #[test]
    fn an_album_plays_by_disc_and_number_whatever_the_file_names() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c);
        let add = |path: &str, artist: &str, title: &str, disc, track, year| {
            let t = Tags {
                album: Some("Moon Safari".into()),
                album_artist: Some("Air".into()),
                disc,
                track,
                year,
                ..Tags::default()
            };
            save(&c, path, artist, title, &t, 1).unwrap();
        };
        add("/m/a.mp3", "Air", "Third", Some(2), Some(1), None);
        add(
            "/m/b.mp3",
            "Air feat. Beth",
            "Second",
            Some(1),
            Some(10),
            Some(1998),
        );
        add("/m/c.mp3", "Beth", "First", Some(1), Some(2), None);
        let all = albums(&c).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(
            (&all[0]["title"], &all[0]["artist"]),
            (&json!("Moon Safari"), &json!("Air • 1998"))
        );
        assert_eq!(all[0]["cover"], format!("local:{}", local_id("/m/c.mp3")));
        let titles = |id: &Value| {
            let got = page(&c, id.as_str().unwrap()).unwrap();
            got.into_iter().map(|t| t.title).collect::<Vec<_>>()
        };
        assert_eq!(titles(&all[0]["id"]), ["First", "Second", "Third"]);
        let who = artists(&c).unwrap();
        let who: Vec<_> = who.iter().map(|a| (&a["title"], &a["count"])).collect();
        assert_eq!(
            who,
            [(&json!("Air"), &json!(2)), (&json!("Beth"), &json!(1))]
        );
        assert_eq!(titles(&json!("file:artist:air")), ["Second", "Third"]);
    }

    #[test]
    fn a_folder_lists_only_its_own_files_by_name() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c);
        let at = |parts: &[&str]| parts.join(std::path::MAIN_SEPARATOR_STR);
        for (path, title) in [
            (at(&["", "m", "Air", "100%_live", "02.mp3"]), "Two"),
            (at(&["", "m", "Air", "100%_live", "01.mp3"]), "One"),
            (
                at(&["", "m", "Air", "100%_live", "extra", "03.mp3"]),
                "Three",
            ),
            (at(&["", "m", "Air", "100%_live 2", "04.mp3"]), "Four"),
        ] {
            save(&c, &path, "Air", title, &Tags::default(), 1).unwrap();
        }
        let all = folders(&c).unwrap();
        let seen: Vec<_> = all
            .iter()
            .map(|f| {
                (
                    f["title"].as_str(),
                    f["artist"].as_str(),
                    f["count"].as_u64(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                (Some("100%_live"), Some("Air"), Some(2)),
                (Some("100%_live 2"), Some("Air"), Some(1)),
                (Some("extra"), Some("100%_live"), Some(1)),
            ]
        );
        let got = page(&c, all[0]["id"].as_str().unwrap()).unwrap();
        assert_eq!(
            got.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
            ["One", "Two"]
        );
    }

    #[test]
    fn numbers_and_years_come_from_loose_tags() {
        assert_eq!(leading("3/12"), Some(3));
        assert_eq!(leading("2004-05-01"), Some(2004));
        assert_eq!(
            (leading("A1"), leading("0"), leading("")),
            (None, None, None)
        );
        assert_eq!(genre_name("(17)".into()), None);
    }

    #[test]
    fn find_matches_keys_and_rejects_other_versions() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c);
        let p = std::env::temp_dir().join(format!("zenith-local-{}.flac", std::process::id()));
        std::fs::write(&p, b"fLaC").unwrap();
        c.execute(
            "INSERT INTO local_files(path,artist,title,duration,mtime,artist_key,title_key)
             VALUES(?1,'Air','La Femme d''Argent',428,0,'air','la femme d argent')",
            params![p.to_string_lossy()],
        )
        .unwrap();
        assert_eq!(
            find(&c, "AIR", "La femme d'argent", Some(430.0)).unwrap(),
            Some(p.clone())
        );
        assert_eq!(
            find(&c, "Air", "La femme d'argent (Remastered)", None).unwrap(),
            Some(p.clone())
        );
        assert_eq!(
            find(&c, "Air", "La femme d'argent", Some(300.0)).unwrap(),
            None
        );
        assert_eq!(
            find(&c, "Air", "La femme d'argent (Live)", None).unwrap(),
            None
        );
        let _ = std::fs::remove_file(p);
    }
}
