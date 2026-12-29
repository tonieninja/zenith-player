use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::Deserialize;

static DB: OnceLock<Mutex<Connection>> = OnceLock::new();
static READ: OnceLock<Mutex<Connection>> = OnceLock::new();
/// Dla okna, gdy oba pozostałe zajmują zadania w tle: na starcie historia i gust trzymały je 26 ms.
static SPARE: OnceLock<Mutex<Connection>> = OnceLock::new();
static PATH: OnceLock<PathBuf> = OnceLock::new();
static NOTICE: Mutex<Option<Health>> = Mutex::new(None);
const COPY_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const OLD: &str = ".4x";
const KEEP_OLD: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Baza wymieniona w trakcie pracy: okno czyta od nowa i mówi, co się stało.
pub const CHANGED: &str = "db-changed";

/// Co okno ma powiedzieć o bazie po starcie; bez tego historia i biblioteka znikały po cichu.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Health {
    Restored,
    Fresh,
    Unavailable,
    NotSaved,
}

#[cfg(test)]
pub const FROM_4_8: &str = include_str!("fixtures/db-4.8.sql");

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS plays(
  id INTEGER PRIMARY KEY,
  video_id TEXT NOT NULL DEFAULT '',
  title TEXT NOT NULL,
  artist TEXT NOT NULL,
  album TEXT,
  duration REAL,
  listened REAL NOT NULL DEFAULT 0,
  at INTEGER NOT NULL,
  source TEXT NOT NULL DEFAULT 'zenith',
  skipped INTEGER NOT NULL DEFAULT 0,
  artist_key TEXT NOT NULL,
  title_key TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS plays_at ON plays(at);
CREATE INDEX IF NOT EXISTS plays_video ON plays(video_id);
CREATE UNIQUE INDEX IF NOT EXISTS plays_import ON plays(source, at, title_key) WHERE source <> 'zenith';
CREATE TABLE IF NOT EXISTS ratings(
  video_id TEXT PRIMARY KEY,
  rating INTEGER NOT NULL,
  title TEXT NOT NULL DEFAULT '',
  artist_key TEXT NOT NULL DEFAULT '',
  artist TEXT,
  at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS prefs(
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS feel(
  video_id TEXT PRIMARY KEY,
  analyzed INTEGER NOT NULL DEFAULT 0,
  bpm REAL,
  beat REAL,
  genre TEXT,
  at INTEGER NOT NULL,
  year INTEGER
);
CREATE TABLE IF NOT EXISTS liked(video_id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS followed(
  artist_id TEXT PRIMARY KEY,
  checked INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS releases(
  id TEXT PRIMARY KEY,
  artist_id TEXT NOT NULL,
  track TEXT NOT NULL,
  kind TEXT NOT NULL,
  released INTEGER NOT NULL,
  told INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS own_lyrics(
  id TEXT PRIMARY KEY,
  lrc TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS spotify_matches(
  spotify_id TEXT PRIMARY KEY,
  track TEXT NOT NULL,
  at INTEGER NOT NULL
);
";

pub fn init() {
    let Ok(dir) = crate::host::data_dir() else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("zenith.db");
    let (c, notice) = open_or_repair(&path);
    *NOTICE.lock().unwrap_or_else(|p| p.into_inner()) = notice;
    if let Some(c) = c {
        install(c, &path);
    }
    let _ = PATH.set(path);
}

fn install(c: Connection, path: &Path) {
    let _ = DB.set(Mutex::new(c));
    for slot in [&READ, &SPARE] {
        if let Ok(r) = open_read(path) {
            let _ = slot.set(Mutex::new(r));
        }
    }
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        if damaged_inside(&path) {
            repair_live(&path);
        }
        if let Err(e) = with(upgrade) {
            crate::diag::error(format!("[db] upgrade failed: {e}"));
        }
        keep_copy(&path);
    });
}

fn open_or_repair(path: &Path) -> (Option<Connection>, Option<Health>) {
    // po zaniku prądu plik bywa pusty, a pusty jest dla SQLite dobrą, świeżą bazą i zastąpiłby też kopię
    let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
    if size(path) == 0 && size(&sibling(path, ".bak")) > 0 {
        crate::diag::error("[db] zenith.db is empty".into());
        return recover(path);
    }
    // plik chwilowo trzymany przez antywirus SQLite na Windows sam próbuje otworzyć jeszcze przez ok. 1,4 s
    let e = match open(path) {
        Ok(c) => return (Some(c), None),
        Err(e) => e,
    };
    crate::diag::error(format!("[db] cannot open zenith.db: {e}"));
    if !is_corrupt(&e) {
        return (None, Some(Health::Unavailable));
    }
    recover(path)
}

/// Uszkodzony plik na bok i praca dalej na kopii dziennej albo od zera.
fn recover(path: &Path) -> (Option<Connection>, Option<Health>) {
    if !set_aside(path) {
        return (None, Some(Health::Unavailable));
    }
    if std::fs::copy(sibling(path, ".bak"), path).is_ok() {
        match open(path) {
            Ok(c) => return (Some(c), Some(Health::Restored)),
            Err(e) => {
                crate::diag::error(format!("[db] the daily copy is damaged too: {e}"));
                remove_db(path);
            }
        }
    }
    match open(path) {
        Ok(c) => (Some(c), Some(Health::Fresh)),
        Err(e) => {
            crate::diag::error(format!("[db] cannot create a new zenith.db: {e}"));
            (None, Some(Health::Unavailable))
        }
    }
}

/// Zepsuta strona w środku pliku nie przeszkadza w otwarciu, a kolekcje znikałyby bez słowa.
fn damaged_inside(path: &Path) -> bool {
    // osobne połączenie, bo sprawdzenie dużej bazy trwa, a okno właśnie czyta z niej ustawienia
    let first = open_read(path)
        .and_then(|c| c.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0)));
    match first {
        Ok(s) if s == "ok" => false,
        Ok(s) => {
            crate::diag::error(format!("[db] zenith.db is damaged: {s}"));
            true
        }
        Err(e) => {
            crate::diag::error(format!("[db] zenith.db check failed: {e}"));
            is_corrupt(&e)
        }
    }
}

/// Zamiana bazy w trakcie pracy: wszystkie połączenia puszczają plik, bo otwartego Windows nie przeniesie.
fn repair_live(path: &Path) {
    let blank = || Connection::open_in_memory();
    let (Some(db), Ok(a), Ok(b), Ok(d)) = (DB.get(), blank(), blank(), blank()) else {
        return;
    };
    // blokada trwa do końca naprawy, bo z pustej bazy odczyt wziąłby brak ustawień za prawdę
    let mut reads: Vec<_> = [&READ, &SPARE]
        .into_iter()
        .filter_map(OnceLock::get)
        .map(|r| r.lock().unwrap_or_else(|p| p.into_inner()))
        .collect();
    for (r, empty) in reads.iter_mut().zip([a, b]) {
        **r = empty;
    }
    let mut c = db.lock().unwrap_or_else(|p| p.into_inner());
    *c = d;
    let (new, health) = recover(path);
    // pliku nie dało się odłożyć: dalej na uszkodzonym, bo część danych jeszcze działa
    if let Some(new) = new.or_else(|| Connection::open(path).ok()) {
        *c = new;
    }
    drop(c);
    for r in &mut reads {
        if let Ok(new) = open_read(path) {
            **r = new;
        }
    }
    drop(reads);
    *NOTICE.lock().unwrap_or_else(|p| p.into_inner()) = health;
    crate::host::emit(CHANGED, ());
}

fn is_corrupt(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase)
    )
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

fn remove_db(path: &Path) {
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(sibling(path, ext));
    }
}

// uszkodzony plik zostaje obok jako .corrupt, żeby dało się z niego jeszcze coś odzyskać
fn set_aside(path: &Path) -> bool {
    ["", "-wal", "-shm"].iter().all(|ext| {
        let from = sibling(path, ext);
        let to = sibling(path, &format!(".corrupt{ext}"));
        let _ = std::fs::remove_file(&to);
        !from.exists() || std::fs::rename(&from, &to).is_ok()
    })
}

/// Raz na dobę spójna kopia obok bazy, z której Zenith sam wraca po uszkodzeniu pliku.
fn keep_copy(path: &Path) {
    let bak = sibling(path, ".bak");
    let age = |p: &Path| std::fs::metadata(p).ok()?.modified().ok()?.elapsed().ok();
    let old = sibling(path, OLD);
    if age(&old).is_some_and(|a| a > KEEP_OLD) {
        let _ = std::fs::remove_file(&old);
    }
    if age(&bak).is_some_and(|a| a < COPY_EVERY) {
        return;
    }
    let tmp = sibling(path, ".bak-new");
    let _ = std::fs::remove_file(&tmp);
    // osobne połączenie nie blokuje statystyk; uszkodzona baza wywróci VACUUM i nie nadpisze dobrej kopii
    let made = open_read(path).and_then(|c| copy_into(&c, &tmp));
    match made
        .map_err(|e| e.to_string())
        .and_then(|()| std::fs::rename(&tmp, &bak).map_err(|e| e.to_string()))
    {
        Ok(()) => {}
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            crate::diag::warn(format!("[db] daily copy not made: {e}"));
        }
    }
}

/// Kopia bazy z 4.x sprzed pierwszej zmiany, do powrotu na starszą wersję; po miesiącu znika.
fn keep_old(c: &Connection, path: &Path) {
    let has = |t: &str| {
        let sql = "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name=?1)";
        c.query_row(sql, [t], |r| r.get(0)).unwrap_or(false)
    };
    let to = sibling(path, OLD);
    if !has("plays") || has("followed") || to.exists() {
        return;
    }
    if let Err(e) = copy_into(c, &to) {
        let _ = std::fs::remove_file(&to);
        crate::diag::warn(format!("[db] copy of the 4.x database not made: {e}"));
    }
}

fn copy_into(c: &Connection, to: &Path) -> rusqlite::Result<()> {
    c.execute("VACUUM INTO ?1", [to.to_string_lossy()])
        .map(|_| ())
}

/// Ustawienie z kopii dziennej, której 4.x nie zna i nie nadpisuje.
pub(crate) fn pref_in_copy(key: &str) -> Option<String> {
    let c = open_read(&sibling(PATH.get()?, ".bak")).ok()?;
    c.query_row("SELECT value FROM prefs WHERE key = ?1", [key], |r| {
        r.get(0)
    })
    .ok()
}

pub fn db_notice() -> Option<Health> {
    NOTICE.lock().unwrap_or_else(|p| p.into_inner()).take()
}

/// Ponowne otwarcie bazy, którą przy starcie trzymał inny program; None znaczy, że wszystko działa.
pub fn db_retry() -> Option<Health> {
    if DB.get().is_some() {
        return None;
    }
    let path = PATH.get()?;
    let (c, notice) = open_or_repair(path);
    if let Some(c) = c {
        install(c, path);
    }
    notice
}

/// Przy dużej historii indeks i sprzątanie trwają ponad sekundę, więc idą w tle, a nie przed pokazaniem okna.
pub fn upgrade(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE INDEX IF NOT EXISTS plays_track ON plays(artist_key, title_key, at);
         DROP INDEX IF EXISTS plays_artist;",
    )?;
    crate::spotify_catalog::drop_old(c)?;
    if c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? < 1 {
        drop_import_dupes(c)?;
        c.execute_batch("PRAGMA user_version=1")?;
    }
    Ok(())
}

/// Odtworzenia z importu (Takeout, dawniej Last.fm), które Zenith zapisał też sam; stara kopia zapasowa bywa ich pełna.
pub fn drop_import_dupes(c: &Connection) -> rusqlite::Result<usize> {
    c.execute(
        "DELETE FROM plays WHERE source<>'zenith' AND EXISTS (SELECT 1 FROM plays z
           WHERE z.source='zenith' AND z.artist_key=plays.artist_key AND z.title_key=plays.title_key
             AND z.at BETWEEN plays.at-600000 AND plays.at+600000)",
        [],
    )
}

fn open(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    // WAL: zapis odtworzenia nie blokuje odczytu statystyk z drugiego wątku
    let _ = c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;");
    small_cache(&c);
    keep_old(&c, path);
    c.execute_batch(SCHEMA)?;
    // bazy sprzed 4.11: klucz wykonawcy ma tylko małe litery, a lista pokazuje jego nazwę
    let _ = c.execute_batch("ALTER TABLE ratings ADD COLUMN artist TEXT");
    let _ = c.execute_batch("ALTER TABLE feel ADD COLUMN year INTEGER");
    crate::library::migrate(&c);
    crate::local_files::migrate(&c);
    crate::media_server::migrate(&c);
    Ok(c)
}

fn open_read(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    small_cache(&c);
    Ok(c)
}

/// Domyślnie każde połączenie trzyma do 2 MB stron, które system i tak ma w swojej pamięci plików.
fn small_cache(c: &Connection) {
    let _ = c.execute_batch("PRAGMA cache_size=-512");
}

pub fn with<R>(f: impl FnOnce(&Connection) -> rusqlite::Result<R>) -> Result<R, String> {
    let m = DB.get().ok_or("database unavailable")?;
    let c = m.lock().unwrap_or_else(|p| p.into_inner());
    let before = c.total_changes();
    let out = f(&c);
    let wrote = c.total_changes() != before;
    drop(c);
    if wrote {
        crate::prefs::changed();
    }
    out.map_err(|e| {
        static SAID: AtomicBool = AtomicBool::new(false);
        if refused(&e) && !SAID.swap(true, Ordering::Relaxed) {
            *NOTICE.lock().unwrap_or_else(|p| p.into_inner()) = Some(Health::NotSaved);
            crate::host::emit(CHANGED, ());
        }
        e.to_string()
    })
}

/// Plik tylko do odczytu albo pełny dysk: przepadłby każdy następny zapis, nie tylko ten.
fn refused(e: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DiskFull, ReadOnly};
    matches!(e.sqlite_error_code(), Some(DiskFull | ReadOnly))
}

/// Statystyki i kopia czytają osobnym połączeniem, więc zapis odtworzenia i start utworu na nie nie czekają.
pub fn with_read<R>(f: impl FnOnce(&Connection) -> rusqlite::Result<R>) -> Result<R, String> {
    let Some(m) = READ.get() else { return with(f) };
    let c = m.lock().unwrap_or_else(|p| p.into_inner());
    f(&c).map_err(|e| e.to_string())
}

/// Schowany program oddaje strony trzymane przez połączenia; następny odczyt weźmie je z pamięci plików systemu.
pub fn shrink() {
    for m in [&DB, &READ, &SPARE].into_iter().filter_map(OnceLock::get) {
        let _ = m
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .execute_batch("PRAGMA shrink_memory");
    }
}

/// Ustawienia czyta wątek okna, więc bierze to z połączeń, którego nikt teraz nie używa.
pub fn with_idle<R>(f: impl FnOnce(&Connection) -> rusqlite::Result<R>) -> Result<R, String> {
    let m = DB.get().ok_or("database unavailable")?;
    f(&idle(m, [READ.get(), SPARE.get()])).map_err(|e| e.to_string())
}

/// Pierwsze wolne, a gdy zajęte są wszystkie, ostatnie, bo to biorą tylko krótkie odczyty.
fn idle<'a, T>(first: &'a Mutex<T>, others: [Option<&'a Mutex<T>>; 2]) -> MutexGuard<'a, T> {
    let mut last = first;
    for m in [Some(first)].into_iter().chain(others).flatten() {
        if let Ok(free) = m.try_lock() {
            return free;
        }
        last = m;
    }
    last.lock().unwrap_or_else(|p| p.into_inner())
}

/// Tempo i gatunek z poprzednich analiz; `analyzed` bez `bpm` to utwór bez wyraźnego pulsu.
/// `genre` "" i `year` 0 to brak w Deezerze.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Feel {
    pub analyzed: bool,
    pub bpm: Option<f64>,
    pub beat: Option<f64>,
    pub genre: Option<String>,
    pub year: Option<u32>,
}

pub fn feel_get(c: &Connection, id: &str) -> rusqlite::Result<Feel> {
    let r = c.query_row(
        "SELECT analyzed, bpm, beat, genre, year FROM feel WHERE video_id=?1",
        params![id],
        |r| {
            Ok(Feel {
                analyzed: r.get::<_, i64>(0)? != 0,
                bpm: r.get(1)?,
                beat: r.get(2)?,
                genre: r.get(3)?,
                year: r.get(4)?,
            })
        },
    );
    match r {
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(Feel::default()),
        r => r,
    }
}

pub fn feel_put_tempo(
    c: &Connection,
    id: &str,
    bpm: Option<f64>,
    beat: Option<f64>,
) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO feel(video_id, analyzed, bpm, beat, at) VALUES(?1, 1, ?2, ?3, ?4)
         ON CONFLICT(video_id) DO UPDATE SET analyzed=1, bpm=?2, beat=?3, at=?4",
        params![id, bpm, beat, now_ms()],
    )
    .map(|_| ())
}

pub fn feel_put_genre(c: &Connection, id: &str, genre: &str, year: u32) -> rusqlite::Result<()> {
    c.execute(
        "INSERT INTO feel(video_id, genre, at, year) VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(video_id) DO UPDATE SET genre=?2, at=?3, year=?4",
        params![id, genre, now_ms(), year],
    )
    .map(|_| ())
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

const VARIANT_WORDS: [&str; 24] = [
    "remix",
    "rmx",
    "sped up",
    "speed up",
    "slowed",
    "reverb",
    "nightcore",
    "8d",
    "bass boosted",
    "cover",
    "karaoke",
    "instrumental",
    "acapella",
    "a cappella",
    "live",
    "mashup",
    "bootleg",
    "flip",
    "tiktok",
    "phonk",
    "lofi",
    "lo-fi",
    "extended",
    "edit",
];

fn has_word(hay: &str, word: &str) -> bool {
    hay.match_indices(word).any(|(i, _)| {
        let before = hay[..i].chars().next_back();
        let after = hay[i + word.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

/// Remiks, przyspieszona wersja, cover albo wersja koncertowa tego samego utworu.
pub fn is_variant(title: &str) -> bool {
    let t = title.to_lowercase();
    VARIANT_WORDS.iter().any(|w| has_word(&t, w))
}

/// Tytuł bez dopisków w nawiasach, „feat.” i wersji: wszystkie remiksy jednej piosenki dają ten sam klucz.
pub fn title_key(title: &str) -> String {
    let t = title.to_lowercase();
    let mut out = String::with_capacity(t.len());
    let mut depth = 0u32;
    for ch in t.chars() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    let mut base = out.as_str();
    for cut in [" feat", " ft.", " ft ", " prod."] {
        if let Some(i) = base.find(cut) {
            base = &base[..i];
        }
    }
    // „Tytuł - Sped Up” albo „Tytuł - Remix”: część po myślniku liczy się tylko, gdy to nie wersja
    let base = match base.rsplit_once(" - ") {
        Some((head, tail)) if is_variant(tail) => head,
        _ => base,
    };
    base.chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Pierwszy wykonawca, małymi literami: „A, B & C” i „A feat. B” liczą się jako A.
pub fn artist_key(artist: &str) -> String {
    let a = artist.to_lowercase();
    let mut end = a.len();
    for sep in [",", " & ", " x ", " feat", " ft.", " • ", " and ", " i "] {
        if let Some(i) = a.find(sep) {
            end = end.min(i);
        }
    }
    a[..end].trim().to_string()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayIn {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration: Option<f64>,
    pub listened: f64,
    pub at: Option<i64>,
}

/// Ucięte przed 30 s (a w krótkim utworze przed połową) znaczy, że ktoś go przewinął.
pub fn was_skipped(listened: f64, duration: Option<f64>) -> bool {
    let d = duration.unwrap_or(0.0);
    d > 40.0 && listened < 30.0_f64.min(d / 2.0)
}

pub fn log_play(p: &PlayIn) -> Result<(), String> {
    if p.title.trim().is_empty() || p.listened.is_nan() || p.listened < 5.0 {
        return Ok(());
    }
    let at = p.at.unwrap_or_else(now_ms);
    // wiersz z wyszukiwarki ma w podpisie też album, a historia i podsumowanie liczą po wykonawcy
    let artist = crate::scrobble_clean::credited_artist(&p.artist);
    with(|c| {
        c.execute(
            "INSERT INTO plays(video_id,title,artist,album,duration,listened,at,skipped,artist_key,title_key)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                p.video_id,
                p.title,
                artist,
                p.album,
                p.duration,
                p.listened,
                at,
                was_skipped(p.listened, p.duration) as i32,
                artist_key(&p.artist),
                title_key(&p.title)
            ],
        )
    })
    .map(|_| {
        PLAYED.fetch_add(1, Ordering::Relaxed);
    })
    .inspect_err(|e| crate::diag::warn(format!("[db] play not saved: {e}")))
}

static PLAYED: AtomicI64 = AtomicI64::new(0);

/// Rośnie z każdym zapisanym odsłuchem.
pub(crate) fn played() -> i64 {
    PLAYED.load(Ordering::Relaxed)
}

/// Id utworów, które grały w ostatniej dobie.
pub fn played_today() -> HashSet<String> {
    with(|c| {
        let mut q = c.prepare_cached("SELECT DISTINCT video_id FROM plays WHERE at > ?1")?;
        let rows = q.query_map([now_ms() - 24 * 3600 * 1000], |r| r.get(0))?;
        rows.collect()
    })
    .unwrap_or_default()
}

/// Odtworzenie, z którego da się odgadnąć album albo wykonawcę.
#[derive(Debug, PartialEq)]
pub struct RecentPlay {
    pub id: String,
    pub artist: String,
    pub album: String,
}

fn sources_in(c: &Connection, before: i64, n: usize) -> rusqlite::Result<Vec<RecentPlay>> {
    // 500 ostatnich wystarcza na rząd kafelków, a cała historia potrafi mieć setki tysięcy wierszy
    let mut q = c.prepare_cached(
        "SELECT video_id, artist, COALESCE(album, ''), MAX(at) FROM
           (SELECT * FROM plays WHERE skipped = 0 AND video_id <> '' AND at < ?1 ORDER BY at DESC LIMIT 500)
         GROUP BY artist_key, COALESCE(album, '') ORDER BY MAX(at) DESC LIMIT ?2",
    )?;
    let rows = q.query_map(params![before, n as i64], |r| {
        Ok(RecentPlay {
            id: r.get(0)?,
            artist: r.get(1)?,
            album: r.get(2)?,
        })
    })?;
    rows.collect()
}

/// Ostatnie albumy i wykonawcy z odtworzeń sprzed `before`, od najnowszych.
pub fn recent_plays(before: i64, n: usize) -> Vec<RecentPlay> {
    with_read(|c| sources_in(c, before, n)).unwrap_or_default()
}

/// Kasuje całą historię słuchania, także przywiezioną z Last.fm; oceny i ulubione zostają.
pub fn db_clear_plays() -> Result<usize, String> {
    if let Some(p) = PATH.get() {
        let _ = std::fs::remove_file(sibling(p, OLD));
    }
    with(|c| c.execute("DELETE FROM plays", []))
}

/// Ocena utworu: 1 lubię, -1 nie lubię, 0 zdejmuje ocenę.
pub fn db_rate(video_id: String, rating: i32, title: String, artist: String) -> Result<(), String> {
    let was = rate(&video_id, rating, &title, &artist)?;
    if (was > 0) != (rating > 0) {
        let t = crate::scrobble_clean::Listen {
            artist,
            track: title,
            video_id: Some(video_id),
            ..Default::default()
        };
        crate::rt::spawn(async move {
            if let Err(e) = crate::lastfm::love(&t, rating > 0).await {
                crate::diag::warn(format!("[zenith] last.fm love: {e}"));
            }
        });
    }
    Ok(())
}

/// Oddaje poprzednią ocenę.
fn rate(video_id: &str, rating: i32, title: &str, artist: &str) -> Result<i32, String> {
    with(|c| {
        let was = c
            .query_row(
                "SELECT rating FROM ratings WHERE video_id=?1",
                params![video_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        if rating <= 0 {
            c.execute("DELETE FROM liked WHERE video_id=?1", params![video_id])?;
        }
        if rating == 0 {
            c.execute("DELETE FROM ratings WHERE video_id=?1", params![video_id])
        } else {
            c.execute(
                "INSERT INTO ratings(video_id,rating,title,artist_key,artist,at) VALUES(?1,?2,?3,?4,?5,?6)
                 ON CONFLICT(video_id) DO UPDATE SET rating=excluded.rating, artist=excluded.artist, at=excluded.at",
                params![
                    video_id,
                    rating.signum(),
                    title,
                    artist_key(artist),
                    artist,
                    now_ms()
                ],
            )
        }?;
        Ok(was)
    })
}

/// Utwory z kciukiem w dół dla wtyczki, która pomija je w każdej kolejce.
pub fn db_disliked() -> Result<Vec<String>, String> {
    with(|c| {
        let mut q = c.prepare("SELECT video_id FROM ratings WHERE rating < 0")?;
        let ids = q.query_map([], |r| r.get(0))?.flatten().collect();
        Ok(ids)
    })
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Cand {
    pub id: String,
    pub title: String,
    pub artist: String,
}

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct OwnPlays {
    pub plays: i64,
    pub last: Option<i64>,
}

/// Własne odtworzenia utworów w podanej kolejności; jak w inteligentnych playlistach liczy każde wydanie piosenki.
fn own_plays_in(c: &Connection, songs: &[Cand]) -> rusqlite::Result<Vec<OwnPlays>> {
    let mut q = c.prepare(OWN_PLAYS)?;
    songs
        .iter()
        .map(|s| {
            q.query_row(
                params![s.id, artist_key(&s.artist), title_key(&s.title)],
                |r| {
                    Ok(OwnPlays {
                        plays: r.get(0)?,
                        last: r.get(1)?,
                    })
                },
            )
        })
        .collect()
}

const OWN_PLAYS: &str = "SELECT COUNT(*), MAX(at) FROM plays
     WHERE skipped=0 AND (video_id=?1 OR (artist_key=?2 AND title_key=?3 AND title_key<>''))";

pub fn db_own_plays(songs: Vec<Cand>) -> Result<Vec<OwnPlays>, String> {
    with_read(|c| own_plays_in(c, &songs))
}

fn artist_plays_in(c: &Connection, artist: &str) -> rusqlite::Result<(i64, Option<i64>)> {
    c.query_row(
        "SELECT COUNT(*), MIN(at) FROM plays WHERE artist_key=?1 AND skipped=0",
        [artist_key(artist)],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
}

/// Ile razy grał wykonawca i kiedy pierwszy raz (ms).
pub fn db_artist_plays(artist: &str) -> Result<(i64, Option<i64>), String> {
    with_read(|c| artist_plays_in(c, artist))
}

/// Utwór z własnej historii w kształcie `Track` z okna; okładkę okno bierze z id.
#[derive(serde::Serialize)]
pub struct Recent {
    pub id: String,
    pub r#type: &'static str,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub cover: &'static str,
    /// Ostatnie odtworzenie (ms); brak poza historią.
    #[serde(rename = "heardAt", skip_serializing_if = "Option::is_none")]
    pub heard_at: Option<i64>,
}

const RECENT_MAX: u32 = 200;

fn recent_in(c: &Connection) -> rusqlite::Result<Vec<Recent>> {
    c.prepare_cached(
        "SELECT video_id, title, artist, album, MAX(at) FROM plays
         WHERE video_id<>'' AND skipped=0 GROUP BY video_id ORDER BY MAX(at) DESC LIMIT ?1",
    )?
    .query_map([RECENT_MAX], |r| {
        Ok(Recent {
            id: r.get(0)?,
            r#type: "track",
            title: r.get(1)?,
            artist: r.get(2)?,
            album: r.get(3)?,
            cover: "",
            heard_at: r.get(4)?,
        })
    })?
    .collect()
}

/// Ostatnio słuchane z tego komputera, każdy utwór raz, od najnowszego.
pub fn db_recent() -> Result<Vec<Recent>, String> {
    with_read(recent_in)
}

/// Co wiemy o guście: świeżo grane, pomijane, oceny i ulubieni wykonawcy.
#[derive(Default)]
pub struct Taste {
    pub recent_ids: HashSet<String>,
    pub recent_titles: HashSet<String>,
    pub skipped_ids: HashSet<String>,
    pub disliked_ids: HashSet<String>,
    pub artist_score: HashMap<String, f64>,
}

const DAY_MS: i64 = 86_400_000;

fn load_taste(now: i64) -> Taste {
    with(|c| taste_in(c, now)).unwrap_or_default()
}

fn taste_in(c: &Connection, now: i64) -> rusqlite::Result<Taste> {
    let mut t = Taste::default();
    {
        let mut q = c.prepare(
            "SELECT video_id, title_key, artist_key, skipped, at FROM plays WHERE at > ?1",
        )?;
        let rows = q.query_map(params![now - 90 * DAY_MS], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i32>(3)? != 0,
                r.get::<_, i64>(4)?,
            ))
        })?;
        for (id, tk, ak, skipped, at) in rows.flatten() {
            if skipped {
                t.skipped_ids.insert(id);
                *t.artist_score.entry(ak).or_default() -= 0.35;
                continue;
            }
            if now - at < 2 * DAY_MS {
                t.recent_ids.insert(id);
                t.recent_titles.insert(tk);
            }
            *t.artist_score.entry(ak).or_default() += 0.25;
        }
        let mut q = c.prepare("SELECT video_id, rating, artist_key FROM ratings")?;
        let rows = q.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i32>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for (id, rating, ak) in rows.flatten() {
            if rating < 0 {
                t.disliked_ids.insert(id);
                *t.artist_score.entry(ak).or_default() -= 2.0;
            } else {
                *t.artist_score.entry(ak).or_default() += 0.6;
            }
        }
    }
    // wykonawca słuchany setki razy nie może zagłuszyć reszty radia
    for v in t.artist_score.values_mut() {
        *v = v.clamp(-4.0, 3.0);
    }
    Ok(t)
}

#[derive(serde::Serialize, Debug, Default, PartialEq)]
pub struct TasteProfile {
    plays: i64,
    seeds: Vec<String>,
    artists: Vec<String>,
}

/// Zalążki rekomendacji: najczęściej grane utwory (po jednym na wykonawcę) i ulubieni wykonawcy z 90 dni.
fn profile_in(c: &Connection, now: i64) -> rusqlite::Result<TasteProfile> {
    let taste = taste_in(c, now)?;
    let since = now - 90 * DAY_MS;
    let plays = c.query_row(
        "SELECT COUNT(*) FROM plays WHERE at > ?1 AND skipped = 0",
        [since],
        |r| r.get(0),
    )?;
    // odsłuchanie sprzed miesiąca waży połowę dzisiejszego, więc zalążki idą za obecnym gustem
    let mut q = c.prepare(
        "SELECT video_id, artist_key, SUM(1.0 / (1.0 + (?2 - at) / (30.0 * 86400000.0))) AS w
         FROM plays WHERE at > ?1 AND skipped = 0 AND length(video_id) = 11
         GROUP BY video_id ORDER BY w DESC LIMIT 300",
    )?;
    let rows = q.query_map(params![since, now], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut seen = HashSet::new();
    let mut seeds = Vec::new();
    for (id, ak) in rows.flatten() {
        if seeds.len() >= 5
            || crate::local_files::is_local_id(&id)
            || taste.disliked_ids.contains(&id)
            || taste.artist_score.get(&ak).is_some_and(|s| *s < 0.0)
            || !seen.insert(ak)
        {
            continue;
        }
        seeds.push(id);
    }
    let mut liked: Vec<(&String, &f64)> = taste
        .artist_score
        .iter()
        .filter(|(k, s)| **s > 0.0 && !k.is_empty())
        .collect();
    liked.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let mut artists = Vec::new();
    for (ak, _) in liked.into_iter().take(6) {
        let name: Option<String> = c
            .query_row(
                "SELECT artist FROM plays WHERE artist_key = ?1 ORDER BY at DESC LIMIT 1",
                [ak],
                |r| r.get(0),
            )
            .ok();
        if let Some(n) = name.filter(|n| !n.trim().is_empty()) {
            artists.push(crate::scrobble_clean::credited_artist(&n).to_string());
        }
    }
    Ok(TasteProfile {
        plays,
        seeds,
        artists,
    })
}

pub fn taste_profile() -> TasteProfile {
    // przy starcie liczy się obok miksów, a jeden z tych odczytów musi zostawić połączenie wątkowi okna
    with_read(|c| profile_in(c, now_ms())).unwrap_or_default()
}

// id utworów i pary (wykonawca, tytuł), bo ta sama piosenka bywa pod kilkoma id
type Heard = (Vec<String>, HashSet<(String, String)>);

/// Utwory i wersje grane w ostatnich 90 dniach, żeby rekomendacje pokazywały tylko nowe rzeczy.
fn heard_in(c: &Connection, now: i64) -> rusqlite::Result<Heard> {
    let mut q = c.prepare("SELECT video_id, artist_key, title_key FROM plays WHERE at > ?1")?;
    let rows = q.query_map([now - 90 * DAY_MS], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut ids = Vec::new();
    let mut songs = HashSet::new();
    for (id, ak, tk) in rows.flatten() {
        ids.push(id);
        songs.insert((ak, tk));
    }
    Ok((ids, songs))
}

pub fn taste_discover(
    candidates: Vec<Cand>,
    blocked_artists: Vec<String>,
    limit: usize,
) -> Vec<String> {
    let now = now_ms();
    let Ok((taste, (heard, songs))) = with_read(|c| Ok((taste_in(c, now)?, heard_in(c, now)?)))
    else {
        return Vec::new();
    };
    let fresh: Vec<Cand> = candidates
        .into_iter()
        .filter(|c| !songs.contains(&(artist_key(&c.artist), title_key(&c.title))))
        .collect();
    let none = Cand {
        id: String::new(),
        title: String::new(),
        artist: String::new(),
    };
    rank(
        &none,
        &fresh,
        &heard,
        &blocked_artists,
        &taste,
        limit.clamp(1, 50),
    )
}

/// Dobiera do kolejki utwory z radia: bez wersji tego samego utworu, bez świeżo granych i pomijanych,
/// z ulubionymi wykonawcami wyżej i najwyżej dwoma utworami jednego wykonawcy w paczce.
pub fn rank(
    seed: &Cand,
    candidates: &[Cand],
    exclude: &[String],
    blocked_artists: &[String],
    taste: &Taste,
    limit: usize,
) -> Vec<String> {
    let seed_title = title_key(&seed.title);
    let seed_variant = is_variant(&seed.title);
    let excluded: HashSet<&str> = exclude.iter().map(String::as_str).collect();
    let blocked: Vec<String> = blocked_artists.iter().map(|b| b.to_lowercase()).collect();
    let n = candidates.len().max(1) as f64;
    let mut seen_titles: HashSet<String> = HashSet::new();
    seen_titles.insert(seed_title.clone());
    let mut scored: Vec<(f64, &Cand, String)> = Vec::new();
    for (i, c) in candidates.iter().enumerate() {
        let tk = title_key(&c.title);
        let ak = artist_key(&c.artist);
        let lower_artist = c.artist.to_lowercase();
        if c.id == seed.id
            || excluded.contains(c.id.as_str())
            || taste.disliked_ids.contains(&c.id)
            || taste.skipped_ids.contains(&c.id)
            || blocked
                .iter()
                .any(|b| !b.is_empty() && has_word(&lower_artist, b))
            || tk.is_empty()
            || !seen_titles.insert(tk.clone())
        {
            continue;
        }
        // kolejność radia YouTube Music to wciąż najlepsza wskazówka podobieństwa (gatunek, tempo, nastrój)
        let mut score = 1.5 * (1.0 - i as f64 / n);
        if taste.recent_ids.contains(&c.id) || taste.recent_titles.contains(&tk) {
            score -= 3.0;
        }
        if is_variant(&c.title) && !seed_variant {
            score -= 1.5;
        }
        score += taste.artist_score.get(&ak).copied().unwrap_or(0.0) * 0.5;
        scored.push((score, c, ak));
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));

    let seed_artist = artist_key(&seed.artist);
    let mut per_artist: HashMap<String, usize> = HashMap::new();
    per_artist.insert(seed_artist.clone(), 0);
    let mut out: Vec<String> = Vec::new();
    let mut last = seed_artist;
    let mut pool = scored;
    while out.len() < limit && !pool.is_empty() {
        // najlepszy, który nie powtarza poprzedniego wykonawcy i nie przekracza dwóch na paczkę
        let pick = pool
            .iter()
            .position(|(_, _, ak)| *ak != last && per_artist.get(ak).copied().unwrap_or(0) < 2)
            .or_else(|| {
                // same powtórki: lepiej zagrać drugi raz tego samego wykonawcę niż urwać radio
                (out.len() < limit / 2).then_some(0)
            });
        let Some(i) = pick else { break };
        let (_, c, ak) = pool.remove(i);
        *per_artist.entry(ak.clone()).or_default() += 1;
        last = ak;
        out.push(c.id.clone());
    }
    out
}

pub fn smart_queue(
    seed: Cand,
    candidates: Vec<Cand>,
    exclude: Vec<String>,
    blocked_artists: Vec<String>,
    limit: usize,
) -> Vec<String> {
    let taste = load_taste(now_ms());
    rank(
        &seed,
        &candidates,
        &exclude,
        &blocked_artists,
        &taste,
        limit.clamp(1, 50),
    )
}

/// Parametry zostają puste: planer bez ANALYZE wybiera indeks z samego kształtu zapytania.
#[cfg(test)]
pub fn query_plan(c: &Connection, sql: &str) -> String {
    let mut q = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let n = q.parameter_count();
    let rows = q
        .query_map(
            rusqlite::params_from_iter(std::iter::repeat_n(rusqlite::types::Null, n)),
            |r| r.get::<_, String>(3),
        )
        .unwrap();
    rows.flatten().collect::<Vec<_>>().join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        upgrade(&c).unwrap();
        c
    }

    #[test]
    fn a_busy_connection_is_passed_over() {
        let [a, b, c] = ['a', 'b', 'c'].map(Mutex::new);
        let pick = || *idle(&a, [Some(&b), Some(&c)]);
        assert_eq!(pick(), 'a');
        let _busy = a.lock().unwrap();
        assert_eq!(pick(), 'b');
        let _both = b.lock().unwrap();
        assert_eq!(pick(), 'c');
    }

    #[test]
    fn a_full_disk_or_a_read_only_file_is_worth_a_word() {
        let c = mem();
        c.execute_batch("CREATE TABLE t(a TEXT); PRAGMA max_page_count=1;")
            .unwrap();
        let full = c.execute("INSERT INTO t VALUES(zeroblob(9000000))", []);
        assert!(refused(&full.unwrap_err()));
        c.execute_batch("PRAGMA query_only=1").unwrap();
        assert!(refused(&c.execute("DELETE FROM t", []).unwrap_err()));
        assert!(!refused(&c.execute("DELETE FROM nope", []).unwrap_err()));
    }

    #[test]
    fn own_plays_count_every_release_of_a_song_but_not_skips() {
        let c = mem();
        play(&c, "a", "Song", "Band", 10, false);
        play(&c, "b", "Song (Live)", "Band & Friend", 30, false);
        // z importu nie ma id, a pominięty utwór nie był słuchany
        play(&c, "", "Song", "Band", 20, false);
        play(&c, "a", "Song", "Band", 40, true);
        play(&c, "c", "???", "Band", 50, false);
        let cand = |id: &str, title: &str| Cand {
            id: id.into(),
            title: title.into(),
            artist: "Band".into(),
        };
        let got = own_plays_in(&c, &[cand("a", "Song"), cand("z", "Other"), cand("c", "!")]);
        let own = |plays, last| OwnPlays { plays, last };
        assert_eq!(
            got.unwrap(),
            [own(3, Some(30)), own(0, None), own(1, Some(50))]
        );
        let plan: Vec<String> = c
            .prepare(&format!("EXPLAIN QUERY PLAN {OWN_PLAYS}"))
            .unwrap()
            .query_map(params!["a", "b", "c"], |r| r.get(3))
            .unwrap()
            .flatten()
            .collect();
        assert!(!plan.iter().any(|p| p.starts_with("SCAN")), "{plan:?}");
    }

    #[test]
    fn feel_keeps_tempo_and_genre_apart() {
        let c = mem();
        assert_eq!(feel_get(&c, "x").unwrap(), Feel::default());
        feel_put_genre(&c, "x", "Pop", 1999).unwrap();
        feel_put_tempo(&c, "x", Some(128.0), Some(0.3)).unwrap();
        let f = feel_get(&c, "x").unwrap();
        assert_eq!(
            (f.analyzed, f.bpm, f.genre.as_deref()),
            (true, Some(128.0), Some("Pop"))
        );
        // utwór bez pulsu zostaje zapamiętany, żeby nie analizować go co raz
        feel_put_tempo(&c, "y", None, None).unwrap();
        assert!(feel_get(&c, "y").unwrap().analyzed);
    }

    fn play(c: &Connection, id: &str, title: &str, artist: &str, at: i64, skipped: bool) {
        c.execute(
            "INSERT INTO plays(video_id,title,artist,at,skipped,artist_key,title_key) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![id, title, artist, at, skipped, artist_key(artist), title_key(title)],
        )
        .unwrap();
    }

    #[test]
    fn an_artist_counts_heard_plays_from_the_first_one() {
        let c = mem();
        play(&c, "a", "One", "Band", 30, false);
        play(&c, "b", "Two", "band, Guest", 20, false);
        play(&c, "c", "Three", "Band", 10, true);
        play(&c, "d", "Four", "Other", 5, false);
        assert_eq!(artist_plays_in(&c, "Band").unwrap(), (2, Some(20)));
        assert_eq!(artist_plays_in(&c, "Nobody").unwrap(), (0, None));
    }

    #[test]
    fn recent_plays_give_one_row_per_album_or_artist_from_the_newest() {
        let c = mem();
        play(&c, "a", "One", "Band", 10, false);
        play(&c, "b", "Two", "Band", 20, false);
        play(&c, "c", "Three", "Other", 30, false);
        play(&c, "d", "Skipped", "Third", 40, true);
        play(&c, "e", "Late", "Fourth", 50, false);
        c.execute("UPDATE plays SET album = 'LP' WHERE video_id = 'a'", [])
            .unwrap();
        let got = sources_in(&c, 50, 8).unwrap();
        let ids: Vec<&str> = got.iter().map(|p| p.id.as_str()).collect();
        assert_eq!((ids, got[2].album.as_str()), (vec!["c", "b", "a"], "LP"));
    }

    #[test]
    fn profile_seeds_one_track_per_artist_and_skips_what_was_skipped() {
        let c = mem();
        let now = 200 * DAY_MS;
        for d in 0..5 {
            play(&c, "aaaaaaaaaaA", "Song A", "Band", now - d * DAY_MS, false);
        }
        play(&c, "bbbbbbbbbbA", "Song B", "Band", now - DAY_MS, false);
        play(&c, "cccccccccc0", "Song C", "Other", now - DAY_MS, false);
        play(&c, "ddddddddddA", "Song D", "Skipper", now - DAY_MS, true);
        play(&c, "eeeeeeeeeeA", "Old", "Gone", now - 120 * DAY_MS, false);
        play(&c, "ffffffffffL", "Disk", "Local", now - DAY_MS, false);
        let p = profile_in(&c, now).unwrap();
        assert_eq!(p.plays, 8);
        assert_eq!(p.seeds, vec!["aaaaaaaaaaA", "cccccccccc0"]);
        assert_eq!(p.artists[0], "Band");
        assert!(!p.artists.iter().any(|a| a == "Skipper" || a == "Gone"));
    }

    #[test]
    fn history_lists_every_song_once_with_the_latest_play_first() {
        let c = mem();
        play(&c, "aaaaaaaaaaA", "Song A", "Band", 10, false);
        play(&c, "bbbbbbbbbbA", "Song B", "Band", 20, false);
        play(&c, "aaaaaaaaaaA", "Song A", "Band", 30, false);
        play(&c, "ddddddddddA", "Skipped", "Band", 40, true);
        play(&c, "", "From Last.fm", "Band", 50, false);
        let ids: Vec<_> = recent_in(&c).unwrap().into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["aaaaaaaaaaA", "bbbbbbbbbbA"]);
    }

    #[test]
    fn discovery_leaves_out_songs_heard_under_another_id() {
        let c = mem();
        let now = 200 * DAY_MS;
        play(&c, "aaaaaaaaaaA", "Song A", "Band", now - DAY_MS, false);
        let (heard, songs) = heard_in(&c, now).unwrap();
        assert_eq!(heard, vec!["aaaaaaaaaaA"]);
        assert!(songs.contains(&(artist_key("Band"), title_key("Song A (Official Video)"))));
    }

    /// Kolumny i indeksy całej bazy; nowa kolumna w tabeli, która już jest, wymaga `ALTER TABLE`.
    fn shape(c: &Connection) -> Vec<String> {
        let mut q = c
            .prepare(
                "SELECT m.name || '.' || t.name || ' ' || t.type || t.\"notnull\" || t.pk || coalesce(t.dflt_value, '')
                 FROM sqlite_master m, pragma_table_info(m.name) t WHERE m.type='table'
                 UNION ALL SELECT 'index ' || name FROM sqlite_master WHERE type='index' ORDER BY 1",
            )
            .unwrap();
        let rows = q.query_map([], |r| r.get(0)).unwrap();
        rows.map(Result::unwrap).collect()
    }

    #[test]
    fn a_database_from_4_8_gets_every_new_column_and_keeps_its_rows() {
        let dir = std::env::temp_dir().join(format!("zenith-db48-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let start = |name: &str| {
            let c = open(&dir.join(name)).unwrap();
            upgrade(&c).unwrap();
            c
        };
        Connection::open(dir.join("old.db"))
            .unwrap()
            .execute_batch(FROM_4_8)
            .unwrap();
        let (old, new) = (start("old.db"), start("new.db"));
        assert_eq!(shape(&old), shape(&new));
        assert!(shape(&new)
            .iter()
            .any(|c| c.starts_with("lib_collections.rule")));
        for (table, rows) in [
            ("plays", 3),
            ("ratings", 2),
            ("lib_tracks", 1),
            ("lib_tags", 1),
            ("lib_collections", 1),
            ("lib_collection_items", 1),
            ("local_files", 1),
        ] {
            let n: i64 = old
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, rows, "{table}");
        }
        drop((old, new));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_comes_back_from_the_daily_copy() {
        let dir = std::env::temp_dir().join(format!("zenith-repair-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("zenith.db");
        let plays = |c: &Connection| -> i64 {
            c.query_row("SELECT COUNT(*) FROM plays", [], |x| x.get(0))
                .unwrap()
        };
        let damage = |p: &Path| {
            remove_db(p);
            std::fs::write(p, vec![b'x'; 4096]).unwrap();
        };
        {
            let c = open(&p).unwrap();
            c.execute(
                "INSERT INTO plays(title,artist,at,artist_key,title_key) VALUES('t','a',1,'a','t')",
                [],
            )
            .unwrap();
        }
        keep_copy(&p);
        let made = std::fs::metadata(sibling(&p, ".bak"))
            .unwrap()
            .modified()
            .unwrap();
        keep_copy(&p);
        let again = std::fs::metadata(sibling(&p, ".bak"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(made, again, "one copy a day");

        damage(&p);
        let (c, notice) = open_or_repair(&p);
        assert_eq!(notice, Some(Health::Restored));
        assert_eq!(plays(&c.unwrap()), 1);
        assert_eq!(std::fs::read(sibling(&p, ".corrupt")).unwrap().len(), 4096);

        // plik wyzerowany przez zanik prądu to dla SQLite dobra, pusta baza
        remove_db(&p);
        std::fs::write(&p, b"").unwrap();
        let (c, notice) = open_or_repair(&p);
        assert_eq!(notice, Some(Health::Restored));
        assert_eq!(plays(&c.unwrap()), 1);

        damage(&p);
        std::fs::remove_file(sibling(&p, ".bak")).unwrap();
        let (c, notice) = open_or_repair(&p);
        assert_eq!(notice, Some(Health::Fresh));
        assert_eq!(plays(&c.unwrap()), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_4x_database_is_copied_once_before_the_first_change() {
        let dir = std::env::temp_dir().join(format!("zenith-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("zenith.db");
        Connection::open(&p)
            .unwrap()
            .execute_batch("CREATE TABLE plays(id INTEGER PRIMARY KEY, video_id TEXT, title TEXT, artist TEXT, at INTEGER, source TEXT, artist_key TEXT, title_key TEXT)")
            .unwrap();
        let old = sibling(&p, OLD);
        drop(open(&p).unwrap());
        assert!(old.exists());
        std::fs::remove_file(&old).unwrap();
        drop(open(&p).unwrap());
        assert!(!old.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_page_damaged_inside_the_file_is_noticed() {
        let dir = std::env::temp_dir().join(format!("zenith-inside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("zenith.db");
        drop(open(&p).unwrap());
        assert!(!damaged_inside(&p));
        let mut bytes = std::fs::read(&p).unwrap();
        bytes[4096..8192].fill(b'x');
        std::fs::write(&p, bytes).unwrap();
        assert!(damaged_inside(&p));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_file_is_reported_and_left_alone() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("zenith-locked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("zenith.db");
        drop(open(&p).unwrap());
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&p)
            .unwrap();
        let (c, notice) = open_or_repair(&p);
        assert!(c.is_none());
        assert_eq!(notice, Some(Health::Unavailable));
        assert!(!sibling(&p, ".corrupt").exists());
        drop(lock);
        let (c, notice) = open_or_repair(&p);
        assert!(c.is_some() && notice.is_none());
        drop(c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reader_does_not_wait_for_an_open_write() {
        let p = std::env::temp_dir().join(format!("zenith-read-{}.db", std::process::id()));
        {
            let w = open(&p).unwrap();
            let r = open_read(&p).unwrap();
            let kept = |c: &Connection| -> i64 {
                c.query_row("PRAGMA cache_size", [], |x| x.get(0)).unwrap()
            };
            assert_eq!((kept(&w), kept(&r)), (-512, -512));
            let tx = w.unchecked_transaction().unwrap();
            tx.execute(
                "INSERT INTO plays(title,artist,at,artist_key,title_key) VALUES('t','a',1,'a','t')",
                [],
            )
            .unwrap();
            let n = |r: &Connection| -> i64 {
                r.query_row("SELECT COUNT(*) FROM plays", [], |x| x.get(0))
                    .unwrap()
            };
            assert_eq!(n(&r), 0);
            tx.commit().unwrap();
            assert_eq!(n(&r), 1);
            assert!(r.execute("DELETE FROM plays", []).is_err());
        }
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", p.display()));
        }
    }

    #[test]
    fn upgrade_drops_duplicates_from_earlier_imports_once() {
        let c = mem();
        let add = |source: &str, title: &str, at: i64| {
            c.execute(
                "INSERT INTO plays(title,artist,listened,at,source,artist_key,title_key) VALUES(?1,'A',200,?2,?3,'a',?1)",
                params![title, at, source],
            )
            .unwrap();
        };
        add("zenith", "x", 1_000_000);
        add("lastfm", "x", 1_000_000);
        add("lastfm", "x", 9_000_000);
        add("lastfm", "y", 1_000_000);
        c.execute_batch("PRAGMA user_version=0").unwrap();
        upgrade(&c).unwrap();
        let n = |c: &Connection| -> i64 {
            c.query_row(
                "SELECT COUNT(*) FROM plays WHERE source='lastfm'",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(n(&c), 2);
        add("lastfm", "x", 1_000_001);
        upgrade(&c).unwrap();
        assert_eq!(n(&c), 3, "cleanup runs only once");
    }

    fn c(id: &str, title: &str, artist: &str) -> Cand {
        Cand {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
        }
    }

    #[test]
    fn variants_of_one_song_share_a_key() {
        let k = title_key("Pobij Mnie");
        assert_eq!(title_key("Pobij Mnie (Sped Up)"), k);
        assert_eq!(title_key("Pobij mnie - Slowed + Reverb"), k);
        assert_eq!(title_key("POBIJ MNIE [Remix] feat. Ktoś"), k);
        assert_ne!(title_key("Pobij Mnie Jeszcze Raz"), k);
        assert_eq!(title_key("Song - Part 2"), "song part 2");
    }

    #[test]
    fn variant_words_need_whole_words() {
        assert!(is_variant("Pobij mnie (sped up)"));
        assert!(is_variant("Track - Live at Wembley"));
        assert!(!is_variant("Deliver"));
        assert!(!is_variant("Coverage"));
    }

    #[test]
    fn first_artist_is_the_key() {
        assert_eq!(
            artist_key("Michał Szczygieł, Ktoś & Inny"),
            "michał szczygieł"
        );
        assert_eq!(artist_key("Justice feat. Tame Impala"), "justice");
        assert_eq!(artist_key("Bedoes 2115"), "bedoes 2115");
    }

    #[test]
    fn short_listen_is_a_skip_only_for_real_tracks() {
        assert!(was_skipped(12.0, Some(200.0)));
        assert!(!was_skipped(45.0, Some(200.0)));
        assert!(!was_skipped(12.0, Some(30.0)));
        assert!(was_skipped(15.0, Some(50.0)));
    }

    #[test]
    fn radio_full_of_remixes_turns_into_different_songs() {
        let seed = c("s", "Pobij Mnie", "Michał Szczygieł");
        let mut cands = vec![
            c("r1", "Pobij Mnie (Sped Up)", "Michał Szczygieł"),
            c("r2", "Pobij Mnie (Slowed)", "Ktoś"),
            c("r3", "pobij mnie - remix", "DJ X"),
        ];
        for i in 0..12 {
            cands.push(c(
                &format!("o{i}"),
                &format!("Inna {i}"),
                &format!("Artysta {}", i % 4),
            ));
        }
        let out = rank(&seed, &cands, &[], &[], &Taste::default(), 10);
        assert!(out.iter().all(|id| id.starts_with('o')), "{out:?}");
        assert_eq!(out.len(), 8, "two per artist: {out:?}");
        for w in out.windows(2) {
            let a = cands.iter().find(|x| x.id == w[0]).unwrap();
            let b = cands.iter().find(|x| x.id == w[1]).unwrap();
            assert_ne!(artist_key(&a.artist), artist_key(&b.artist));
        }
    }

    #[test]
    fn history_and_dislikes_steer_the_pick() {
        let seed = c("s", "Seed", "A");
        let cands = vec![
            c("x1", "One", "B"),
            c("x2", "Two", "C"),
            c("x3", "Three", "D"),
            c("x4", "Four", "E"),
        ];
        let mut taste = Taste::default();
        taste.disliked_ids.insert("x1".into());
        taste.recent_ids.insert("x2".into());
        taste.artist_score.insert("e".into(), 3.0);
        let out = rank(&seed, &cands, &["x3".into()], &[], &taste, 4);
        assert_eq!(out, vec!["x4".to_string(), "x2".to_string()]);
        let out = rank(&seed, &cands, &[], &["b".into()], &Taste::default(), 4);
        assert!(!out.contains(&"x1".to_string()));
    }

    #[test]
    fn a_setting_already_read_shows_every_later_write() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        let _ = DB.set(Mutex::new(c));
        let known = || crate::prefs::value("zenith_known");
        crate::prefs::put("zenith_known", "1");
        assert_eq!(known().as_deref(), Some("1"));
        // kopia zapasowa pisze prosto do tabeli
        with(|c| c.execute("UPDATE prefs SET value='2' WHERE key='zenith_known'", [])).unwrap();
        assert_eq!(known().as_deref(), Some("2"));
    }

    #[test]
    fn plays_and_ratings_feed_the_taste() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        let _ = DB.set(Mutex::new(c));
        let base = PlayIn {
            video_id: "aaaaaaaaaaa".into(),
            title: "Hit (Sped Up)".into(),
            artist: "Fav, Other".into(),
            album: None,
            duration: Some(200.0),
            listened: 190.0,
            at: None,
        };
        log_play(&base).unwrap();
        log_play(&PlayIn {
            video_id: "bbbbbbbbbbb".into(),
            listened: 8.0,
            ..base
        })
        .unwrap();
        assert_eq!(rate("ccccccccccc", 1, "Bad", "Nope"), Ok(0));
        assert_eq!(rate("ccccccccccc", -1, "Bad", "Nope"), Ok(1));
        assert!(played_today().contains("aaaaaaaaaaa"));
        let t = load_taste(now_ms());
        assert!(t.recent_ids.contains("aaaaaaaaaaa"));
        assert!(t.recent_titles.contains("hit"));
        assert!(t.skipped_ids.contains("bbbbbbbbbbb"));
        assert!(t.disliked_ids.contains("ccccccccccc"));
        assert!(t.artist_score["nope"] < 0.0);
        assert_eq!(db_disliked().unwrap(), vec!["ccccccccccc".to_string()]);
        db_clear_plays().unwrap();
        let t = load_taste(now_ms());
        assert!(t.recent_ids.is_empty() && t.disliked_ids.contains("ccccccccccc"));
    }
}
