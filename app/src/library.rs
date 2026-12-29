// Biblioteka: działy, listy, kolekcje, półki z tego komputera i zaznaczanie.
pub(crate) use crate::ago::tracks_label;
use crate::covers::{self, Size};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Lib, LibChip, LibDlg, LibGroup, LibRow, LibTile, MenuItem, Nav, Now};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use unicode_normalization::UnicodeNormalization;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib as zp;

/// LIBRARY_CATEGORIES: id, klucz podpisu i czy bez konta znika.
pub(crate) const CATS: [(&str, &str, bool); 15] = [
    ("landing", "libAll", false),
    ("playlists", "libPlaylists", false),
    ("favorites", "favs", false),
    ("songs", "libSongs", true),
    ("albums", "libAlbums", false),
    ("artists", "libArtists", false),
    ("subscriptions", "libSubscriptions", true),
    ("podcasts", "libPodcasts", false),
    ("uploads", "libUploads", true),
    ("collections", "libCollectionsTags", false),
    ("downloads", "settingDownloads", false),
    ("local", "libLocal", false),
    ("server", "ownServer", false),
    ("history", "libHistory", false),
    ("spotify", "libSpotify", false),
];

/// Zakładka pokazuje się z kontem YouTube, gdy go wymaga, Spotify po połączeniu, a podcasty, póki nie są ukryte.
pub(crate) fn has_cat(w: &AppWindow, id: &str, account: bool, authed: bool) -> bool {
    (authed || !account)
        && (id != "spotify" || crate::spotify::ready(w))
        && (id != "podcasts" || !zp::filters::hide_podcasts())
}

/// Konto Spotify doszło albo znikło: zakładka razem z nim.
pub fn spotify_changed(w: &AppWindow) {
    let (open, here) = ST.with(|s| (s.borrow().open, s.borrow().cat == "spotify"));
    match (open, here) {
        (true, true) => load(w),
        (true, false) => render(w),
        _ => {}
    }
}

const GUEST_KEY: &str = "zenith_guest_library";
const SHELF_KEY: &str = "zenith.playlistFolders";
const MAX_PINS: usize = 6;
// wiersz wyniku 68 px, tytuł sekcji 8 + 22 + 10, odstęp sekcji 28; wiersz listy utworów 7 + 44 + 7
const SEC_ROW: f32 = 68.0;
const SEC_HEAD: f32 = 40.0;
const SEC_GAP: f32 = 28.0;
const TRACK_ROW: f32 = 58.0;
const KEEP: usize = 40;
// siatka okładek: najmniejsza karta jak w Odkrywaj, a pod okładką po dwie linie tytułu i podpisu z odstępami CardView
const CARD_W: f32 = 170.0;
const CARD_TEXT: f32 = 102.0;
const CARD_PAD: f32 = 10.0;
const SORTS: [&str; 7] = ["order", "title", "artist", "album", "time", "plays", "recent"];
// pierwszy ekran od razu, reszta jednym zapytaniem
const FIRST_ROWS: u32 = 200;
const LOCAL_PAGE: u32 = 5000;
// albumy ponad ten limit znajduje tylko wyszukiwarka; przewijana lista z serwera, gdyby komuś zabrakło
const SERVER_ALBUMS: usize = 5000;
// tyle pierwszych pozycji sekcji zostaje w pamięci zakładki; resztę doczytuje tło
const KEPT: usize = 300;
// numer bieżącego wczytywania dla wątków roboczych; starsze odpowiedzi tylko kończą pracę
static REQ: AtomicU64 = AtomicU64::new(0);

/// Widok zakładki własnego serwera na jego rodzaj listy i klucz podpisu.
fn server_view(cat: &str) -> Option<(&'static str, &'static str)> {
    Some(match cat {
        "server" => ("albums", "libAlbums"),
        "serverArtists" => ("artists", "libArtists"),
        "serverPlaylists" => ("playlists", "libPlaylists"),
        "serverStarred" => ("starred", "favs"),
        _ => return None,
    })
}

/// Karty z plików na dysku obok listy utworów „Na tym komputerze”.
fn local_view(cat: &str) -> Option<&'static str> {
    match cat {
        "localAlbums" => Some("albums"),
        "localArtists" => Some("artists"),
        "localFolders" => Some("folders"),
        _ => None,
    }
}

fn is_own(cat: &str) -> bool {
    matches!(
        cat,
        "favorites" | "collections" | "downloads" | "local" | "heard" | "spotify"
    ) || server_view(cat).is_some()
        || local_view(cat).is_some()
}

/// Klucze napisów pustych działów.
fn empty_key(cat: &str) -> &'static str {
    match cat {
        "playlists" => "libEmptyPlaylists",
        "favorites" => "favsEmptyDesc",
        "songs" => "libEmptySongs",
        "albums" => "libEmptyAlbums",
        "artists" => "libEmptyArtists",
        "subscriptions" => "libEmptySubscriptions",
        "podcasts" => "libEmptyPodcasts",
        "uploads" | "uploadAlbums" => "libEmptyUploads",
        "collections" => "libLocalEmpty",
        "downloads" => "settingDownloadsDesc",
        "local" | "localAlbums" | "localArtists" | "localFolders" => "libEmptyLocal",
        "server" | "serverArtists" | "serverPlaylists" | "serverStarred" => "libEmptyServer",
        "history" | "heard" => "libEmptyHistory",
        _ => "libraryNoItems",
    }
}

/// Zakładki, które są jedną listą utworów.
fn track_list(cat: &str) -> Option<(&'static str, &'static str)> {
    match cat {
        "favorites" => Some(("__favorites", "favs")),
        "songs" => Some(("__songs", "libSongs")),
        "downloads" => Some(("__downloads", "settingDownloads")),
        "local" => Some(("__local", "libLocal")),
        "serverStarred" => Some(("__server", "favs")),
        "uploads" => Some(("__uploads", "libUploads")),
        _ => None,
    }
}

#[derive(Clone)]
struct ListView {
    query: String,
    by: &'static str,
    desc: bool,
    grid: bool,
}

impl ListView {
    /// Kolejność i siatka z poprzedniego razu; szukanie żyje tylko do zamknięcia programu.
    fn saved(list: &str) -> Self {
        let was = crate::sorts::get(list);
        Self {
            query: String::new(),
            by: SORTS.iter().copied().find(|b| *b == was.by).unwrap_or("order"),
            desc: was.desc,
            grid: was.grid,
        }
    }
}

/// Zakładki z samymi okładkami do otwarcia; utwory zostają listą, bo siatka nie pokazuje czasu ani albumu.
fn has_grid(cat: &str) -> bool {
    matches!(
        cat,
        "playlists" | "albums" | "artists" | "subscriptions" | "uploadAlbums" | "spotify"
    ) || local_view(cat).is_some()
        || (server_view(cat).is_some() && cat != "serverStarred")
}

/// Utwór listy jako tekst JSON: `Value` zajmuje ok. 2,3 KB, tekst ok. 0,4 KB, a lista miewa 10 000 pozycji.
/// Pola obok tekstu wystarczają do filtra i nagłówka, więc cała lista nie rozpakowuje się przy każdej literze.
#[derive(Clone)]
struct Packed {
    text: Arc<str>,
    find: Arc<str>,
    secs: f64,
    track: bool,
    // utwór z YouTube, więc można go pobrać
    save: bool,
}

impl Packed {
    fn of(t: &Value) -> Self {
        let find = fold(&format!("{} {} {}", s(t, "title"), s(t, "artist"), s(t, "album")));
        Packed {
            text: t.to_string().into(),
            find: find.into(),
            secs: t["durationSec"].as_f64().unwrap_or(0.0),
            track: t["type"] == "track",
            save: crate::playerview::can_download(t["id"].as_str().unwrap_or("")),
        }
    }

    fn value(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_default()
    }
}

fn values(items: &[Packed]) -> Vec<Value> {
    items.iter().map(Packed::value).collect()
}

/// Po jednym utworze, bo drzewo z 10 000 to ponad 20 MB; None, gdy nikt już na tę listę nie patrzy.
fn pack_each<T: serde::Serialize>(rows: Vec<T>, req: u64, to: fn(&Value) -> Value) -> Option<Vec<Packed>> {
    let one = |r: T| {
        let v = serde_json::to_value(r).unwrap_or_default();
        (REQ.load(AtomicOrdering::Relaxed) == req).then(|| Packed::of(&to(&v)))
    };
    rows.into_iter().map(one).collect()
}

// krótsze listy zostają w `sections` jako Value, bo pakowanie oszczędza tam najwyżej 1 MB
const PACK_FROM: usize = 500;

/// Utwory jedynej długiej sekcji leżą między rysowaniami w `St::long`, a jej „items” jest puste.
fn pack(st: &mut St) {
    let [sec] = &mut st.sections[..] else { return };
    if let Some(items) = sec["items"].as_array().filter(|i| i.len() >= PACK_FROM) {
        st.long = items.iter().map(Packed::of).collect();
        sec["items"].take();
    }
}

fn unpack(st: &mut St) {
    let long = std::mem::take(&mut st.long);
    if let Some(sec) = st.sections.first_mut().filter(|_| !long.is_empty()) {
        sec["items"] = values(&long).into();
    }
}

#[derive(Default)]
struct St {
    cat: String,
    view: String,
    open: bool,
    /// ostatnie wczytanie nic nie zmieniło
    same: bool,
    authed: bool,
    expired: bool,
    loading: bool,
    error: String,
    sections: Vec<Value>,
    long: Vec<Packed>,
    req: u64,
    likes: Vec<Value>,
    likes_at: Option<Instant>,
    collections: Vec<Value>,
    tags: Vec<Value>,
    // wyszukiwanie i kolejność każdej listy zostają po powrocie
    views: HashMap<String, ListView>,
    list: String,
    // przeliczone przez render
    page: Option<(String, String)>,
    // wiersz dla „Od utworu N”
    resume: Option<usize>,
    // wszystkie utwory strony w kolejności źródła, tylko przy wyszukiwaniu; bez niego to te same co `rows`
    all: Vec<Packed>,
    rows: Vec<Packed>,
    owner: Vec<usize>,
    titles: Vec<String>,
    mixed: Vec<bool>,
    tops: Vec<f32>,
    heads: HashMap<usize, String>,
    plays: HashMap<String, (i64, Option<i64>)>,
    picked: BTreeSet<usize>,
    anchor: usize,
    thumbs: HashMap<String, Image>,
    asked: HashSet<String>,
    window: (usize, usize),
    /// adresy okładek wierszy w oknie: każda gotowa rozpakowywała je wszystkie w trakcie przewijania
    urls: Vec<String>,
    vis: (f32, f32),
    width: f32,
    // siatka okładek: kolumny (0 to lista) i szerokość karty
    cols: usize,
    card_w: f32,
    // rozmiar okładek w `thumbs`; w trakcie zmiany szerokości okna zostaje stary
    px: u32,
    resizing: bool,
    armed: u64,
    cover: String,
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::new(RefCell::new(St { cat: "landing".into(), ..St::default() }));
    static ROWS: Rc<VecModel<LibRow>> = Rc::new(VecModel::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static SPARE: crate::rows::Spare = crate::rows::Spare::default();
    /// z czego powstały chipy, które stoją na stronie
    static CHIPS: RefCell<String> = RefCell::default();
    static AHEAD: RefCell<Option<Ahead>> = const { RefCell::new(None) };
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

impl St {
    /// Wiersze widoku z zapasem; w siatce cały rząd ma to samo miejsce, a okno zaczyna się od jego pierwszej karty.
    fn range(&self) -> (usize, usize) {
        let ((top, h), spare) = (self.vis, SPARE.with(crate::rows::Spare::px));
        // strona bez pierwszego układu nie zna jeszcze swojej wysokości
        let h = if h > 0.0 { h } else { 800.0 };
        let from = self.tops.partition_point(|&t| t <= top - spare - SEC_HEAD).saturating_sub(1);
        let from = self.tops.get(from).map_or(from, |y| self.tops.partition_point(|t| t < y));
        (from, self.tops.partition_point(|&t| t < top + h + spare))
    }

    fn cover_url(&self, t: &Value) -> String {
        covers::url(t, if self.cols > 0 { Size::Medium } else { Size::Small })
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

/// Bez znaków diakrytycznych i wielkości liter; „ł” nie rozkłada się w NFD.
pub fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
        .replace('ł', "l")
        .replace('ø', "o")
}

enum Field {
    Text(Vec<u8>),
    Num(f64),
}

/// Pola do kolejności, czytane z tekstu bez budowania drzewa całego utworu.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Keys {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    own: Option<Own>,
}

#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct Own {
    plays: Option<f64>,
    last: Option<f64>,
}

fn field(t: &Packed, by: &str) -> Option<Field> {
    let num = |v: Option<f64>| v.filter(|n| *n != 0.0).map(Field::Num);
    if by == "time" {
        return num(Some(t.secs));
    }
    let k: Keys = serde_json::from_str(&t.text).unwrap_or_default();
    let own = k.own.unwrap_or_default();
    let text = match by {
        "title" => k.title,
        "artist" => k.artist,
        "album" => k.album,
        "plays" => return num(own.plays),
        "recent" => return num(own.last),
        _ => None,
    };
    text.filter(|v| !v.is_empty()).map(|v| Field::Text(crate::collate::key(&v)))
}

/// Wiersze bez pola idą na koniec w obie strony; przy odsłuchach zwykła kolejność to największe.
fn sort_list(mut items: Vec<Packed>, by: &str, desc: bool) -> Vec<Packed> {
    if by == "order" {
        if desc {
            items.reverse();
        }
        return items;
    }
    let flip = desc != matches!(by, "plays" | "recent");
    let keys = |part: &[Packed]| part.iter().map(|t| field(t, by)).collect::<Vec<_>>();
    // klucze 10 000 utworów to ok. 60 ms, a czeka na nie wątek okna
    let part = items.len().div_ceil(4).max(1000);
    let keys: Vec<_> = std::thread::scope(|s| {
        let rest: Vec<_> = items.chunks(part).skip(1).map(|p| s.spawn(move || keys(p))).collect();
        let first = keys(&items[..part.min(items.len())]);
        first.into_iter().chain(rest.into_iter().flat_map(|p| p.join().expect("klucze sortowania"))).collect()
    });
    let mut out: Vec<_> = keys.into_iter().zip(items).collect();
    out.sort_by(|(x, _), (y, _)| match (x, y) {
        (None, None) => Ordering::Equal,
        (None, _) => Ordering::Greater,
        (_, None) => Ordering::Less,
        (Some(a), Some(b)) => {
            let o = match (a, b) {
                (Field::Num(a), Field::Num(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
                (Field::Text(a), Field::Text(b)) => a.cmp(b),
                _ => Ordering::Equal,
            };
            if flip {
                o.reverse()
            } else {
                o
            }
        }
    });
    out.into_iter().map(|(_, t)| t).collect()
}

/// Kolejność wykonawców według języka aplikacji; utwory jednego (także „feat.”) zostają albumami, jak przyszły.
fn by_artist(mut items: Vec<Packed>) -> Vec<Packed> {
    items.sort_by_cached_key(|t| {
        let k: Keys = serde_json::from_str(&t.text).unwrap_or_default();
        crate::collate::key(&zp::artist_key(&k.artist.unwrap_or_default()))
    });
    items
}

/// Każde słowo zapytania w tytule, wykonawcy albo albumie.
fn filter_list(mut items: Vec<Packed>, query: &str) -> Vec<Packed> {
    let q = fold(query);
    let words: Vec<&str> = q.split_whitespace().collect();
    items.retain(|t| words.iter().all(|w| t.find.contains(w)));
    items
}

fn is_video(id: &str) -> bool {
    id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Tylko utwory dają się zaznaczyć.
pub(crate) fn is_track_row(t: &Value) -> bool {
    is_video(t["id"].as_str().unwrap_or("")) && t["type"].as_str().is_none_or(|k| k == "track")
}

fn bare(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

thread_local! {
    // zapis idzie w tle, więc odczyt zaraz po nim musi widzieć nowy stan, nie bazę
    static SHELF: RefCell<Option<Value>> = const { RefCell::new(None) };
}

/// Foldery, przypięcia, ukryte i własna kolejność playlist.
pub fn shelf() -> Value {
    if let Some(v) = SHELF.with(|c| c.borrow().clone()) {
        return v;
    }
    let v = zp::prefs::value(SHELF_KEY)
        .and_then(|v| serde_json::from_str::<Value>(&v).ok())
        .filter(|v| v["folders"].is_array() && v["assign"].is_object())
        .unwrap_or_else(|| json!({ "folders": [], "assign": {} }));
    SHELF.with(|c| *c.borrow_mut() = Some(v.clone()));
    v
}

pub fn shelf_save(v: &Value) {
    SHELF.with(|c| *c.borrow_mut() = Some(v.clone()));
    zp::prefs::put_later(SHELF_KEY, v.to_string());
}

fn has_id(list: &Value, id: &str) -> bool {
    list.as_array().is_some_and(|l| {
        l.iter().any(|x| {
            let x = x.as_str().or(x["id"].as_str()).unwrap_or("");
            bare(x) == bare(id)
        })
    })
}

pub fn is_pinned(sh: &Value, id: &str) -> bool {
    has_id(&sh["pins"], id)
}

pub fn is_hidden(sh: &Value, id: &str) -> bool {
    has_id(&sh["hidden"], id)
}

/// None, gdy przypiętych jest już komplet.
pub fn toggle_pin(sh: &Value, item: &Value) -> Option<Value> {
    let id = s(item, "id");
    let mut next = sh.clone();
    let mut pins = sh["pins"].as_array().cloned().unwrap_or_default();
    if is_pinned(sh, &id) {
        pins.retain(|p| bare(p["id"].as_str().unwrap_or("")) != bare(&id));
    } else if pins.len() >= MAX_PINS {
        return None;
    } else {
        let mut p = serde_json::Map::new();
        for k in ["id", "type", "title", "artist", "cover"] {
            p.insert(k.into(), item.get(k).cloned().unwrap_or(json!("")));
        }
        // kafelek z „Ostatnio słuchane” niesie okładkę utworu, nie zdjęcie wykonawcy
        if item["type"] == "artist" {
            p.insert("cover".into(), covers::url(item, Size::Medium).into());
        }
        pins.push(Value::Object(p));
    }
    next["pins"] = Value::Array(pins);
    Some(next)
}

pub fn pin_and_tell(item: &Value) {
    match toggle_pin(&shelf(), item) {
        Some(next) => {
            shelf_save(&next);
            shelf_changed();
        }
        None => toast::push(&tr("pinsFull"), Tone::Info),
    }
}

/// Lista spoza własnej kolejności staje na górze.
fn arrange(sh: &Value, items: &[Value]) -> Vec<Value> {
    let Some(order) = sh["order"].as_array() else {
        return items.to_vec();
    };
    let pos: HashMap<&str, i64> = order
        .iter()
        .enumerate()
        .filter_map(|(i, x)| Some((x.as_str()?, i as i64)))
        .collect();
    let at = |x: &Value| *pos.get(bare(x["id"].as_str().unwrap_or(""))).unwrap_or(&-1);
    let mut out = items.to_vec();
    out.sort_by_key(at);
    out
}

/// Przypięte na górze, ukryte playlisty znikają; listy utworów zostają jak są.
fn arrange_library(sh: &Value, sections: &[Value], cat: &str) -> Vec<Value> {
    let pins = sh["pins"].as_array().cloned().unwrap_or_default();
    let quiet = pins.is_empty()
        && sh["hidden"].as_array().is_none_or(Vec::is_empty)
        && sh["order"].is_null();
    let tracks = sections
        .iter()
        .all(|x| x["items"][0]["type"].as_str() == Some("track"));
    if quiet || tracks {
        return sections.to_vec();
    }
    let rank = |x: &Value| {
        let id = x["id"].as_str().unwrap_or("");
        pins.iter()
            .position(|p| bare(p["id"].as_str().unwrap_or("")) == bare(id))
            .unwrap_or(MAX_PINS)
    };
    sections
        .iter()
        .filter_map(|sec| {
            let seen: Vec<Value> = sec["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|x| {
                    x["type"] != "playlist" || !is_hidden(sh, x["id"].as_str().unwrap_or(""))
                })
                .cloned()
                .collect();
            let mut items = if cat == "playlists" {
                arrange(sh, &seen)
            } else {
                seen
            };
            if cat != "landing" {
                items.sort_by_key(rank);
            }
            let mut sec = sec.clone();
            sec["items"] = Value::Array(items);
            Some(sec).filter(|s| s["items"].as_array().is_some_and(|i| !i.is_empty()))
        })
        .collect()
}

/// Zapisane tutaj przed polubionymi na koncie, każdy utwór raz.
pub(crate) fn merge_favorites(local: &[Value], account: &[Value]) -> Vec<Value> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in local.iter().chain(account) {
        let id = s(t, "id");
        let kind = t["type"].as_str();
        if id.is_empty() || kind.is_some_and(|k| k != "track") || !seen.insert(id) {
            continue;
        }
        let mut t = t.clone();
        t["type"] = json!("track");
        out.push(t);
    }
    out
}

/// Zapisane bez konta, od ostatnio zapisanego.
pub fn guest_saved() -> Vec<Value> {
    let all: Value = zp::prefs::value(GUEST_KEY)
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default();
    let mut out: Vec<Value> = all
        .as_object()
        .into_iter()
        .flatten()
        .map(|(_, v)| v.clone())
        .collect();
    out.reverse();
    out
}

/// Sekcje gościa bez historii, która czyta bazę osobno.
fn guest_sections(cat: &str, favorites: Vec<Value>) -> Vec<Value> {
    let all = guest_saved();
    let of = |kind: &str, title: String| {
        let items: Vec<Value> = all.iter().filter(|x| x["type"] == kind).cloned().collect();
        json!({ "title": title, "items": items })
    };
    let shown = match cat {
        "landing" => vec![
            of("playlist", tr("libPlaylists")),
            of("album", tr("libAlbums")),
            of("artist", tr("libArtists")),
            of("podcast", tr("libPodcasts")),
            json!({ "title": tr("favs"), "items": favorites }),
        ],
        "playlists" => vec![of("playlist", String::new())],
        "albums" => vec![of("album", String::new())],
        "artists" => vec![of("artist", String::new())],
        "podcasts" => vec![of("podcast", String::new())],
        _ => Vec::new(),
    };
    shown
        .into_iter()
        .filter(|s| s["items"].as_array().is_some_and(|i| !i.is_empty()))
        .collect()
}

pub fn format_bytes(n: u64) -> String {
    let point = matches!(&*zp::innertube::native_lang(), "en" | "ja" | "ko" | "zh-CN" | "zh-TW" | "th" | "hi" | "ar");
    let text = bytes(n);
    if point { text } else { text.replace('.', ",") }
}

fn bytes(n: u64) -> String {
    let f = n as f64;
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1_048_575 => format!("{:.0} KB", f / 1024.0),
        1_048_576..=1_073_741_823 => format!("{:.1} MB", f / 1_048_576.0),
        _ => format!("{:.2} GB", f / 1_073_741_824.0),
    }
}

/// Pobrany plik jako utwór listy.
pub fn download_track(d: &zp::DownloadMeta) -> Value {
    let note = format!("{} {}", d.format(), format_bytes(d.size));
    let mut t = json!({
        "id": d.id, "type": "track", "title": d.title, "artist": d.artist,
        "cover": d.cover, "note": note.trim(),
    });
    if !d.album.is_empty() {
        t["album"] = json!(d.album);
    }
    if d.duration.round() > 0.0 {
        t["durationSec"] = json!(d.duration.round());
    }
    t
}

/// Linia pod tytułem wiersza: wykonawca, odtworzenia i dopisek odcinka.
fn subtitle(t: &Value) -> String {
    let mut out = s(t, "artist");
    // YouTube podaje „wykonawca • album” jednym tekstem, a album ma w wierszu własną kolumnę
    if let Some(n) = t["album"].as_str().and_then(|a| out.strip_suffix(a)?.strip_suffix(" • ")).map(str::len) {
        out.truncate(n);
    }
    let plays = s(t, "playCount");
    if !plays.is_empty() {
        out.push_str(" • ");
        out.push_str(&plays);
    }
    if let Some(at) = t["heardAt"].as_i64() {
        out.push_str(" • ");
        out.push_str(&crate::ago::ago(at));
    }
    out + &crate::episode::note(t, false)
}

/// Rodzaj utworu wielkimi literami, bo tak wygląda plakietka.
fn type_label(t: &Value) -> String {
    let key = match (t.get("show").is_some(), t["type"].as_str().unwrap_or("")) {
        (true, _) => "typeEpisode",
        (_, "album") => "typeAlbum",
        (_, "playlist") => "typePlaylist",
        (_, "artist") => "typeArtist",
        (_, "profile") => "typeProfile",
        (_, "podcast") => "typePodcast",
        _ => "typeTrack",
    };
    zp::i18n::upper(&tr(key))
}

fn collection_of(view: &str) -> Option<i64> {
    view.strip_prefix("lib:")?.parse().ok()
}

/// Utwory własnej kolekcji `lib:ID`, tagu `tag:…` albo wszystkie („all”); None, gdy kolekcji już nie ma.
pub async fn tracks_of(view: &str) -> Option<Vec<Value>> {
    let (collection, tag) = (collection_of(view), tag_of(view).map(str::to_string));
    if collection.is_none() && tag.is_none() && view != "all" {
        return None;
    }
    let read = move || {
        if let Some(id) = collection {
            let all = serde_json::to_value(zp::lib_collections().ok()?).ok()?;
            all.as_array()?.iter().find(|c| c["id"] == id)?;
        }
        let q = zp::LibQuery { collection, tag, limit: None };
        serde_json::to_value(zp::lib_query(q).ok()?).ok()
    };
    let rows = zp::rt::spawn_blocking(read).await.ok()??;
    Some(rows.as_array()?.iter().map(lib_track).collect())
}

fn tag_of(view: &str) -> Option<&str> {
    view.strip_prefix("tag:")
}

fn own_collection(st: &St) -> Option<Value> {
    let id = collection_of(&st.view)?;
    st.collections.iter().find(|c| c["id"] == id).cloned()
}

/// Zakładka z jedną listą utworów jako strona listy.
fn library_page(st: &St) -> Option<(String, String, String)> {
    if st.sections.len() > 1 {
        return None;
    }
    if st.cat == "collections" {
        let title = match (st.view.as_str(), tag_of(&st.view)) {
            ("", _) => return None,
            ("all", _) => tr("libAllSaved"),
            (_, Some(tag)) => format!("#{tag}"),
            _ => s(&own_collection(st)?, "name"),
        };
        return Some((st.view.clone(), title, String::new()));
    }
    let (id, title) = track_list(&st.cat)?;
    let first = st.sections.first()?;
    let tracks = match first["items"].as_array() {
        Some(items) => !items.is_empty() && items.iter().all(|i| i["type"] == "track"),
        None => !st.long.is_empty() && st.long.iter().all(|t| t.track),
    };
    if !tracks {
        return None;
    }
    Some((id.into(), tr(title), s(first, "strapline")))
}

/// Utwory we „Wszystko” to Ulubione, więc znikają z nich te same co na ich własnej stronie; pusta sekcja też.
fn kept_sections(mut all: Vec<Value>, keep: &zp::filters::Keep) -> Vec<Value> {
    if keep.any() || keep.podcasts {
        all.retain_mut(|sec| {
            let Some(items) = sec["items"].as_array_mut() else { return true };
            items.retain(|t| match t["type"].as_str() {
                Some("track") => keep.track(t, Some("__favorites")),
                Some("podcast") => !keep.podcasts,
                _ => true,
            });
            !items.is_empty()
        });
    }
    all
}

/// Sekcje w ustawionej kolejności, a na stronie „Wszystko” przypięte nad nimi.
fn shown_library(st: &St) -> Vec<Value> {
    let sh = shelf();
    let mut own = arrange_library(&sh, &st.sections, &st.cat);
    if st.cat == "landing" {
        own = kept_sections(own, &zp::filters::Keep::now());
    }
    let pins = sh["pins"].as_array().cloned().unwrap_or_default();
    if st.cat == "landing" && !pins.is_empty() {
        own.insert(
            0,
            json!({ "id": "pinned", "title": tr("pinned"), "items": pins }),
        );
    }
    own
}

pub(crate) fn lh(size: f32) -> f32 {
    (size * 2210.0 / 2048.0).round() + (size * 514.0 / 2048.0).round()
}

/// Chipy z zawijaniem jak flex-wrap z odstępem 6 px; szerokość z pomiaru napisu.
fn lay_chips(
    w: &AppWindow,
    items: &[(String, String, bool)],
    width: f32,
    sub: bool,
) -> (Vec<LibChip>, f32) {
    let fs = if sub { 12.0 } else { 13.0 };
    let h = if sub { 10.0 } else { 16.0 } + lh(fs) + 2.0;
    w.set_probe_size(fs);
    w.set_probe_weight(w.global::<crate::ui::Theme>().get_fw_bold());
    w.set_probe_spacing(0.0);
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut out = Vec::new();
    let size = |label: &str| {
        w.set_probe_text(label.into());
        w.get_probe_w() + 28.0 + 2.0
    };
    // gdy brakuje kilku pikseli, chipy są węższe, zamiast zostawiać ostatni sam w drugim rzędzie
    let n = items.len().max(1) as f32;
    let over = items.iter().map(|i| size(&i.1)).sum::<f32>() + 6.0 * (n - 1.0) - width;
    let cut = Some(over / n).filter(|c| (0.0..=8.0).contains(c)).unwrap_or(0.0);
    for (id, label, active) in items {
        let cw = size(label) - cut;
        if x > 0.0 && x + cw > width + 0.5 {
            x = 0.0;
            y += h + 6.0;
        }
        out.push(LibChip {
            id: id.into(),
            label: label.into(),
            count: SharedString::new(),
            active: *active,
            x,
            y,
            w: cw,
        });
        x += cw + 6.0;
    }
    let total = if out.is_empty() { 0.0 } else { y + h };
    (out, total)
}

/// Tagi: „#tag” i liczba, odstęp 6 px.
fn lay_tags(w: &AppWindow, tags: &[Value], width: f32) -> (Vec<LibChip>, f32) {
    let h = 8.0 + lh(12.0) + 2.0;
    w.set_probe_size(12.0);
    w.set_probe_weight(400);
    w.set_probe_spacing(0.0);
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut out = Vec::new();
    for t in tags {
        let label = format!("#{}", s(t, "tag"));
        let count = t["count"].as_i64().unwrap_or(0).to_string();
        w.set_probe_text(label.as_str().into());
        let a = w.get_probe_w();
        w.set_probe_text(count.as_str().into());
        let cw = 1.0 + 10.0 + a + 4.0 + w.get_probe_w() + 10.0 + 1.0;
        if x > 0.0 && x + cw > width {
            x = 0.0;
            y += h + 6.0;
        }
        out.push(LibChip {
            id: format!("tag:{}", s(t, "tag")).into(),
            label: label.into(),
            count: count.into(),
            active: false,
            x,
            y,
            w: cw,
        });
        x += cw + 6.0;
    }
    let total = if out.is_empty() { 0.0 } else { y + h };
    (out, total)
}

fn chips(w: &AppWindow) {
    let (cat, authed, width) = ST.with(|s| {
        let s = s.borrow();
        (s.cat.clone(), s.authed, s.width)
    });
    if width <= 0.0 {
        return;
    }
    let uploaded = cat == "uploads" || cat == "uploadAlbums";
    let on_server = server_view(&cat).is_some();
    let on_disk = cat == "local" || local_view(&cat).is_some();
    let connected = zp::media_server::connected();
    let main: Vec<(String, String, bool)> = CATS
        .iter()
        .filter(|c| has_cat(w, c.0, c.2, authed) && (c.0 != "server" || connected))
        .map(|&(id, key, _)| {
            let on = cat == id
                || (id == "history" && cat == "heard")
                || (id == "uploads" && uploaded)
                || (id == "server" && on_server)
                || (id == "local" && on_disk);
            (id.to_string(), tr(key), on)
        })
        .collect();
    let sub: Vec<(String, String, bool)> = match cat.as_str() {
        "history" | "heard" if authed => vec![
            ("history".into(), "YouTube Music".into(), cat == "history"),
            ("heard".into(), tr("libThisComputer"), cat == "heard"),
        ],
        "uploads" | "uploadAlbums" if authed => vec![
            ("uploads".into(), tr("libSongs"), cat == "uploads"),
            (
                "uploadAlbums".into(),
                tr("libAlbums"),
                cat == "uploadAlbums",
            ),
        ],
        _ if on_disk => [
            ("local", "libSongs"),
            ("localAlbums", "libAlbums"),
            ("localArtists", "libArtists"),
            ("localFolders", "libFolders"),
        ]
        .map(|(id, key)| (id.to_string(), tr(key), cat == id))
            .to_vec(),
        _ if on_server => ["server", "serverArtists", "serverPlaylists", "serverStarred"]
            .into_iter()
            .filter_map(|id| Some((id.to_string(), tr(server_view(id)?.1), cat == id)))
            .collect(),
        _ => Vec::new(),
    };
    let tags = ST.with(|s| s.borrow().tags.clone());
    // otwarcie listy przelicza widok dwa razy, a nowy model budowałby te same chipy od początku
    let key = format!("{main:?}{sub:?}{tags:?}{width}{}", w.global::<crate::ui::Theme>().get_font());
    if CHIPS.replace(key.clone()) == key {
        return;
    }
    let (row, h) = lay_chips(w, &main, width, false);
    let (subs, sh) = lay_chips(w, &sub, width, true);
    let lib = w.global::<Lib>();
    lib.set_chips(ModelRc::new(VecModel::from(row)));
    lib.set_chips_h(h);
    lib.set_subs(ModelRc::new(VecModel::from(subs)));
    lib.set_subs_h(sh);
    let (tags, th) = lay_tags(w, &tags, width);
    lib.set_tags(ModelRc::new(VecModel::from(tags)));
    lib.set_tags_h(th);
}

fn plays_on() -> bool {
    zp::prefs::plugin_flag("play-history").unwrap_or(true)
}

/// Przelicza widok po zmianie stanu: tryb, wiersze listy, nagłówek strony i pasek zaznaczenia.
fn render(w: &AppWindow) {
    chips(w);
    let lib = w.global::<Lib>();
    let page = ST.with(|s| library_page(&s.borrow()));
    // strona jednej listy bierze utwory sama, a kopia 10 000 to 20 MB
    let shown = ST.with(|s| {
        if page.is_some() {
            return Vec::new();
        }
        let mut s = s.borrow_mut();
        unpack(&mut s);
        shown_library(&s)
    });
    let (cat, authed, expired, loading, error) = ST.with(|s| {
        let s = s.borrow();
        (
            s.cat.clone(),
            s.authed,
            s.expired,
            s.loading,
            s.error.clone(),
        )
    });
    let own = is_own(&cat);
    let guest = !authed;
    let hello = guest && cat == "landing" && shown.is_empty();
    let mode = match () {
        _ if hello && !loading => 5,
        _ if loading => 0,
        _ if cat == "collections" && page.is_none() => 3,
        _ if page.is_some() => 2,
        _ if shown.is_empty() => 4,
        _ => 1,
    };
    let status = if expired {
        "sessionExpired"
    } else {
        "guestLibraryDesc"
    };
    lib.set_banner(
        if guest && !own && !hello {
            tr(status)
        } else {
            String::new()
        }
        .into(),
    );
    lib.set_error(error.into());
    lib.set_hello_desc(
        tr(if expired {
            "sessionExpired"
        } else {
            "libraryEmptyDesc"
        })
        .into(),
    );
    let title = match cat.as_str() {
        "favorites" => tr("favsEmptyTitle"),
        // w Ustawieniach to zdanie, tu nagłówek
        "downloads" => tr("dlEmpty").trim_end_matches(['.', '。', '।']).into(),
        _ => String::new(),
    };
    lib.set_empty_title(title.into());
    lib.set_empty_desc(tr(empty_key(&cat)).into());
    lib.set_empty_refresh(authed && !own);
    lib.set_page_downloads(cat == "downloads");
    lib.set_extra(match cat.as_str() {
        "playlists" | "landing" if authed => 1,
        "uploads" | "uploadAlbums" if authed => 2,
        "playlists" if mode == 4 => 3,
        _ => 0,
    });
    lib.set_dl_items(false);
    if cat == "downloads" {
        dl_bar(&lib, false);
    }
    let list = match (&page, mode) {
        (Some((id, _, _)), 2) => id.clone(),
        _ => format!("library-{cat}"),
    };
    let view = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.page = page
            .as_ref()
            .map(|p| (p.0.clone(), p.1.clone()))
            .filter(|_| mode == 2);
        if s.list != list {
            s.list = list.clone();
            s.picked.clear();
        }
        s.cols = 0;
        s.views.get(&list).cloned().unwrap_or_else(|| ListView::saved(&list))
    });
    if lib.get_query().as_str() != view.query {
        lib.set_query(view.query.clone().into());
    }
    lib.set_desc(view.desc);
    let ruled = ST.with(|s| own_collection(&s.borrow())).filter(|_| mode == 2);
    crate::smart::page(w, ruled.as_ref());
    match mode {
        1 => sections_rows(w, &shown, &view),
        2 => page_rows(w, page.unwrap_or_default(), &view),
        3 => shelves(w),
        _ => {
            // szkielet stoi tak, jak lista, która po nim przyjdzie
            lib.set_grid(has_grid(&cat) && view.grid);
            lib.set_wait(if track_list(&cat).is_some() { 2 } else { i32::from(cat == "landing") });
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.rows.clear();
                s.tops.clear();
                s.picked.clear();
            });
            lib.set_list_h(0.0);
            lib.set_tools(false);
            lib.set_no_match(false);
        }
    }
    lib.set_mode(mode);
    let open_id = ST.with(|s| {
        let s = s.borrow();
        if s.cat == "collections" {
            s.view.clone()
        } else {
            String::new()
        }
    });
    w.global::<crate::ui::Pls>().set_open_id(open_id.into());
    window(w);
    picked(w);
}

/// Zaznaczenie idzie za utworami, bo po usunięciu albo dojściu wiersza te same numery wskazałyby inne.
fn follow(s: &mut St, rows: &[Packed]) {
    if s.picked.is_empty() || s.rows.iter().map(|r| &r.text).eq(rows.iter().map(|r| &r.text)) {
        return;
    }
    let texts: HashSet<&str> = s.picked.iter().filter_map(|&i| s.rows.get(i)).map(|r| &*r.text).collect();
    let next: BTreeSet<usize> = (0..rows.len()).filter(|&i| texts.contains(&*rows[i].text)).collect();
    // ten sam utwór kilka razy: nie wiadomo, który był zaznaczony
    s.picked = if next.len() > s.picked.len() { BTreeSet::new() } else { next };
    s.anchor = s.picked.first().copied().unwrap_or(0);
}

/// Każda sekcja posortowana i przefiltrowana osobno, tytuły przy kilku sekcjach.
fn sections_rows(w: &AppWindow, shown: &[Value], view: &ListView) {
    let lib = w.global::<Lib>();
    let cat = ST.with(|s| s.borrow().cat.clone());
    let titled = shown.len() > 1 || cat == "landing";
    let lists: Vec<(String, Vec<Packed>)> = shown
        .iter()
        .map(|sec| {
            let items = sec["items"].as_array().into_iter().flatten().map(Packed::of).collect();
            let items = filter_list(sort_list(items, view.by, view.desc), &view.query);
            (s(sec, "title"), items)
        })
        .filter(|(_, items)| !items.is_empty())
        .collect();
    let mut y = 0.0;
    let (mut rows, mut owner, mut tops, mut heads, mut mixed) = (
        Vec::new(),
        Vec::new(),
        Vec::new(),
        HashMap::new(),
        Vec::new(),
    );
    lib.set_no_match(lists.is_empty());
    let mut titles = Vec::new();
    for (k, (title, items)) in lists.into_iter().enumerate() {
        let first = items[0].value()["type"].take();
        let titled = titled && !title.is_empty();
        mixed.push(items.iter().any(|x| x.value()["type"] != first));
        for (i, t) in items.into_iter().enumerate() {
            if i == 0 && titled {
                heads.insert(rows.len(), title.clone());
            }
            tops.push(y);
            y += SEC_ROW + if i == 0 && titled { SEC_HEAD } else { 0.0 };
            rows.push(t);
            owner.push(k);
        }
        titles.push(title);
        y += SEC_GAP;
    }
    lib.set_tools(true);
    lib.set_sort_label(sort_label(view.by, None).into());
    lib.set_list_h(y);
    let remove = if cat == "history" && ST.with(|s| s.borrow().authed) {
        tr("historyRemove")
    } else {
        String::new()
    };
    lib.set_remove_label(remove.into());
    ST.with(|s| {
        let mut s = s.borrow_mut();
        follow(&mut s, &rows);
        s.rows = rows;
        s.owner = owner;
        s.tops = tops;
        s.heads = heads;
        s.mixed = mixed;
        s.titles = titles;
        s.all.clear();
        pack(&mut s);
    });
    let grid = has_grid(&cat);
    lib.set_can_grid(grid);
    lib.set_grid(grid && view.grid);
    if grid && view.grid {
        lay_grid(w);
    }
}

/// Miejsca kart siatki: rzędy po `cols`, nowa sekcja od nowego rzędu z tytułem nad nim. Zwraca też wysokość całości.
fn grid_tops(owner: &[usize], heads: &HashMap<usize, String>, cols: usize, row_h: f32) -> (Vec<f32>, f32) {
    let (mut tops, mut y, mut col) = (Vec::with_capacity(owner.len()), 0.0, 0);
    for (i, k) in owner.iter().enumerate() {
        let new = i > 0 && owner[i - 1] != *k;
        if new || col == cols {
            y += row_h + if new { SEC_GAP } else { 0.0 };
            col = 0;
        }
        if heads.contains_key(&i) {
            y += SEC_HEAD;
        }
        tops.push(y);
        col += 1;
    }
    let h = if owner.is_empty() { 0.0 } else { y + row_h + SEC_GAP };
    (tops, h)
}

/// Kolumny i miejsca kart dla bieżącej szerokości, bez ponownego sortowania i filtrowania.
fn lay_grid(w: &AppWindow) {
    let k = w.window().scale_factor();
    let (card_w, h) = ST.with(|s| {
        let s = &mut *s.borrow_mut();
        // karta ma wcięcie wokół okładki, więc siatka wystaje o nie i okładki równają do tytułów
        let avail = s.width + 2.0 * CARD_PAD;
        s.cols = ((avail / CARD_W) as usize).max(1);
        // całe piksele ekranu, bo okładka szersza o ułamek byłaby skalowana i traciła ostrość
        s.card_w = (avail / s.cols as f32 * k).floor() / k;
        let (tops, h) = grid_tops(&s.owner, &s.heads, s.cols, s.card_w - 2.0 * CARD_PAD + CARD_TEXT);
        s.tops = tops;
        (s.card_w, h)
    });
    let lib = w.global::<Lib>();
    lib.set_card_w(card_w);
    lib.set_list_h(h);
}

fn sort_label(by: &str, order: Option<&str>) -> String {
    match by {
        "title" => tr("libSortTitle"),
        "artist" => tr("libSortArtist"),
        "album" => tr("typeAlbum"),
        "time" => tr("sortTime"),
        "plays" => tr("libSortPlays"),
        "recent" => tr("libSortRecent"),
        _ => order.map(str::to_string).unwrap_or_else(|| tr(ST.with(|s| first_order(&s.borrow().cat)))),
    }
}

/// Nazwa kolejności, w której lista przychodzi; historia i pliki z dysku nie trzymają kolejności dodania.
fn first_order(cat: &str) -> &'static str {
    match cat {
        "history" | "heard" => "libSortRecent",
        "local" => "libSortArtist",
        c if local_view(c).is_some() => "libSortTitle",
        _ => "libSortOrder",
    }
}

/// Ukryte tutaj, zablokowani i explicit; ukryty dalej zajmuje dysk, więc pobrane bez filtra.
fn kept_items(s: &mut St) -> Vec<Packed> {
    pack(s);
    let mut items = if s.long.is_empty() {
        let first = s.sections.first().and_then(|x| x["items"].as_array());
        first.into_iter().flatten().map(Packed::of).collect()
    } else {
        s.long.clone()
    };
    let keep = zp::filters::Keep::now();
    if s.cat != "downloads" && keep.any() {
        let page = s.page.as_ref().map_or("", |p| p.0.as_str());
        let from = page.strip_prefix("VL").unwrap_or(page);
        items.retain(|t| keep.track(&t.value(), Some(from)));
    }
    items
}

/// Najdłuższy czas listy z cyframi zamienionymi na 0: tyle miejsca ma jego kolumna; pusty, gdy żaden wiersz go nie ma.
fn widest(secs: impl Iterator<Item = f64>) -> String {
    let max = secs.fold(0.0, f64::max);
    match max > 0.0 {
        true => crate::player::clock(max).replace(|c: char| c.is_ascii_digit(), "0"),
        false => String::new(),
    }
}

/// Zwarta kolekcja: nagłówek, pasek pobranych, lista utworów z numerami.
fn page_rows(w: &AppWindow, page: (String, String, String), view: &ListView) {
    let lib = w.global::<Lib>();
    let (items, smart, cat, removable) = ST.with(|s| {
        let mut s = s.borrow_mut();
        let items = kept_items(&mut s);
        let own = own_collection(&s);
        let smart = own.as_ref().is_some_and(|c| !c["rule"].is_null());
        (items, smart, s.cat.clone(), own.is_some() && !smart)
    });
    // COUNT_PART: liczba utworów z bylinu byłaby w nagłówku drugi raz; tu właściciel to najwyżej rozmiar pobranych
    let total: f64 = items.iter().map(|t| t.secs).sum();
    let timed = items.iter().all(|t| t.secs > 0.0);
    let meta: Vec<String> = [
        page.2.clone(),
        tracks_label(items.len()),
        if timed && total > 0.0 {
            crate::queue::total(total)
        } else {
            String::new()
        },
    ]
    .into_iter()
    .filter(|x| !x.is_empty())
    .collect();
    lib.set_page_title(page.1.clone().into());
    lib.set_can_download(cat != "downloads" && items.iter().any(|t| t.save));
    lib.set_dl_progress(crate::downloads::progress(&page.0).into());
    lib.set_page_meta(meta.join(" • ").into());
    let first = items.first().map(Packed::value);
    let own = first.as_ref().is_some_and(|t| t.get("own").is_some());
    let cover = first.map(|t| covers::url(&t, Size::Big)).unwrap_or_default();
    let count = items.len();
    lib.set_tools(count > 1);
    if cat == "downloads" {
        let id = s(&headless::current_track(), "id");
        dl_bar(&lib, crate::playerview::can_download(&id) && !items.iter().any(|t| t.value()["id"] == id.as_str()));
    }
    let all = if view.query.trim().is_empty() { Vec::new() } else { items.clone() };
    let rows = sort_list(filter_list(items, &view.query), view.by, view.desc);
    let mut sorts = vec!["order", "title", "artist", "album", "time"];
    if own {
        sorts.extend(["plays", "recent"]);
    }
    let order = smart.then(|| tr("smartOrder"));
    lib.set_sort_label(sort_label(view.by, order.as_deref()).into());
    lib.set_no_match(rows.is_empty() && !view.query.is_empty());
    let empty = match (count == 0, smart) {
        (false, _) => String::new(),
        (true, true) => tr("smartEmpty"),
        (true, false) => tr("libLocalEmpty"),
    };
    lib.set_page_empty(empty.into());
    lib.set_list_h(rows.len() as f32 * TRACK_ROW);
    lib.set_time0(widest(rows.iter().map(|t| t.secs)).into());
    lib.set_dl_items(cat == "downloads" && count > 0);
    let remove = match cat.as_str() {
        "favorites" => tr("ctxRemoveFav"),
        "downloads" => tr("dlDelete"),
        "collections" if removable => tr("libRemoveFromCollection"),
        "uploads" => tr("upDelete"),
        _ => String::new(),
    };
    lib.set_remove_label(remove.into());
    let find = |track: &str| {
        let id = format!("\"id\":\"{track}\"");
        rows.iter().position(|r| r.text.contains(&id))
    };
    let at = all.is_empty().then(|| crate::resume::place(&page.1, rows.len(), find)).flatten();
    lib.set_resume(crate::resume::label(at));
    let fresh = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.resume = at;
        s.all = all;
        s.tops = (0..rows.len()).map(|i| i as f32 * TRACK_ROW).collect();
        s.heads.clear();
        s.owner = vec![0; rows.len()];
        follow(&mut s, &rows);
        s.rows = rows;
        std::mem::replace(&mut s.cover, cover.clone()) != cover
    });
    lib.set_page_art(count > 0);
    // bez adresu okładka nie przyjdzie, a błysk ładowania kręciłby się bez końca
    let waiting = !cover.is_empty();
    if fresh {
        lib.set_page_has_cover(false);
        lib.set_page_cover(Image::default());
        if !cover.is_empty() {
            page_cover(cover);
        }
    }
    lib.set_page_cover_wait(waiting && !lib.get_page_has_cover());
}

fn page_cover(url: String) {
    let px = (72.0 * scale()).round().max(1.0) as u32;
    covers::thumb(url.clone(), px, move |img, lost| {
        if ST.with(|s| s.borrow().cover != url) {
            return;
        }
        with_window(|w| {
            let lib = w.global::<Lib>();
            lib.set_page_cover(img);
            lib.set_page_has_cover(true);
            lib.set_page_cover_wait(false);
        });
        if lost {
            covers::later(move || {
                if ST.with(|s| s.borrow().cover == url) {
                    page_cover(url);
                }
            });
        }
    });
}

/// OwnPlays bez listy z bazy: odsłuchy z tego komputera dla utworów strony.
fn own_plays(want: Vec<Value>) {
    if want.is_empty() {
        return;
    }
    zp::rt::spawn(async move {
        let cands: Vec<zp::Cand> = want
            .iter()
            .map(|t| zp::Cand {
                id: s(t, "id"),
                title: s(t, "title"),
                artist: s(t, "artist"),
            })
            .collect();
        let Ok(Ok(got)) = zp::rt::spawn_blocking(move || zp::db_own_plays(cands)).await else {
            return;
        };
        let got: Vec<(String, i64, Option<i64>)> = want
            .iter()
            .zip(got)
            .map(|(t, p)| (s(t, "id"), p.plays, p.last))
            .collect();
        let _ = slint::invoke_from_event_loop(move || {
            ST.with(|s| {
                let mut s = s.borrow_mut();
                for (id, n, last) in got {
                    s.plays.insert(id, (n, last));
                }
            });
            with_window(window);
        });
    });
}

/// „12× • 3 dni temu” i sam licznik dla okna do 1100 px; puste, gdy utwór nie był grany.
fn plays_label(t: &Value, plays: &HashMap<String, (i64, Option<i64>)>) -> (String, String) {
    let (n, last) = match t.get("own") {
        Some(o) => (o["plays"].as_i64().unwrap_or(0), o["last"].as_i64()),
        None => plays
            .get(t["id"].as_str().unwrap_or(""))
            .copied()
            .unwrap_or_default(),
    };
    if n <= 0 {
        return Default::default();
    }
    let short = format!("{n}×");
    match last {
        Some(at) => (format!("{short} • {}", crate::ago::ago(at)), short),
        None => (short.clone(), short),
    }
}

/// Kolekcje bez folderu z „Wszystkie zapisane”, potem foldery paska, każdy z kaflami.
fn shelves(w: &AppWindow) {
    let lib = w.global::<Lib>();
    let (collections, tags) = ST.with(|s| {
        let s = s.borrow();
        (s.collections.clone(), s.tags.clone())
    });
    let sh = shelf();
    let folders: HashSet<&str> = sh["folders"].as_array().into_iter().flatten().filter_map(|f| f["id"].as_str()).collect();
    // folder skasowany na innym komputerze nie może zabrać kolekcji ze strony
    let folder_of = |c: &Value| {
        let id = sh["assign"][format!("lib:{}", c["id"])].as_str();
        id.filter(|id| folders.contains(id)).map(str::to_string)
    };
    let tile = |c: &Value| LibTile {
        view: format!("lib:{}", c["id"]).into(),
        icon: if c["rule"].is_null() {
            "archive"
        } else {
            "smart"
        }
        .into(),
        name: s(c, "name").into(),
        about: if c["rule"].is_null() {
            tracks_label(c["count"].as_u64().unwrap_or(0) as usize)
        } else {
            tr("smartLabel")
        }
        .into(),
    };
    let mut root = vec![LibTile {
        view: "all".into(),
        icon: "all".into(),
        name: tr("libAllSaved").into(),
        about: SharedString::new(),
    }];
    root.extend(
        collections
            .iter()
            .filter(|c| folder_of(c).is_none())
            .map(tile),
    );
    let mut groups = vec![LibGroup {
        title: SharedString::new(),
        tiles: ModelRc::new(VecModel::from(root)),
    }];
    for f in sh["folders"].as_array().into_iter().flatten() {
        let id = f["id"].as_str().unwrap_or("");
        let list: Vec<LibTile> = collections
            .iter()
            .filter(|c| folder_of(c).as_deref() == Some(id))
            .map(tile)
            .collect();
        if !list.is_empty() {
            groups.push(LibGroup {
                title: s(f, "name").into(),
                tiles: ModelRc::new(VecModel::from(list)),
            });
        }
    }
    lib.set_groups(ModelRc::new(VecModel::from(groups)));
    lib.set_shelves_empty(collections.is_empty() && tags.is_empty());
    lib.set_tools(false);
    lib.set_list_h(0.0);
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.rows.clear();
        s.tops.clear();
    });
}

fn scale() -> f32 {
    let mut f = 1.0;
    with_window(|w| f = w.window().scale_factor());
    f
}

/// Wiersze w oknie przewijania i tyle zapasu nad nim i pod nim; reszta listy nie ma elementów w Slincie.
fn window(w: &AppWindow) {
    lay(w, false);
}

/// Wiersz granego utworu na stronie listy, do którego przewija przycisk paska narzędzi.
fn playing(w: &AppWindow) {
    let (lib, now) = (w.global::<Lib>(), w.global::<Now>());
    // szukanie w tekście, bo rozpakowanie 10 000 wierszy trwałoby kilka klatek
    let ids: Vec<String> = [now.get_track_id(), now.get_from_id()]
        .iter()
        .filter(|id| !id.is_empty() && lib.get_mode() == 2)
        .map(|id| format!("\"id\":{}", json!(id.as_str())))
        .collect();
    let y = ST.with(|s| {
        let s = s.borrow();
        let i = s.rows.iter().position(|r| ids.iter().any(|id| r.text.contains(id)))?;
        s.tops.get(i).copied()
    });
    lib.set_playing_y(y.unwrap_or(-1.0));
}

/// `moved`: lista tylko się przewinęła, więc wiersze, które już są w oknie, zostają bez rozpakowywania.
fn lay(w: &AppWindow, moved: bool) {
    let mode = w.global::<Lib>().get_mode();
    let k = scale();
    let on = plays_on();
    let (rows, want, px) = ST.with(|st| {
        let mut st = st.borrow_mut();
        // siatka przed pierwszym pomiarem szerokości nie zna rozmiaru kart
        if st.cols > 0 && st.width <= 0.0 {
            return Default::default();
        }
        let side = match mode {
            2 => 44.0,
            _ if st.cols > 0 => st.card_w - 2.0 * CARD_PAD,
            _ => 50.0,
        };
        let px = (side * k).round().max(1.0) as u32;
        let had: Vec<LibRow> = match moved && st.px == px {
            true => ROWS.with(|m| m.iter().collect()),
            false => Vec::new(),
        };
        if st.px != px && !st.resizing {
            st.px = px;
            st.asked.clear();
        }
        let old = st.window;
        let was = std::mem::take(&mut st.urls);
        if crate::rows::apart(old, st.range()) {
            crate::rows::spread(&SPARE, w, |w| lay(w, true));
        }
        let (from, to) = st.range();
        st.window = (from, to);
        let spare = if st.cols > 0 { st.cols } else { KEEP };
        // rozpakowanie stu wierszy przy każdym nowym kosztowałoby więcej niż on sam, a miniatury listy to po 6 KB
        if st.cols > 0 || st.asked.len() > 2 * (to - from) + 4 * spare {
            let keep = from.saturating_sub(spare)..(to + spare).min(st.rows.len());
            let kept: HashSet<String> = st.rows[keep]
                .iter()
                .map(|r| st.cover_url(&r.value()))
                .collect();
            st.thumbs.retain(|u, _| kept.contains(u));
            st.asked.retain(|u| kept.contains(u));
        }
        let mut want = Vec::new();
        let mut urls = Vec::new();
        let mut unknown = Vec::new();
        let rows: Vec<LibRow> = (from..to)
            .map(|i| {
                let same = i.checked_sub(old.0).and_then(|k| had.get(k).zip(was.get(k)));
                if let Some((r, url)) = same.filter(|(r, _)| r.index == i as i32) {
                    urls.push(url.clone());
                    return r.clone();
                }
                let t = &st.rows[i].value();
                if on && mode == 2 && t.get("own").is_none() && !st.plays.contains_key(t["id"].as_str().unwrap_or("")) {
                    unknown.push(t.clone());
                }
                let url = st.cover_url(t);
                let cover = st.thumbs.get(&url).cloned();
                urls.push(url.clone());
                if !st.asked.contains(&url) {
                    want.push(url);
                }
                let col = if st.cols > 0 { i - st.tops.partition_point(|&t| t < st.tops[i]) } else { 0 };
                let k = st.owner.get(i).copied().unwrap_or(0);
                let badge = if st.mixed.get(k).copied().unwrap_or(false) {
                    type_label(t)
                } else {
                    String::new()
                };
                let note = s(t, "note");
                let sub = if mode == 2 && t.get("show").is_none() && !note.is_empty() {
                    format!("{} • {note}", s(t, "artist"))
                } else if mode == 2 {
                    s(t, "artist") + &crate::episode::note(t, true)
                } else {
                    subtitle(t)
                };
                let plays = if on {
                    plays_label(t, &st.plays)
                } else {
                    Default::default()
                };
                let dur = t["durationSec"].as_f64().unwrap_or(0.0);
                let time = if dur > 0.0 {
                    crate::player::clock(dur)
                } else {
                    String::new()
                };
                LibRow {
                    index: i as i32,
                    x: col as f32 * st.card_w - CARD_PAD,
                    y: st.tops[i],
                    head: st.heads.get(&i).cloned().unwrap_or_default().into(),
                    id: s(t, "id").into(),
                    title: s(t, "title").into(),
                    sub: sub.into(),
                    kind: t["type"].as_str().unwrap_or("track").into(),
                    badge: badge.into(),
                    explicit: t["explicit"].as_bool().unwrap_or(false),
                    has_cover: cover.is_some(),
                    cover: cover.unwrap_or_default(),
                    num: i as i32 + 1,
                    album: s(t, "album").into(),
                    plays: plays.0.into(),
                    plays_n: plays.1.into(),
                    time: time.into(),
                    track: is_track_row(t),
                    picked: st.picked.contains(&i),
                }
            })
            .collect();
        st.asked.extend(want.iter().cloned());
        st.urls = urls;
        own_plays(unknown);
        (rows, want, st.px)
    });
    let top = ST.with(|s| s.borrow().vis.0);
    let line = |r: &LibRow| (r.index, r.id.clone(), r.y);
    let old: Vec<_> = ROWS.with(|m| m.iter().map(|r| line(&r)).collect());
    crate::veil::rows(w, top, &old, &rows.iter().map(line).collect::<Vec<_>>());
    ROWS.with(|m| crate::rows::sync(m, rows));
    if !moved {
        playing(w);
    }
    w.global::<Lib>().set_own_col(on && mode == 2);
    w.global::<Lib>().set_count(ST.with(|s| s.borrow().rows.len()) as i32);
    for url in want {
        fetch(url, px);
    }
}

fn fetch(url: String, px: u32) {
    covers::thumb(url.clone(), px, move |img, lost| {
        let at: Vec<usize> = ST.with(|s| {
            let mut s = s.borrow_mut();
            // lista zamknięta, wiersz wypadł z okna albo okładki mają już inny rozmiar
            if !s.asked.contains(&url) || s.px != px {
                return Vec::new();
            }
            s.thumbs.insert(url.clone(), img.clone());
            s.urls.iter().enumerate().filter(|(_, u)| **u == url).map(|(i, _)| i).collect()
        });
        ROWS.with(|m| {
            for i in at {
                if let Some(mut r) = m.row_data(i) {
                    (r.cover, r.has_cover) = (img.clone(), true);
                    m.set_row_data(i, r);
                }
            }
        });
        if lost {
            covers::later(move || {
                if ST.with(|s| s.borrow().px == px && s.borrow().asked.contains(&url)) {
                    fetch(url, px);
                }
            });
        }
    });
}

/// Otwiera wpis historii: „library” (ostatnia zakładka), „library:<kategoria>”, „library:collections:<lista>”,
/// „favorites” albo „downloads”.
pub fn open(w: &AppWindow, entry: &str) {
    let (cat, view) = match entry {
        "favorites" | "downloads" => (Some(entry), ""),
        "library" => (None, ""),
        e => {
            let rest = e.strip_prefix("library:").unwrap_or("landing");
            match rest.strip_prefix("collections:") {
                Some(v) => (Some("collections"), v),
                None => (Some(rest), ""),
            }
        }
    };
    let cat_now = ST.with(|s| {
        let mut s = s.borrow_mut();
        let (c, v) = match cat {
            Some(c) => (c.to_string(), view.to_string()),
            None => (s.cat.clone(), s.view.clone()),
        };
        // ukryta zakładka zostaje w historii i jako strona startowa
        let c = if c == "podcasts" && zp::filters::hide_podcasts() { "landing".to_string() } else { c };
        // wiersze poprzedniej zakładki znikają, bo nowe dopiero się wczytają
        if s.cat != c || s.view != v {
            s.cat = c;
            s.view = v;
            s.sections.clear();
            s.loading = true;
            s.picked.clear();
        }
        s.open = true;
        s.cat.clone()
    });
    let nav = w.global::<Nav>();
    nav.set_in_favorites(cat_now == "favorites");
    let lib = w.global::<Lib>();
    lib.set_top_rev(lib.get_top_rev() + 1);
    load(w);
}

/// Wygasła sesja: biblioteka wraca do widoku gościa z prośbą o zalogowanie.
pub fn session_expired() {
    forget_cats();
    let open = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.authed = false;
        s.expired = true;
        s.loading = false;
        if !is_own(&s.cat) {
            s.sections.clear();
        }
        s.open
    });
    if open {
        with_window(render);
    }
}

/// Koniec skanu folderów: „Na tym komputerze” pokazuje nowe pliki.
pub fn scanned() {
    if ST.with(|s| s.borrow().cat.starts_with("local")) {
        reload();
    }
}

/// Doszły wgrane pliki: otwarta lista plików z konta wczytuje się od nowa.
pub fn uploads_changed() {
    if ST.with(|s| s.borrow().cat.starts_with("upload")) {
        reload();
    }
}

/// Polubione konta wczytane wcześniej należą do poprzedniego konta.
pub fn forget_likes() {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.likes.clear();
        s.likes_at = None;
    });
    crate::favorites::forget();
}

/// Serca w wierszach po zmianie listy ulubionych albo polubionych konta.
pub fn mark_hearts() {
    ST.with(|s| crate::favorites::marked(&s.borrow().likes));
}

/// Zdjęte serce znika też z polubionych konta, bo ich świeża lista przychodzi dopiero po minutach.
pub fn drop_likes(ids: &[String]) {
    ST.with(|s| s.borrow_mut().likes.retain(|t| !ids.iter().any(|id| t["id"] == id.as_str())));
    crate::favorites::dropped(ids);
}

pub fn liked_on_account(id: &str) -> bool {
    crate::favorites::seen_liked(id) || ST.with(|s| s.borrow().likes.iter().any(|t| t["id"] == id))
}

/// Własny serwer podłączony albo odłączony: zakładka pojawia się i znika.
pub fn server_changed() {
    let open = ST.with(|s| {
        let mut s = s.borrow_mut();
        if server_view(&s.cat).is_some() {
            s.cat = "landing".into();
            s.sections.clear();
        }
        s.open
    });
    if open {
        with_window(load);
    }
}

/// Konto zmienione (logowanie, wylogowanie, przełączenie): otwarta zakładka wczytuje się od nowa.
pub fn account_changed() {
    forget_cats();
    let open = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.req += 1;
        s.expired = false;
        s.open
    });
    if open {
        with_window(load);
    }
}

/// Zakładka zamknięta: wiersze i okładki nie muszą czekać w pamięci.
pub fn hide() {
    let was = ST.with(|s| {
        let mut s = s.borrow_mut();
        let was = s.open;
        s.open = false;
        s.thumbs.clear();
        s.asked.clear();
        s.window = (0, 0);
        // krótka lista zostaje, żeby powrót był od razu; długa to kilka MB, a wczytuje się i tak od nowa
        if s.long.len() >= PACK_FROM {
            s.long = Vec::new();
            s.sections.clear();
            s.rows = Vec::new();
            s.all = Vec::new();
            s.tops = Vec::new();
            s.owner = Vec::new();
            s.loading = true;
        }
        was
    });
    if was {
        ROWS.with(|m| m.set_vec(Vec::new()));
        with_window(|w| {
            crate::smart::page(w, None);
            crate::settings::show_local(w, false);
        });
    }
}

/// Otwarta zakładka jeszcze raz, np. po sprawdzeniu utworów reguły.
pub(crate) fn reload() {
    if ST.with(|s| s.borrow().open) {
        with_window(load);
    }
}

/// Własne zakładki z dysku, bez konta zapisane tutaj, z kontem biblioteka YouTube Music.
fn load(w: &AppWindow) {
    let authed = zp::innertube::signed_in_native();
    let (cat, view, req) = ST.with(|s| {
        let mut s = s.borrow_mut();
        // rozłączony serwer nie ma zakładki
        if server_view(&s.cat).is_some() && !zp::media_server::connected() {
            s.cat = "landing".into();
            s.sections.clear();
        }
        s.req += 1;
        REQ.store(s.req, AtomicOrdering::Relaxed);
        s.error.clear();
        s.authed = authed;
        if authed {
            s.expired = false;
        }
        (s.cat.clone(), s.view.clone(), s.req)
    });
    if cat == "collections" {
        refresh_shelf();
    }
    crate::settings::show_local(w, cat == "local");
    if is_own(&cat) {
        load_own(&cat, &view, req);
    } else if !authed {
        if cat == "history" {
            load_heard(req);
        } else {
            let favs = crate::favorites::list();
            let own = guest_sections(&cat, favs);
            show(req, own.clone(), true);
            if cat == "podcasts" {
                fresh_episodes(req, own);
            }
        }
    } else {
        load_account(&cat, req);
    }
    render(w);
}

fn live(req: u64) -> bool {
    ST.with(|s| s.borrow().req == req)
}

/// Wynik wczytywania; `done` false zostawia na ekranie dłuższą listę tej samej zakładki.
fn show(req: u64, sections: Vec<Value>, done: bool) -> bool {
    put(req, sections, Vec::new(), done)
}

/// `long` to utwory jedynej sekcji, spakowane już w wątku roboczym; bez nich zakładka jest pusta.
fn show_packed(req: u64, sec: Value, long: Vec<Packed>, done: bool) {
    put(req, if long.is_empty() { Vec::new() } else { vec![sec] }, long, done);
}

fn put(req: u64, sections: Vec<Value>, long: Vec<Packed>, done: bool) -> bool {
    if !live(req) {
        return false;
    }
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let same = s
            .sections
            .first()
            .is_some_and(|p| sections.first().is_some_and(|n| p["id"] == n["id"]));
        s.same = !s.loading && (same && !done || same_rows(&s, &sections, &long));
        if (done || !same) && !s.same {
            s.sections = sections;
            s.long = long;
        }
        s.loading = false;
    });
    true
}

/// Po powrocie na listę z bazy przychodzi to samo, co już stoi.
fn same_rows(st: &St, sections: &[Value], long: &[Packed]) -> bool {
    if st.long.is_empty() {
        return long.is_empty() && st.sections == sections;
    }
    let ([old], [new]) = (&st.sections[..], sections) else { return false };
    let items = new["items"].as_array();
    let same = |(i, p): (usize, &Packed)| match items {
        Some(items) => {
            let now = items[i].to_string();
            *p.text == *now
        }
        None => p.text == long[i].text,
    };
    ["id", "title", "strapline"].iter().all(|k| old[*k] == new[*k])
        && st.long.len() == items.map_or(long.len(), Vec::len)
        && st.long.iter().enumerate().all(same)
}

fn after(req: u64, f: impl FnOnce() + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if live(req) {
            ST.with(|s| s.borrow_mut().same = false);
            f();
            if !ST.with(|s| s.borrow().same) {
                with_window(render);
            }
        }
    });
}

fn failed(req: u64) {
    after(req, || {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.loading = false;
            s.error = tr("libraryLoadError");
        });
    });
}

/// „Audycje”: nad zapisanymi audycjami ich nieprzesłuchane nowe odcinki.
fn fresh_episodes(req: u64, own: Vec<Value>) {
    let shows: Vec<String> = own
        .first()
        .and_then(|x| x["items"].as_array())
        .into_iter()
        .flatten()
        .map(|p| s(p, "id"))
        .collect();
    if shows.is_empty() {
        return;
    }
    zp::rt::spawn(async move {
        let got = zp::innertube::fresh_episodes_native(shows).await;
        after(req, move || {
            let items: Vec<Value> = got.into_iter().filter(|e| !crate::episode::heard(&s(e, "id"))).collect();
            if items.is_empty() {
                return;
            }
            let mut out = own;
            out[0]["title"] = tr("libPodcasts").into();
            out.insert(0, json!({ "title": tr("newEpisodes"), "items": items }));
            show(req, out, true);
        });
    });
}

fn load_heard(req: u64) {
    zp::rt::spawn(async move {
        let got = zp::rt::spawn_blocking(zp::db_recent).await;
        let items = match got {
            Ok(Ok(r)) => serde_json::to_value(r).unwrap_or_default(),
            _ => Value::Array(Vec::new()),
        };
        after(req, move || {
            let has = items.as_array().is_some_and(|i| !i.is_empty());
            let sec = json!({ "id": "heard", "title": tr("libHistory"), "items": items });
            show(req, if has { vec![sec] } else { Vec::new() }, true);
        });
    });
}

fn query(view: &str, limit: Option<u32>) -> zp::LibQuery {
    zp::LibQuery { collection: collection_of(view), tag: tag_of(view).map(str::to_string), limit }
}

/// Lista, chwila zapytania i pierwsze wiersze, gdy już przyjdą.
type Ahead = (String, Instant, std::sync::mpsc::Receiver<Vec<Packed>>);

/// Pierwsze wiersze własnej listy, czytane od wciśnięcia przycisku, żeby otwarcie na nie nie czekało.
pub fn ahead(view: &str) {
    // odczyt sprzed sekundy mógłby nie znać dodanego od tamtej pory utworu
    if AHEAD.with_borrow(|a| a.as_ref().is_some_and(|a| a.0 == view && a.1.elapsed() < Duration::from_secs(1))) {
        return;
    }
    // listę z regułą baza liczy dłużej, niż okno może czekać
    let rule = |id: i64| ST.with(|s| s.borrow().collections.iter().any(|c| c["id"] == id && !c["rule"].is_null()));
    if collection_of(view).is_some_and(rule) {
        return;
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let q = query(view, Some(FIRST_ROWS));
    AHEAD.set(Some((view.into(), Instant::now(), rx)));
    zp::rt::spawn_blocking(move || {
        let rows = zp::lib_query(q).ok()?;
        let one = |r| Packed::of(&lib_track(&serde_json::to_value(r).unwrap_or_default()));
        tx.send(rows.into_iter().map(one).collect()).ok()
    });
}

fn load_own(cat: &str, view: &str, req: u64) {
    match cat {
        "spotify" => {
            zp::rt::spawn(async move {
                match zp::spotify_catalog::mine().await {
                    Ok(items) => after(req, move || {
                        show(req, vec![json!({ "id": "spotify", "title": "", "items": items })], true);
                    }),
                    Err(e) => after(req, move || {
                        ST.with(|s| {
                            let mut s = s.borrow_mut();
                            s.loading = false;
                            s.error = crate::spotify::error(&e).unwrap_or_else(|| tr("libraryLoadError"));
                        });
                    }),
                }
            });
        }
        "heard" => load_heard(req),
        "favorites" => {
            let local = crate::favorites::list();
            let likes = ST.with(|s| s.borrow().likes.clone());
            let items = merge_favorites(&local, &likes);
            let has = !items.is_empty();
            if has || !ST.with(|s| s.borrow().authed) {
                let sec = json!({ "id": "__favorites", "title": tr("favs"), "items": items });
                show(req, if has { vec![sec] } else { Vec::new() }, true);
            }
            load_likes(req);
        }
        "downloads" => {
            zp::rt::spawn(async move {
                let files = zp::rt::spawn_blocking(zp::downloads_list)
                    .await
                    .unwrap_or_default();
                let size: u64 = files.iter().map(|f| f.size).sum();
                let items: Vec<Packed> = files.iter().map(|f| Packed::of(&download_track(f))).collect();
                after(req, move || {
                    let sec = json!({ "id": "__downloads", "title": "", "strapline": format_bytes(size) });
                    show_packed(req, sec, items, true);
                });
            });
        }
        "local" => {
            zp::rt::spawn(async move {
                let mut items: Vec<Packed> = Vec::new();
                let mut limit = FIRST_ROWS;
                loop {
                    let offset = items.len() as u32;
                    let read = move || zp::local_list(offset, limit).map(|p| pack_each(p, req, local_track));
                    let Ok(Ok(page)) = zp::rt::spawn_blocking(read).await else {
                        failed(req);
                        return;
                    };
                    // nikt już na tę listę nie patrzy, więc dalsze porcje nie mają po co się czytać
                    let Some(page) = page else { return };
                    let done = (page.len() as u32) < limit;
                    items.extend(page);
                    // baza zna kolejność bajtów, więc „Óla” stała za „Z”; w obrębie wykonawcy zostają albumy i numery
                    if done {
                        let whole = std::mem::take(&mut items);
                        let Ok(sorted) = zp::rt::spawn_blocking(move || by_artist(whole)).await else {
                            return failed(req);
                        };
                        items = sorted;
                    }
                    let all = items.clone();
                    after(req, move || {
                        let sec = json!({ "id": "local", "title": tr("libLocalSection") });
                        show_packed(req, sec, all, done);
                    });
                    if done {
                        return;
                    }
                    limit = LOCAL_PAGE;
                }
            });
        }
        _ if local_view(cat).is_some() => {
            let what = local_view(cat).unwrap_or_default();
            zp::rt::spawn(async move {
                let read = move || {
                    let mut items = zp::local_browse(what)?;
                    items.sort_by_cached_key(|a| crate::collate::key(a["title"].as_str().unwrap_or("")));
                    Ok::<_, String>(items)
                };
                let Ok(Ok(mut items)) = zp::rt::spawn_blocking(read).await else {
                    return failed(req);
                };
                after(req, move || {
                    for a in items.iter_mut() {
                        let Some(n) = a["count"].as_u64() else { continue };
                        let above = a["artist"].as_str().filter(|s| !s.is_empty()).map(|s| format!("{s} • "));
                        a["artist"] = (above.unwrap_or_default() + &tracks_label(n as usize)).into();
                    }
                    let sec = json!({ "id": format!("local-{what}"), "title": "", "items": items });
                    let has = sec["items"].as_array().is_some_and(|i| !i.is_empty());
                    show(req, if has { vec![sec] } else { Vec::new() }, true);
                });
            });
        }
        _ if server_view(cat).is_some() => {
            let Some((what, name)) = server_view(cat) else { return };
            let id = format!("server-{what}");
            zp::rt::spawn(async move {
                let servers = zp::media_server::servers().await;
                // przy kilku serwerach każdy ma swoją część z nazwą, przy jednym zostaje sam tytuł zakładki
                let many = servers.len() > 1;
                let (mut shown, mut lost) = (Vec::new(), 0);
                for (i, on) in servers.iter().enumerate() {
                    let mut items: Vec<Value> = Vec::new();
                    let before = shown.len();
                    loop {
                        let page = match zp::media_server::browse(&on.key, what, items.len()).await {
                            Ok(p) => p,
                            Err(e) => {
                                zp::diag::warn(format!("[app] server {what}: {e}"));
                                lost += 1;
                                if many {
                                    let text = format!("{}: {}", on.name, crate::homeserver::error(&e));
                                    after(req, move || crate::toast::push(&text, crate::toast::Tone::Error));
                                }
                                break;
                            }
                        };
                        let full = what == "albums" && page.len() >= zp::media_server::PAGE_LEN;
                        items.extend(page);
                        if items.is_empty() {
                            break;
                        }
                        let title = if many { on.name.clone() } else { tr(name) };
                        shown.truncate(before);
                        shown.push(json!({ "id": format!("{id}-{i}"), "title": title, "items": items }));
                        let all = shown.clone();
                        after(req, move || {
                            show(req, all, true);
                        });
                        if REQ.load(AtomicOrdering::Relaxed) != req {
                            return;
                        }
                        if !full || items.len() >= SERVER_ALBUMS {
                            break;
                        }
                    }
                }
                if lost == servers.len() {
                    failed(req);
                } else if shown.is_empty() {
                    after(req, move || {
                        show(req, Vec::new(), true);
                    });
                }
            });
        }
        "collections" if !view.is_empty() => {
            let rule = ST.with(|s| own_collection(&s.borrow())).map(|c| c["rule"].clone()).unwrap_or_default();
            ahead(view);
            let ready = AHEAD.take().filter(|a| a.0 == view);
            let view = view.to_string();
            let section = {
                let view = view.clone();
                move |items: &[Packed]| {
                    let none = if items.is_empty() { json!([]) } else { Value::Null };
                    json!({ "id": view, "title": "", "items": none })
                }
            };
            // baza oddaje je w 2 ms, a szkielet na jedną klatkę zamieniałby się w wiersze w trakcie przejścia
            let first = ready.and_then(|(_, _, rx)| rx.recv_timeout(Duration::from_millis(4)).ok());
            let mut limits = vec![Some(FIRST_ROWS), None];
            if let Some(items) = first {
                let done = items.len() as u32 != FIRST_ROWS;
                put(req, vec![section(&items)], items, done);
                if done {
                    return;
                }
                limits.remove(0);
            }
            let read = async move {
                for limit in limits {
                    let q = query(&view, limit);
                    let read = move || zp::lib_query(q).map(|r| pack_each(r, req, lib_track));
                    let Ok(Ok(rows)) = zp::rt::spawn_blocking(read).await else {
                        failed(req);
                        return;
                    };
                    let Some(items) = rows else { return };
                    let done = limit.is_none_or(|l| items.len() as u32 != l);
                    let sec = section(&items);
                    after(req, move || {
                        put(req, vec![sec], items, done);
                    });
                    if done {
                        return;
                    }
                }
            };
            if rule["liked"] != true {
                zp::rt::spawn(read);
                return;
            }
            let _ = slint::spawn_local(async move {
                crate::smart::liked_ready(&rule).await;
                zp::rt::spawn(read);
            });
        }
        _ => {
            ST.with(|s| s.borrow_mut().loading = false);
        }
    }
}

/// Plik z dysku jako utwór aplikacji.
pub(crate) fn local_track(f: &Value) -> Value {
    let mut t = json!({ "id": f["id"], "type": "track", "title": f["title"], "artist": f["artist"], "cover": "" });
    if let Some(a) = f["album"].as_str().filter(|a| !a.is_empty()) {
        t["album"] = json!(a);
    }
    if let Some(d) = f["duration"].as_f64().filter(|d| *d > 0.0) {
        t["durationSec"] = json!(d.round());
    }
    t
}

/// Tagi jako dopisek, odsłuchy z tego komputera do sortowania.
pub(crate) fn lib_track(t: &Value) -> Value {
    let tags: Vec<String> = t["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| Some(format!("#{}", g.as_str()?)))
        .collect();
    let mut out = json!({
        "id": t["id"], "type": "track", "title": t["title"], "artist": t["artist"],
        "cover": t["cover"].as_str().unwrap_or(""), "note": tags.join(" "),
        "own": { "plays": t["plays"], "last": t["lastPlayed"] },
    });
    if let Some(a) = t["album"].as_str() {
        out["album"] = json!(a);
    }
    if let Some(d) = t["durationSec"].as_f64() {
        out["durationSec"] = json!(d);
    }
    if t["explicit"] == true {
        out["explicit"] = json!(true);
    }
    out
}

/// Pełna lista polubionych to do 51 stron, więc przez 3 minuty wystarcza poprzednia.
fn load_likes(req: u64) {
    let fresh = ST.with(|s| {
        let s = s.borrow();
        !s.likes.is_empty()
            && s.likes_at
                .is_some_and(|t| t.elapsed() < Duration::from_secs(180))
    });
    if fresh || !ST.with(|s| s.borrow().authed) {
        ST.with(|s| s.borrow_mut().loading = false);
        return;
    }
    zp::rt::spawn(async move {
        let likes = zp::innertube::account_likes_native()
            .await
            .unwrap_or_default();
        after(req, move || {
            let likes: Vec<Value> = likes.as_array().cloned().unwrap_or_default();
            // bez sieci odpowiedź jest pusta, a serca z konta mają zostać na liście
            if !likes.is_empty() {
                ST.with(|s| {
                    let mut s = s.borrow_mut();
                    s.likes_at = Some(Instant::now());
                    s.likes = likes;
                });
                mark_hearts();
            }
            let items = merge_favorites(
                &crate::favorites::list(),
                &ST.with(|s| s.borrow().likes.clone()),
            );
            let has = !items.is_empty();
            let sec = json!({ "id": "__favorites", "title": tr("favs"), "items": items });
            show(req, if has { vec![sec] } else { Vec::new() }, true);
        });
    });
}

fn count_items(v: &Value) -> usize {
    v.as_array().into_iter().flatten().map(|s| s["items"].as_array().map_or(0, Vec::len)).sum()
}

thread_local! {
    // (język, zakładka) → sekcje; numer rośnie ze zmianą konta, żeby spóźniona odpowiedź nie wróciła
    static CACHE: RefCell<HashMap<(String, String), Box<str>>> = RefCell::default();
    static EPOCH: Cell<u32> = const { Cell::new(0) };
}

fn forget_cats() {
    CACHE.with(|c| c.borrow_mut().clear());
    EPOCH.set(EPOCH.get() + 1);
}

/// początek kategorii z tego konta do pokazania od razu, jako zwarty tekst JSON.
fn remember_cat(cat: &str, v: &Value) {
    let head: Vec<Value> = v
        .as_array()
        .into_iter()
        .flatten()
        .map(|sec| {
            let mut head = sec.clone();
            if let Some(items) = head["items"].as_array_mut() {
                items.truncate(KEPT);
            }
            head
        })
        .collect();
    let text = Value::Array(head).to_string().into_boxed_str();
    CACHE.with(|c| c.borrow_mut().insert((zp::innertube::native_lang(), cat.into()), text));
}

fn remembered(cat: &str) -> Option<Vec<Value>> {
    CACHE.with(|c| {
        let c = c.borrow();
        let text = c.get(&(zp::innertube::native_lang(), cat.to_string()))?;
        let v: Vec<Value> = serde_json::from_str(text).ok()?;
        (!v.is_empty()).then_some(v)
    })
}

/// Biblioteka zalogowanych, potem reszta długich sekcji; sesja wygasła wraca do widoku gościa.
fn load_account(cat: &str, req: u64) {
    crate::sidebar::load_user();
    // wynik krótszy od tego, co już widać, zgubiłby przewinięcie, więc czeka na całość
    let mut had = match remembered(cat) {
        Some(old) => {
            let n = old.iter().map(|s| s["items"].as_array().map_or(0, Vec::len)).sum();
            show(req, old, false);
            n
        }
        None => 0,
    };
    let cat = cat.to_string();
    let copy = format!("lib:{cat}");
    let place = zp::kept::place(&copy);
    zp::rt::spawn(async move {
        // po starcie programu pamięć jest pusta, a kopia z dysku nie czeka na sieć
        if had == 0 {
            if let Some(old) = zp::kept::load(&copy).await {
                had = count_items(&old);
                after(req, move || {
                    show(req, old.as_array().cloned().unwrap_or_default(), false);
                });
            }
        }
        let got = zp::innertube::library_native(cat.clone(), false, |_| {}).await;
        let first = got.as_ref().ok().map(count_items);
        let name = cat.clone();
        after(req, move || match got {
            Ok(v) => {
                if had == 0 {
                    remember_cat(&name, &v);
                    prefetch(name);
                }
                show(req, v.as_array().cloned().unwrap_or_default(), count_items(&v) >= had);
            }
            Err(e) if e.contains("session expired") => session_expired(),
            Err(e) => {
                zp::diag::warn(format!("[app] library: {e}"));
                ST.with(|s| {
                    let mut s = s.borrow_mut();
                    s.loading = false;
                    if had == 0 {
                        s.sections.clear();
                        s.error = tr("libraryLoadError");
                    }
                });
            }
        });
        // reszta długiej kategorii porcjami; bez nowych pozycji nic się nie przerysowuje
        let Some(first) = first.filter(|n| *n > 0) else { return };
        let more = move |v: Value| {
            if count_items(&v) > first.max(had) {
                after(req, move || {
                    show(req, v.as_array().cloned().unwrap_or_default(), true);
                });
            }
        };
        if let Ok(whole) = zp::innertube::library_native(cat.clone(), true, more).await {
            zp::kept::save(&place, &whole);
            after(req, move || {
                remember_cat(&cat, &whole);
                if cat == "uploads" || had > first || count_items(&whole) > first {
                    show(req, whole.as_array().cloned().unwrap_or_default(), true);
                }
            });
        }
    });
}

/// pozostałe zakładki po kolei w tle, żeby pierwsze wejście w każdą pokazało ją od razu.
fn prefetch(except: String) {
    if CACHE.with(|c| c.borrow().len()) > 1 {
        return;
    }
    let epoch = EPOCH.get();
    let _ = slint::spawn_local(async move {
        for cat in ["playlists", "songs", "albums", "artists", "subscriptions", "history", "podcasts"] {
            if cat == except || remembered(cat).is_some() {
                continue;
            }
            let task = zp::rt::spawn(zp::innertube::library_native(cat.to_string(), false, |_| {}));
            match task.await {
                Ok(Ok(v)) if EPOCH.get() == epoch => remember_cat(cat, &v),
                _ => return,
            }
        }
    });
}

/// Kolekcje i tagi od nowa; nieudany odczyt zostawia poprzednie.
pub fn refresh_shelf() {
    zp::rt::spawn(async {
        let got = zp::rt::spawn_blocking(|| (zp::lib_collections(), zp::lib_tags())).await;
        let Ok((Ok(cols), tags)) = got else {
            return;
        };
        let cols = serde_json::to_value(cols).unwrap_or_default();
        let tags = serde_json::to_value(tags.unwrap_or_default()).unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            let cols: Vec<Value> = cols.as_array().cloned().unwrap_or_default();
            sync_collections(&cols);
            let tags = tags.as_array().cloned().unwrap_or_default();
            let same = ST.with(|s| {
                let mut s = s.borrow_mut();
                let same = s.collections == cols && s.tags == tags;
                (s.collections, s.tags) = (cols, tags);
                same
            });
            if same {
                // otwarta lista 10 000 utworów układa się 35 ms, a nic się w niej nie zmieniło
                with_window(|w| {
                    crate::sidebar::render(w);
                    crate::browse::sync_pin(w);
                });
            } else {
                shelf_changed();
            }
        });
    });
}

/// Pasek idzie za zmianą nazwy i usunięciem kolekcji.
fn sync_collections(cols: &[Value]) {
    let sh = shelf();
    let names: HashMap<String, String> = cols
        .iter()
        .map(|c| (format!("lib:{}", c["id"]), s(c, "name")))
        .collect();
    let keep = |id: &str| !id.starts_with("lib:") || names.contains_key(id);
    let mut next = sh.clone();
    if let Some(a) = sh["assign"].as_object() {
        next["assign"] = Value::Object(
            a.iter()
                .filter(|(k, _)| keep(k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        );
    }
    if let Some(p) = sh["pins"].as_array() {
        next["pins"] = p
            .iter()
            .filter(|p| keep(p["id"].as_str().unwrap_or("")))
            .map(|p| {
                let mut p = p.clone();
                if let Some(n) = names.get(p["id"].as_str().unwrap_or("")) {
                    p["title"] = json!(n);
                }
                p
            })
            .collect();
    }
    for k in ["hidden", "order"] {
        if let Some(l) = sh[k].as_array() {
            next[k] = l
                .iter()
                .filter(|x| keep(x.as_str().unwrap_or("")))
                .cloned()
                .collect();
        }
    }
    if next != sh {
        shelf_save(&next);
    }
}

/// Kolekcje z tego komputera ({id, name, folder, count, rule}) dla paska bocznego.
pub fn collections() -> Vec<Value> {
    ST.with(|s| s.borrow().collections.clone())
}

/// Kolekcje, tagi albo pasek się zmieniły: kafle, przypięte i pasek boczny od nowa.
pub fn shelf_changed() {
    with_window(|w| {
        crate::sidebar::render(w);
        crate::browse::sync_pin(w);
        if ST.with(|s| s.borrow().open) {
            render(w);
        }
    });
}

/// Lista ulubionych się zmieniła (serce w odtwarzaczu, usunięcie z listy).
pub fn favorites_changed() {
    mark_hearts();
    let (open, cat, authed) = ST.with(|s| {
        let s = s.borrow();
        (s.open, s.cat.clone(), s.authed)
    });
    if open && (cat == "favorites" || (cat == "landing" && !authed)) {
        with_window(load);
    }
}

fn go(w: &AppWindow, entry: String) {
    w.global::<Nav>().invoke_go(entry.into());
}

/// Zakładka albo lista z „Kolekcji i tagów”.
pub(crate) fn open_library(w: &AppWindow, cat: &str, view: Option<&str>) {
    let entry = match (cat, view) {
        ("collections", Some(v)) => format!("library:collections:{v}"),
        ("favorites" | "downloads", None) => cat.to_string(),
        _ => format!("library:{cat}"),
    };
    go(w, entry);
}

/// Kolekcja otwiera swoją listę, reszta stronę albo od razu gra.
pub fn open_pin(w: &AppWindow, item: &Value) {
    match collection_of(item["id"].as_str().unwrap_or("")) {
        Some(n) => open_library(w, "collections", Some(&format!("lib:{n}"))),
        None => crate::play::item(item, &[], "", false),
    }
}

fn list_view() -> (String, ListView) {
    ST.with(|s| {
        let s = s.borrow();
        (
            s.list.clone(),
            s.views.get(&s.list).cloned().unwrap_or_else(|| ListView::saved(&s.list)),
        )
    })
}

fn set_view(w: &AppWindow, f: impl FnOnce(&mut ListView)) {
    let (id, mut v) = list_view();
    let was = (v.by, v.desc, v.grid);
    f(&mut v);
    if was != (v.by, v.desc, v.grid) {
        crate::sorts::put(&id, crate::sorts::Saved { by: v.by.into(), desc: v.desc, grid: v.grid });
        // pisanie w filtrze zostaje bez przejścia, bo każda litera gasiłaby listę
        crate::veil::view(w);
    }
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.views.insert(id, v);
        s.picked.clear();
    });
    render(w);
    let lib = w.global::<Lib>();
    lib.set_list_rev(lib.get_list_rev() + 1);
}

fn sort_menu(w: &AppWindow, anchor: [f32; 4]) {
    let (_, v) = list_view();
    let (page, smart, own) = ST.with(|s| {
        let s = s.borrow();
        let own = s.rows.first().or(s.all.first()).is_some_and(|t| t.value().get("own").is_some());
        let smart = own_collection(&s).is_some_and(|c| !c["rule"].is_null());
        (s.page.is_some(), smart, own)
    });
    let mut sorts = vec!["order", "title", "artist"];
    if page {
        sorts.extend(["album", "time"]);
        if own {
            sorts.extend(["plays", "recent"]);
        }
    }
    let order = smart.then(|| tr("smartOrder"));
    // kolejność, w której lista przyszła, bywa jedną z pozostałych; zostaje raz, na górze
    let first = sort_label("order", order.as_deref());
    sorts.retain(|by| *by == "order" || sort_label(by, None) != first);
    let items: Vec<MenuItem> = sorts
        .iter()
        .map(|by| MenuItem {
            key: (*by).into(),
            section: SharedString::new(),
            label: sort_label(by, order.as_deref()).into(),
            hint: SharedString::new(),
            mark: *by == v.by || (*by == "order" && !sorts.contains(&v.by)),
            danger: false,
        })
        .collect();
    crate::menu::open(w, "lib-sort", anchor, items, move |w, key| {
        let by = sorts.iter().copied().find(|b| *b == key).unwrap_or("order");
        set_view(w, |v| {
            v.by = by;
            v.desc = false;
        });
    });
}

/// Do kolejki od razu bez pustych pól, bo pełne 10 000 utworów to chwilowo ponad 20 MB.
fn queued(rows: &[Packed]) -> Vec<Value> {
    rows.iter().map(|t| headless::slim(t.value())).collect()
}

/// Utwory do grania z listy: posortowane wszystkie, nie wynik szukania.
fn play_row(i: usize, play: bool) {
    let picked = ST.with(|s| {
        let s = s.borrow();
        let t = s.rows.get(i)?.value();
        if let Some((id, title)) = &s.page {
            if s.all.is_empty() {
                return Some((t, queued(&s.rows), title.clone()));
            }
            let v = s.views.get(id).cloned().unwrap_or_else(|| ListView::saved(id));
            return Some((t, queued(&sort_list(s.all.clone(), v.by, v.desc)), title.clone()));
        }
        let k = *s.owner.get(i)?;
        let items = s.rows.iter().zip(&s.owner).filter(|p| *p.1 == k);
        let items = items.map(|p| headless::slim(p.0.value())).collect::<Vec<_>>();
        Some((t, items, s.titles.get(k)?.clone()))
    });
    let Some((t, list, title)) = picked else {
        return;
    };
    with_window(|w| {
        if play && t["id"].as_str() == Some(w.global::<crate::ui::Now>().get_track_id().as_str()) {
            zp::tray_action("toggle-play");
            return;
        }
        if collection_of(t["id"].as_str().unwrap_or("")).is_some() {
            open_pin(w, &t);
            return;
        }
        crate::play::row(&t, list, &title, play);
    });
}

/// „Odtwórz wszystko” z widocznych wierszy; losowo bez dwóch utworów wykonawcy z rzędu.
fn play_page(mode: &str) {
    let (rows, title, at) = ST.with(|s| {
        let s = s.borrow();
        (
            queued(&s.rows),
            s.page.as_ref().map(|p| p.1.clone()).unwrap_or_default(),
            s.resume.filter(|_| mode == "resume").unwrap_or(0),
        )
    });
    let Some(first) = rows.get(at).cloned() else { return };
    if mode == "shuffle" {
        crate::play::shuffled(rows, &title, None);
    } else {
        crate::play::tracks_of(&first, rows, Some(&title), None, at);
    }
    with_window(|w| w.global::<Lib>().set_resume(SharedString::new()));
}

/// `next` zaraz za bieżącym, inaczej za dołożonymi; pusta kolejka od razu gra.
pub(crate) fn enqueue(tracks: Vec<Value>, title: String, next: bool) {
    if tracks.is_empty() {
        return;
    }
    // gość „Słuchaj razem” wysyła najwyżej 50 utworów, bo przekaźnik odrzuca serie; paczka w jednej wiadomości
    const SENT: usize = 50;
    let sent: Vec<_> = tracks.iter().take(SENT).filter_map(zp::together::propose).collect();
    if sent.contains(&false) {
        return toast::push(&tr("togetherClosed"), Tone::Info);
    }
    if !sent.is_empty() {
        let title = if tracks.len() > SENT { format!("{title} ({SENT} / {})", tracks.len()) } else { title };
        return toast::push(&tr("togetherSent").replace("{title}", &title), Tone::Success);
    }
    let (len, at, current) = headless::with_queue(|q, i| {
        let mut end = i + 1;
        while !next && end < q.len() && q[end]["added"].as_bool().unwrap_or(false) {
            end += 1;
        }
        (q.len(), end.min(q.len()), i < q.len())
    });
    if len == 0 || !current {
        crate::play::tracks(&tracks[0], &tracks, None);
        return;
    }
    let insert: Vec<Value> = tracks
        .into_iter()
        .map(|mut t| {
            t["added"] = json!(true);
            if let Some(o) = t.as_object_mut() {
                o.remove("similar");
                o.remove("suggested");
            }
            t
        })
        .collect();
    let _ = headless::edit_queue(headless::QueueEdit {
        base: headless::queue_rev(),
        full: false,
        start: at,
        delete: 0,
        insert,
        index: None,
    });
    crate::player::poke();
    let key = if next { "ctxQueuedNext" } else { "ctxQueued" };
    toast::push(&tr(key).replace("{title}", &title), Tone::Success);
}

/// Numery zaznaczonych wierszy i ich utwory, dla menu całego zaznaczenia.
pub fn picked_rows() -> (Vec<usize>, Vec<Value>) {
    let (tracks, rows) = picked_tracks();
    (rows, tracks)
}

fn picked_tracks() -> (Vec<Value>, Vec<usize>) {
    ST.with(|s| {
        let s = s.borrow();
        let idx: Vec<usize> = s
            .picked
            .iter()
            .copied()
            .filter(|&i| i < s.rows.len())
            .collect();
        (idx.iter().map(|&i| s.rows[i].value()).collect(), idx)
    })
}

fn picked(w: &AppWindow) {
    let n = ST.with(|s| s.borrow().picked.len());
    let lib = w.global::<Lib>();
    lib.set_picked(n as i32);
    lib.set_picked_label(tr("pmSelected").replace("{n}", &n.to_string()).into());
}

/// Ctrl przełącza, Shift zaznacza zakres od kotwicy, potem wystarczy klik.
/// Zwraca nowe zaznaczenie i kotwicę; `can` odrzuca wiersze, których nie da się zaznaczyć.
pub fn pick_rows(
    picked: &BTreeSet<usize>,
    anchor: usize,
    i: usize,
    (ctrl, shift): (bool, bool),
    can: impl Fn(usize) -> bool,
) -> (BTreeSet<usize>, usize) {
    let mut next = if shift && !ctrl { BTreeSet::new() } else { picked.clone() };
    if shift {
        let from = if picked.is_empty() { i } else { anchor };
        next.extend((from.min(i)..=from.max(i)).filter(|j| can(*j)));
        return (next, from);
    }
    if !next.remove(&i) && can(i) {
        next.insert(i);
    }
    (next, i)
}

fn select(w: &AppWindow, i: usize, ctrl: bool, shift: bool) {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let s = &mut *s;
        let Some(t) = s.rows.get(i) else { return };
        if !is_track_row(&t.value()) {
            return;
        }
        // zaznaczenie żyje w jednej liście naraz, a każda sekcja to osobna lista
        let k = s.owner.get(i).copied().unwrap_or(0);
        if s.picked
            .first()
            .is_some_and(|&p| s.owner.get(p).copied().unwrap_or(0) != k)
        {
            s.picked.clear();
        }
        let can = |j: usize| {
            s.rows.get(j).is_some_and(|t| is_track_row(&t.value())) && s.owner.get(j).copied().unwrap_or(0) == k
        };
        (s.picked, s.anchor) = pick_rows(&s.picked, s.anchor, i, (ctrl, shift), can);
    });
    window(w);
    picked(w);
}

fn unpick(w: &AppWindow) {
    ST.with(|s| s.borrow_mut().picked.clear());
    window(w);
    picked(w);
}

fn pick_all(w: &AppWindow) {
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let k = s
            .picked
            .first()
            .and_then(|&p| s.owner.get(p).copied())
            .unwrap_or(0);
        let all: BTreeSet<usize> = (0..s.rows.len())
            .filter(|&i| is_track_row(&s.rows[i].value()) && s.owner.get(i).copied().unwrap_or(0) == k)
            .collect();
        s.picked = all;
    });
    window(w);
    picked(w);
}

/// Usuwa zaznaczone z otwartej listy i mówi, ile ubyło.
fn remove_picked(w: &AppWindow) {
    let (tracks, _) = picked_tracks();
    if !tracks.is_empty() {
        remove_tracks(w, tracks);
        unpick(w);
    }
}

/// Usuwanie w menu utworu: pobrane i własna kolekcja (serce i wgrane mają w menu własne pozycje).
pub fn remove_label() -> Option<String> {
    let mut label = String::new();
    with_window(|w| label = w.global::<Lib>().get_remove_label().to_string());
    (label == tr("dlDelete") || label == tr("libRemoveFromCollection")).then_some(label)
}

/// Usunięcie z otwartej listy biblioteki: ulubione, pobrane, własna kolekcja, historia albo wgrane.
pub fn remove_tracks(w: &AppWindow, tracks: Vec<Value>) {
    let (cat, coll) = ST.with(|s| {
        let s = s.borrow();
        (
            s.cat.clone(),
            own_collection(&s).and_then(|c| c["id"].as_i64()),
        )
    });
    let n = tracks.len();
    let removed_text = |n: usize| tr("pmRemoved").replace("{count}", &tracks_label(n));
    let ids: Vec<String> = tracks.iter().map(|t| s(t, "id")).collect();
    match (cat.as_str(), coll) {
        ("favorites", _) => {
            let places = crate::favorites::unlike(&tracks);
            toast::push_action(&removed_text(n), Tone::Success, 6000, &tr("undo"), move |w| {
                crate::favorites::relike(&tracks, &places);
                load(w);
            });
        }
        ("downloads", _) => {
            zp::rt::spawn(async move {
                let job = zp::rt::spawn_blocking(move || {
                    // bez tego utwór usunięty ręcznie pobrałby się sam od nowa
                    let auto = crate::autodl::on();
                    for id in &ids {
                        zp::downloads_delete(id.clone())?;
                        if auto {
                            crate::autodl::change(|m| drop(m.insert(id.clone(), "skip".into())));
                        }
                    }
                    Ok::<(), String>(())
                })
                .await;
                let err = job.map_err(|e| e.to_string()).and_then(|r| r).err();
                let _ = slint::invoke_from_event_loop(move || {
                    match err {
                        None => toast::push_action(&removed_text(n), Tone::Success, 6000, &tr("undo"), move |_| {
                            crate::downloads::all(String::new(), tracks.clone());
                        }),
                        Some(e) => toast::push(&toast::error_text(&e), Tone::Error),
                    }
                    with_window(load);
                });
            });
        }
        ("collections", Some(id)) => {
            zp::rt::spawn(async move {
                let job = zp::rt::spawn_blocking(move || {
                    ids.into_iter()
                        .map(|v| zp::lib_collection_remove(id, v))
                        .collect::<Result<Vec<_>, _>>()
                })
                .await;
                let got = job.map_err(|e| e.to_string()).and_then(|r| r);
                let _ = slint::invoke_from_event_loop(move || {
                    match got {
                        Ok(at) => toast::push_action(&removed_text(n), Tone::Success, 6000, &tr("undo"), move |_| {
                            let back: Vec<_> = tracks.iter().map(track_in).zip(at.clone()).collect();
                            restore_to_collection(id, back);
                        }),
                        Err(e) => toast::push(&toast::error_text(&e), Tone::Error),
                    }
                    refresh_shelf();
                    with_window(load);
                });
            });
        }
        ("history", _) => remove_history(tracks),
        ("uploads", _) => ask_uploads(w, tracks),
        _ => {}
    }
}

/// Edytowalne playlisty konta (tylko dla utworów z YouTube), kolekcje z tego komputera i nowa kolekcja.
pub(crate) fn add_menu(w: &AppWindow, anchor: [f32; 4], tracks: Vec<Value>, done: impl Fn(&AppWindow) + 'static) {
    let items = add_items(&tracks);
    let names: Vec<(String, String)> = items.iter().map(|i| (i.key.to_string(), i.label.to_string())).collect();
    crate::menu::open(w, "lib-add", anchor, items, move |w, key| {
        if key.is_empty() {
            return;
        }
        let name = names.iter().find(|n| n.0 == key).map(|n| n.1.clone()).unwrap_or_default();
        add_chosen(w, key, &name, tracks.clone());
        // okno nowej kolekcji można anulować, więc zaznaczenie zostaje do zapisu
        if key != "collection:new" {
            done(w);
        }
    });
}

/// Pozycje „Dodaj do”: kolekcje i nowa kolekcja, pod nimi edytowalne listy konta (tylko utwory z YouTube).
pub(crate) fn add_items(tracks: &[Value]) -> Vec<MenuItem> {
    let sh = shelf();
    let cols = ST.with(|s| s.borrow().collections.clone());
    let section: SharedString = zp::i18n::upper(&tr("ctxCollections")).into();
    let last = zp::prefs::value("zenith_last_playlist").unwrap_or_default();
    let online = tracks.iter().all(|t| crate::playerview::video_id(&s(t, "id")) || crate::spotify::is_track(t));
    let yt: SharedString = zp::i18n::upper(&tr("ctxAddToPlaylist")).into();
    let mut lists: Vec<MenuItem> = crate::sidebar::user_lists()
        .iter()
        .filter(|p| online && crate::playlists::editable_id(&s(p, "id")))
        .map(|p| MenuItem {
            key: s(p, "id").into(),
            section: yt.clone(),
            label: s(p, "title").into(),
            hint: SharedString::new(),
            mark: false,
            danger: false,
        })
        .collect();
    // lista z regułą układa się sama, więc dodany utwór nigdy by się w niej nie pokazał
    let ids: Vec<String> = tracks.iter().map(|t| s(t, "id")).collect();
    let within = zp::lib_collections_with(&ids).unwrap_or_default();
    let mut items: Vec<MenuItem> = cols
        .iter()
        .filter(|c| c["rule"].is_null())
        .map(|c| {
            let folder = sh["folders"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|f| f["id"] == sh["assign"][format!("lib:{}", c["id"])])
                .map(|f| format!("{} / ", s(f, "name")))
                .unwrap_or_default();
            MenuItem {
                key: format!("collection:{}", c["id"]).into(),
                section: section.clone(),
                label: format!("{folder}{}", s(c, "name")).into(),
                hint: SharedString::new(),
                mark: c["id"].as_i64().is_some_and(|id| within.contains(&id)),
                danger: false,
            }
        })
        .collect();
    // ostatnio wybrana na początek swojej grupy
    for group in [&mut items, &mut lists] {
        if let Some(i) = group.iter().position(|x| x.key.as_str() == last) {
            group[..=i].rotate_right(1);
        }
    }
    items.push(MenuItem {
        key: "collection:new".into(),
        section,
        label: tr("libNewCollection").into(),
        hint: SharedString::new(),
        mark: false,
        danger: false,
    });
    if lists.is_empty() {
        lists.push(MenuItem {
            key: SharedString::new(),
            section: yt,
            label: tr("ctxNoPlaylists").into(),
            hint: SharedString::new(),
            mark: false,
            danger: false,
        });
    }
    items.extend(lists);
    items
}

/// Wybór z `add_items`: `name` to podpis pozycji, czyli nazwa listy konta.
pub(crate) fn add_chosen(w: &AppWindow, key: &str, name: &str, tracks: Vec<Value>) {
    if tracks.iter().any(crate::spotify::is_track) {
        let (key, name) = (key.to_string(), name.to_string());
        return crate::spotify::settled(w, tracks, move |w, found| add_chosen(w, &key, &name, found));
    }
    if key == "collection:new" {
        dialog_new(w, tracks);
        return;
    }
    match key.strip_prefix("collection:").and_then(|k| k.parse::<i64>().ok()) {
        Some(id) => add_to_collection(id, collection_name(id), tracks, Some(key.to_string())),
        None => add_to_playlist(key.to_string(), name.to_string(), tracks.iter().map(|t| s(t, "id")).collect()),
    }
}

/// Album, playlista albo wykonawca zapisany na koncie, którego da się stąd usunąć; własna playlista nie.
pub(crate) fn removable(card: &Value) -> bool {
    let id = card["id"].as_str().unwrap_or("");
    let saved = ST.with(|s| {
        let s = s.borrow();
        // „Artyści” i „Wszystko” pokazują też wykonawców samych utworów, których nikt nie subskrybuje
        let cats: &[&str] = match card["type"] == "artist" {
            true => &["subscriptions"],
            false => &["landing", "playlists", "albums", "podcasts"],
        };
        let mut items = s.sections.iter().flat_map(|x| x["items"].as_array().into_iter().flatten());
        s.authed && cats.contains(&s.cat.as_str()) && items.any(|x| x["id"] == id)
    });
    saved && !crate::playlists::own_list(id)
}

/// Prawy przycisk na kaflu kolekcji i na tagu.
fn tile_menu(w: &AppWindow, view: &str, anchor: [f32; 4]) {
    let title = match (collection_of(view), tag_of(view)) {
        (Some(id), _) => collection_name(id),
        (_, Some(tag)) => format!("#{tag}"),
        _ => tr("libAllSaved"),
    };
    let card = json!({ "id": view, "type": "playlist", "title": title, "artist": "", "cover": "" });
    crate::cardmenu::open(w, "library", card, anchor);
}

/// Wiersz albo karta biblioteki dla menu pod prawym przyciskiem.
pub fn item_at(i: usize) -> Option<Value> {
    ST.with(|s| s.borrow().rows.get(i).map(Packed::value))
}

/// Wiersz utworu z listy biblioteki.
pub fn track_at(i: usize) -> Option<Value> {
    item_at(i).filter(crate::trackmenu::is_track)
}

/// DownloadsBar: „Pobierz bieżący” dla grającego utworu z YouTube, którego jeszcze nie ma wśród `items`.
/// `current` to grający utwór, którego nie ma jeszcze wśród pobranych.
fn dl_bar(lib: &Lib, current: bool) {
    lib.set_dl_current(current);
    lib.set_dl_busy(crate::downloads::status().into());
    lib.set_dl_format(crate::downloads::format_label(&crate::downloads::format()).into());
}

/// Postęp pobierania i licznik kopii w pasku Pobranych; koniec pobierania odświeża listę.
pub fn dl_status(busy: &str, copying: &str, finished: bool) {
    let on = ST.with(|s| {
        let s = s.borrow();
        s.open && s.cat == "downloads"
    });
    with_window(|w| {
        let lib = w.global::<Lib>();
        lib.set_dl_busy(busy.into());
        lib.set_dl_copying(copying.into());
        if finished && on {
            // nowy plik wchodzi na górę listy, więc zaznaczenie po numerach wierszy wskazałoby inne utwory
            ST.with(|s| s.borrow_mut().picked.clear());
            picked(w);
            load(w);
        }
    });
}

/// Postęp „Pobierz całość” na przycisku otwartej strony listy.
pub fn bulk_changed() {
    let list = ST.with(|s| s.borrow().page.as_ref().map(|p| p.0.clone()));
    if let Some(list) = list {
        with_window(|w| w.global::<Lib>().set_dl_progress(crate::downloads::progress(&list).into()));
    }
}

/// Otwarta zakładka Pobrane: menu utworu zapisuje kopię zamiast pobierać.
/// Otwarta lista utworów biblioteki (id, tytuł) dla „Ukryj tutaj”; pobrane nie, bo ich nie filtrujemy.
pub fn list_ref() -> Option<(String, String)> {
    ST.with(|s| s.borrow().page.clone()).filter(|p| p.0 != "__downloads")
}

/// Ukryty albo zablokowany utwór znika z otwartej listy bez wczytywania jej od nowa.
pub fn refilter() {
    // zamknięta biblioteka filtruje się przy otwarciu, a tu zaznaczyłaby w pasku kolekcję, której nie widać
    if ST.with(|s| s.borrow().open) {
        with_window(render);
        // liczby na kafelkach kolekcji i tagów idą za filtrami
        refresh_shelf();
    }
}

pub fn on_downloads() -> bool {
    ST.with(|s| s.borrow().cat == "downloads")
}

/// Wpisy historii konta znikają po feedbackTokens; historia wczytuje się od nowa.
pub fn remove_history(tracks: Vec<Value>) {
    let tokens: Vec<String> = tracks
        .iter()
        .filter_map(|t| t["historyToken"].as_str().map(str::to_string))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if tokens.is_empty() {
        return;
    }
    let n = tracks.len();
    let body = json!({ "feedbackTokens": tokens });
    let task = zp::rt::spawn(zp::innertube::action_native("feedback".into(), body));
    let _ = slint::spawn_local(async move {
        if !matches!(task.await, Ok(Ok(_))) {
            toast::push(&tr("pmActionFailed"), Tone::Error);
            return;
        }
        toast::push(&tr("pmRemoved").replace("{count}", &tracks_label(n)), Tone::Success);
        with_window(load);
    });
}

/// Brakujące utwory na listę konta; jeden już obecny można dodać drugi raz.
fn add_to_playlist(id: String, name: String, ids: Vec<String>) {
    zp::prefs::put("zenith_last_playlist", &id);
    let task = zp::rt::spawn(crate::playlists::add_missing(id.clone(), ids.clone()));
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        crate::sidebar::load_user();
        match got {
            Ok(0) if ids.len() == 1 => {
                let list = name.clone();
                let again = move |_: &AppWindow| {
                    let (id, ids) = (id.clone(), ids.clone());
                    let task = zp::rt::spawn(crate::playlists::add_tracks(id, ids));
                    let name = list.clone();
                    let _ = slint::spawn_local(async move {
                        match task.await.is_ok_and(|r| r.is_ok()) {
                            true => toast::push(&tr("addedToPlaylist").replace("{name}", &name), Tone::Success),
                            false => toast::push(&tr("addToPlaylistFailed"), Tone::Error),
                        }
                    });
                };
                let text = tr("alreadyInPlaylist").replace("{name}", &name);
                toast::push_action(&text, Tone::Info, 6000, &tr("addAnyway"), again);
            }
            Ok(0) => toast::push(&tr("alreadyInPlaylist").replace("{name}", &name), Tone::Info),
            Ok(n) if ids.len() == 1 && n == 1 => {
                toast::push(&tr("addedToPlaylist").replace("{name}", &name), Tone::Success)
            }
            Ok(n) => {
                let text = tr("pmAdded").replace("{count}", &crate::queue::tracks_label(n)).replace("{name}", &name);
                toast::push(&text, Tone::Success)
            }
            Err(e) => {
                zp::diag::warn(format!("[app] adding to a playlist: {e}"));
                toast::push(&tr("addToPlaylistFailed"), Tone::Error)
            }
        }
    });
}

pub(crate) fn track_in(t: &Value) -> zp::LibTrackIn {
    let cover = [s(t, "coverSmall"), s(t, "cover")]
        .into_iter()
        .find(|c| !c.is_empty());
    zp::LibTrackIn {
        id: s(t, "id"),
        title: s(t, "title"),
        artist: s(t, "artist"),
        album: t["album"].as_str().map(str::to_string),
        duration_sec: t["durationSec"].as_f64(),
        cover,
        explicit: t["explicit"].as_bool(),
    }
}

/// Po kolei, potem kolekcje od nowa i komunikat z nazwą; `remember` to klucz ostatniej listy.
pub(crate) fn add_to_collection(id: i64, name: String, tracks: Vec<Value>, remember: Option<String>) {
    let rows: Vec<zp::LibTrackIn> = tracks.iter().map(track_in).collect();
    zp::rt::spawn(async move {
        let job = zp::rt::spawn_blocking(move || {
            rows.into_iter()
                .try_for_each(|t| zp::lib_collection_add(id, t))?;
            if let Some(k) = remember {
                zp::prefs::put("zenith_last_playlist", &k);
            }
            Ok::<(), String>(())
        })
        .await;
        let err = job.map_err(|e| e.to_string()).and_then(|r| r).err();
        let _ = slint::invoke_from_event_loop(move || {
            match err {
                None => toast::push(
                    &tr("ctxAddedToCollection").replace("{name}", &name),
                    Tone::Success,
                ),
                Some(e) => toast::push(&toast::error_text(&e), Tone::Error),
            }
            refresh_shelf();
            let shown = ST.with(|st| {
                let st = st.borrow();
                st.open && st.view == format!("lib:{id}")
            });
            if shown {
                with_window(load);
            }
        });
    });
}

/// Liczba utworów otwartej własnej kolekcji, gdy stoją w jej kolejności; posortowanych nie ma jak ułożyć.
pub(crate) fn movable() -> Option<usize> {
    ST.with(|st| {
        let st = st.borrow();
        own_collection(&st).filter(|c| c["rule"].is_null())?;
        let v = st.views.get(&st.list).cloned().unwrap_or_else(|| ListView::saved(&st.list));
        (v.by == "order" && !v.desc && v.query.trim().is_empty()).then_some(st.rows.len())
    })
}

pub(crate) fn move_to(video: String, before: Option<String>) {
    let Some(id) = ST.with(|st| collection_of(&st.borrow().view)) else { return };
    let task = zp::rt::spawn_blocking(move || zp::lib_collection_move(id, &video, before.as_deref()));
    let _ = slint::spawn_local(async move {
        if let Err(e) = task.await.map_err(|e| e.to_string()).and_then(|r| r) {
            toast::push(&toast::error_text(&e), Tone::Error);
        }
        with_window(load);
    });
}

fn restore_to_collection(id: i64, back: Vec<(zp::LibTrackIn, Option<i64>)>) {
    let task = zp::rt::spawn_blocking(move || {
        back.into_iter()
            .try_for_each(|(t, pos)| pos.map_or(Ok(()), |pos| zp::lib_collection_restore(id, t, pos)))
    });
    let _ = slint::spawn_local(async move {
        if let Err(e) = task.await.map_err(|e| e.to_string()).and_then(|r| r) {
            toast::push(&e, Tone::Error);
        }
        refresh_shelf();
        with_window(load);
    });
}

/// Kolekcja po samej nazwie; etykieta w menu ma przed nią folder z paska bocznego.
pub(crate) fn collection_id(name: &str) -> Option<i64> {
    ST.with(|st| st.borrow().collections.iter().find(|c| c["name"] == name).and_then(|c| c["id"].as_i64()))
}

fn collection_name(id: i64) -> String {
    ST.with(|st| {
        st.borrow()
            .collections
            .iter()
            .find(|c| c["id"] == id)
            .map(|c| s(c, "name"))
            .unwrap_or_default()
    })
}

/// Menu „…” strony listy: przypięcie, czynności kolekcji, eksport.
fn more_menu(w: &AppWindow, anchor: [f32; 4]) {
    let (page, coll) = ST.with(|s| {
        let s = s.borrow();
        (s.page.clone(), own_collection(&s))
    });
    let Some((id, title)) = page else { return };
    let sh = shelf();
    let mut items = Vec::new();
    let item = |key: &str, label: String| MenuItem {
        key: key.into(),
        section: SharedString::new(),
        label: label.into(),
        hint: SharedString::new(),
        mark: false,
        danger: key == "delete",
    };
    if id.starts_with("lib:") {
        items.push(item(
            "pin",
            tr(if is_pinned(&sh, &id) { "unpin" } else { "pin" }),
        ));
    }
    if coll.is_some() {
        items.push(MenuItem { mark: crate::autodl::keeps(&id), ..item("keep", tr("dlKeepList")) });
    }
    if let Some(c) = &coll {
        items.push(item("edit", tr(if c["rule"].is_null() { "libRenameCollection" } else { "smartEdit" })));
        items.push(item("folder", tr("moveToFolder")));
        items.push(item("delete", tr("libDeleteCollection")));
    }
    items.extend(crate::playlists::export_items());
    crate::menu::open(w, "lib-more", anchor, items, move |w, key| match key {
        "pin" => pin_and_tell(
            &json!({ "id": id, "type": "playlist", "title": title, "artist": "", "cover": "" }),
        ),
        "edit" => {
            if let Some(c) = &coll {
                match c["rule"].is_null() {
                    true => dialog_rename(w, c.clone()),
                    false => crate::smart::open(w, Some(c)),
                }
            }
        }
        "keep" => crate::autodl::keep_list(&json!({ "id": id, "type": "playlist", "title": title })),
        "folder" => crate::listdlg::folder_move(w, &id),
        "delete" => {
            if let Some(c) = &coll {
                dialog_delete(w, c.clone());
            }
        }
        ext => {
            let list = ST.with(|s| {
                let s = s.borrow();
                let short = || s.sections.first()?["items"].as_array().cloned();
                if s.long.is_empty() { short() } else { Some(values(&s.long)) }
            });
            crate::playlists::save_as(ext, title.clone(), list.unwrap_or_default());
        }
    });
}

/// Wybrana lista staje się kolekcją i od razu się otwiera.
fn import_m3u() {
    let task = zp::rt::spawn_blocking(|| {
        let path = zp::pick_file_blocking("M3U", &["m3u", "m3u8"])?;
        Some(zp::m3u_import(&path))
    });
    let _ = slint::spawn_local(async move {
        let got = match task.await {
            Ok(None) => return,
            Ok(Some(r)) => r,
            Err(e) => Err(e.to_string()),
        };
        match got {
            Ok(m) => match m.id {
                Some(id) => {
                    let text = tr("libImportDone")
                        .replace("{n}", &m.added.to_string())
                        .replace("{total}", &m.total.to_string())
                        .replace("{name}", &m.name);
                    toast::push(&text, Tone::Success);
                    refresh_shelf();
                    with_window(|w| open_library(w, "collections", Some(&format!("lib:{id}"))));
                }
                None => toast::push(&tr("libImportEmpty"), Tone::Error),
            },
            Err(e) => toast::push(&toast::error_text(&e), Tone::Error),
        }
    });
}

thread_local! {
    // otwarte okno: nowa kolekcja (z utworami do dodania), zmiana nazwy albo usunięcie kolekcji o tym id
    static DIALOG: RefCell<Option<Dialog>> = const { RefCell::new(None) };
}

enum Dialog {
    New(Vec<Value>),
    Rename(Value),
    Delete(Value),
    // lista z konta: zmiana nazwy albo (true) usunięcie z YouTube Music
    List(Value, bool),
    // wgrane utwory do usunięcia z konta
    Uploads(Vec<Value>),
    Ask(Answer),
}

type Answer = Box<dyn FnOnce(&AppWindow, i32)>;

/// Potwierdzenie spoza Biblioteki (wylogowanie, zamykanie do zasobnika, nowa wersja).
#[derive(Default)]
pub struct Ask {
    pub title: String,
    pub text: String,
    pub ok: String,
    pub danger: bool,
    pub cancel: String,
    pub other: String,
}

/// `answer` dostaje 1 za główny przycisk, 0 za lewy i 2 za środkowy; Escape i klik w tło zamykają bez odpowiedzi.
pub fn ask(w: &AppWindow, a: Ask, answer: impl FnOnce(&AppWindow, i32) + 'static) {
    let dlg = w.global::<LibDlg>();
    DIALOG.with(|x| *x.borrow_mut() = Some(Dialog::Ask(Box::new(answer))));
    dlg.set_title(a.title.into());
    dlg.set_label(SharedString::new());
    dlg.set_text(a.text.into());
    dlg.set_ok(a.ok.into());
    dlg.set_danger(a.danger);
    dlg.set_cancel(a.cancel.into());
    dlg.set_other(a.other.into());
    dlg.set_busy(false);
    dlg.set_failed(SharedString::new());
    dlg.set_open(true);
}

/// `ask` z wątku okna bez uchwytu do niego; false, gdy trwa już inne okno dialogowe.
pub fn ask_free(a: Ask, answer: impl FnOnce(&AppWindow, i32) + 'static) -> bool {
    let free = DIALOG.with(|x| x.borrow().is_none());
    if free {
        with_window(|w| ask(w, a, answer));
    }
    free
}

fn dialog_answer(w: &AppWindow, which: i32) {
    let d = DIALOG.with(|x| x.borrow_mut().take());
    dialog_close(w);
    if let Some(Dialog::Ask(f)) = d {
        f(w, which);
    }
}

fn dialog_open(w: &AppWindow, d: Dialog) {
    let dlg = w.global::<LibDlg>();
    let (title, label, text, value, ok, danger) = match &d {
        Dialog::Ask(_) => return,
        Dialog::New(_) => (
            tr("libNewCollection"),
            tr("libCollectionName"),
            String::new(),
            String::new(),
            tr("libSave"),
            false,
        ),
        Dialog::Rename(c) => (
            tr("libRenameCollection"),
            tr("npTitle"),
            String::new(),
            s(c, "name"),
            tr("saveChanges"),
            false,
        ),
        Dialog::Delete(c) => (
            tr("libDeleteCollection"),
            String::new(),
            tr("libDeleteConfirm").replace("{name}", &s(c, "name")),
            String::new(),
            tr("libDeleteCollection"),
            true,
        ),
        Dialog::List(p, false) => (
            tr("renamePlaylist"),
            tr("npTitle"),
            String::new(),
            s(p, "title"),
            tr("saveChanges"),
            false,
        ),
        Dialog::List(p, true) => (
            tr("deletePlaylist"),
            String::new(),
            tr("deletePlaylistConfirm").replace("{name}", &s(p, "title")),
            String::new(),
            tr("deletePlaylist"),
            true,
        ),
        Dialog::Uploads(t) => (
            tr("upDeleteTitle"),
            String::new(),
            tr("upDeleteDesc").replace("{count}", &tracks_label(t.len())),
            String::new(),
            tr("upDelete"),
            true,
        ),
    };
    DIALOG.with(|x| *x.borrow_mut() = Some(d));
    dlg.set_title(title.into());
    dlg.set_label(label.into());
    dlg.set_text(text.into());
    dlg.set_value(value.into());
    dlg.set_ok(ok.into());
    dlg.set_danger(danger);
    dlg.set_busy(false);
    dlg.set_failed(SharedString::new());
    dlg.set_open(true);
}

fn dialog_new(w: &AppWindow, tracks: Vec<Value>) {
    dialog_open(w, Dialog::New(tracks));
}

fn dialog_rename(w: &AppWindow, c: Value) {
    dialog_open(w, Dialog::Rename(c));
}

fn dialog_delete(w: &AppWindow, c: Value) {
    dialog_open(w, Dialog::Delete(c));
}

/// Potwierdzenie usunięcia wgranych utworów z konta (menu utworu i pasek zaznaczenia).
pub fn ask_uploads(w: &AppWindow, tracks: Vec<Value>) {
    let tracks: Vec<Value> = tracks.into_iter().filter(|t| !t["upload"].is_null()).collect();
    if !tracks.is_empty() {
        dialog_open(w, Dialog::Uploads(tracks));
    }
}

/// Po jednym, do pierwszego błędu; usunięte znikają z listy bez wczytywania jej od nowa.
fn remove_uploads(tracks: Vec<Value>) {
    zp::rt::spawn(async move {
        let mut gone = Vec::new();
        let mut error = None;
        for t in &tracks {
            let body = json!({ "entityId": t["upload"] });
            match zp::innertube::action_native("music/delete_privately_owned_entity".into(), body).await {
                Ok(_) => gone.push(s(t, "id")),
                Err(e) => {
                    error = Some(e);
                    break;
                }
            }
        }
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(e) = error {
                toast::push(&toast::error_text(&e), Tone::Error);
            }
            if gone.is_empty() {
                return;
            }
            ST.with(|st| {
                let mut st = st.borrow_mut();
                unpack(&mut st);
                for sec in st.sections.iter_mut() {
                    if let Some(items) = sec["items"].as_array_mut() {
                        items.retain(|i| !gone.contains(&s(i, "id")));
                    }
                }
                st.sections.retain(|sec| sec["items"].as_array().is_some_and(|i| !i.is_empty()));
            });
            toast::push(&tr("pmRemoved").replace("{count}", &tracks_label(gone.len())), Tone::Success);
            with_window(render);
        });
    });
}

/// Rename i delete z menu paska bocznego dla edytowalnej listy z konta.
pub fn edit_list(w: &AppWindow, list: Value, delete: bool) {
    dialog_open(w, Dialog::List(list, delete));
}

/// Rename i delete z menu paska bocznego dla kolekcji `lib:<id>`.
pub fn edit_collection(w: &AppWindow, id: &str, delete: bool) {
    let Some(n) = collection_of(id) else { return };
    let c = ST.with(|s| {
        s.borrow()
            .collections
            .iter()
            .find(|c| c["id"] == n)
            .cloned()
    });
    if let Some(c) = c {
        if delete {
            dialog_delete(w, c);
        } else {
            dialog_rename(w, c);
        }
    }
}

fn dialog_close(w: &AppWindow) {
    DIALOG.with(|x| *x.borrow_mut() = None);
    let dlg = w.global::<LibDlg>();
    dlg.set_open(false);
    dlg.set_cancel(SharedString::new());
    dlg.set_other(SharedString::new());
}

/// Zatwierdzenie okna: zapis w bazie poza wątkiem okna, potem kolekcje i pasek od nowa.
fn dialog_submit(w: &AppWindow) {
    let dlg = w.global::<LibDlg>();
    let name = dlg.get_value().trim().to_string();
    let Some(d) = DIALOG.with(|x| x.borrow_mut().take()) else {
        return;
    };
    let d = match d {
        Dialog::Uploads(tracks) => {
            dialog_close(w);
            return remove_uploads(tracks);
        }
        Dialog::Ask(f) => {
            dialog_close(w);
            return f(w, 1);
        }
        Dialog::List(p, true) => {
            dialog_close(w);
            return crate::playlists::delete_later(s(&p, "id"));
        }
        Dialog::Delete(c) => {
            dialog_close(w);
            return delete_collection(w, c["id"].as_i64().unwrap_or(0));
        }
        d => d,
    };
    if dlg.get_busy() || name.is_empty() {
        DIALOG.with(|x| *x.borrow_mut() = Some(d));
        return;
    }
    dlg.set_busy(true);
    dlg.set_ok(tr("working").into());
    if let Dialog::List(p, _) = &d {
        let task = zp::rt::spawn(crate::playlists::rename(s(p, "id"), name.clone()));
        DIALOG.with(|x| *x.borrow_mut() = Some(d));
        let _ = slint::spawn_local(async move {
            let res = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let Some(d) = DIALOG.with(|x| x.borrow_mut().take()) else { return };
            with_window(|w| match res {
                Ok(_) => {
                    dialog_close(w);
                    toast::push(&tr("playlistRenamed"), Tone::Success);
                    crate::playlists::changed(None);
                }
                Err(e) => {
                    zp::diag::warn(format!("[app] playlist: {e}"));
                    let dlg = w.global::<LibDlg>();
                    dlg.set_busy(false);
                    dlg.set_failed(tr("playlistEditFailed").into());
                    dialog_open_again(w, d);
                }
            });
        });
        return;
    }
    let job: Box<dyn FnOnce() -> Result<i64, String> + Send> = match &d {
        Dialog::New(_) => {
            let n = name.clone();
            Box::new(move || zp::lib_collection_save(None, n, None))
        }
        Dialog::Rename(c) => {
            let (id, rule) = (
                c["id"].as_i64().unwrap_or(0),
                serde_json::from_value::<zp::SmartRule>(c["rule"].clone()).ok(),
            );
            let n = name.clone();
            Box::new(move || zp::lib_collection_save(Some(id), n, rule))
        }
        Dialog::Delete(_) | Dialog::List(..) | Dialog::Uploads(_) | Dialog::Ask(_) => return,
    };
    DIALOG.with(|x| *x.borrow_mut() = Some(d));
    zp::rt::spawn(async move {
        let res = zp::rt::spawn_blocking(job)
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
        let name = name.clone();
        let _ = slint::invoke_from_event_loop(move || {
            with_window(|w| {
                let Some(d) = DIALOG.with(|x| x.borrow_mut().take()) else {
                    return;
                };
                let id = match res {
                    Ok(id) => id,
                    Err(e) => {
                        zp::diag::warn(format!("[app] collection: {e}"));
                        let dlg = w.global::<LibDlg>();
                        dlg.set_busy(false);
                        dlg.set_failed(tr("playlistEditFailed").into());
                        dialog_open_again(w, d);
                        return;
                    }
                };
                dialog_close(w);
                refresh_shelf();
                match d {
                    // z paska zaznaczenia nowa kolekcja tylko dostaje utwory, z Biblioteki od razu się otwiera
                    Dialog::New(tracks) if !tracks.is_empty() => {
                        add_to_collection(id, name, tracks, None);
                    }
                    Dialog::New(_) => open_library(w, "collections", Some(&format!("lib:{id}"))),
                    Dialog::Rename(_) => toast::push(&tr("collectionRenamed"), Tone::Success),
                    Dialog::Delete(_) | Dialog::List(..) | Dialog::Uploads(_) | Dialog::Ask(_) => {}
                }
            });
        });
    });
}

/// Pozycja wraca na swój folder, przypięcie i miejsce na pasku, z których zdjęło ją zniknięcie z listy.
fn shelf_back(now: &Value, before: &Value, id: &str) -> Value {
    let mut next = now.clone();
    if let Some(folder) = before["assign"].get(id) {
        next["assign"][id] = folder.clone();
    }
    for k in ["pins", "order", "hidden"] {
        let own = |x: &Value| x == id || x["id"] == id;
        let was = before[k].as_array().and_then(|l| l.iter().position(own).map(|i| (i, l[i].clone())));
        if let (Some((i, x)), Some(l)) = (was, next[k].as_array_mut()) {
            if !l.iter().any(own) {
                l.insert(i.min(l.len()), x);
            }
        }
    }
    next
}

/// Kolekcja znika z list od razu, a z bazy dopiero po czasie na „Cofnij”.
fn delete_collection(w: &AppWindow, id: i64) {
    let before = shelf();
    let back = move || {
        zp::lib_collection_hide(id, false);
        refresh_shelf();
    };
    zp::lib_collection_hide(id, true);
    refresh_shelf();
    let (at, open) = ST.with(|s| (s.borrow().view.clone(), s.borrow().open));
    if at == format!("lib:{id}") {
        if open {
            open_library(w, "collections", None);
        } else {
            ST.with(|s| s.borrow_mut().view.clear());
        }
    }
    let undo = move || {
        shelf_save(&shelf_back(&shelf(), &before, &format!("lib:{id}")));
        back();
    };
    toast::undoable(&tr("collectionDeleted"), undo, move || {
        let task = zp::rt::spawn_blocking(move || zp::lib_collection_delete(id));
        let _ = slint::spawn_local(async move {
            if let Err(e) = task.await.map_err(|e| e.to_string()).and_then(|r| r) {
                zp::diag::warn(format!("[app] collection: {e}"));
                toast::push(&tr("playlistEditFailed"), Tone::Error);
            }
            back();
        });
    });
}

// po błędzie okno zostaje z tym samym stanem i komunikatem
fn dialog_open_again(w: &AppWindow, d: Dialog) {
    let dlg = w.global::<LibDlg>();
    let ok = match &d {
        Dialog::New(_) => tr("libSave"),
        _ => tr("saveChanges"),
    };
    dlg.set_ok(ok.into());
    DIALOG.with(|x| *x.borrow_mut() = Some(d));
}

/// DownloadsBar: folder, ustawienia i dwuklikowe kasowanie wszystkiego.
fn downloads(w: &AppWindow, what: &str) {
    match what {
        "current" => crate::downloads::add(&headless::current_track()),
        "copies" => {
            // wszystkie pobrane, nie tylko pasujące do wyszukiwania (`all` jest pełne tylko przy szukaniu)
            let ids: Vec<String> = ST.with(|st| {
                let st = st.borrow();
                let all = if st.all.is_empty() { &st.rows } else { &st.all };
                all.iter().map(|t| s(&t.value(), "id")).collect()
            });
            crate::downloads::export(ids);
        }
        "folder" => {
            if let Err(e) = zp::downloads_open_native() {
                toast::push(&toast::error_text(&e), Tone::Error);
            }
        }
        "settings" => go(w, "settings".into()),
        "clear" => {
            let lib = w.global::<Lib>();
            if !lib.get_dl_armed() {
                lib.set_dl_armed(true);
                let gen = ST.with(|s| {
                    let mut s = s.borrow_mut();
                    s.armed += 1;
                    s.armed
                });
                let weak = w.as_weak();
                slint::Timer::single_shot(Duration::from_secs(3), move || {
                    if ST.with(|s| s.borrow().armed) == gen {
                        if let Some(w) = weak.upgrade() {
                            w.global::<Lib>().set_dl_armed(false);
                        }
                    }
                });
                return;
            }
            lib.set_dl_armed(false);
            crate::downloads::stop();
            zp::rt::spawn(async {
                let res = zp::rt::spawn_blocking(|| {
                    // inaczej skasowane pliki zaczęłyby się pobierać od nowa
                    crate::autodl::off();
                    zp::downloads_clear()
                })
                .await;
                let _ = slint::invoke_from_event_loop(move || {
                    if let Ok(Err(e)) = res {
                        toast::push(&toast::error_text(&e), Tone::Error);
                    }
                    with_window(load);
                });
            });
        }
        _ => {}
    }
}

thread_local! {
    static SETTLE: slint::Timer = slint::Timer::default();
}

/// Nowa szerokość treści: chipy i kolumny siatki; cała lista od nowa przy każdym kroku zmiany rozmiaru okna to 90 ms.
fn layout(w: &AppWindow, width: f32) {
    // zminimalizowane okno ma zerową szerokość; lista ułoży się po powrocie tylko wtedy, gdy szerokość się zmieniła
    if width < 1.0 {
        return;
    }
    let old = ST.with(|s| std::mem::replace(&mut s.borrow_mut().width, width));
    if (old - width).abs() <= 0.5 {
        return;
    }
    chips(w);
    if ST.with(|s| s.borrow().cols == 0) {
        return;
    }
    // przy przeciąganiu krawędzi okładki tylko się skalują, a w nowym rozmiarze wczytują się raz, na końcu
    ST.with(|s| s.borrow_mut().resizing = old > 0.0);
    lay_grid(w);
    window(w);
    let weak = w.as_weak();
    SETTLE.with(|t| {
        t.start(slint::TimerMode::SingleShot, Duration::from_millis(200), move || {
            ST.with(|s| s.borrow_mut().resizing = false);
            if let Some(w) = weak.upgrade().filter(|_| ST.with(|s| s.borrow().open)) {
                window(&w);
            }
        });
    });
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let lib = w.global::<Lib>();
    lib.set_rows(ModelRc::from(ROWS.with(Rc::clone)));
    let weak = w.as_weak();
    let on = move |f: fn(&AppWindow)| {
        let weak = weak.clone();
        move || {
            if let Some(w) = weak.upgrade() {
                f(&w);
            }
        }
    };
    lib.on_refresh(on(load));
    lib.on_retry(on(load));
    lib.on_sign_in(|| crate::account::open(false));
    let weak = w.as_weak();
    lib.on_browser_import(move |x, y, wd, h| {
        if let Some(w) = weak.upgrade() {
            crate::account::browser_menu(&w, [x, y, wd, h]);
        }
    });
    lib.on_unpick(on(unpick));
    lib.on_pick_all(on(pick_all));
    lib.on_remove_picked(on(remove_picked));
    lib.on_reverse(on(|w| set_view(w, |v| v.desc = !v.desc)));
    lib.on_toggle_grid(on(|w| set_view(w, |v| v.grid = !v.grid)));
    lib.on_new_collection(on(|w| dialog_new(w, Vec::new())));
    lib.on_new_smart(on(|w| crate::smart::open(w, None)));
    lib.on_manage(crate::playlists::open);
    lib.on_new_playlist(on(crate::listdlg::playlist));
    lib.on_upload(|start| match start {
        true => crate::uploads::add(),
        false => zp::innertube::uploads_stop(),
    });
    lib.on_notice_clicked(on(crate::smart::toggle));
    lib.on_import_m3u(import_m3u);
    lib.on_enqueue_picked(on(|w| {
        let (tracks, _) = picked_tracks();
        let title = if tracks.len() > 1 {
            tracks_label(tracks.len())
        } else {
            tracks.first().map(|t| s(t, "title")).unwrap_or_default()
        };
        enqueue(tracks, title, false);
        unpick(w);
    }));
    lib.on_download(|| {
        let (items, list) = ST.with(|s| {
            let mut s = s.borrow_mut();
            (values(&kept_items(&mut s)), s.page.as_ref().map(|p| p.0.clone()).unwrap_or_default())
        });
        crate::downloads::toggle(list, items);
    });
    lib.on_enqueue(|| {
        let (items, title) = ST.with(|s| {
            let mut s = s.borrow_mut();
            (
                kept_items(&mut s),
                s.page.as_ref().map(|p| p.1.clone()).unwrap_or_default(),
            )
        });
        // kolejność z ekranu, jak przy „Odtwórz wszystko” i na stronie playlisty
        let (_, v) = list_view();
        enqueue(values(&sort_list(items, v.by, v.desc)), title, false);
    });
    let weak = w.as_weak();
    lib.on_layout(move |width| {
        if let Some(w) = weak.upgrade() {
            layout(&w, width);
        }
    });
    let weak = w.as_weak();
    lib.on_track_turned(move || {
        if let Some(w) = weak.upgrade() {
            playing(&w);
        }
    });
    let weak = w.as_weak();
    lib.on_scrolled(move |top, h| {
        // wiersze dochodzą po jednym, bo kilka naraz nie mieści się w klatce
        let edge = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.vis = (top, h);
            s.range() != s.window
        });
        if let Some(w) = weak.upgrade().filter(|_| edge) {
            lay(&w, true);
        }
    });
    let weak = w.as_weak();
    lib.on_chip(move |id| {
        let Some(w) = weak.upgrade() else { return };
        if let Some(view) = id.strip_prefix("tag:") {
            open_library(&w, "collections", Some(&format!("tag:{view}")));
            return;
        }
        open_library(&w, &id, None);
    });
    let weak = w.as_weak();
    lib.on_tile(move |view| {
        if let Some(w) = weak.upgrade() {
            open_library(&w, "collections", Some(&view));
        }
    });
    lib.on_tile_menu(|view, x, y| with_window(|w| tile_menu(w, &view, [x, y, 0.0, 0.0])));
    lib.on_open(|i, play| play_row(i.max(0) as usize, play));
    let weak = w.as_weak();
    lib.on_select(move |i, ctrl, shift| {
        if let Some(w) = weak.upgrade() {
            select(&w, i.max(0) as usize, ctrl, shift);
        }
    });
    let weak = w.as_weak();
    lib.on_filter(move |q| {
        let Some(w) = weak.upgrade() else { return };
        let q = q.to_string();
        set_view(&w, |v| v.query = q);
    });
    lib.on_play(|mode| play_page(&mode));
    let weak = w.as_weak();
    lib.on_sort(move |x, y, ww, h| {
        if let Some(w) = weak.upgrade() {
            sort_menu(&w, [x, y, ww, h]);
        }
    });
    let weak = w.as_weak();
    lib.on_more(move |x, y, ww, h| {
        if let Some(w) = weak.upgrade() {
            more_menu(&w, [x, y, ww, h]);
        }
    });
    let weak = w.as_weak();
    lib.on_add_picked(move |x, y, ww, h| {
        if let Some(w) = weak.upgrade() {
            add_menu(&w, [x, y, ww, h], picked_tracks().0, unpick);
        }
    });
    let weak = w.as_weak();
    lib.on_dl_menu(move |x, y, mw, mh| {
        let Some(w) = weak.upgrade() else { return };
        let cur = crate::downloads::format();
        let items: Vec<MenuItem> = crate::downloads::FORMATS
            .iter()
            .map(|f| MenuItem {
                key: (*f).into(),
                section: SharedString::new(),
                label: crate::downloads::format_label(f).into(),
                hint: SharedString::new(),
                mark: *f == cur,
                danger: false,
            })
            .collect();
        crate::menu::open(&w, "dl-format", [x, y, mw, mh], items, |w, key| {
            zp::prefs::put("zenith_export_format", key);
            w.global::<Lib>().set_dl_format(crate::downloads::format_label(key).into());
        });
    });
    let weak = w.as_weak();
    lib.on_dl(move |what| {
        if let Some(w) = weak.upgrade() {
            downloads(&w, &what);
        }
    });
    let dlg = w.global::<LibDlg>();
    let weak = w.as_weak();
    dlg.on_submit(move || {
        if let Some(w) = weak.upgrade() {
            dialog_submit(&w);
        }
    });
    let weak = w.as_weak();
    dlg.on_close(move || {
        if let Some(w) = weak.upgrade() {
            if !w.global::<LibDlg>().get_busy() {
                dialog_close(&w);
            }
        }
    });
    let weak = w.as_weak();
    dlg.on_answer(move |which| {
        if let Some(w) = weak.upgrade() {
            if !w.global::<LibDlg>().get_busy() {
                dialog_answer(&w, which);
            }
        }
    });
    refresh_shelf();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_songs_follow_the_alphabet_and_keep_albums_together() {
        let song = |artist: &str, title: &str| Packed::of(&json!({ "artist": artist, "title": title }));
        // tak oddaje je baza: bajty, a u wykonawcy album po albumie
        let from_db = vec![song("Zespol", "1"), song("Zespol feat. Ktos", "2"), song("Zespol", "3"), song("Óla", "4")];
        let titles: Vec<String> = by_artist(from_db).iter().map(|t| s(&t.value(), "title")).collect();
        assert_eq!(titles, ["4", "1", "2", "3"]);
    }

    #[test]
    fn the_time_column_fits_the_longest_song() {
        assert_eq!(widest([0.0, 61.0, 3725.0].into_iter()), "0:00:00");
        assert_eq!(widest([0.0].into_iter()), "");
    }

    #[test]
    fn a_long_list_is_packed_and_comes_back_whole() {
        let items: Vec<Value> = (0..PACK_FROM).map(|i| json!({ "id": format!("{i:011}"), "title": "ż" })).collect();
        let one = |items: &[Value]| json!({ "id": "x", "items": items });
        let mut st = St { sections: vec![one(&items)], ..St::default() };
        pack(&mut st);
        assert!(same_rows(&st, &[one(&items)], &[]) && !same_rows(&st, &[one(&items[1..])], &[]));
        let long: Vec<Packed> = items.iter().map(Packed::of).collect();
        assert!(same_rows(&st, &[json!({ "id": "x" })], &long) && !same_rows(&st, &[json!({ "id": "x" })], &long[1..]));
        assert!(st.sections[0]["items"].is_null() && st.long.len() == PACK_FROM);
        assert_eq!(values(&kept_items(&mut st)), items);
        unpack(&mut st);
        assert!(st.long.is_empty());
        assert_eq!(st.sections, [one(&items)]);
        // krótka lista i kilka sekcji zostają bez zmian
        for sections in [vec![one(&items[1..])], vec![one(&items), one(&items)]] {
            let mut st = St { sections: sections.clone(), ..St::default() };
            pack(&mut st);
            assert!(st.long.is_empty() && st.sections == sections);
        }
    }

    #[test]
    fn selection_follows_songs_when_rows_move() {
        let rows = |s: &str| s.chars().map(|c| Packed::of(&json!({ "id": c.to_string() }))).collect::<Vec<_>>();
        let after = |old: &str, picked: &[usize], new: &str| {
            let mut st = St { rows: rows(old), picked: picked.iter().copied().collect(), ..St::default() };
            follow(&mut st, &rows(new));
            st.picked.into_iter().collect::<Vec<_>>()
        };
        assert_eq!(after("abcd", &[1, 3], "xabcd"), [2, 4]);
        assert_eq!(after("abcd", &[1, 3], "acd"), [2]);
        assert_eq!(after("abca", &[0], "abca"), [0]);
        assert!(after("abca", &[0], "xabca").is_empty(), "dwa takie same: lepiej nic niż nie ten");
    }

    #[test]
    fn fold_drops_marks_and_the_polish_l() {
        assert_eq!(fold("Łódź Café"), "lodz cafe");
    }

    #[test]
    fn natural_order_and_missing_fields_last() {
        let items = [
            json!({ "id": "a", "title": "b2" }),
            json!({ "id": "b", "title": "" }),
            json!({ "id": "c", "title": "B10" }),
        ];
        let items: Vec<Packed> = items.iter().map(Packed::of).collect();
        let ids = |v: Vec<Packed>| v.iter().map(|t| s(&t.value(), "id")).collect::<Vec<_>>();
        assert_eq!(
            ids(sort_list(items.clone(), "title", false)),
            ["a", "c", "b"]
        );
        assert_eq!(
            ids(sort_list(items.clone(), "title", true)),
            ["c", "a", "b"]
        );
        assert_eq!(
            ids(sort_list(items.clone(), "order", true)),
            ["c", "b", "a"]
        );
    }

    #[test]
    fn grid_rows_break_at_sections_and_leave_room_for_titles() {
        let heads = HashMap::from([(0, "a".to_string()), (5, "b".to_string())]);
        let (tops, h) = grid_tops(&[0, 0, 0, 0, 0, 1], &heads, 2, 100.0);
        assert_eq!(tops, [40.0, 40.0, 140.0, 140.0, 240.0, 408.0]);
        assert_eq!(h, 408.0 + 100.0 + SEC_GAP);
        assert_eq!(grid_tops(&[0, 0, 0], &HashMap::new(), 5, 100.0).0, [0.0; 3]);
        assert_eq!(grid_tops(&[], &heads, 3, 100.0), (Vec::new(), 0.0));
    }

    #[test]
    fn filter_needs_every_word() {
        let items = [
            json!({ "title": "Żółć", "artist": "Ana", "album": "X" }),
            json!({ "title": "Other", "artist": "Ana" }),
        ];
        let items: Vec<Packed> = items.iter().map(Packed::of).collect();
        assert_eq!(filter_list(items.clone(), "zolc ana").len(), 1);
        assert_eq!(filter_list(items, "  ").len(), 2);
    }

    #[test]
    fn favorites_merge_keeps_local_first_once() {
        let local = vec![json!({ "id": "a" }), json!({ "id": "b", "type": "track" })];
        let account = vec![
            json!({ "id": "b" }),
            json!({ "id": "c", "type": "album" }),
            json!({ "id": "d" }),
        ];
        let ids: Vec<String> = merge_favorites(&local, &account)
            .iter()
            .map(|t| s(t, "id"))
            .collect();
        assert_eq!(ids, ["a", "b", "d"]);
    }

    #[test]
    fn an_undone_deletion_returns_the_folder_pin_and_place() {
        let before = json!({ "assign": { "lib:7": "f1", "PLa": "f2" }, "pins": [{ "id": "lib:7" }, { "id": "PLa" }],
            "order": ["PLa", "lib:7", "PLb"], "hidden": [] });
        // tak pasek wygląda po zniknięciu kolekcji, a w międzyczasie ktoś przypiął inną listę
        let now = json!({ "assign": { "PLa": "f2" }, "pins": [{ "id": "PLa" }, { "id": "PLc" }],
            "order": ["PLa", "PLb"], "hidden": [] });
        let back = shelf_back(&now, &before, "lib:7");
        assert_eq!(back["assign"], before["assign"]);
        assert_eq!(back["pins"], json!([{ "id": "lib:7" }, { "id": "PLa" }, { "id": "PLc" }]));
        assert_eq!(back["order"], before["order"]);
        assert_eq!(back["hidden"], json!([]));
        assert_eq!(shelf_back(&back, &before, "lib:7"), back);
    }

    #[test]
    fn pins_stop_at_six() {
        let mut sh = json!({ "folders": [], "assign": {} });
        for i in 0..MAX_PINS {
            sh = toggle_pin(&sh, &json!({ "id": format!("VLx{i}") })).unwrap();
        }
        assert!(toggle_pin(&sh, &json!({ "id": "y" })).is_none());
        assert!(is_pinned(&sh, "x0"));
        let off = toggle_pin(&sh, &json!({ "id": "x0" })).unwrap();
        assert_eq!(off["pins"].as_array().unwrap().len(), MAX_PINS - 1);
    }

    #[test]
    fn bytes_read_like_the_web() {
        assert_eq!(bytes(900), "900 B");
        assert_eq!(bytes(5 * 1024 * 1024 + 1), "5.0 MB");
    }

    #[test]
    fn ctrl_toggles_and_shift_takes_a_range_without_headers() {
        // wiersz 2 to nagłówek
        let pick = |was: &[usize], anchor, i, keys| {
            let (next, anchor) = pick_rows(&was.iter().copied().collect::<BTreeSet<_>>(), anchor, i, keys, |j| j != 2);
            (next.into_iter().collect::<Vec<_>>(), anchor)
        };
        let (ctrl, shift, both) = ((true, false), (false, true), (true, true));
        assert_eq!(pick(&[1], 1, 4, ctrl), (vec![1, 4], 4));
        assert_eq!(pick(&[1, 4], 4, 1, ctrl), (vec![4], 1));
        assert_eq!(pick(&[1], 1, 4, shift), (vec![1, 3, 4], 1));
        assert_eq!(pick(&[4], 4, 1, shift), (vec![1, 3, 4], 4));
        assert_eq!(pick(&[0, 3], 3, 5, shift), (vec![3, 4, 5], 3));
        assert_eq!(pick(&[0, 3], 3, 5, both), (vec![0, 3, 4, 5], 3));
        assert_eq!(pick(&[], 9, 3, shift), (vec![3], 3), "bez zaznaczenia stara kotwica się nie liczy");
        assert_eq!(pick(&[1], 1, 2, ctrl), (vec![1], 2), "nagłówka nie da się zaznaczyć");
    }
}
