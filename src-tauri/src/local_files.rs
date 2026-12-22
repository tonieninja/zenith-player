use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTagKey, StandardVisualKey, Visual};
use symphonia::core::probe::Hint;

use crate::db::{artist_key, title_key, with};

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
-- bez niego każda strona listy sortowałaby od nowa całą bibliotekę
CREATE INDEX IF NOT EXISTS local_files_order ON local_files(artist_key, album COLLATE NOCASE, path);
";
// większy obrazek niż na okładkę to pomyłka w tagach, a dekoder wziąłby na niego setki MB
const MAX_COVER: usize = 16 * 1024 * 1024;
const EXTS: [&str; 7] = ["flac", "mp3", "opus", "ogg", "m4a", "wav", "aac"];
// wpis z niższą wersją skan czyta ponownie, bo stare odgadywanie z folderów dawało złego wykonawcę
const PARSER: i64 = 1;

static SCANNING: AtomicBool = AtomicBool::new(false);

// zdejmuje flagę także przy panice w wątku skanu, inaczej każdy następny skan dostałby „scan already running”
struct ScanDone;

impl Drop for ScanDone {
    fn drop(&mut self) {
        SCANNING.store(false, Ordering::SeqCst);
    }
}
// pliki bez wykonawcy lub tytułu z ostatniego skanu; ustawienia pokazują je też po skanie przy starcie
static SKIPPED: AtomicUsize = AtomicUsize::new(0);
// id z YouTube Music -> lokalny plik tego samego utworu, ustalane przy starcie odtwarzania
static BOUND: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

pub fn migrate(c: &Connection) {
    let _ = c.execute_batch(SCHEMA);
    let _ = c.execute_batch("ALTER TABLE local_files ADD COLUMN parser INTEGER NOT NULL DEFAULT 0");
}

#[derive(Debug, PartialEq, Default)]
pub struct Tags {
    pub artist: Option<String>,
    pub title: Option<String>,
    pub album: Option<String>,
    pub duration: Option<f64>,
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
    // panika symphonii na uszkodzonym pliku nie może zabrać wątku, który podaje okładki
    std::panic::catch_unwind(|| {
        symphonia_cover(path)
            .or_else(|| ogg_cover(path))
            .filter(|b| !b.is_empty() && b.len() <= MAX_COVER)
    })
    .ok()
    .flatten()
    .or_else(|| folder_cover(path))
}

fn probe(path: &Path) -> Option<symphonia::core::probe::ProbeResult> {
    let f = std::fs::File::open(path).ok()?;
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    symphonia::default::get_probe()
        .format(
            &hint,
            MediaSourceStream::new(Box::new(f), Default::default()),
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
    if let Some(tr) = probed.format.default_track() {
        let p = &tr.codec_params;
        if let (Some(n), Some(tb)) = (p.n_frames, p.time_base) {
            let tm = tb.calc_time(n);
            t.duration = Some(tm.seconds as f64 + tm.frac);
        }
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

/// CD1, „Disc 2”: foldery płyt wewnątrz albumu nie są ani albumem, ani wykonawcą.
fn disc_folder(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["cd", "disc", "disk"]
        .iter()
        .find_map(|p| n.strip_prefix(p))
        .map(str::trim)
        .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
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
    dirs.retain(|d| !disc_folder(d));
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
        let v = ogg_tags(path);
        t.artist = t.artist.or(v.artist);
        t.title = t.title.or(v.title);
        t.album = t.album.or(v.album);
    }
    // symphonia widzi w WAV tylko INFO przed danymi, a edycja tagów zostawia ID3 i INFO za nimi
    if ext == "wav" {
        if let Ok(Some([artist, title, album])) =
            std::panic::catch_unwind(|| crate::local_tags::names(path))
        {
            t.artist = artist.or(t.artist);
            t.title = title.or(t.title);
            t.album = album.or(t.album);
        }
    }
    // składanki bywają otagowane „Various Artists” zamiast wykonawcy utworu
    t.artist = t.artist.filter(|a| !generic(a));
    if t.artist.is_none() || t.title.is_none() {
        let n = from_name(path, root);
        t.artist = t.artist.or(n.artist);
        t.title = t.title.or(n.title);
    }
    t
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
        } else if ft.is_file() && is_audio(&p) {
            out.push(p);
        }
    }
}

fn is_audio(p: &Path) -> bool {
    p.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| EXTS.contains(&x.to_ascii_lowercase().as_str()))
}

pub(crate) fn mtime(p: &Path) -> i64 {
    std::fs::metadata(p)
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

/// Skanuje foldery w tle; niezmienione pliki (ta sama data) nie są czytane drugi raz.
#[tauri::command(async)]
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
        let known: HashMap<String, i64> = with(|c| {
            let mut q = c.prepare(
                "SELECT path, CASE WHEN parser=?1 THEN mtime ELSE -1 END FROM local_files",
            )?;
            let rows = q.query_map([PARSER], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.flatten().collect())
        })
        .unwrap_or_default();
        let total = files.len();
        let (mut added, mut skipped) = (0, 0);
        for (i, p) in files.iter().enumerate() {
            let key = p.to_string_lossy().to_string();
            let m = mtime(p);
            if known.get(&key) == Some(&m) {
                continue;
            }
            let root = folders.iter().find(|r| p.starts_with(r));
            let t = read_tags(p, root.map_or(Path::new(""), |r| r.as_path()));
            let (Some(artist), Some(title)) = (t.artist, t.title) else {
                skipped += 1;
                // wpis zgadnięty starszą wersją nie może zostać, skoro dziś pliku nie da się rozpoznać
                if known.contains_key(&key) {
                    let _ = with(|c| c.execute("DELETE FROM local_files WHERE path=?1", [&key]));
                    files_changed();
                }
                continue;
            };
            let ok = with(|c| {
                c.execute(
                    "INSERT OR REPLACE INTO local_files(path,artist,title,album,duration,mtime,artist_key,title_key,parser)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                    params![key, artist, title, t.album, t.duration, m, artist_key(&artist), title_key(&title), PARSER],
                )
            });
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
        let gone: Vec<&String> = known
            .keys()
            .filter(|p| {
                !Path::new(p).is_file() || !folders.iter().any(|r| Path::new(p).starts_with(r))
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

/// Systemowe okno wyboru jednego pliku; Ok(None), gdy użytkownik je zamknął bez wyboru.
pub async fn pick_file(
    window: &tauri::WebviewWindow,
    label: &'static str,
    types: &'static [&'static str],
) -> Result<Option<PathBuf>, String> {
    let picked = ask_for(window, label, types, |d| d.pick_file()).await?;
    Ok(picked.map(|f| f.path().to_path_buf()))
}

/// Jak `pick_file`, ale wielu plików naraz; pusto, gdy okno zamknięto.
pub async fn pick_files(
    window: &tauri::WebviewWindow,
    label: &'static str,
    types: &'static [&'static str],
) -> Result<Vec<PathBuf>, String> {
    let picked = ask_for(window, label, types, |d| d.pick_files()).await?;
    let files = picked.unwrap_or_default();
    Ok(files.iter().map(|f| f.path().to_path_buf()).collect())
}

async fn ask_for<F: std::future::Future + Send + 'static>(
    window: &tauri::WebviewWindow,
    label: &'static str,
    types: &'static [&'static str],
    open: impl FnOnce(rfd::AsyncFileDialog) -> F + Send + 'static,
) -> Result<F::Output, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            let dialog = rfd::AsyncFileDialog::new().set_parent(&parent);
            let _ = tx.send(open(dialog.add_filter(label, types)));
        })
        .map_err(|e| e.to_string())?;
    Ok(rx.await.map_err(|e| e.to_string())?.await)
}

/// Systemowe okno wyboru folderu; Ok(None), gdy użytkownik je zamknął bez wyboru.
#[tauri::command]
pub async fn local_pick_folder(window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let parent = window.clone();
    window
        .run_on_main_thread(move || {
            // GTK i AppKit tworzą okna tylko w głównym wątku; na wybór czekamy już poza nim
            let _ = tx.send(
                rfd::AsyncFileDialog::new()
                    .set_parent(&parent)
                    .pick_folder(),
            );
        })
        .map_err(|e| e.to_string())?;
    let picked = rx.await.map_err(|e| e.to_string())?.await;
    Ok(picked.map(|h| h.path().to_string_lossy().into_owned()))
}

#[derive(Serialize)]
pub struct LocalStatus {
    pub count: usize,
    pub folders: Vec<usize>,
    pub skipped: usize,
}

/// Okno natywne: systemowy wybór pliku z rozszerzeniem `ext` (kopia zapasowa, M3U).
pub fn pick_file_blocking(name: &str, ext: &[&str]) -> Option<std::path::PathBuf> {
    rfd::FileDialog::new().add_filter(name, ext).pick_file()
}

/// Okno natywne: systemowy wybór folderu bez rodzica Tauri; woła się poza wątkiem okna, bo czeka na użytkownika.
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

#[tauri::command(async)]
pub fn local_status(folders: Vec<String>) -> LocalStatus {
    let paths: Vec<String> = with(|c| {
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

/// Pusta biblioteka lokalna nie potrzebuje 500 zapytań przy każdej zmianie kolejki.
pub fn has_files() -> bool {
    with(|c| {
        c.query_row("SELECT EXISTS(SELECT 1 FROM local_files)", [], |r| {
            r.get::<_, bool>(0)
        })
    })
    .unwrap_or(true)
}

/// 11 znaków jak id z YouTube (kolejka i proxy działają bez zmian), z „L” na końcu, którego YouTube nie daje:
/// tam ostatni znak niesie 4 z 64 bitów, więc zawsze jest jednym z AEIMQUYcgkosw048.
pub fn local_id(path: &str) -> String {
    const ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let h = path.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    let mut id: String = (0..10)
        .map(|i| ALPHA[((h >> (i * 6)) & 63) as usize] as char)
        .collect();
    id.push('L');
    id
}

pub fn is_local_id(id: &str) -> bool {
    crate::downloads::valid_id(id) && id.ends_with('L')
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

// upuszczone pliki grają do końca sesji, a do biblioteki trafiają tylko upuszczone foldery
static DROPPED: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

fn local_path(id: &str) -> Option<PathBuf> {
    let dropped = DROPPED
        .lock()
        .ok()
        .and_then(|d| d.as_ref()?.get(id).cloned());
    if dropped.is_some() {
        return dropped.filter(|p| p.is_file());
    }
    let mut g = IDS.lock().ok()?;
    let generation = FILES_GEN.load(Ordering::SeqCst);
    if stale(g.as_ref(), id, generation) {
        let paths: Vec<String> = with(|c| {
            let mut q = c.prepare("SELECT path FROM local_files")?;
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
    g.as_ref()?.1.get(id).cloned().filter(|p| p.is_file())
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
#[tauri::command(async)]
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
        } else if let Some(t) = open_file(&p) {
            out.tracks.push(t);
        }
    }
    out
}

/// Plik audio spoza biblioteki: gra do końca sesji pod tym samym id, jakie dostałby ze skanu.
pub(crate) fn open_file(p: &Path) -> Option<LocalTrack> {
    // „/” z listy M3U albo innego programu dawałby temu samemu plikowi drugie id; skaner zapisuje ścieżki systemowe
    let p: &Path = &p.components().collect::<PathBuf>();
    if !p.is_file() || !is_audio(p) {
        return None;
    }
    let t = read_tags(p, p.parent().unwrap_or(Path::new("")));
    let id = local_id(&p.to_string_lossy());
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string());
    let mut d = DROPPED.lock().unwrap_or_else(|e| e.into_inner());
    d.get_or_insert_with(HashMap::new)
        .insert(id.clone(), p.to_path_buf());
    Some(LocalTrack {
        id,
        title: t.title.or(stem).unwrap_or_default(),
        artist: t.artist.unwrap_or_default(),
        album: t.album,
        duration: t.duration,
    })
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
    let t = read_tags(p, p.parent().unwrap_or(Path::new("")));
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string());
    let artist = t.artist.unwrap_or_default();
    let title = t.title.or(stem).unwrap_or_default();
    with(|c| {
        c.execute(
            "UPDATE local_files SET artist=?2,title=?3,album=?4,duration=?5,mtime=?6,artist_key=?7,title_key=?8
             WHERE path=?1",
            params![key, artist, title, t.album, t.duration, mtime(p), artist_key(&artist), title_key(&title)],
        )
    })
    .ok()?;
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

#[tauri::command(async)]
pub fn local_list(offset: u32, limit: u32) -> Result<Vec<LocalTrack>, String> {
    with(|c| list(c, offset, limit)).map_err(|e| e.to_string())
}

fn list(c: &Connection, offset: u32, limit: u32) -> rusqlite::Result<Vec<LocalTrack>> {
    let mut q = c.prepare(
        "SELECT path, title, artist, album, duration FROM local_files
         ORDER BY artist_key, album COLLATE NOCASE, path LIMIT ?1 OFFSET ?2",
    )?;
    let rows = q.query_map(params![limit, offset], |r| {
        Ok(LocalTrack {
            id: local_id(&r.get::<_, String>(0)?),
            title: r.get(1)?,
            artist: r.get(2)?,
            album: r.get(3)?,
            duration: r.get(4)?,
        })
    })?;
    Ok(rows.flatten().collect())
}

/// Wiąże id z YouTube Music z lokalnym plikiem; zwraca true, gdy utwór zagra z dysku.
pub fn bind(id: &str, artist: &str, title: &str, duration: Option<f64>) -> bool {
    if is_local_id(id) {
        return local_path(id).is_some();
    }
    if !crate::downloads::valid_id(id) {
        return false;
    }
    let found = with(|c| find(c, artist, title, duration))
        .ok()
        .flatten()
        .filter(|p| p.is_file());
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
        .filter(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn local_ids_are_stable_and_never_youtube_ids() {
        let a = local_id(r"D:\Music\Artist\01 Song.flac");
        assert_eq!(a, local_id(r"D:\Music\Artist\01 Song.flac"));
        assert_ne!(a, local_id(r"D:\Music\Artist\02 Song.flac"));
        assert!(crate::downloads::valid_id(&a) && is_local_id(&a));
        for yt in ["dQw4w9WgXcQ", "HyHNuVaZJ-k", "StZcUAPRRac", "4NRXx6U8ABQ"] {
            assert!(!is_local_id(yt), "{yt}");
        }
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
        assert!(disc_folder("CD1") && disc_folder("Disc 2") && !disc_folder("Cdelta"));
        assert!(generic("Various Artists") && generic(" VA ") && !generic("Vanessa"));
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
                "INSERT INTO local_files VALUES(?1,?2,'Song',?3,200,0,?2,'song',1)",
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
                "EXPLAIN QUERY PLAN SELECT title FROM local_files
                 ORDER BY artist_key, album COLLATE NOCASE, path LIMIT 5",
                [],
                |r| r.get(3),
            )
            .unwrap();
        assert!(plan.contains("local_files_order"), "{plan}");
    }

    #[test]
    fn find_matches_keys_and_rejects_other_versions() {
        let c = Connection::open_in_memory().unwrap();
        migrate(&c);
        let p = std::env::temp_dir().join(format!("zenith-local-{}.flac", std::process::id()));
        std::fs::write(&p, b"fLaC").unwrap();
        c.execute(
            "INSERT INTO local_files VALUES(?1,'Air','La Femme d''Argent',NULL,428,0,'air','la femme d argent',1)",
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
