// Przenoszenie muzyki i eksport do Spotify.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Mv, MvDoubt, MvLine, MvOffer, MvOpt, Nav};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use zenith_player_lib::spotify_api::{self as spotify, Song as Src};
use zenith_player_lib::{self as zp};

// więcej YouTube Music nie mieści w jednej playliście
const LIST_MAX: usize = 5000;
const SAVE_EVERY: usize = 25;
const REMINDED: &str = "zenith_transfer_reminded";
const LINE_H: f32 = 22.0;

fn some_value<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

// pola jak w transfer.json z 4.x, więc przerwane tam przenoszenie da się tu dokończyć
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Song {
    title: String,
    artist: String,
    #[serde(default)]
    duration_sec: Option<f64>,
    // bez pola: jeszcze nie szukano; null: nic pewnego
    #[serde(default, deserialize_with = "some_value", skip_serializing_if = "Option::is_none")]
    hit: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    options: Option<Vec<Value>>,
}

impl From<Src> for Song {
    fn from(s: Src) -> Self {
        Self { title: s.title, artist: s.artist, duration_sec: s.duration_sec, ..Self::default() }
    }
}

/// Utwór z innego programu do YouTube Music ma już id, więc nie trzeba go szukać.
fn known(t: Value) -> Song {
    Song { title: s(&t, "title"), artist: s(&t, "artist"), duration_sec: t["durationSec"].as_f64(), hit: Some(slim(t)), ..Song::default() }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
struct List {
    name: String,
    #[serde(default)]
    liked: bool,
    songs: Vec<usize>,
    /// Id założonej playlisty albo „lib:5” dla kolekcji na tym komputerze.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    saved: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failed: Option<usize>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Job {
    about: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    lists: Vec<List>,
    songs: Vec<Song>,
    phase: String,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);
static RUN: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static ERROR: Mutex<Option<String>> = Mutex::new(None);
// poprzedni przebieg kończy jeszcze jedno zapytanie; drugi obok niego założyłby tę samą playlistę dwa razy
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static SEQ: AtomicU64 = AtomicU64::new(0);
static WRITE: Mutex<()> = Mutex::new(());

fn job() -> MutexGuard<'static, Option<Job>> {
    JOB.lock().unwrap_or_else(|e| e.into_inner())
}

fn error() -> MutexGuard<'static, Option<String>> {
    ERROR.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn live(mine: u64) -> bool {
    RUN.load(Ordering::SeqCst) == mine
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or_default().to_string()
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn fill(key: &str, vars: &[(&str, String)]) -> String {
    vars.iter()
        .fold(tr(key), |t, (k, v)| t.replace(&format!("{{{k}}}"), v))
}

fn fmt_time(sec: Option<f64>) -> String {
    match sec.filter(|d| *d > 0.0) {
        Some(d) => {
            let d = d.round() as u64;
            if d >= 3600 {
                format!("{}:{:02}:{:02}", d / 3600, d / 60 % 60, d % 60)
            } else {
                format!("{}:{:02}", d / 60, d % 60)
            }
        }
        None => String::new(),
    }
}

/// Postęp na dysku; skończone przenoszenie kasuje plik. Starszy zapis nie nadpisze nowszego.
fn persist() -> tokio::task::JoinHandle<()> {
    let n = SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let body = job()
        .as_ref()
        .filter(|j| j.phase != "done")
        .and_then(|j| serde_json::to_string(j).ok());
    zp::rt::spawn_blocking(move || {
        let _g = WRITE.lock().unwrap_or_else(|e| e.into_inner());
        if SEQ.load(Ordering::SeqCst) != n {
            return;
        }
        if let Err(e) = zp::transfer_save(body) {
            zp::diag::warn(format!("[app] transfer not saved: {e}"));
        }
    })
}

fn emit() {
    let _ = slint::invoke_from_event_loop(|| with_window(render));
}

/// Utwory zapisane na liście docelowej: każdy raz, w kolejności z serwisu.
fn songs_of(j: &Job, l: &List) -> Vec<Value> {
    let mut seen = HashSet::new();
    l.songs
        .iter()
        .filter_map(|&i| j.songs.get(i)?.hit.clone())
        .filter(|t| t.is_object() && seen.insert(s(t, "id")))
        .collect()
}

// tyle wystarczy, żeby pokazać, zagrać i zapisać utwór, a plik postępu zostaje mały
fn slim(t: Value) -> Value {
    json!({ "id": t["id"], "type": "track", "title": t["title"], "artist": t["artist"], "cover": t["cover"],
        "album": t["album"], "durationSec": t["durationSec"] })
}

fn start(lists: Vec<(String, bool, Vec<impl Into<Song>>)>, about: String, note: Option<String>) {
    *job() = Some(build(lists, about, note));
    *error() = None;
    run();
}

/// Każdy utwór raz, choćby był na wielu listach; za długie listy dzielone na części.
fn build(lists: Vec<(String, bool, Vec<impl Into<Song>>)>, about: String, note: Option<String>) -> Job {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut songs: Vec<Song> = Vec::new();
    let mut parts = Vec::new();
    for (name, liked, tracks) in lists {
        let mut all = Vec::new();
        let mut mine = HashSet::new();
        for t in tracks {
            let t: Song = t.into();
            let key = match &t.hit {
                Some(h) => s(h, "id"),
                None => format!("{}|{}", t.title, t.artist).to_lowercase(),
            };
            let i = *at.entry(key).or_insert_with(|| {
                songs.push(t);
                songs.len() - 1
            });
            if mine.insert(i) {
                all.push(i);
            }
        }
        // polubione to jedna lista na koncie, a playlista mieści najwyżej LIST_MAX utworów
        let size = if liked { usize::MAX } else { LIST_MAX };
        let count = all.len().div_ceil(size).max(1);
        for n in 0..count {
            let from = (n * size).min(all.len());
            let to = from.saturating_add(size).min(all.len());
            parts.push(List {
                name: if n > 0 { format!("{name} ({})", n + 1) } else { name.clone() },
                liked,
                songs: all[from..to].to_vec(),
                ..List::default()
            });
        }
    }
    Job {
        about,
        note,
        lists: parts,
        songs,
        phase: "matching".into(),
    }
}

/// Zaczyna albo wznawia od miejsca, w którym przerwano.
fn run() {
    let mine = RUN.fetch_add(1, Ordering::SeqCst) + 1;
    RUNNING.store(true, Ordering::SeqCst);
    *error() = None;
    emit();
    // ulubione żyją w wątku okna, więc ich liczbę bierzemy przed wyjściem do zadania
    let fav = crate::favorites::list().len();
    zp::rt::spawn(async move {
        let _turn = TURN.lock().await;
        if !live(mine) || job().is_none() {
            return;
        }
        let _ = persist().await;
        let res = pass(mine, fav).await;
        if !live(mine) {
            return;
        }
        let phase = job().as_ref().map(|j| j.phase.clone()).unwrap_or_default();
        let note = match &res {
            Err(e) => {
                *error() = Some(e.clone());
                Some(("moveFailed", Tone::Error, e.clone()))
            }
            Ok(()) if phase == "review" => Some(("moveReviewReady", Tone::Info, String::new())),
            Ok(()) if phase == "done" => Some(("moveDoneToast", Tone::Success, String::new())),
            Ok(()) => None,
        };
        RUNNING.store(false, Ordering::SeqCst);
        emit();
        if let Some((key, tone, err)) = note {
            let _ = slint::invoke_from_event_loop(move || {
                let text = tr(key).replace("{err}", &toast::error_text(&err));
                crate::bell::note(crate::bell::Kind::Move, &text, "");
                tell(&text, tone)
            });
        }
        let _ = persist().await;
    });
}

async fn pass(mine: u64, fav: usize) -> Result<(), String> {
    let phase = || job().as_ref().map(|j| j.phase.clone()).unwrap_or_default();
    if phase() == "matching" {
        find(mine).await?;
    }
    if phase() == "saving" && live(mine) {
        save(mine, fav).await?;
    }
    Ok(())
}

async fn find(mine: u64) -> Result<(), String> {
    let mut fresh = 0;
    loop {
        let next = job().as_ref().and_then(|j| {
            let i = j.songs.iter().position(|s| s.hit.is_none())?;
            let s = &j.songs[i];
            Some((i, Src { title: s.title.clone(), artist: s.artist.clone(), duration_sec: s.duration_sec }))
        });
        let Some((i, src)) = next else { break };
        // setki wyszukiwań bez przerwy kończą się limitem 429
        if fresh > 0 {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        if !live(mine) {
            return Ok(());
        }
        let (sure, options) = zp::innertube::find_on_youtube_native(src).await?;
        if !live(mine) {
            return Ok(());
        }
        if let Some(song) = job().as_mut().and_then(|j| j.songs.get_mut(i)) {
            song.hit = Some(sure.map(slim).unwrap_or(Value::Null));
            if song.hit == Some(Value::Null) && !options.is_empty() {
                song.options = Some(options.into_iter().map(slim).collect());
            }
        }
        fresh += 1;
        emit();
        if fresh % SAVE_EVERY == 0 {
            persist();
        }
    }
    if let Some(j) = job().as_mut() {
        j.phase = if j.songs.iter().any(|s| s.options.is_some()) { "review" } else { "saving" }.into();
    }
    Ok(())
}

/// Zmiana listy bieżącego przenoszenia; anulowane po await nie pisze już do następnego, które zajęło JOB.
fn with_list(mine: u64, li: usize, f: impl FnOnce(&mut List)) {
    if !live(mine) {
        return;
    }
    if let Some(l) = job().as_mut().and_then(|j| j.lists.get_mut(li)) {
        f(l);
    }
}

/// Oceny w bazie po kolei w jednym wątku: osobny na każdy z 2000 utworów rozdmuchałby pulę wątków.
fn rated<'a>(tracks: impl IntoIterator<Item = &'a Value>) {
    let rows: Vec<(String, String, String)> = tracks.into_iter().map(|t| (s(t, "id"), s(t, "title"), s(t, "artist"))).collect();
    zp::rt::spawn_blocking(move || {
        let mut lost = 0;
        for (id, title, artist) in rows {
            lost += usize::from(zp::db_rate(id, 1, title, artist).is_err());
        }
        if lost > 0 {
            zp::diag::warn(format!("[app] {lost} transferred likes not saved in the database"));
            let _ = slint::invoke_from_event_loop(|| toast::push(&tr("pmSaveFailed"), Tone::Error));
        }
    });
}

async fn like(mine: u64, li: usize, tracks: &[Value], from: usize) -> Result<(), String> {
    // YouTube układa polubione po czasie kliknięcia, więc najstarszy idzie pierwszy
    let order: Vec<&Value> = tracks.iter().rev().collect();
    let mut row = 0;
    for (i, t) in order.iter().enumerate().skip(from) {
        if !live(mine) {
            return Ok(());
        }
        match zp::innertube::rate_now_native(s(t, "id"), "LIKE").await {
            Ok(()) => {
                rated([*t]);
                row = 0;
            }
            Err(e) => {
                // jeden usunięty utwór nie zatrzymuje reszty, ale kilka z rzędu to już brak sieci albo limit
                with_list(mine, li, |l| l.failed = Some(l.failed.unwrap_or(0) + 1));
                row += 1;
                if row == 3 || e.contains("session expired") {
                    with_list(mine, li, |l| {
                        l.failed = Some(l.failed.unwrap_or(0).saturating_sub(row));
                        l.saved = Some(i + 1 - row);
                    });
                    return Err(e);
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
        with_list(mine, li, |l| l.saved = Some(i + 1));
        emit();
        if (i + 1) % SAVE_EVERY == 0 {
            persist();
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    // YouTube Music potrafi potwierdzić polubienie i go nie zapisać
    let liked = zp::innertube::playlist_details_native("VLLM".into(), |_| {}).await?;
    let entries = liked["entries"].as_array().map(Vec::as_slice).unwrap_or_default();
    let have: HashSet<String> = entries.iter().map(|e| s(e, "videoId")).collect();
    let lost: Vec<&Value> = tracks[..entries.len().min(tracks.len())]
        .iter()
        .filter(|t| !have.contains(&s(t, "id")))
        .collect();
    for t in lost.into_iter().rev() {
        if !live(mine) {
            return Ok(());
        }
        let _ = zp::innertube::rate_now_native(s(t, "id"), "LIKE").await;
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Ok(())
}

async fn save(mine: u64, fav: usize) -> Result<(), String> {
    let authed = zp::innertube::signed_in_native();
    let count = job().as_ref().map_or(0, |j| j.lists.len());
    for li in 0..count {
        let Some((list, tracks, about)) = job().as_ref().and_then(|j| {
            let l = j.lists.get(li)?.clone();
            let t = songs_of(j, &l);
            Some((l, t, j.about.clone()))
        }) else {
            return Ok(());
        };
        if !live(mine) {
            return Ok(());
        }
        if tracks.is_empty() || list.saved == Some(tracks.len()) {
            continue;
        }
        let mut local = Vec::new();
        let in_lib = list.target.as_deref().is_some_and(|t| t.starts_with("lib:"));
        if list.liked && authed {
            like(mine, li, &tracks, list.saved.unwrap_or(0)).await?;
        } else if list.liked && fav + tracks.len() <= zp::prefs::FAVORITES_MAX_TRACKS {
            local = tracks.clone();
            rated(&tracks);
        } else if authed && !in_lib {
            let ids: Vec<String> = tracks.iter().map(|t| s(t, "id")).collect();
            match list.target {
                Some(target) => {
                    crate::playlists::add_missing(target, ids).await?;
                }
                None => {
                    let id = crate::playlists::new_list(&list.name, &about, "PRIVATE")
                        .await?
                        .ok_or("no playlist id")?;
                    with_list(mine, li, |l| l.target = Some(id.clone()));
                    let _ = persist().await;
                    crate::playlists::add_tracks(id, ids).await?;
                }
            }
        } else {
            let name = list.name.clone();
            let known = list
                .target
                .as_deref()
                .and_then(|t| t.strip_prefix("lib:"))
                .and_then(|n| n.parse::<i64>().ok());
            let id = match known {
                Some(n) => n,
                None => zp::rt::spawn_blocking(move || zp::lib_collection_save(None, name, None))
                    .await
                    .map_err(|e| e.to_string())??,
            };
            with_list(mine, li, |l| l.target = Some(format!("lib:{id}")));
            let _ = persist().await;
            let rows: Vec<zp::LibTrackIn> = tracks.iter().map(crate::library::track_in).collect();
            zp::rt::spawn_blocking(move || rows.into_iter().try_for_each(|t| zp::lib_collection_add(id, t)))
                .await
                .map_err(|e| e.to_string())??;
        }
        if !live(mine) {
            return Ok(());
        }
        with_list(mine, li, |l| l.saved = Some(tracks.len()));
        emit();
        persist();
        let _ = slint::invoke_from_event_loop(move || saved(local));
    }
    if let Some(j) = job().as_mut() {
        j.phase = "done".into();
    }
    Ok(())
}

/// TRANSFER_SAVED: polubione bez konta trafiają do ulubionych, a nowe playlisty do paska i biblioteki.
fn saved(local: Vec<Value>) {
    if !local.is_empty() {
        crate::favorites::merge(&local);
    }
    crate::sidebar::load_user();
    crate::library::refresh_shelf();
    crate::library::account_changed();
    crate::playlists::refresh();
}

/// Kolekcja z przenoszenia jednej listy: „Gotowe” od razu ją otwiera, bo okno nie mówi, gdzie trafiła.
fn only_list() -> Option<String> {
    let j = job();
    let [one] = j.as_ref()?.lists.as_slice() else { return None };
    one.target.clone().filter(|t| t.starts_with("lib:") && one.saved.is_some_and(|n| n > 0))
}

fn pause() {
    RUN.fetch_add(1, Ordering::SeqCst);
    RUNNING.store(false, Ordering::SeqCst);
    emit();
    persist();
}

fn drop_job() {
    RUN.fetch_add(1, Ordering::SeqCst);
    *job() = None;
    RUNNING.store(false, Ordering::SeqCst);
    *error() = None;
    emit();
    persist();
}

/// Niedokończone przenoszenie z dysku, np. po zamknięciu programu.
fn load(then: impl FnOnce() + Send + 'static) {
    if job().is_some() {
        return then();
    }
    zp::rt::spawn(async move {
        let raw = zp::rt::spawn_blocking(zp::transfer_load).await.ok().and_then(Result::ok).flatten();
        // ucięty plik: przenoszenie zaczyna się od nowa
        let parsed = raw.and_then(|r| serde_json::from_str::<Job>(&r).ok());
        if let Some(j) = parsed {
            let mut slot = job();
            if slot.is_none() {
                *slot = Some(j);
            }
        }
        emit();
        then();
    });
}

/// Po starcie przypomina o przerwanym przenoszeniu, najwyżej raz dziennie.
pub fn remind() {
    load(|| {
        let _ = slint::invoke_from_event_loop(|| {
            let today = (now_secs() / 86_400).to_string();
            if job().is_none()
                || RUNNING.load(Ordering::SeqCst)
                || zp::prefs::value(REMINDED).as_deref() == Some(today.as_str())
            {
                return;
            }
            zp::prefs::put(REMINDED, &today);
            tell(&tr("moveUnfinished"), Tone::Info);
        });
    });
}

// otwarte okno samo pokazuje postęp i błędy, więc powiadomienie jest tylko dla zamkniętego
fn tell(text: &str, tone: Tone) {
    let open = WINDOW
        .with(|w| w.borrow().upgrade())
        .is_some_and(|w| w.global::<Mv>().get_open());
    if !open {
        toast::push_action(text, tone, 12_000, &tr("moveOpen"), |_| open_move(None));
    }
}

#[derive(Clone)]
enum Load {
    Ready(Vec<Src>),
    Known(Vec<Value>),
    Ids(Vec<String>),
    // historia i przełączniki z innego programu
    Plays(&'static str),
    Switches(Vec<&'static str>),
    Liked,
    Playlist(String),
}

struct Offer {
    name: String,
    liked: bool,
    total: Option<u64>,
    load: Load,
    // program na tym komputerze, z którego to pochodzi
    app: &'static str,
}

#[derive(Default)]
struct Export {
    name: String,
    description: String,
    songs: Vec<Src>,
    // 0 czeka, 1 dopasowuje, 2 gotowe
    phase: i32,
    done: usize,
    url: String,
    matched: usize,
    missing: Vec<usize>,
}

#[derive(Default)]
struct Ui {
    offers: Vec<Offer>,
    // opis zakładanych playlist
    about: String,
    off: HashSet<usize>,
    covers: HashMap<String, Image>,
    asked: HashSet<String>,
    view: (f32, f32),
    lines: (f32, f32),
    export: Option<Export>,
    // drugie kliknięcie w ciągu 3 s potwierdza
    armed: u64,
}

thread_local! {
    static UI: Box<RefCell<Ui>> = Box::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

/// Okno przenoszenia (Ustawienia → Biblioteka, menedżer playlist, przycisk w powiadomieniu).
pub fn open_move(link: Option<String>) {
    if exporting() {
        return;
    }
    with_window(|w| {
        UI.with(|u| *u.borrow_mut() = Ui::default());
        let mv = w.global::<Mv>();
        mv.set_mode("move".into());
        mv.set_step(if link.is_some() { "link" } else { "start" }.into());
        mv.set_link(link.unwrap_or_default().into());
        mv.set_error(SharedString::new());
        mv.set_reading(false);
        mv.set_connected(spotify::can_read_library());
        mv.set_connecting(false);
        connect_fields(w);
        mv.set_open(true);
        render(w);
    });
    load(emit);
}

/// Sam krok połączenia konta Spotify, dla katalogu w wyszukiwarce; po połączeniu okno się zamyka.
pub fn open_connect() {
    open_move(None);
    with_window(|w| {
        let mv = w.global::<Mv>();
        mv.set_step("spotify".into());
        mv.set_connecting(true);
    });
}

fn connect_fields(w: &AppWindow) {
    let mv = w.global::<Mv>();
    mv.set_client_id(spotify::client_id().into());
    mv.set_waiting(false);
    mv.set_unreadable(
        spotify::unreadable()
            .map(|e| fill("pmSpotifyUnreadable", &[("err", e)]))
            .unwrap_or_default()
            .into(),
    );
    mv.set_client_help(fill("pmSpotifyClientHelp", &[("uri", spotify::REDIRECT_URI.into())]).into());
}

/// Otwarta playlista z menedżera na nowej prywatnej playliście Spotify.
pub fn open_export(name: String, description: String, entries: &[Value]) {
    if exporting() {
        return;
    }
    let songs = entries
        .iter()
        .map(|e| Src { title: s(e, "title"), artist: s(e, "artist"), duration_sec: e["durationSec"].as_f64() })
        .collect();
    with_window(|w| {
        UI.with(|u| {
            *u.borrow_mut() = Ui {
                export: Some(Export { name, description, songs, ..Export::default() }),
                ..Ui::default()
            }
        });
        let mv = w.global::<Mv>();
        mv.set_mode("export".into());
        mv.set_error(SharedString::new());
        mv.set_connected(spotify::connected());
        connect_fields(w);
        mv.set_open(true);
        render(w);
    });
}

/// Trwa zapis na Spotify: okno zostaje otwarte, bo jego wynik nie ma innego miejsca.
fn exporting() -> bool {
    UI.with(|u| u.borrow().export.as_ref().is_some_and(|e| e.phase == 1))
}

fn close(w: &AppWindow) {
    if exporting() {
        return;
    }
    w.global::<Mv>().set_open(false);
    // okładki propozycji schodzą z pamięci razem z oknem
    UI.with(|u| *u.borrow_mut() = Ui::default());
}

fn rows_of(view: (f32, f32), row_h: f32, n: usize) -> (usize, usize) {
    let (top, h) = view;
    let from = ((top / row_h).floor().max(0.0) as usize).saturating_sub(8).min(n);
    let to = (((top + h.max(400.0)) / row_h).ceil() as usize + 8).min(n);
    (from, to)
}

fn lines(w: &AppWindow, list: Vec<(String, String)>) {
    let mv = w.global::<Mv>();
    let view = UI.with(|u| u.borrow().lines);
    let (from, to) = rows_of(view, LINE_H, list.len());
    mv.set_missing_count(list.len() as i32);
    let rows: Vec<MvLine> = list[from..to]
        .iter()
        .enumerate()
        .map(|(k, (t, a))| MvLine { text: t.into(), sub: a.into(), y: (from + k) as f32 * LINE_H })
        .collect();
    mv.set_missing(ModelRc::new(VecModel::from(rows)));
}

// wysokość fieldsetu: legenda, propozycje po 46 px, „Pomiń” i odstęp pod spodem
fn doubt_h(options: usize) -> f32 {
    4.0 + 30.0 + options as f32 * 46.0 + 34.0 + 8.0 + 2.0 + 10.0
}

fn render(w: &AppWindow) {
    let mv = w.global::<Mv>();
    let px = (36.0 * w.window().scale_factor()).round() as u32;
    if let Some(want) = UI.with(|u| u.borrow().export.is_some()).then(|| render_export(w)) {
        return want;
    }
    UI.with(|u| {
        let u = u.borrow();
        let offers: Vec<MvOffer> = u
            .offers
            .iter()
            .enumerate()
            .map(|(i, o)| MvOffer {
                name: if o.name.is_empty() { "Spotify".into() } else { o.name.as_str().into() },
                total: match (o.app, o.total) {
                    (app, Some(t)) if !app.is_empty() => format!("{app} · {t}"),
                    (app, None) => app.to_string(),
                    (_, Some(t)) => t.to_string(),
                }
                .into(),
                on: !u.off.contains(&i),
            })
            .collect();
        let chosen: Vec<&Offer> = u.offers.iter().enumerate().filter(|(i, _)| !u.off.contains(i)).map(|(_, o)| o).collect();
        let searched = chosen.iter().filter(|o| o.app.is_empty());
        let total: u64 = searched.map(|o| o.total.unwrap_or(0)).sum();
        // jedno wyszukanie z przerwą trwa niecałą sekundę
        let min = ((total as f64 * 0.8) / 60.0).ceil() as u64;
        let known = chosen.iter().any(|o| !o.app.is_empty());
        mv.set_time_hint(if known { String::new() } else { fill("moveTime", &[("min", min.to_string())]) }.into());
        mv.set_can_start(!chosen.is_empty());
        mv.set_offers(ModelRc::new(VecModel::from(offers)));
        mv.set_armed(u.armed > 0);
    });
    let snapshot = job().clone();
    let running = RUNNING.load(Ordering::SeqCst);
    mv.set_running(running);
    let Some(j) = snapshot else {
        mv.set_phase(SharedString::new());
        return;
    };
    mv.set_phase(j.phase.as_str().into());
    mv.set_note(j.note.clone().unwrap_or_default().into());
    match j.phase.as_str() {
        "done" => {
            let rows: Vec<MvLine> = j
                .lists
                .iter()
                .map(|l| {
                    let moved = songs_of(&j, l).len().saturating_sub(l.failed.unwrap_or(0));
                    MvLine { text: l.name.as_str().into(), sub: format!("{moved} / {}", l.songs.len()).into(), y: 0.0 }
                })
                .collect();
            mv.set_rows(ModelRc::new(VecModel::from(rows)));
            let missing: Vec<(String, String)> = j
                .songs
                .iter()
                .filter(|s| !s.hit.as_ref().is_some_and(Value::is_object))
                .map(|s| (s.title.clone(), s.artist.clone()))
                .collect();
            let moved = (j.songs.len() - missing.len()).to_string();
            mv.set_done_text(fill("moveDone", &[("moved", moved), ("total", j.songs.len().to_string())]).into());
            mv.set_missing_title(tr("pmSpotifyNotOnYtm").into());
            lines(w, missing);
        }
        "review" => {
            let doubts: Vec<&Song> = j.songs.iter().filter(|s| s.options.is_some()).collect();
            let mut ys = Vec::with_capacity(doubts.len());
            let mut y = 0.0;
            for d in &doubts {
                ys.push(y);
                y += doubt_h(d.options.as_ref().map_or(0, Vec::len));
            }
            mv.set_doubts_h(y);
            let view = UI.with(|u| u.borrow().view);
            let (top, h) = (view.0, view.1.max(400.0));
            let from = ys.partition_point(|&dy| dy < top - 400.0);
            let to = ys.partition_point(|&dy| dy < top + h + 400.0);
            let mut want: Vec<String> = Vec::new();
            let shown: Vec<MvDoubt> = (from..to)
                .map(|k| {
                    let d = doubts[k];
                    let opts = d.options.as_deref().unwrap_or_default();
                    let pick = d.hit.as_ref().filter(|h| h.is_object()).map(|h| s(h, "id"));
                    let opts: Vec<MvOpt> = opts
                        .iter()
                        .map(|o| {
                            let url = s(o, "cover");
                            let cover = UI.with(|u| u.borrow().covers.get(&url).cloned());
                            if !url.is_empty() {
                                want.push(url);
                            }
                            MvOpt {
                                title: s(o, "title").into(),
                                artist: s(o, "artist").into(),
                                dur: fmt_time(o["durationSec"].as_f64()).into(),
                                has_cover: cover.is_some(),
                                cover: cover.unwrap_or_default(),
                                on: pick.as_deref() == Some(s(o, "id").as_str()),
                            }
                        })
                        .collect();
                    MvDoubt {
                        at: k as i32,
                        title: d.title.as_str().into(),
                        artist: d.artist.as_str().into(),
                        dur: fmt_time(d.duration_sec).into(),
                        opts: ModelRc::new(VecModel::from(opts)),
                        skip: pick.is_none(),
                        y: ys[k],
                        h: doubt_h(d.options.as_ref().map_or(0, Vec::len)) - 10.0,
                    }
                })
                .collect();
            mv.set_doubts(ModelRc::new(VecModel::from(shown)));
            covers(want, px);
        }
        _ => {
            let matching = j.phase == "matching";
            let searched: Vec<&Song> = j.songs.iter().filter(|s| s.hit.is_some()).collect();
            let (done, total) = if matching {
                (searched.len(), j.songs.len())
            } else {
                (
                    j.lists.iter().map(|l| l.saved.unwrap_or(0)).sum(),
                    j.lists.iter().map(|l| songs_of(&j, l).len()).sum(),
                )
            };
            mv.set_progress(done as f32 / total.max(1) as f32);
            let key = if matching { "pmSpotifyFinding" } else { "moveSaving" };
            mv.set_progress_text(fill(key, &[("done", done.to_string()), ("total", total.to_string())]).into());
            let check = searched.iter().filter(|s| s.options.is_some()).count();
            let missing = searched.iter().filter(|s| s.hit == Some(Value::Null) && s.options.is_none()).count();
            mv.set_counts(fill("moveCounts", &[("check", check.to_string()), ("missing", missing.to_string())]).into());
            mv.set_status(tr(if running { "moveBackground" } else { "movePaused" }).into());
            let err = error().clone().filter(|_| !running);
            mv.set_job_error(
                err.map(|e| fill("moveFailed", &[("err", toast::error_text(&e))]))
                    .unwrap_or_default()
                    .into(),
            );
        }
    }
}

fn render_export(w: &AppWindow) {
    let mv = w.global::<Mv>();
    let missing = UI.with(|u| {
        let u = u.borrow();
        let Some(e) = u.export.as_ref() else { return Vec::new() };
        mv.set_ex_phase(e.phase);
        mv.set_progress(e.done as f32 / e.songs.len().max(1) as f32);
        let progress = [("done", e.done.to_string()), ("total", e.songs.len().to_string())];
        mv.set_progress_text(fill("pmSpotifyMatching", &progress).into());
        let done = [("matched", e.matched.to_string()), ("total", e.songs.len().to_string())];
        mv.set_done_text(fill("pmSpotifyDone", &done).into());
        mv.set_missing_title(tr("pmSpotifyUnmatched").into());
        e.missing
            .iter()
            .filter_map(|&i| e.songs.get(i))
            .map(|s| (s.title.clone(), s.artist.clone()))
            .collect()
    });
    lines(w, missing);
}

fn covers(want: Vec<String>, px: u32) {
    let fresh: Vec<String> = UI.with(|u| {
        let mut u = u.borrow_mut();
        let keep: HashSet<&String> = want.iter().collect();
        u.covers.retain(|k, _| keep.contains(k));
        u.asked.retain(|k| keep.contains(k));
        want.iter().filter(|w| u.asked.insert((*w).clone())).cloned().collect()
    });
    for url in fresh {
        zp::rt::spawn(async move {
            let Ok(bytes) = zp::cover_cache::get(crate::covers::cache_px(px), url.clone()).await else {
                return;
            };
            let fitted = zp::rt::heavy(move || crate::covers::fit(&bytes, px, px, 1.0)).await;
            let Ok(Some(buf)) = fitted else { return };
            let _ = slint::invoke_from_event_loop(move || {
                let live = UI.with(|u| {
                    let mut u = u.borrow_mut();
                    let live = u.asked.contains(&url);
                    if live {
                        u.covers.insert(url, Image::from_rgb8(buf));
                    }
                    live
                });
                if live {
                    with_window(render);
                }
            });
        });
    }
}

/// Jedna operacja naraz, kody błędów zamienione na teksty okna.
fn guard<T: Send + 'static>(
    fut: impl std::future::Future<Output = Result<T, String>> + Send + 'static,
    done: impl FnOnce(&AppWindow, T) + 'static,
) {
    let busy = WINDOW
        .with(|w| w.borrow().upgrade())
        .map(|w| {
            let mv = w.global::<Mv>();
            let busy = mv.get_reading();
            if !busy {
                mv.set_error(SharedString::new());
                mv.set_reading(true);
            }
            busy
        })
        .unwrap_or(true);
    if busy {
        return;
    }
    let task = zp::rt::spawn(fut);
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        with_window(|w| {
            let mv = w.global::<Mv>();
            mv.set_reading(false);
            match got {
                Ok(v) => done(w, v),
                Err(e) => {
                    let text = match e.as_str() {
                        "unsupported" => tr("pmImportUnsupported"),
                        "amazon" => tr("pmImportAmazon"),
                        "not_found" => tr("pmImportNotFound"),
                        "empty" => tr("pmImportEmpty"),
                        _ => fill("pmImportFailed", &[("err", toast::error_text(&e))]),
                    };
                    mv.set_error(text.into());
                    if e.contains("not connected") {
                        mv.set_connected(false);
                    }
                }
            }
            render(w);
        });
    });
}

fn offer(w: &AppWindow, list: Vec<Offer>, about: String, back: &str, note: String) {
    UI.with(|u| {
        let mut u = u.borrow_mut();
        u.offers = list;
        u.about = about;
        u.off.clear();
    });
    let mv = w.global::<Mv>();
    mv.set_pick_back(back.into());
    mv.set_pick_note(note.into());
    mv.set_step("pick".into());
}

/// Playlisty, historia i przełączniki innych programów z tego komputera.
fn from_apps() {
    let fut = async { zp::rt::spawn_blocking(zp::other_apps).await.map_err(|e| e.to_string()) };
    guard(fut, |w, apps| {
        if apps.is_empty() {
            w.global::<Mv>().set_error(tr("moveAppsNone").into());
            return;
        }
        let names = |all: Vec<&zp::OtherApp>| all.iter().map(|a| a.app).collect::<Vec<_>>().join(", ");
        let web = names(apps.iter().filter(|a| a.lists.is_empty() && a.plays == 0).collect());
        let note = if web.is_empty() { String::new() } else { fill("moveAppsAccount", &[("apps", web)]) };
        let about = fill("pmImportedFrom", &[("service", names(apps.iter().collect()))]);
        let mut offers = Vec::new();
        for a in apps {
            let app = a.app;
            offers.extend(a.lists.into_iter().map(|l| Offer {
                name: match l.name {
                    _ if l.liked => tr("moveLiked"),
                    n if n.is_empty() => tr("settingDownloads"),
                    n => n,
                },
                liked: l.liked,
                total: Some(l.tracks.len() as u64),
                load: Load::Known(l.tracks),
                app,
            }));
            if a.plays > 0 {
                let total = Some(a.plays as u64);
                offers.push(Offer { name: tr("libHistory"), liked: false, total, load: Load::Plays(app), app });
            }
            let (ids, labels): (Vec<_>, Vec<_>) = a
                .switches
                .into_iter()
                .filter_map(|id| Some((id, crate::settings::row_of(id).filter(|r| !r.on && !r.unavailable)?.name.to_string())))
                .unzip();
            if !ids.is_empty() {
                let name = format!("{}: {}", tr("settings"), labels.join(", "));
                offers.push(Offer { name, liked: false, total: None, load: Load::Switches(ids), app });
            }
        }
        if offers.is_empty() {
            w.global::<Mv>().set_error(note.into());
            return;
        }
        offer(w, offers, about, "start", note);
    });
}

fn src_list(v: &Value) -> Vec<Src> {
    v.as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|t| Src { title: s(t, "title"), artist: s(t, "artist"), duration_sec: t["durationSec"].as_f64() })
        .collect()
}

fn from_file(filter: &'static str) {
    let fut = async move {
        let picked = zp::rt::spawn_blocking(move || zp::pick_file_blocking(filter, &["zip", "json", "csv"]))
            .await
            .map_err(|e| e.to_string())?;
        let Some(path) = picked else { return Ok(None) };
        zp::rt::spawn_blocking(move || zp::file_lists_native(path))
            .await
            .map_err(|e| e.to_string())?
            .map(Some)
    };
    guard(fut, move |w, lists| {
        let Some(lists) = lists else { return };
        let lists = lists.as_array().cloned().unwrap_or_default();
        if lists.is_empty() {
            w.global::<Mv>().set_error(tr("moveFileEmpty").into());
            return;
        }
        let offers = lists
            .iter()
            .map(|l| {
                let liked = l["liked"].as_bool().unwrap_or(false);
                let tracks = src_list(&l["tracks"]);
                let ids: Vec<String> = serde_json::from_value(l["ids"].clone()).unwrap_or_default();
                Offer {
                    name: if liked { tr("moveLiked") } else { s(l, "name") },
                    liked,
                    total: Some(tracks.len().max(ids.len()) as u64),
                    load: if ids.is_empty() { Load::Ready(tracks) } else { Load::Ids(ids) },
                    app: "",
                }
            })
            .collect();
        let (about, back) = match filter {
            "Spotify" => (tr("pmSpotifyImportedDesc"), "spotify"),
            _ => (fill("pmImportedFrom", &[("service", filter.into())]), "takeout"),
        };
        offer(w, offers, about, back, String::new());
    });
}

fn from_account() {
    guard(spotify::playlists(), |w, lists| {
        let mut offers = vec![Offer { name: tr("moveLiked"), liked: true, total: None, load: Load::Liked, app: "" }];
        offers.extend(lists.into_iter().map(|(id, name, total)| Offer {
            name,
            liked: false,
            total: Some(total),
            load: Load::Playlist(id),
            app: "",
        }));
        offer(w, offers, tr("pmSpotifyImportedDesc"), "spotify", String::new());
    });
}

const SERVICES: [(&str, &str); 4] =
    [("spotify", "Spotify"), ("deezer", "Deezer"), ("apple", "Apple Music"), ("tidal", "TIDAL")];

fn from_link(w: &AppWindow) {
    let text = w.global::<Mv>().get_link().trim().to_string();
    if spotify::is_track_list_text(&text) {
        let tracks = spotify::parse_track_list(&text);
        if tracks.is_empty() {
            w.global::<Mv>().set_error(tr("pmImportEmpty").into());
            return;
        }
        return start(vec![(tr("pmImportListName"), false, tracks)], tr("pmImportListDesc"), None);
    }
    let can_read = spotify::can_read_playlists();
    let fut = async move {
        let mut l = zp::playlist_import_link_native(text).await?;
        // embed Spotify kończy się na 100 utworach; resztę da tylko API połączonego konta
        if l["service"] == "spotify" && l["partial"] == true && can_read {
            let full = spotify::playlist_tracks(&s(&l, "id")).await.unwrap_or_default();
            if full.len() > l["tracks"].as_array().map_or(0, Vec::len) {
                l["tracks"] = serde_json::to_value(full).unwrap_or_default();
                l["partial"] = json!(false);
            }
        }
        Ok(l)
    };
    guard(fut, |_, l| {
        let code = s(&l, "service");
        let service = SERVICES.iter().find(|(k, _)| *k == code).map_or(code.as_str(), |(_, n)| n).to_string();
        let tracks = src_list(&l["tracks"]);
        let note = (l["partial"] == true).then(|| {
            if code == "spotify" {
                tr("pmImportPartialSpotify")
            } else {
                let total = l["total"].as_u64().map_or("?".into(), |t| t.to_string());
                let got = tracks.len().to_string();
                fill("pmImportPartial", &[("got", got), ("total", total), ("service", service.clone())])
            }
        });
        let about = fill("pmImportedFrom", &[("service", service.clone())]);
        let name = Some(s(&l, "name")).filter(|n| !n.is_empty()).unwrap_or(service);
        start(vec![(name, false, tracks)], about, note);
    });
}

fn from_picked() {
    let picked: Vec<(String, bool, Load)> = UI.with(|u| {
        let u = u.borrow();
        u.offers
            .iter()
            .enumerate()
            .filter(|(i, _)| !u.off.contains(i))
            .map(|(_, o)| {
                let name = if o.name.is_empty() { "Spotify".to_string() } else { o.name.clone() };
                (name, o.liked, o.load.clone())
            })
            .collect()
    });
    // z konta Spotify utwory pobierają się dopiero teraz, po zaznaczeniu
    let fut = async move {
        let (mut lists, mut plays, mut switches, mut lost) = (Vec::new(), Vec::new(), Vec::new(), 0);
        for (name, liked, load) in picked {
            let tracks = match load {
                Load::Ready(t) => t,
                Load::Playlist(id) => spotify::playlist_tracks(&id).await?,
                Load::Liked => spotify::liked_tracks().await?,
                Load::Known(t) => {
                    lists.push((name, liked, t.into_iter().map(known).collect()));
                    continue;
                }
                Load::Ids(ids) => {
                    let mut got = Vec::new();
                    for pack in ids.chunks(50) {
                        got.extend(zp::innertube::tracks_by_id_native(pack.to_vec()).await?);
                    }
                    lost += ids.len().saturating_sub(got.len());
                    lists.push((name, liked, got.into_iter().map(known).collect()));
                    continue;
                }
                Load::Plays(app) => {
                    let work = zp::rt::spawn_blocking(move || zp::other_app_plays(app));
                    plays.push(work.await.map_err(|e| e.to_string())??);
                    continue;
                }
                Load::Switches(ids) => {
                    switches.extend(ids);
                    continue;
                }
            };
            lists.push((name, liked, tracks.into_iter().map(Song::from).collect::<Vec<_>>()));
        }
        Ok((lists, plays, switches, lost))
    };
    guard(fut, |w, (lists, plays, switches, lost)| {
        // dwa programy mogą mieć włączone to samo, a drugie przełączenie by to wyłączyło
        for id in &switches {
            if crate::settings::row_of(id).is_some_and(|r| !r.on) {
                crate::settings::toggle_entry(id);
            }
        }
        if !plays.is_empty() {
            crate::own::reset();
        }
        for p in plays.iter().filter(|p| p.added > 0) {
            crate::history::added(p);
        }
        if !lists.iter().any(|(_, _, t)| !t.is_empty()) {
            if plays.is_empty() && switches.is_empty() {
                w.global::<Mv>().set_error(tr("pmImportEmpty").into());
                return;
            }
            toast::push(&tr("moveDoneToast"), Tone::Success);
            return close(w);
        }
        let note = (lost > 0).then(|| format!("{}: {lost}", tr("pmSpotifyNotOnYtm")));
        start(lists, UI.with(|u| u.borrow().about.clone()), note);
    });
}

// ponowne „Połącz” po zamknięciu okna wypiera poprzednie czekanie, które kończy się błędem „superseded”
static ATTEMPT: AtomicU64 = AtomicU64::new(0);

fn connect(w: &AppWindow) {
    let attempt = ATTEMPT.fetch_add(1, Ordering::SeqCst) + 1;
    let mv = w.global::<Mv>();
    spotify::set_client_id(&mv.get_client_id());
    mv.set_error(SharedString::new());
    mv.set_waiting(true);
    let export = mv.get_mode() == "export";
    let task = zp::rt::spawn(spotify::connect(|url| {
        let _ = open::that_detached(url);
    }));
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        if ATTEMPT.load(Ordering::SeqCst) != attempt {
            return;
        }
        with_window(|w| {
            let mv = w.global::<Mv>();
            mv.set_waiting(false);
            match got {
                Ok(()) => {
                    mv.set_connected(if export { spotify::connected() } else { spotify::can_read_library() });
                    if mv.get_connecting() && mv.get_connected() {
                        mv.set_open(false);
                        toast::push(&tr("pmSpotifyConnected"), Tone::Success);
                    }
                    crate::spotify::changed(w);
                }
                Err(e) => {
                    let key = if export { "pmSpotifyFailed" } else { "pmImportFailed" };
                    mv.set_error(fill(key, &[("err", toast::error_text(&e))]).into());
                }
            }
            render(w);
        });
    });
}

fn export_start(w: &AppWindow) {
    let Some((name, description, songs)) = UI.with(|u| {
        let mut u = u.borrow_mut();
        let e = u.export.as_mut().filter(|e| e.phase != 1)?;
        e.phase = 1;
        e.done = 0;
        Some((e.name.clone(), e.description.clone(), e.songs.clone()))
    }) else {
        return;
    };
    w.global::<Mv>().set_error(SharedString::new());
    render(w);
    let task = zp::rt::spawn(async move {
        spotify::export(&name, &description, &songs, |done, _| {
            let _ = slint::invoke_from_event_loop(move || {
                UI.with(|u| {
                    if let Some(e) = u.borrow_mut().export.as_mut() {
                        e.done = done;
                    }
                });
                with_window(render);
            });
        })
        .await
    });
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        with_window(|w| {
            let mv = w.global::<Mv>();
            UI.with(|u| {
                let mut u = u.borrow_mut();
                let Some(e) = u.export.as_mut() else { return };
                match got {
                    Ok((url, matched, missing)) => {
                        e.phase = 2;
                        e.url = url;
                        e.matched = matched;
                        e.missing = missing;
                    }
                    Err(err) => {
                        e.phase = 0;
                        mv.set_error(fill("pmSpotifyFailed", &[("err", toast::error_text(&err))]).into());
                        if err.contains("not connected") {
                            mv.set_connected(false);
                        }
                    }
                }
            });
            render(w);
        });
    });
}

fn cancel(w: &AppWindow) {
    let armed = UI.with(|u| u.borrow().armed);
    if armed > 0 {
        UI.with(|u| u.borrow_mut().armed = 0);
        drop_job();
        return;
    }
    let token = now_secs().max(1);
    UI.with(|u| u.borrow_mut().armed = token);
    render(w);
    slint::Timer::single_shot(Duration::from_secs(3), move || {
        let reset = UI.with(|u| {
            let mut u = u.borrow_mut();
            let same = u.armed == token;
            if same {
                u.armed = 0;
            }
            same
        });
        if reset {
            with_window(render);
        }
    });
}

fn choose(at: usize, option: i32) {
    if let Some(j) = job().as_mut() {
        if let Some(song) = j.songs.iter_mut().filter(|s| s.options.is_some()).nth(at) {
            let pick = usize::try_from(option)
                .ok()
                .and_then(|o| song.options.as_ref()?.get(o).cloned());
            song.hit = Some(pick.unwrap_or(Value::Null));
        }
    }
    emit();
    persist();
}

fn take_first() {
    if let Some(j) = job().as_mut() {
        for song in &mut j.songs {
            if !song.hit.as_ref().is_some_and(Value::is_object) {
                song.hit = Some(song.options.as_ref().and_then(|o| o.first().cloned()).unwrap_or(Value::Null));
            }
        }
    }
    emit();
    persist();
}

fn save_review() {
    if let Some(j) = job().as_mut() {
        j.phase = "saving".into();
    }
    run();
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let mv = w.global::<Mv>();
    let weak = w.as_weak();
    let on = move |f: fn(&AppWindow)| {
        let weak = weak.clone();
        move || {
            if let Some(w) = weak.upgrade() {
                f(&w);
            }
        }
    };
    mv.on_close(on(close));
    mv.on_turned(on(crate::veil::all));
    mv.on_from_file(on(|w| {
        let takeout = w.global::<Mv>().get_step() == "takeout";
        from_file(if takeout { "Google Takeout" } else { "Spotify" })
    }));
    mv.on_from_apps(on(|_| from_apps()));
    mv.on_from_account(on(|_| from_account()));
    mv.on_from_link(on(from_link));
    mv.on_from_picked(on(|_| from_picked()));
    mv.on_connect(on(connect));
    mv.on_disconnect(on(|w| {
        spotify::disconnect();
        w.global::<Mv>().set_connected(false);
        render(w);
        crate::spotify::changed(w);
    }));
    mv.on_pause(on(|_| pause()));
    mv.on_resume(on(|_| run()));
    mv.on_cancel(on(cancel));
    mv.on_finish(on(|w| {
        let made = only_list();
        drop_job();
        close(w);
        if let Some(id) = made {
            crate::library::open_pin(w, &json!({ "id": id }));
        }
    }));
    mv.on_take_first(on(|_| take_first()));
    mv.on_save_review(on(|_| save_review()));
    mv.on_export_start(on(export_start));
    mv.on_export_open(on(|_| {
        let url = UI.with(|u| u.borrow().export.as_ref().map(|e| e.url.clone()));
        if let Some(url) = url {
            let _ = open::that_detached(url);
        }
    }));
    mv.on_privacy_page(|| {
        let _ = open::that_detached("https://www.spotify.com/account/privacy/");
    });
    mv.on_choose(|at, option| choose(at.max(0) as usize, option));
    let weak = w.as_weak();
    mv.on_toggle(move |i| {
        UI.with(|u| {
            let mut u = u.borrow_mut();
            let i = i.max(0) as usize;
            if !u.off.remove(&i) {
                u.off.insert(i);
            }
        });
        if let Some(w) = weak.upgrade() {
            render(&w);
        }
    });
    let weak = w.as_weak();
    mv.on_go(move |step| {
        let Some(w) = weak.upgrade() else { return };
        let mv = w.global::<Mv>();
        mv.set_error(SharedString::new());
        // historia i pliki otwierają swoje panele w Ustawieniach, bo tam stoi ich postęp
        let page = match step.as_str() {
            "history" => Some("settings:library:play-history"),
            "files" => Some("settings:library:local-files"),
            _ => None,
        };
        match page {
            Some(p) => {
                close(&w);
                crate::onboarding::leave();
                w.global::<Nav>().invoke_go(p.into());
            }
            None => {
                mv.set_step(step);
                render(&w);
            }
        }
    });
    let weak = w.as_weak();
    mv.on_doubts_scrolled(move |top, h| {
        let moved = UI.with(|u| {
            let mut u = u.borrow_mut();
            let was = (u.view.0 / 200.0) as i64;
            u.view = (top, h);
            (top / 200.0) as i64 != was
        });
        if moved {
            if let Some(w) = weak.upgrade() {
                render(&w);
            }
        }
    });
    let weak = w.as_weak();
    mv.on_missing_scrolled(move |top, h| {
        let moved = UI.with(|u| {
            let mut u = u.borrow_mut();
            let was = rows_of(u.lines, LINE_H, usize::MAX);
            u.lines = (top, h);
            rows_of(u.lines, LINE_H, usize::MAX) != was
        });
        if moved {
            if let Some(w) = weak.upgrade() {
                render(&w);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_job_from_the_web_window_reads_back_with_null_and_missing_hits() {
        let raw = r#"{"about":"a","lists":[{"name":"L","liked":false,"songs":[0,1]}],
            "songs":[{"title":"A","artist":"X","durationSec":null,"hit":null},{"title":"B","artist":"Y"}],
            "phase":"matching"}"#;
        let j: Job = serde_json::from_str(raw).unwrap();
        assert_eq!(j.songs[0].hit, Some(Value::Null));
        assert_eq!(j.songs[1].hit, None);
        let back = serde_json::to_value(&j).unwrap();
        assert_eq!(back["songs"][0]["hit"], Value::Null);
        assert!(back["songs"][1].get("hit").is_none());
    }

    #[test]
    fn long_lists_split_but_liked_songs_stay_one_list() {
        let src = |n: usize| (0..n).map(|i| Src { title: format!("t{i}"), ..Src::default() }).collect::<Vec<_>>();
        let j = build(vec![("Big".into(), false, src(LIST_MAX + 1)), ("Liked".into(), true, src(LIST_MAX + 1))], "a".into(), None);
        let names: Vec<&str> = j.lists.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["Big", "Big (2)", "Liked"]);
        assert_eq!((j.lists[1].songs.len(), j.lists[2].songs.len(), j.songs.len()), (1, LIST_MAX + 1, LIST_MAX + 1));
    }

    #[test]
    fn songs_with_an_id_are_not_searched_again() {
        let t = |id: &str| known(json!({ "id": id, "title": "One", "artist": "Ann", "durationSec": 60.0 }));
        let j = build(vec![("L".into(), false, vec![t("a"), t("b"), t("a")])], "a".into(), None);
        assert_eq!((j.songs.len(), &j.lists[0].songs), (2, &vec![0, 1]));
        assert!(j.songs.iter().all(|s| s.hit.is_some()));
        assert_eq!(songs_of(&j, &j.lists[0]).len(), 2);
    }

    #[test]
    fn songs_of_skips_misses_and_repeats() {
        let hit = |id: &str| Some(json!({ "id": id }));
        let j = Job {
            songs: vec![
                Song { hit: hit("a"), ..Song::default() },
                Song { hit: Some(Value::Null), ..Song::default() },
                Song { hit: hit("a"), ..Song::default() },
                Song { hit: hit("b"), ..Song::default() },
            ],
            ..Job::default()
        };
        let l = List { songs: vec![0, 1, 2, 3, 9], ..List::default() };
        let ids: Vec<String> = songs_of(&j, &l).iter().map(|t| s(t, "id")).collect();
        assert_eq!(ids, ["a", "b"]);
    }
}
