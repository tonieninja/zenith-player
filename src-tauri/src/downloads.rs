use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DownloadMeta {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub saved_at: u64,
    #[serde(default)]
    pub file: String,
    /// ALAC z własnego serwera; w `.m4a` zwykle siedzi stratne AAC, więc samo rozszerzenie tego nie powie.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alac: bool,
}

impl DownloadMeta {
    /// Format pliku do pokazania; FLAC, WAV i ALAC są bezstratne, reszta nie.
    pub fn format(&self) -> &'static str {
        match self.file.rsplit('.').next().unwrap_or("") {
            "flac" => "FLAC",
            "wav" => "WAV",
            "m4a" if self.alac => "ALAC",
            "m4a" | "mka" | "aac" => "AAC",
            "mp3" => "MP3",
            "webm" | "opus" => "Opus",
            "ogg" => "Ogg",
            _ => "",
        }
    }
}

/// Folder na pobrane wybrany w Ustawieniach; brak to folder programu.
pub const FOLDER: &str = "zenith_download_dir";

// folder programu: tu leży spis, także gdy pliki są gdzie indziej
static DIR: OnceLock<PathBuf> = OnceLock::new();
static INDEX: OnceLock<Mutex<BTreeMap<String, DownloadMeta>>> = OnceLock::new();
static ACTIVE: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();

pub fn valid_id(id: &str) -> bool {
    id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

// pierwsze użycie czeka na przejrzenie folderu, które init zaczyna w tle
fn index() -> &'static Mutex<BTreeMap<String, DownloadMeta>> {
    static NO_FOLDER: Mutex<BTreeMap<String, DownloadMeta>> = Mutex::new(BTreeMap::new());
    match DIR.get() {
        Some(dir) => INDEX.get_or_init(|| Mutex::new(scan(dir))),
        None => &NO_FOLDER,
    }
}

fn active() -> &'static Mutex<std::collections::HashSet<String>> {
    ACTIVE.get_or_init(|| Mutex::new(Default::default()))
}

// usunięte w trakcie pobierania: kończące się pobranie nie może wrócić na listę
fn dropped() -> &'static Mutex<std::collections::HashSet<String>> {
    static DROPPED: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    DROPPED.get_or_init(|| Mutex::new(Default::default()))
}

fn own_folder() -> Option<PathBuf> {
    crate::prefs::value(FOLDER)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// Sama ścieżka, bez dotykania dysku; dla Ustawień.
pub fn folder_path() -> Option<PathBuf> {
    own_folder().or_else(|| DIR.get().cloned())
}

/// Gdzie trafiają nowe pobrania. Odłączony dysk to błąd, bo zapis w folderze programu po cichu zapełniłby C:.
pub fn folder() -> Result<PathBuf, String> {
    folder_path()
        .filter(|d| std::fs::create_dir_all(d).is_ok())
        .ok_or_else(|| "downloads folder unavailable".into())
}

pub fn init() {
    let Ok(local) = crate::host::local_data_dir() else {
        return;
    };
    let dir = local.join("downloads");
    // gigabajty audio w profilu Roaming spowalniają logowanie w firmach; stary katalog przenosimy raz
    if let Ok(old) = crate::host::data_dir().map(|b| b.join("downloads")) {
        if old != dir && old.is_dir() && !dir.exists() {
            let _ = std::fs::create_dir_all(&local);
            if std::fs::rename(&old, &dir).is_err() {
                return init_dir(old);
            }
        }
    }
    init_dir(dir);
}

// przy tysiącach plików przeglądanie trwa dłużej niż cała reszta startu, więc okno na nie nie czeka
fn init_dir(dir: PathBuf) {
    let _ = DIR.set(dir);
    std::thread::spawn(index);
}

fn scan(dir: &std::path::Path) -> BTreeMap<String, DownloadMeta> {
    let _ = std::fs::create_dir_all(dir);
    // przerwane pobrania nie wznawiają się po restarcie, a mogą ważyć setki MB
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.path().extension().is_some_and(|x| x == "part") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    // w folderze użytkownika tylko nasze: <id>.part i <id>.tag.part
    for e in own_folder()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = e.file_name();
        let stem = name
            .to_str()
            .and_then(|n| n.strip_suffix(".part"))
            .unwrap_or("");
        if valid_id(stem.strip_suffix(".tag").unwrap_or(stem)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let raw = std::fs::read_to_string(dir.join("index.json")).unwrap_or_default();
    let map = load_index(dir, &raw, own_folder().as_deref());
    // zapis tylko po zmianie: przemianowany <id>.audio, sierota, zniknięty plik
    if let Ok(body) = serde_json::to_string(&map.values().collect::<Vec<_>>()) {
        if body != raw {
            write_index(dir, body.as_bytes());
        }
    }
    map
}

/// Spis dla danych skopiowanych do `new`: same pliki zostają w starym folderze, więc wpisy dostają całą ścieżkę.
pub(crate) fn link_index(old: &Path, new: &Path) -> std::io::Result<()> {
    // plik zajęty przez antywirusa to nie pusty spis; opisy utworów przepadłyby na dobre
    let raw = match std::fs::read_to_string(old.join("index.json")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        read => read.unwrap_or_default(),
    };
    let mut map = load_index(old, &raw, None);
    for m in map.values_mut() {
        if let Some(p) = place(old, m) {
            m.file = p.to_string_lossy().into_owned();
        }
    }
    std::fs::create_dir_all(new)?;
    let list: Vec<_> = map.values().collect();
    std::fs::write(new.join("index.json"), serde_json::to_vec(&list)?)
}

fn write_index(dir: &std::path::Path, body: &[u8]) -> bool {
    let saved = crate::fsx::write_atomic(&dir.join("index.json"), body);
    if let Err(e) = &saved {
        crate::diag::warn(format!("[downloads] index not saved: {e}"));
    }
    saved.is_ok()
}

const AUDIO_EXTS: [&str; 10] = [
    "webm", "m4a", "ogg", "opus", "mp3", "mka", "flac", "wav", "aac", "audio",
];

fn ext_for(head: &[u8]) -> &'static str {
    ext_of(sniff_mime(head))
}

fn ext_of(mime: &str) -> &'static str {
    match mime {
        "audio/webm" => "webm",
        "audio/mp4" => "m4a",
        "audio/ogg" => "ogg",
        "audio/mpeg" => "mp3",
        "audio/flac" => "flac",
        "audio/wav" => "wav",
        "audio/aac" => "aac",
        _ => "audio",
    }
}

// nazwa jak w yt-dlp: czytelna po skopiowaniu na pendrive, a id w nawiasie zostaje do odszukania utworu
fn file_name(meta: &DownloadMeta, ext: &str) -> String {
    let who = if meta.artist.is_empty() {
        meta.title.clone()
    } else {
        format!("{} - {}", meta.artist, meta.title)
    };
    format!(
        "{} [{}].{ext}",
        crate::export_file::safe_name(&who),
        meta.id
    )
}

// nazwa z index.json trafia do join; ukośnik, „..” albo „C:x” wyprowadziłyby ścieżkę poza folder pobrań
fn plain_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':']) && !name.starts_with('.')
}

/// W folderze programu wpis to sama nazwa, a w wybranym cała ścieżka; id w nazwie nie pozwala wskazać cudzego pliku.
fn place(dir: &Path, meta: &DownloadMeta) -> Option<PathBuf> {
    if plain_name(&meta.file) {
        return Some(dir.join(&meta.file));
    }
    let p = PathBuf::from(&meta.file);
    let ours = p
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(id_of)
        .is_some_and(|id| id == meta.id);
    (ours && p.is_absolute()).then_some(p)
}

/// Wpis do spisu dla pliku pod tą ścieżką; odwrotność `place`.
fn entry(dir: &Path, p: &Path) -> String {
    let name = p.file_name().filter(|_| p.parent() == Some(dir));
    name.unwrap_or(p.as_os_str()).to_string_lossy().into_owned()
}

fn id_of(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    if !AUDIO_EXTS.contains(&ext) {
        return None;
    }
    let id = match stem.strip_suffix(']').and_then(|s| s.rsplit_once(" [")) {
        Some((_, id)) => id,
        None => stem,
    };
    valid_id(id).then(|| id.to_string())
}

// pliki sprzed nazw z tytułem (<id>.audio) dostają tytuł i prawdziwe rozszerzenie przy pierwszym starcie
fn settle_file(dir: &Path, meta: &mut DownloadMeta, live: &HashSet<PathBuf>) -> bool {
    if let Some(p) = place(dir, meta).filter(|_| !meta.file.ends_with(".audio")) {
        // wpis z odłączonego dysku czeka, aż dysk wróci; po dysku zostaje czasem pusty katalog
        if p.is_file() || p.parent().is_some_and(|d| d != dir && !live.contains(d)) {
            return true;
        }
    }
    let old = dir.join(format!("{}.audio", meta.id));
    let mut head = [0u8; 12];
    let Ok(n) = std::fs::File::open(&old).and_then(|mut f| f.read(&mut head)) else {
        return false;
    };
    let name = file_name(meta, ext_for(&head[..n]));
    meta.file = if std::fs::rename(&old, dir.join(&name)).is_ok() {
        name
    } else {
        format!("{}.audio", meta.id)
    };
    true
}

fn load_index(dir: &Path, raw: &str, own: Option<&Path>) -> BTreeMap<String, DownloadMeta> {
    let read = serde_json::from_str::<Vec<DownloadMeta>>(raw);
    let lost = read.is_err();
    let list = read.unwrap_or_default();
    let live = list
        .iter()
        .filter_map(|m| place(dir, m).filter(|p| p.is_file()))
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .collect();
    let mut map: BTreeMap<String, DownloadMeta> = list
        .into_iter()
        .filter_map(|mut m| (valid_id(&m.id) && settle_file(dir, &mut m, &live)).then_some(m))
        .map(|m| (m.id.clone(), m))
        .collect();
    // plik spoza indeksu (zepsuty JSON, zamknięcie przed zapisem) musi dać się usunąć z aplikacji
    for mut m in rebuild_index(dir) {
        if !map.contains_key(&m.id) && settle_file(dir, &mut m, &live) {
            map.insert(m.id.clone(), m);
        }
    }
    // w wybranym folderze tylko po stracie spisu: tak samo nazywa pliki yt-dlp, a te nie są nasze
    if let Some(own) = own.filter(|o| lost && *o != dir) {
        for mut m in rebuild_index(own) {
            m.file = entry(dir, &own.join(&m.file));
            map.entry(m.id.clone()).or_insert(m);
        }
    }
    map
}

fn rebuild_index(dir: &std::path::Path) -> Vec<DownloadMeta> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    rd.flatten()
        .filter_map(|e| {
            let file = e.file_name().to_str()?.to_string();
            let id = id_of(&file)?;
            let md = e.metadata().ok()?;
            let saved_at = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            let title = file
                .rsplit_once(" [")
                .map_or(id.clone(), |(t, _)| t.to_string());
            Some(DownloadMeta {
                title,
                id,
                artist: String::new(),
                album: String::new(),
                cover: String::new(),
                duration: 0.0,
                size: md.len(),
                saved_at,
                file,
                alac: false,
            })
        })
        .collect()
}

/// Fałsz, gdy spis nie trafił na dysk.
fn save_index() -> bool {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static WRITTEN: Mutex<u64> = Mutex::new(0);
    let Some(dir) = DIR.get() else { return false };
    // numer nadany pod blokadą indeksu trzyma kolejność zmian, a sam zapis nie blokuje file_for przy starcie utworu
    let (n, body) = {
        let Ok(m) = index().lock() else { return false };
        let list: Vec<&DownloadMeta> = m.values().collect();
        let Ok(body) = serde_json::to_vec(&list) else {
            return false;
        };
        (
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1,
            body,
        )
    };
    let Ok(mut last) = WRITTEN.lock() else {
        return false;
    };
    if n <= *last {
        return true;
    }
    *last = n;
    write_index(dir, &body)
}

pub fn file_for(id: &str) -> Option<PathBuf> {
    if !valid_id(id) {
        return None;
    }
    let p = place(DIR.get()?, index().lock().ok()?.get(id)?)?;
    p.is_file().then_some(p)
}

/// Pobrany plik albo plik z lokalnej biblioteki przypięty do tego id.
pub fn source_for(id: &str) -> Option<PathBuf> {
    file_for(id).or_else(|| crate::local_files::bound(id))
}

pub fn meta_for(id: &str) -> Option<DownloadMeta> {
    index().lock().ok()?.get(id).cloned()
}

/// „Tylko pobrane”: gra wyłącznie to, co leży na dysku.
pub const ONLY: &str = "zenith_only_saved";

pub fn only_saved() -> bool {
    crate::prefs::value(ONLY).as_deref() == Some("1")
}

/// Utwór, którego w trybie „tylko pobrane” nie wolno puścić.
pub fn off_limits(id: &str) -> bool {
    only_saved() && !has_file(id)
}

pub fn has_file(id: &str) -> bool {
    source_for(id).is_some()
}

pub fn is_downloaded(id: &str) -> bool {
    index().lock().map(|m| m.contains_key(id)).unwrap_or(false) && file_for(id).is_some()
}

pub fn downloads_open_native() -> Result<(), String> {
    open::that_detached(folder()?).map_err(|e| e.to_string())
}

/// Nowy folder na pobrane (pusty: znów folder programu) i przeniesienie do niego tego, co już jest.
/// Oddaje liczbę plików, które zostały na starym miejscu.
pub fn downloads_folder(path: &str) -> Result<usize, String> {
    let own = DIR.get().ok_or("no downloads folder")?;
    let to = PathBuf::from(path);
    if path.is_empty() || to == *own {
        crate::prefs::clear(FOLDER);
    } else {
        // próba zapisu od razu, a nie przy pierwszym pobieraniu
        let probe = to.join(".zenith");
        std::fs::write(&probe, b"")
            .and_then(|()| std::fs::remove_file(&probe))
            .map_err(|e| e.to_string())?;
        crate::prefs::put(FOLDER, path);
    }
    Ok(move_files(own, &folder()?))
}

// drugi wybór w trakcie przenoszenia czeka, a potem zabiera pliki z miejsca, w którym zostawił je pierwszy
fn move_files(own: &Path, to: &Path) -> usize {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut left = 0;
    for part in downloads_list().chunks(20) {
        let mut old = Vec::new();
        for meta in part {
            let from = place(own, meta).filter(|p| p.is_file() && p.parent() != Some(to));
            let Some(from) = from.filter(|p| !same_folder(p, to)) else {
                continue;
            };
            match carry(&from, to, &meta.id) {
                Ok(new) => {
                    let known = index().lock().ok().and_then(|mut m| {
                        let e = m.get_mut(&meta.id)?;
                        e.file = entry(own, &new);
                        Some(())
                    });
                    // usunięty w trakcie: znika też nowa kopia
                    old.push(if known.is_some() { from } else { new });
                }
                Err(e) => {
                    crate::diag::warn(format!("[downloads] {} not moved: {e}", meta.id));
                    left += 1;
                }
            }
        }
        // stare pliki dopiero po zapisie spisu, bo bez niego po restarcie nie byłoby ani jednych, ani drugich
        if save_index() {
            for p in old {
                let _ = std::fs::remove_file(p);
            }
        } else {
            left += old.len();
        }
    }
    left
}

/// Folder `to` to ten, w którym plik już leży, tylko pod inną ścieżką (dowiązanie, subst, dysk sieciowy).
/// Kopia trafiłaby w ten sam plik, a skasowanie starego zabrałoby jedyny.
fn same_folder(file: &Path, to: &Path) -> bool {
    let name = file.file_name().unwrap_or_default();
    if !to.join(name).exists() {
        return false;
    }
    let probe = to.join(".zenith");
    let seen = std::fs::write(&probe, b"").is_ok() && file.with_file_name(".zenith").exists();
    let _ = std::fs::remove_file(&probe);
    seen
}

/// Na tym samym dysku dowiązanie, czyli od razu i bez miejsca; na inny cała kopia zapisana do końca.
fn carry(from: &Path, to: &Path, id: &str) -> std::io::Result<PathBuf> {
    let new = to.join(from.file_name().unwrap_or_default());
    if std::fs::hard_link(from, &new).is_ok() {
        return Ok(new);
    }
    let part = to.join(format!("{id}.part"));
    let copy = || {
        let n = std::fs::copy(from, &part)?;
        if n != from.metadata()?.len() {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        std::fs::File::options()
            .write(true)
            .open(&part)?
            .sync_all()?;
        std::fs::rename(&part, &new)
    };
    let done = copy();
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done.map(|()| new)
}

pub fn downloads_list() -> Vec<DownloadMeta> {
    let mut v: Vec<DownloadMeta> = index()
        .lock()
        .map(|m| m.values().cloned().collect())
        .unwrap_or_default();
    v.sort_by_key(|m| std::cmp::Reverse(m.saved_at));
    v
}

pub fn downloads_delete(id: String) -> Result<(), String> {
    if !valid_id(&id) {
        return Err("bad id".into());
    }
    if active().lock().is_ok_and(|a| a.contains(&id)) {
        if let Ok(mut d) = dropped().lock() {
            d.insert(id.clone());
        }
    }
    if let Some(p) = file_for(&id) {
        std::fs::remove_file(p).map_err(|e| e.to_string())?;
    }
    if let Ok(mut m) = index().lock() {
        m.remove(&id);
    }
    save_index();
    Ok(())
}

// jeden zapis indeksu na końcu: zapis po każdym pliku przy tysiącu pobrań to setki MB i sekundy pracy
pub fn downloads_clear() -> Result<usize, String> {
    if let (Ok(a), Ok(mut d)) = (active().lock(), dropped().lock()) {
        d.extend(a.iter().cloned());
    }
    let ids: Vec<String> = downloads_list().into_iter().map(|m| m.id).collect();
    let mut first_err = None;
    for id in &ids {
        if let Some(Err(e)) = file_for(id).map(std::fs::remove_file) {
            first_err.get_or_insert(e.to_string());
        } else if let Ok(mut m) = index().lock() {
            m.remove(id);
        }
    }
    save_index();
    first_err.map_or(Ok(ids.len()), Err)
}

pub async fn downloads_add(
    meta: DownloadMeta,
    tags: Option<bool>,
    lyrics: Option<serde_json::Value>,
    limit: Option<u64>,
) -> Result<DownloadMeta, String> {
    let own = crate::media_server::is_server_id(&meta.id);
    if !valid_id(&meta.id) || (crate::local_files::is_local_id(&meta.id) && !own) {
        return Err("bad id".into());
    }
    if is_downloaded(&meta.id) {
        return index()
            .lock()
            .ok()
            .and_then(|m| m.get(&meta.id).cloned())
            .ok_or_else(|| "index".into());
    }
    let full = index()
        .lock()
        .is_ok_and(|m| limit_reached(m.values().map(|d| d.size), limit));
    if full {
        return Err("downloads limit reached".into());
    }
    let dir = folder()?;
    {
        let mut a = active().lock().map_err(|_| "lock")?;
        if !a.insert(meta.id.clone()) {
            return Err("already downloading".into());
        }
    }
    if let Ok(mut d) = dropped().lock() {
        d.remove(&meta.id);
    }
    let id = meta.id.clone();
    let lyrics = lyrics.unwrap_or_default();
    let r = fetch_to_disk(&dir, meta, tags.unwrap_or(false), &lyrics).await;
    if let Ok(mut a) = active().lock() {
        a.remove(&id);
    }
    if r.is_err() {
        // bez końcowego zdarzenia panel pobrań zostaje na ostatnim procencie z zablokowanym przyciskiem
        crate::host::emit(
            "download-progress",
            serde_json::json!({ "id": id, "done": 0, "total": 0, "finished": true }),
        );
    }
    r
}

// limit sprawdza się przed pobraniem, więc trwające pobrania mogą go przekroczyć o rozmiar jednego utworu
fn limit_reached(sizes: impl Iterator<Item = u64>, limit: Option<u64>) -> bool {
    limit.is_some_and(|max| sizes.sum::<u64>() >= max)
}

// po tylu nieudanych próbach z rzędu (backoff do 32 s) uznajemy, że sieci nie ma
const MAX_FAILS: u32 = 8;
const PROGRESS_STEP: u64 = 1024 * 1024;

pub(crate) async fn fetch_part(
    url: &str,
    part: &std::path::Path,
    on_progress: impl FnMut(u64, u64),
) -> Result<u64, String> {
    // wspólny klient, bo każdy build wczytuje systemowy magazyn certyfikatów od nowa
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    // bez całkowitego limitu czasu: 9 h audio to kilkaset MB, a ten limit liczy też czytanie body
    let client = crate::stream_proxy::cached_client(&CLIENT, || {
        reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(std::time::Duration::from_secs(10))
            .read_timeout(std::time::Duration::from_secs(90))
            .no_gzip()
            .no_brotli()
            .build()
    })
    .ok_or("no http client")?;
    fetch_part_with(client, url, part, 0, on_progress).await
}

/// Pobiera do pliku i po zerwaniu wznawia od miejsca przerwania; klient musi mieć wyłączone gzip i brotli.
/// `from` to długość części z poprzedniej próby; wznawiać można tylko plik, który na końcu sprawdza suma.
pub(crate) async fn fetch_part_with(
    client: &reqwest::Client,
    url: &str,
    part: &std::path::Path,
    from: u64,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<u64, String> {
    use reqwest::header::{CONTENT_RANGE, RANGE};
    use tokio::io::{AsyncSeekExt, AsyncWriteExt};
    let mut file = tokio::fs::File::options()
        .create(true)
        .write(true)
        .truncate(from == 0)
        .open(part)
        .await
        .map_err(|e| e.to_string())?;
    file.seek(std::io::SeekFrom::Start(from))
        .await
        .map_err(|e| e.to_string())?;
    // sieć oddaje po kilkanaście KB, a zapis każdego kawałka osobno dzielił prędkość na pół
    let mut file = tokio::io::BufWriter::with_capacity(1 << 20, file);
    let (mut done, mut total, mut fails) = (from, 0u64, 0u32);
    let mut why = String::from("download failed");
    while total == 0 || done < total {
        if fails > MAX_FAILS {
            return Err(why);
        }
        if fails > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(1 << fails.min(5))).await;
        }
        let res = match client
            .get(url)
            .header(RANGE, format!("bytes={done}-"))
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                why = format!("http {}", r.status().as_u16());
                fails += 1;
                continue;
            }
            Err(e) => {
                why = e.to_string();
                fails += 1;
                continue;
            }
        };
        let ranged = res.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        let (start, size) = match res
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(crate::stream_proxy::parse_content_range)
        {
            Some((a, _, t)) if ranged => (a, t),
            _ => (0, res.content_length().unwrap_or(0)),
        };
        // po odświeżeniu linku może przyjść inny format; sklejenie dwóch plików zepsułoby nagranie
        if start != done || (total > 0 && size != total) {
            file.seek(std::io::SeekFrom::Start(0))
                .await
                .map_err(|e| e.to_string())?;
            let whole = file.get_mut();
            whole.set_len(0).await.map_err(|e| e.to_string())?;
            done = 0;
            if start != 0 {
                why = "server returned the wrong range".into();
                fails += 1;
                continue;
            }
        }
        total = size;
        let before = done;
        let mut cut = false;
        let mut body = res.bytes_stream();
        while let Some(chunk) = body.next().await {
            match chunk {
                Ok(c) => {
                    file.write_all(&c).await.map_err(|e| e.to_string())?;
                    done += c.len() as u64;
                    on_progress(done, total);
                }
                Err(e) => {
                    why = e.to_string();
                    cut = true;
                    break;
                }
            }
        }
        if done > before {
            fails = 0;
        }
        if cut || done == before {
            fails += 1;
            continue;
        }
        if total == 0 {
            break;
        }
    }
    file.flush().await.map_err(|e| e.to_string())?;
    if done == 0 {
        return Err("empty download".into());
    }
    Ok(done)
}

async fn fetch_to_disk(
    dir: &std::path::Path,
    mut meta: DownloadMeta,
    tags: bool,
    lyrics: &serde_json::Value,
) -> Result<DownloadMeta, String> {
    let Some(url) = crate::stream::file_url(meta.id.clone()).await? else {
        let why = crate::stream::stream_last_failure(Some(meta.id.clone()));
        let offline = why.as_deref() == Some("network");
        return Err(if offline {
            "network"
        } else {
            "no stream for this track"
        }
        .into());
    };
    if url.contains("/offline/") {
        return Err("already offline".into());
    }
    if meta.duration.is_nan() || meta.duration <= 0.0 {
        // adres proxy nie ma dur=, ma go dopiero link z googlevideo pod spodem
        meta.duration = crate::stream_proxy::file_upstream(&meta.id)
            .and_then(|u| duration_from_url(&u.url))
            .unwrap_or(0.0);
    }
    let part = dir.join(format!("{}.part", meta.id));
    let mut last_emit = 0u64;
    let fetched = fetch_part(&url, &part, |done, total| {
        if done.saturating_sub(last_emit) >= PROGRESS_STEP || done < last_emit {
            last_emit = done;
            crate::host::emit(
                "download-progress",
                serde_json::json!({ "id": meta.id, "done": done, "total": total }),
            );
        }
    })
    .await;
    let done = match fetched {
        Ok(n) => n,
        Err(e) => {
            let _ = tokio::fs::remove_file(&part).await;
            return Err(e);
        }
    };
    let mut head = [0u8; 12];
    let n = std::fs::File::open(&part)
        .and_then(|mut f| f.read(&mut head))
        .unwrap_or(0);
    let mut ext = ext_for(&head[..n]);
    // plik złożony z HLS to AAC w Matrosce, a WebM zna tylko Opusa i Vorbisa
    if ext == "webm" && holds_aac(&part) {
        ext = "mka";
    }
    let mut done = done;
    let own = crate::media_server::is_server_id(&meta.id);
    if own {
        let id = meta.id.clone();
        let known = crate::rt::spawn_blocking(move || crate::media_server::kind_of(&id)).await;
        if let Some((mime, lossless)) = known.ok().flatten() {
            // FLAC z tagiem ID3 na początku i surowe AAC wyglądają jak MP3; serwer zna prawdziwy format
            if matches!(ext, "mp3" | "audio") {
                ext = ext_of(mime);
            }
            meta.alac = lossless && ext == "m4a";
        }
        if tags {
            done = fill_tags(&part, &meta).await.unwrap_or(done);
        }
    } else if tags && (ext == "webm" || ext == "m4a") {
        if let Some(size) = tag_file(&part, &meta, ext, lyrics).await {
            ext = if ext == "webm" { "opus" } else { ext };
            done = size;
        }
    }
    let path = dir.join(file_name(&meta, ext));
    meta.file = entry(DIR.get().ok_or("no downloads folder")?, &path);
    if let Err(e) = tokio::fs::rename(&part, &path).await {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e.to_string());
    }
    meta.size = done;
    meta.saved_at = crate::now_secs();
    if dropped().lock().is_ok_and(|mut d| d.remove(&meta.id)) {
        let _ = tokio::fs::remove_file(&path).await;
        return Err("cancelled".into());
    }
    if let Ok(mut m) = index().lock() {
        m.insert(meta.id.clone(), meta.clone());
    }
    let _ = crate::rt::spawn_blocking(save_index).await;
    crate::host::emit(
        "download-progress",
        serde_json::json!({ "id": meta.id, "done": done, "total": done, "finished": true }),
    );
    Ok(meta)
}

fn holds_aac(path: &std::path::Path) -> bool {
    let mut head = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(1024).read_to_end(&mut head));
    read.is_ok() && head.windows(5).any(|w| w == b"A_AAC")
}

// plik z serwera ma zwykle własne tagi, więc dopisuje się tylko puste; koncerty z archive.org bywają bez żadnych
async fn fill_tags(part: &Path, meta: &DownloadMeta) -> Option<u64> {
    let (part, m) = (part.to_path_buf(), meta.clone());
    let work = move || {
        crate::local_tags::fill(&part, &m.title, &m.artist, &m.album)?;
        let size = std::fs::metadata(&part).map_err(|e| e.to_string())?.len();
        Ok::<_, String>(size)
    };
    let r = crate::rt::spawn_blocking(work).await.ok()?;
    r.inspect_err(|e| crate::diag::warn(format!("[downloads] tags skipped for {}: {e}", meta.id)))
        .ok()
}

// nieudane tagowanie zostawia oryginalny plik bez tagów, bo utwór i tak jest już na dysku
async fn tag_file(
    part: &std::path::Path,
    meta: &DownloadMeta,
    ext: &str,
    lyrics_cfg: &serde_json::Value,
) -> Option<u64> {
    let cover = async {
        match meta.cover.as_str() {
            "" => None,
            url => crate::cover_cache::get(544, url.to_string()).await.ok(),
        }
    };
    let track = crate::lyrics::TrackIn {
        id: meta.id.clone(),
        title: meta.title.clone(),
        artist: meta.artist.clone(),
        duration_sec: Some(meta.duration),
    };
    // wolne źródło tekstu nie może trzymać gotowego pliku w nieskończoność
    let lyrics = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        crate::lyrics::as_guest(track, lyrics_cfg),
    );
    let (cover, lyrics) = tokio::join!(cover, lyrics);
    let lyrics = lyrics
        .ok()
        .flatten()
        .as_ref()
        .and_then(crate::lyrics::embeddable);
    let (src, dst, m) = (
        part.to_path_buf(),
        part.with_extension("tag.part"),
        meta.clone(),
    );
    let (out, m4a) = (dst.clone(), ext == "m4a");
    let r = crate::rt::spawn_blocking(move || {
        let tags = crate::opus_tags::Tags {
            title: &m.title,
            artist: &m.artist,
            album: &m.album,
            cover_jpeg: cover.as_deref(),
            lyrics: lyrics.as_deref(),
        };
        if m4a {
            crate::opus_tags::tag_m4a(&src, &out, &tags)
        } else {
            crate::opus_tags::webm_to_ogg(&src, &out, &tags)
        }
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    let size = r
        .and_then(|()| std::fs::rename(&dst, part).map_err(|e| e.to_string()))
        .and_then(|()| {
            std::fs::metadata(part)
                .map(|m| m.len())
                .map_err(|e| e.to_string())
        });
    match size {
        Ok(n) => Some(n),
        Err(e) => {
            crate::diag::warn(format!("[downloads] tags skipped for {}: {e}", meta.id));
            let _ = std::fs::remove_file(&dst);
            None
        }
    }
}

pub fn sniff_mime(head: &[u8]) -> &'static str {
    if head.len() >= 4 && head[..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        "audio/webm"
    } else if head.len() >= 8 && &head[4..8] == b"ftyp" {
        "audio/mp4"
    } else if head.len() >= 4 && &head[..4] == b"OggS" {
        "audio/ogg"
    } else if head.len() >= 4 && &head[..4] == b"fLaC" {
        "audio/flac"
    } else if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WAVE" {
        "audio/wav"
    } else if head.len() >= 3
        && (&head[..3] == b"ID3" || (head[0] == 0xFF && head[1] & 0xE0 == 0xE0))
    {
        "audio/mpeg"
    } else {
        "application/octet-stream"
    }
}

pub fn parse_range(h: Option<&str>, len: u64) -> Option<(u64, u64)> {
    let v = h?.trim().strip_prefix("bytes=")?;
    let (a, b) = v.split_once('-')?;
    if len == 0 {
        return None;
    }
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        (len.saturating_sub(n), len - 1)
    } else {
        let s: u64 = a.parse().ok()?;
        let e = if b.is_empty() {
            len - 1
        } else {
            b.parse::<u64>().ok()?.min(len - 1)
        };
        (s, e)
    };
    (start <= end && start < len).then_some((start, end))
}

const SLICE_MAX: u64 = 8 * 1024 * 1024;

pub type Slice = (u16, Vec<u8>, u64, u64, u64, &'static str);

pub fn read_slice(id: &str, range: Option<&str>) -> Option<Slice> {
    slice_of(
        &source_for(id).or_else(|| crate::heard::file(id, true))?,
        range,
    )
}

/// Status i granice odpowiedzi; bez Range też najwyżej 8 MiB, bo 9 h nagranie w całości to setki MB w pamięci.
pub(crate) fn window(range: Option<&str>, len: u64) -> (u16, u64, u64) {
    let cap = |s: u64, e: u64| e.min(s + SLICE_MAX - 1);
    match parse_range(range, len) {
        Some((s, e)) => (206, s, cap(s, e)),
        None if len > SLICE_MAX => (206, 0, cap(0, len - 1)),
        None => (200, 0, len.saturating_sub(1)),
    }
}

pub fn slice_of(path: &Path, range: Option<&str>) -> Option<Slice> {
    if crate::pcm_file::wanted(path) {
        return crate::pcm_file::slice(path, range);
    }
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut head = [0u8; 12];
    let n = f.read(&mut head).ok()?;
    let mime = sniff_mime(&head[..n]);
    let (status, start, end) = window(range, len);
    f.seek(SeekFrom::Start(start)).ok()?;
    let want = if len == 0 { 0 } else { end - start + 1 };
    let mut buf = vec![0u8; want as usize];
    f.read_exact(&mut buf).ok()?;
    Some((status, buf, start, end, len, mime))
}

pub(crate) fn duration_from_url(url: &str) -> Option<f64> {
    if crate::hls::is(url) {
        return crate::hls::secs(url);
    }
    let q = url.split_once('?')?.1;
    q.split('&')
        .find_map(|kv| kv.strip_prefix("dur="))
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0)
}

#[cfg(test)]
mod tests {
    // serwer z Range: odpowiedź n-ta (od 0) dostaje bodies[n], a cut[n] zrywa ją po tylu bajtach
    fn flaky_server(bodies: Vec<Vec<u8>>, cut: Vec<Option<usize>>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for (n, c) in l.incoming().flatten().enumerate() {
                let body = bodies[n.min(bodies.len() - 1)].clone();
                let cut = cut.get(n).copied().flatten();
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut from = 0usize;
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        from = v.trim().trim_end_matches('-').parse().unwrap_or(0);
                    }
                }
                let len = body.len();
                let from = from.min(len);
                let mut c = c;
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{len}\r\nConnection: close\r\n\r\n",
                    len - from,
                    len - 1
                );
                let _ = c.write_all(head.as_bytes());
                let end = cut.map(|k| (from + k).min(len)).unwrap_or(len);
                let _ = c.write_all(&body[from..end]);
                let _ = c.flush();
            }
        });
        format!("http://127.0.0.1:{port}/a")
    }

    fn tmp_part(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("zenith-part-{tag}-{}.part", std::process::id()))
    }

    #[tokio::test]
    async fn resumes_from_the_byte_where_the_connection_dropped() {
        let body: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let url = flaky_server(vec![body.clone()], vec![Some(120_000), None]);
        let part = tmp_part("resume");
        let mut seen = 0u64;
        let n = super::fetch_part(&url, &part, |d, _| seen = d)
            .await
            .unwrap();
        assert_eq!(n, body.len() as u64);
        assert_eq!(seen, n);
        assert_eq!(std::fs::read(&part).unwrap(), body);
        let _ = std::fs::remove_file(&part);
    }

    #[tokio::test]
    async fn a_download_goes_on_from_what_an_earlier_run_left() {
        let body: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let url = flaky_server(vec![body.clone()], vec![]);
        let part = tmp_part("again");
        std::fs::write(&part, &body[..200_000]).unwrap();
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let mut first = 0;
        let n = super::fetch_part_with(&client, &url, &part, 200_000, |d, _| {
            first = if first == 0 { d } else { first };
        });
        assert_eq!(n.await.unwrap(), 300_000);
        assert!(first > 200_000, "started over: {first}");
        assert_eq!(std::fs::read(&part).unwrap(), body);
        let _ = std::fs::remove_file(&part);
    }

    #[tokio::test]
    async fn restarts_when_the_file_changes_under_a_new_link() {
        let first: Vec<u8> = vec![1; 200_000];
        let second: Vec<u8> = vec![2; 150_000];
        let url = flaky_server(vec![first, second.clone()], vec![Some(50_000), None, None]);
        let part = tmp_part("swap");
        let n = super::fetch_part(&url, &part, |_, _| {}).await.unwrap();
        assert_eq!(n, second.len() as u64);
        assert_eq!(std::fs::read(&part).unwrap(), second);
        let _ = std::fs::remove_file(&part);
    }

    #[test]
    fn duration_from_stream_url() {
        assert_eq!(
            super::duration_from_url(
                "https://x.googlevideo.com/videoplayback?itag=251&dur=223.481&mime=audio"
            ),
            Some(223.481)
        );
        assert_eq!(
            super::duration_from_url("https://x/videoplayback?itag=251"),
            None
        );
        assert_eq!(super::duration_from_url("https://x/v?dur=abc"), None);
    }
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range(Some("bytes=0-"), 100), Some((0, 99)));
        assert_eq!(parse_range(Some("bytes=10-19"), 100), Some((10, 19)));
        assert_eq!(parse_range(Some("bytes=-10"), 100), Some((90, 99)));
        assert_eq!(parse_range(Some("bytes=50-500"), 100), Some((50, 99)));
        assert_eq!(parse_range(Some("bytes=200-"), 100), None);
        assert_eq!(parse_range(None, 100), None);
    }

    #[test]
    fn mime() {
        assert_eq!(sniff_mime(&[0x1A, 0x45, 0xDF, 0xA3]), "audio/webm");
        assert_eq!(sniff_mime(b"\0\0\0\x20ftypM4A "), "audio/mp4");
        assert_eq!(sniff_mime(b"xx"), "application/octet-stream");
    }

    #[test]
    fn a_saved_file_says_whether_it_is_lossless() {
        let of = |head: &[u8], alac| DownloadMeta {
            file: format!("x.{}", ext_for(head)),
            alac,
            ..serde_json::from_value(serde_json::json!({ "id": "aaaaaaaaaaS", "title": "" }))
                .unwrap()
        };
        assert_eq!(of(b"fLaC", false).format(), "FLAC");
        assert_eq!(of(b"RIFF\x24\0\0\0WAVE", false).format(), "WAV");
        let m4a = b"\0\0\0\x20ftypM4A ";
        assert_eq!(of(m4a, true).format(), "ALAC");
        assert_eq!(of(m4a, false).format(), "AAC");
        assert_eq!(of(&[0x1A, 0x45, 0xDF, 0xA3], false).format(), "Opus");
        assert_eq!(
            id_of("x [aaaaaaaaaaS].flac").as_deref(),
            Some("aaaaaaaaaaS")
        );
        assert_eq!(ext_of("audio/aac"), "aac");
    }

    #[test]
    fn limit_counts_every_saved_file() {
        let sizes = [600u64, 400];
        assert!(!limit_reached(sizes.into_iter(), None));
        assert!(!limit_reached(sizes.into_iter(), Some(1001)));
        assert!(limit_reached(sizes.into_iter(), Some(1000)));
    }

    #[test]
    fn ids() {
        assert!(valid_id("dQw4w9WgXcQ"));
        assert!(!valid_id("../etc/pass"));
        assert!(!valid_id("short"));
    }

    #[test]
    fn audio_missing_from_a_valid_index_comes_back() {
        let dir = std::env::temp_dir().join(format!("zenith-dl-orphan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("aaaaaaaaaaa.audio"), b"OggS").unwrap();
        std::fs::write(dir.join("bbbbbbbbbbb.audio"), b"OggS0123").unwrap();
        let known = DownloadMeta {
            id: "aaaaaaaaaaa".into(),
            title: "known".into(),
            artist: String::new(),
            album: String::new(),
            cover: String::new(),
            duration: 1.0,
            size: 4,
            saved_at: 1,
            file: String::new(),
            alac: false,
        };
        std::fs::write(
            dir.join("index.json"),
            serde_json::to_string(&vec![known.clone()]).unwrap(),
        )
        .unwrap();
        let raw = std::fs::read_to_string(dir.join("index.json")).unwrap();
        let map = load_index(&dir, &raw, None);
        let renamed = DownloadMeta {
            file: "known [aaaaaaaaaaa].ogg".into(),
            ..known
        };
        assert_eq!(map.get("aaaaaaaaaaa"), Some(&renamed));
        assert!(dir.join("known [aaaaaaaaaaa].ogg").is_file());
        let orphan = map.get("bbbbbbbbbbb").unwrap();
        assert_eq!((orphan.title.as_str(), orphan.size), ("bbbbbbbbbbb", 8));
        assert!(dir.join(&orphan.file).is_file() && orphan.file.ends_with(".ogg"));
        assert!(!dir.join("bbbbbbbbbbb.audio").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn index_roundtrip_and_slice() {
        let dir = std::env::temp_dir().join(format!("zenith-dl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let id = "abcdefghijk";
        std::fs::write(dir.join(format!("{id}.audio")), b"OggS0123456789").unwrap();
        let meta = DownloadMeta {
            id: id.into(),
            title: "t".into(),
            artist: String::new(),
            album: String::new(),
            cover: String::new(),
            duration: 1.0,
            size: 14,
            saved_at: 1,
            file: String::new(),
            alac: false,
        };
        let ghost = DownloadMeta {
            id: "zzzzzzzzzzz".into(),
            ..meta.clone()
        };
        std::fs::write(
            dir.join("index.json"),
            serde_json::to_string(&vec![meta.clone(), ghost]).unwrap(),
        )
        .unwrap();
        init_dir(dir.clone());
        let file = format!("t [{id}].ogg");
        let meta = DownloadMeta { file, ..meta };
        assert_eq!(downloads_list(), vec![meta.clone()]);
        let saved: Vec<DownloadMeta> =
            serde_json::from_str(&std::fs::read_to_string(dir.join("index.json")).unwrap())
                .unwrap();
        assert_eq!(saved, vec![meta.clone()]);
        let (st, buf, s, e, len, mime) = read_slice(id, Some("bytes=4-7")).unwrap();
        assert_eq!(
            (st, &buf[..], s, e, len, mime),
            (206, &b"0123"[..], 4, 7, 14, "audio/ogg")
        );
        downloads_delete(id.into()).unwrap();
        assert!(downloads_list().is_empty());
        assert!(!dir.join(&meta.file).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_chosen_folder_takes_the_files_and_an_unplugged_one_keeps_its_entries() {
        let base = std::env::temp_dir().join(format!("zenith-dl-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (own, to) = (base.join("own"), base.join("to"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        let mut meta: DownloadMeta =
            serde_json::from_str(r#"{"id":"abcdefghijk","title":"t"}"#).unwrap();
        meta.file = "t [abcdefghijk].ogg".into();
        std::fs::write(own.join(&meta.file), b"OggS0123").unwrap();
        // plik o tej nazwie już tam jest, więc dowiązanie odpada i idzie cała kopia
        std::fs::write(to.join(&meta.file), b"old").unwrap();
        let new = carry(&own.join(&meta.file), &to, &meta.id).unwrap();
        assert_eq!(std::fs::read(&new).unwrap(), b"OggS0123");
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 1);

        assert_eq!(entry(&own, &own.join(&meta.file)), meta.file);
        meta.file = entry(&own, &new);
        assert_eq!(place(&own, &meta), Some(new.clone()));
        let live = HashSet::from([to.clone()]);
        assert!(settle_file(&own, &mut meta, &live));

        // ten sam folder pod inną ścieżką: przeniesienie skasowałoby jedyny plik
        assert!(same_folder(&new, &to.join("..").join("to")));
        assert!(!same_folder(&own.join("t [abcdefghijk].ogg"), &to));
        std::fs::remove_file(own.join("t [abcdefghijk].ogg")).unwrap();
        let raw = serde_json::to_string(&[&meta]).unwrap();
        assert_eq!(load_index(&own, "[{", Some(&to))[&meta.id].file, meta.file);

        std::fs::remove_file(&new).unwrap();
        assert!(!settle_file(&own, &mut meta.clone(), &live));
        // sam pusty katalog to odpięty dysk
        assert_eq!(load_index(&own, &raw, None)[&meta.id].file, meta.file);
        std::fs::remove_dir_all(&to).unwrap();
        assert!(settle_file(&own, &mut meta, &HashSet::new()));

        // spis nie wskaże pliku, który nie jest nagraniem o tym id
        for file in [
            base.join("x [zzzzzzzzzzz].ogg"),
            base.join("notes.txt"),
            "../t [abcdefghijk].ogg".into(),
        ] {
            meta.file = file.to_string_lossy().into_owned();
            assert_eq!(place(&own, &meta), None, "{}", meta.file);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn readable_names_keep_the_id() {
        let meta = DownloadMeta {
            id: "HyHNuVaZJ-k".into(),
            title: "Feel Good Inc.".into(),
            artist: "Gorillaz".into(),
            album: String::new(),
            cover: String::new(),
            duration: 0.0,
            size: 0,
            saved_at: 0,
            file: String::new(),
            alac: false,
        };
        let name = file_name(&meta, ext_for(&[0x1A, 0x45, 0xDF, 0xA3]));
        assert_eq!(name, "Gorillaz - Feel Good Inc [HyHNuVaZJ-k].webm");
        assert_eq!(id_of(&name).as_deref(), Some("HyHNuVaZJ-k"));
        assert_eq!(id_of("HyHNuVaZJ-k.audio").as_deref(), Some("HyHNuVaZJ-k"));
        assert_eq!(id_of("notes [HyHNuVaZJ-k].txt"), None);
        assert_eq!(id_of("x [short].webm"), None);
        assert!(plain_name(&name));
        assert!(!plain_name("../index.json") && !plain_name("a/b.webm") && !plain_name("a\\b"));
        assert!(!plain_name("C:x.webm") && !plain_name("a.webm:stream"));
    }
}
