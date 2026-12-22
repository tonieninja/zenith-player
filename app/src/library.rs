// Biblioteka okna natywnego: LibraryView.tsx z useLibrary, useOpenedCollection, ListTools, OwnShelves i useSelection.
pub(crate) use crate::ago::tracks_label;
use crate::covers::{self, Size};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Lib, LibChip, LibDlg, LibGroup, LibRow, LibTile, MenuItem, Nav};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::time::{Duration, Instant};
use unicode_normalization::UnicodeNormalization;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, cover_cache};

/// LIBRARY_CATEGORIES: id, klucz podpisu i czy bez konta znika.
pub(crate) const CATS: [(&str, &str, bool); 13] = [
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
    ("history", "libHistory", false),
];

const GUEST_KEY: &str = "zenith_guest_library";
const SHELF_KEY: &str = "zenith.playlistFolders";
const MAX_PINS: usize = 6;
// wiersz ResultList 68 px, tytuł sekcji 8 + 22 + 10, odstęp sekcji 28; wiersz listy utworów 7 + 44 + 7
const SEC_ROW: f32 = 68.0;
const SEC_HEAD: f32 = 40.0;
const SEC_GAP: f32 = 28.0;
const TRACK_ROW: f32 = 58.0;
const OVERSCAN: f32 = 400.0;
const KEEP: usize = 40;
// loadShelfTracks i local_list: pierwszy ekran od razu, reszta jednym zapytaniem
const FIRST_ROWS: u32 = 200;
const LOCAL_PAGE: u32 = 5000;
// tyle pierwszych pozycji sekcji zostaje w pamięci zakładki; resztę doczytuje tło
const KEPT: usize = 300;
// numer bieżącego wczytywania dla wątków roboczych; starsze odpowiedzi tylko kończą pracę
static REQ: AtomicU64 = AtomicU64::new(0);

fn is_own(cat: &str) -> bool {
    matches!(
        cat,
        "favorites" | "collections" | "downloads" | "local" | "heard"
    )
}

/// LIB_EMPTY_KEYS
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
        "local" => "libEmptyLocal",
        "history" | "heard" => "libEmptyHistory",
        _ => "libraryNoItems",
    }
}

/// TRACK_LISTS z useOpenedCollection: zakładki, które są jedną listą utworów.
fn track_list(cat: &str) -> Option<(&'static str, &'static str)> {
    match cat {
        "favorites" => Some(("__favorites", "favs")),
        "songs" => Some(("__songs", "libSongs")),
        "downloads" => Some(("__downloads", "settingDownloads")),
        "local" => Some(("__local", "libLocal")),
        "uploads" => Some(("__uploads", "libUploads")),
        _ => None,
    }
}

#[derive(Clone)]
struct ListView {
    query: String,
    by: &'static str,
    desc: bool,
}

impl Default for ListView {
    fn default() -> Self {
        Self {
            query: String::new(),
            by: "order",
            desc: false,
        }
    }
}

#[derive(Default)]
struct St {
    cat: String,
    view: String,
    open: bool,
    authed: bool,
    expired: bool,
    loading: bool,
    error: String,
    sections: Vec<Value>,
    req: u64,
    likes: Vec<Value>,
    likes_at: Option<Instant>,
    collections: Vec<Value>,
    tags: Vec<Value>,
    // useListView: wyszukiwanie i kolejność każdej listy zostają po powrocie
    views: HashMap<String, ListView>,
    list: String,
    // przeliczone przez render
    page: Option<(String, String)>,
    // pełna posortowana lista tylko przy wyszukiwaniu; bez niego to te same utwory co `rows`
    sorted: Vec<Value>,
    rows: Vec<Value>,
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
    vis: (f32, f32),
    width: f32,
    armed: u64,
    cover: String,
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St { cat: "landing".into(), ..St::default() });
    static ROWS: Rc<VecModel<LibRow>> = Rc::new(VecModel::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

/// fold z utils/similar.ts: bez znaków diakrytycznych i wielkości liter; „ł” nie rozkłada się w NFD.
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

fn field(t: &Value, by: &str) -> Option<Field> {
    let text = |k: &str| Some(s(t, k)).filter(|v| !v.is_empty()).map(|v| Field::Text(crate::collate::key(&v)));
    let num = |v: &Value| v.as_f64().filter(|n| *n != 0.0).map(Field::Num);
    match by {
        "title" | "artist" | "album" => text(by),
        "time" => num(&t["durationSec"]),
        "plays" => num(&t["own"]["plays"]),
        "recent" => num(&t["own"]["last"]),
        _ => None,
    }
}

/// sortList: wiersze bez pola idą na koniec w obie strony; przy odsłuchach zwykła kolejność to największe.
fn sort_list(mut items: Vec<Value>, by: &str, desc: bool) -> Vec<Value> {
    if by == "order" {
        if desc {
            items.reverse();
        }
        return items;
    }
    let flip = desc != matches!(by, "plays" | "recent");
    let mut out: Vec<_> = items.into_iter().map(|t| (field(&t, by), t)).collect();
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

/// filterList: każde słowo zapytania w tytule, wykonawcy albo albumie.
fn filter_list(items: Vec<Value>, query: &str) -> Vec<Value> {
    let q = fold(query);
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() {
        return items;
    }
    items
        .into_iter()
        .filter(|t| {
            let text = fold(&format!(
                "{} {} {}",
                s(t, "title"),
                s(t, "artist"),
                s(t, "album")
            ));
            words.iter().all(|w| text.contains(w))
        })
        .collect()
}

fn is_video(id: &str) -> bool {
    id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// isTrackRow: tylko utwory dają się zaznaczyć.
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

/// FolderState z paska: foldery, przypięcia, ukryte i własna kolejność playlist.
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
    let body = v.to_string();
    zp::rt::spawn_blocking(move || zp::prefs::put(SHELF_KEY, &body));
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

/// togglePin; None, gdy przypiętych jest już komplet.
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
        pins.push(Value::Object(p));
    }
    next["pins"] = Value::Array(pins);
    Some(next)
}

/// pinAndTell
pub fn pin_and_tell(item: &Value) {
    match toggle_pin(&shelf(), item) {
        Some(next) => {
            shelf_save(&next);
            shelf_changed();
        }
        None => toast::push(&tr("pinsFull"), Tone::Info),
    }
}

/// arrangePlaylists: lista spoza własnej kolejności staje na górze.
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

/// arrangeLibrary: przypięte na górze, ukryte playlisty znikają; listy utworów zostają jak są.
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

/// mergeFavoriteTracks: zapisane tutaj przed polubionymi na koncie, każdy utwór raz.
fn merge_favorites(local: &[Value], account: &[Value]) -> Vec<Value> {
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

/// Zapisane bez konta (guestLibrary.ts), od ostatnio zapisanego.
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

/// guestSections bez historii, która czyta bazę osobno.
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

/// fmtTotal
fn fmt_total(sec: f64) -> String {
    let all = (sec / 60.0).round() as u64;
    let (h, m) = (all / 60, all % 60);
    if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min")
    }
}

/// formatBytes z offlineDownloads.ts
pub fn format_bytes(n: u64) -> String {
    let f = n as f64;
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1_048_575 => format!("{:.0} KB", f / 1024.0),
        1_048_576..=1_073_741_823 => format!("{:.1} MB", f / 1_048_576.0),
        _ => format!("{:.2} GB", f / 1_073_741_824.0),
    }
}

/// entryToTrack: pobrany plik jako utwór listy.
pub fn download_track(d: &zp::DownloadMeta) -> Value {
    let mut t = json!({
        "id": d.id, "type": "track", "title": d.title, "artist": d.artist,
        "cover": d.cover, "note": format_bytes(d.size),
    });
    if !d.album.is_empty() {
        t["album"] = json!(d.album);
    }
    if d.duration.round() > 0.0 {
        t["durationSec"] = json!(d.duration.round());
    }
    t
}

/// Linia pod tytułem wiersza ResultList: wykonawca, odtworzenia i dopisek odcinka.
fn subtitle(t: &Value) -> String {
    let mut out = s(t, "artist");
    let plays = s(t, "playCount");
    if !plays.is_empty() {
        out.push_str(" • ");
        out.push_str(&plays);
    }
    out + &crate::episode::note(t, false)
}

/// trackTypeLabel wielkimi literami jak plakietka w CSS.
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
    tr(key).to_uppercase()
}

fn collection_of(view: &str) -> Option<i64> {
    view.strip_prefix("lib:")?.parse().ok()
}

fn tag_of(view: &str) -> Option<&str> {
    view.strip_prefix("tag:")
}

fn own_collection(st: &St) -> Option<Value> {
    let id = collection_of(&st.view)?;
    st.collections.iter().find(|c| c["id"] == id).cloned()
}

/// libraryList z useOpenedCollection: zakładka z jedną listą utworów jako strona listy.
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
    let items = first["items"].as_array()?;
    if items.is_empty() || !items.iter().all(|i| i["type"] == "track") {
        return None;
    }
    Some((id.into(), tr(title), s(first, "strapline")))
}

/// shownLibrary: sekcje po arrangeLibrary, a na stronie „Wszystko” przypięte nad nimi.
fn shown_library(st: &St) -> Vec<Value> {
    let sh = shelf();
    let mut own = arrange_library(&sh, &st.sections, &st.cat);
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
    w.set_probe_weight(700);
    w.set_probe_spacing(0.0);
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut out = Vec::new();
    for (id, label, active) in items {
        w.set_probe_text(label.into());
        let cw = w.get_probe_w() + 28.0 + 2.0;
        if x > 0.0 && x + cw > width {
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

/// Tagi .lib-chip: „#tag” i liczba, padding 4 px 10 px, odstęp 6 px.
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
    let main: Vec<(String, String, bool)> = CATS
        .iter()
        .filter(|c| authed || !c.2)
        .map(|&(id, key, _)| {
            let on =
                cat == id || (id == "history" && cat == "heard") || (id == "uploads" && uploaded);
            (id.to_string(), tr(key), on)
        })
        .collect();
    let (row, h) = lay_chips(w, &main, width, false);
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
        _ => Vec::new(),
    };
    let (subs, sh) = lay_chips(w, &sub, width, true);
    let lib = w.global::<Lib>();
    lib.set_chips(ModelRc::new(VecModel::from(row)));
    lib.set_chips_h(h);
    lib.set_subs(ModelRc::new(VecModel::from(subs)));
    lib.set_subs_h(sh);
    let tags = ST.with(|s| s.borrow().tags.clone());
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
    let shown = ST.with(|s| shown_library(&s.borrow()));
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
    let page = ST.with(|s| library_page(&s.borrow()));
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
        "downloads" => tr("dlEmpty"),
        _ => String::new(),
    };
    lib.set_empty_title(title.into());
    lib.set_empty_desc(tr(empty_key(&cat)).into());
    lib.set_empty_refresh(authed && !own);
    lib.set_page_downloads(cat == "downloads");
    lib.set_extra(match cat.as_str() {
        "playlists" | "landing" if authed => 1,
        "uploads" | "uploadAlbums" if authed => 2,
        _ => 0,
    });
    lib.set_dl_items(false);
    if cat == "downloads" {
        dl_bar(&lib, &[]);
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
        s.views.get(&list).cloned().unwrap_or_default()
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

/// LibrarySections: każda sekcja posortowana i przefiltrowana osobno, tytuły przy kilku sekcjach.
fn sections_rows(w: &AppWindow, shown: &[Value], view: &ListView) {
    let lib = w.global::<Lib>();
    let cat = ST.with(|s| s.borrow().cat.clone());
    let titled = shown.len() > 1 || cat == "landing";
    let lists: Vec<(String, Vec<Value>)> = shown
        .iter()
        .map(|sec| {
            let items = sec["items"].as_array().cloned().unwrap_or_default();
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
        let first = items[0]["type"].clone();
        let titled = titled && !title.is_empty();
        mixed.push(items.iter().any(|x| x["type"] != first));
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
        s.rows = rows;
        s.owner = owner;
        s.tops = tops;
        s.heads = heads;
        s.mixed = mixed;
        s.titles = titles;
        s.sorted.clear();
    });
}

fn sort_label(by: &str, order: Option<&str>) -> String {
    match by {
        "title" => tr("libSortTitle"),
        "artist" => tr("libSortArtist"),
        "album" => tr("typeAlbum"),
        "time" => tr("sortTime"),
        "plays" => tr("libSortPlays"),
        "recent" => tr("libSortRecent"),
        _ => order
            .map(str::to_string)
            .unwrap_or_else(|| tr("libSortOrder")),
    }
}

/// CollectionView is-compact: nagłówek, pasek pobranych, lista utworów z numerami.
fn page_rows(w: &AppWindow, page: (String, String, String), view: &ListView) {
    let lib = w.global::<Lib>();
    let (items, smart, cat, removable) = ST.with(|s| {
        let s = s.borrow();
        let mut items = s
            .sections
            .first()
            .and_then(|x| x["items"].as_array().cloned())
            .unwrap_or_default();
        // keepInCollection: ukryte tutaj, zablokowani i explicit; ukryty dalej zajmuje dysk, więc pobrane bez filtra
        if s.cat != "downloads" {
            let keep = zp::filters::Keep::now();
            let from = page.0.strip_prefix("VL").unwrap_or(&page.0);
            items.retain(|t| keep.track(t, Some(from)));
        }
        let own = own_collection(&s);
        let smart = own.as_ref().is_some_and(|c| !c["rule"].is_null());
        (items, smart, s.cat.clone(), own.is_some() && !smart)
    });
    // COUNT_PART: liczba utworów z bylinu byłaby w nagłówku drugi raz; tu właściciel to najwyżej rozmiar pobranych
    let total: f64 = items
        .iter()
        .map(|i| i["durationSec"].as_f64().unwrap_or(0.0))
        .sum();
    let timed = items
        .iter()
        .all(|i| i["durationSec"].as_f64().is_some_and(|d| d > 0.0));
    let meta: Vec<String> = [
        page.2.clone(),
        tracks_label(items.len()),
        if timed && total > 0.0 {
            fmt_total(total)
        } else {
            String::new()
        },
    ]
    .into_iter()
    .filter(|x| !x.is_empty())
    .collect();
    lib.set_page_title(page.1.clone().into());
    lib.set_can_download(cat != "downloads" && items.iter().any(|i| crate::playerview::video_id(i["id"].as_str().unwrap_or(""))));
    lib.set_dl_progress(crate::downloads::progress(&page.0).into());
    lib.set_page_meta(meta.join(" • ").into());
    let own = items.first().is_some_and(|i| i.get("own").is_some());
    let cover = items
        .first()
        .map(|t| covers::url(t, Size::Big))
        .unwrap_or_default();
    let count = items.len();
    lib.set_tools(count > 1);
    let sorted = sort_list(items, view.by, view.desc);
    let (rows, sorted) = if fold(&view.query).split_whitespace().next().is_some() {
        (filter_list(sorted.clone(), &view.query), sorted)
    } else {
        (sorted, Vec::new())
    };
    if plays_on() {
        own_plays(if sorted.is_empty() { &rows } else { &sorted });
    }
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
    lib.set_dl_items(cat == "downloads" && count > 0);
    if cat == "downloads" {
        dl_bar(&lib, if sorted.is_empty() { &rows } else { &sorted });
    }
    let remove = match cat.as_str() {
        "favorites" => tr("ctxRemoveFav"),
        "downloads" => tr("dlDelete"),
        "collections" if removable => tr("libRemoveFromCollection"),
        "uploads" => tr("upDelete"),
        _ => String::new(),
    };
    lib.set_remove_label(remove.into());
    let fresh = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.sorted = sorted;
        s.tops = (0..rows.len()).map(|i| i as f32 * TRACK_ROW).collect();
        s.heads.clear();
        s.owner = vec![0; rows.len()];
        s.rows = rows;
        std::mem::replace(&mut s.cover, cover.clone()) != cover
    });
    lib.set_page_art(count > 0);
    // bez adresu okładka nie przyjdzie, a pas coverSweep kręciłby się bez końca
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
    zp::rt::spawn(async move {
        let bytes = cover_cache::get(covers::cache_px(px), url.clone())
            .await
            .ok();
        let fitted = move || {
            let fit = bytes.and_then(|b| covers::fit(&b, px, px, 1.0));
            fit.unwrap_or_else(|| covers::stub(px, px))
        };
        let Ok(buf) = zp::rt::spawn_blocking(fitted).await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|s| s.borrow().cover != url) {
                return;
            }
            with_window(|w| {
                let lib = w.global::<Lib>();
                lib.set_page_cover(Image::from_rgb8(buf));
                lib.set_page_has_cover(true);
                lib.set_page_cover_wait(false);
            });
        });
    });
}

/// OwnPlays bez listy z bazy (useOwnPlays): odsłuchy z tego komputera dla utworów strony.
fn own_plays(items: &[Value]) {
    let want: Vec<Value> = items
        .iter()
        .filter(|t| t.get("own").is_none() && t["type"] == "track")
        .filter(|t| {
            ST.with(|s| {
                !s.borrow()
                    .plays
                    .contains_key(t["id"].as_str().unwrap_or(""))
            })
        })
        .cloned()
        .collect();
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

/// PlaysLabel: „12× • 3 dni temu” i sam licznik dla okna do 1100 px; puste, gdy utwór nie był grany.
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

/// OwnShelves: kolekcje bez folderu z „Wszystkie zapisane”, potem foldery paska, każdy z kaflami.
fn shelves(w: &AppWindow) {
    let lib = w.global::<Lib>();
    let (collections, tags) = ST.with(|s| {
        let s = s.borrow();
        (s.collections.clone(), s.tags.clone())
    });
    let sh = shelf();
    let folder_of = |c: &Value| {
        sh["assign"][format!("lib:{}", c["id"])]
            .as_str()
            .map(str::to_string)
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
    let mode = w.global::<Lib>().get_mode();
    let px = ((if mode == 2 { 44.0 } else { 50.0 }) * scale())
        .round()
        .max(1.0) as u32;
    let on = plays_on();
    let (rows, want) = ST.with(|st| {
        let mut st = st.borrow_mut();
        let (top, h) = st.vis;
        let from = st
            .tops
            .partition_point(|&t| t <= top - OVERSCAN - SEC_HEAD)
            .saturating_sub(1);
        let to = st
            .tops
            .partition_point(|&t| t < top + h.max(800.0) + OVERSCAN);
        st.window = (from, to);
        let keep = from.saturating_sub(KEEP)..(to + KEEP).min(st.rows.len());
        let kept: HashSet<String> = st.rows[keep]
            .iter()
            .map(|r| covers::url(r, Size::Small))
            .collect();
        st.thumbs.retain(|u, _| kept.contains(u));
        st.asked.retain(|u| kept.contains(u));
        let mut want = Vec::new();
        let rows: Vec<LibRow> = (from..to)
            .map(|i| {
                let t = &st.rows[i];
                let url = covers::url(t, Size::Small);
                let cover = st.thumbs.get(&url).cloned();
                if cover.is_none() && !st.asked.contains(&url) {
                    want.push(url);
                }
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
                    time: time.as_str().into(),
                    time0: time.replace(|c: char| c.is_ascii_digit(), "0").into(),
                    track: is_track_row(t),
                    picked: st.picked.contains(&i),
                }
            })
            .collect();
        st.asked.extend(want.iter().cloned());
        (rows, want)
    });
    ROWS.with(|m| sync(m, rows));
    w.global::<Lib>().set_own_col(on && mode == 2);
    for url in want {
        fetch(url, px);
    }
}

// pozycje modelu zostają, zmieniają się tylko ich dane, więc Slint nie buduje widocznych wierszy od nowa
fn sync(m: &VecModel<LibRow>, rows: Vec<LibRow>) {
    while m.row_count() > rows.len() {
        m.remove(m.row_count() - 1);
    }
    for (i, r) in rows.into_iter().enumerate() {
        if i >= m.row_count() {
            m.push(r);
        } else if m.row_data(i).as_ref() != Some(&r) {
            m.set_row_data(i, r);
        }
    }
}

fn fetch(url: String, px: u32) {
    zp::rt::spawn(async move {
        let bytes = match url.is_empty() {
            true => None,
            false => cover_cache::get(covers::cache_px(px), url.clone())
                .await
                .ok(),
        };
        let fitted = move || {
            let fit = bytes.and_then(|b| covers::fit(&b, px, px, 1.0));
            fit.unwrap_or_else(|| covers::stub(px, px))
        };
        let Ok(buf) = zp::rt::spawn_blocking(fitted).await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            let img = Image::from_rgb8(buf);
            let at: Vec<usize> = ST.with(|s| {
                let mut s = s.borrow_mut();
                // lista zamknięta albo wiersz wypadł z okna w trakcie pobierania
                if !s.asked.contains(&url) {
                    return Vec::new();
                }
                s.thumbs.insert(url.clone(), img.clone());
                let (from, to) = s.window;
                (from..to.min(s.rows.len()))
                    .filter(|&i| covers::url(&s.rows[i], Size::Small) == url)
                    .map(|i| i - from)
                    .collect()
            });
            ROWS.with(|m| {
                for i in at {
                    if let Some(mut r) = m.row_data(i) {
                        (r.cover, r.has_cover) = (img.clone(), true);
                        m.set_row_data(i, r);
                    }
                }
            });
        });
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
        // showLibrary: wiersze poprzedniej zakładki znikają, bo nowe dopiero się wczytają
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
    if ST.with(|s| s.borrow().cat == "local") {
        reload();
    }
}

/// Doszły wgrane pliki: otwarta lista plików z konta wczytuje się od nowa.
pub fn uploads_changed() {
    if ST.with(|s| s.borrow().cat.starts_with("upload")) {
        reload();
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

/// loadLibrary: własne zakładki z dysku, bez konta zapisane tutaj, z kontem biblioteka YouTube Music.
fn load(w: &AppWindow) {
    let authed = zp::innertube::signed_in_native();
    let (cat, view, req) = ST.with(|s| {
        let mut s = s.borrow_mut();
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
    if !live(req) {
        return false;
    }
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let same = s
            .sections
            .first()
            .is_some_and(|p| sections.first().is_some_and(|n| p["id"] == n["id"]));
        if done || !same {
            s.sections = sections;
        }
        s.loading = false;
    });
    true
}

fn after(req: u64, f: impl FnOnce() + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if live(req) {
            f();
            with_window(render);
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

/// guestSections „Audycje”: nad zapisanymi audycjami ich nieprzesłuchane nowe odcinki.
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

fn load_own(cat: &str, view: &str, req: u64) {
    match cat {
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
                let items: Vec<Value> = files.iter().map(download_track).collect();
                after(req, move || {
                    let sec = json!({ "id": "__downloads", "title": "", "strapline": format_bytes(size), "items": items });
                    let has = sec["items"].as_array().is_some_and(|i| !i.is_empty());
                    show(req, if has { vec![sec] } else { Vec::new() }, true);
                });
            });
        }
        "local" => {
            zp::rt::spawn(async move {
                let mut items: Vec<Value> = Vec::new();
                let mut limit = FIRST_ROWS;
                loop {
                    let offset = items.len() as u32;
                    let page = zp::rt::spawn_blocking(move || zp::local_list(offset, limit)).await;
                    let Ok(Ok(page)) = page else {
                        failed(req);
                        return;
                    };
                    let done = (page.len() as u32) < limit;
                    let got = serde_json::to_value(page).unwrap_or_default();
                    items.extend(got.as_array().into_iter().flatten().map(local_track));
                    let sec =
                        json!({ "id": "local", "title": tr("libLocalSection"), "items": items });
                    let has = !items.is_empty();
                    after(req, move || {
                        show(req, if has { vec![sec] } else { Vec::new() }, done);
                    });
                    // nikt już na tę listę nie patrzy, więc dalsze porcje nie mają po co się czytać
                    if done || REQ.load(AtomicOrdering::Relaxed) != req {
                        return;
                    }
                    limit = LOCAL_PAGE;
                }
            });
        }
        "collections" if !view.is_empty() => {
            let view = view.to_string();
            zp::rt::spawn(async move {
                for limit in [Some(FIRST_ROWS), None] {
                    let q = zp::LibQuery {
                        collection: collection_of(&view),
                        tag: tag_of(&view).map(str::to_string),
                        limit,
                    };
                    let Ok(Ok(rows)) = zp::rt::spawn_blocking(move || zp::lib_query(q)).await
                    else {
                        failed(req);
                        return;
                    };
                    let done = limit.is_none_or(|l| rows.len() as u32 != l);
                    let rows = serde_json::to_value(rows).unwrap_or_default();
                    let items: Vec<Value> = rows
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(lib_track)
                        .collect();
                    let sec = json!({ "id": view, "title": "", "items": items });
                    after(req, move || {
                        show(req, vec![sec], done);
                    });
                    if done || REQ.load(AtomicOrdering::Relaxed) != req {
                        return;
                    }
                }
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

/// toTrack z api/library.ts: tagi jako dopisek, odsłuchy z tego komputera do sortowania.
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
    out
}

/// loadLikes: pełna lista polubionych to do 51 stron, więc przez 3 minuty wystarcza poprzednia.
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
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.likes_at = (!likes.is_empty()).then(Instant::now);
                s.likes = likes;
            });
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

/// peekLibraryCache: początek kategorii z tego konta do pokazania od razu, jako zwarty tekst JSON.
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

/// getLibrary dla zalogowanych, potem extendLibrarySections; sesja wygasła wraca do widoku gościa.
fn load_account(cat: &str, req: u64) {
    crate::sidebar::load_user();
    // wynik krótszy od tego, co już widać, zgubiłby przewinięcie, więc czeka na całość
    let had = match remembered(cat) {
        Some(old) => {
            let n = old.iter().map(|s| s["items"].as_array().map_or(0, Vec::len)).sum();
            show(req, old, false);
            n
        }
        None => 0,
    };
    let cat = cat.to_string();
    zp::rt::spawn(async move {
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
                zp::diag::warn(format!("[native] library: {e}"));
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
        // extendLibrarySections: reszta długiej kategorii porcjami; bez nowych pozycji nic się nie przerysowuje
        let Some(first) = first.filter(|n| *n > 0) else { return };
        let more = move |v: Value| {
            if count_items(&v) > first.max(had) {
                after(req, move || {
                    show(req, v.as_array().cloned().unwrap_or_default(), true);
                });
            }
        };
        if let Ok(whole) = zp::innertube::library_native(cat.clone(), true, more).await {
            after(req, move || {
                remember_cat(&cat, &whole);
                if cat == "uploads" || had > first || count_items(&whole) > first {
                    show(req, whole.as_array().cloned().unwrap_or_default(), true);
                }
            });
        }
    });
}

/// prefetchLibrary: pozostałe zakładki po kolei w tle, żeby pierwsze wejście w każdą pokazało ją od razu.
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

/// refreshShelf: kolekcje i tagi od nowa; nieudany odczyt zostawia poprzednie.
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
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.collections = cols;
                s.tags = tags.as_array().cloned().unwrap_or_default();
            });
            shelf_changed();
        });
    });
}

/// syncCollections: pasek idzie za zmianą nazwy i usunięciem kolekcji.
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

/// openLibrary: zakładka albo lista z „Kolekcji i tagów”.
pub(crate) fn open_library(w: &AppWindow, cat: &str, view: Option<&str>) {
    let entry = match (cat, view) {
        ("collections", Some(v)) => format!("library:collections:{v}"),
        ("favorites" | "downloads", None) => cat.to_string(),
        _ => format!("library:{cat}"),
    };
    go(w, entry);
}

/// openPin: kolekcja otwiera swoją listę, reszta stronę albo od razu gra.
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
            s.views.get(&s.list).cloned().unwrap_or_default(),
        )
    })
}

fn set_view(w: &AppWindow, f: impl FnOnce(&mut ListView)) {
    let (id, mut v) = list_view();
    f(&mut v);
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
        let own = s
            .sections
            .first()
            .and_then(|x| x["items"][0].get("own"))
            .is_some();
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
    let items: Vec<MenuItem> = sorts
        .iter()
        .map(|by| MenuItem {
            key: (*by).into(),
            section: SharedString::new(),
            label: sort_label(by, order.as_deref()).into(),
            hint: SharedString::new(),
            mark: *by == v.by,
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

/// Utwory do grania z listy: posortowane wszystkie (onItemClick dostaje `sorted`, nie wynik szukania).
fn play_row(i: usize, play: bool) {
    let picked = ST.with(|s| {
        let s = s.borrow();
        let t = s.rows.get(i)?.clone();
        if let Some((_, title)) = &s.page {
            let all = if s.sorted.is_empty() {
                &s.rows
            } else {
                &s.sorted
            };
            return Some((t, all.clone(), title.clone(), true));
        }
        let k = *s.owner.get(i)?;
        let items = s.rows.iter().zip(&s.owner).filter(|p| *p.1 == k);
        let items = items.map(|p| p.0.clone()).collect();
        Some((t, items, s.titles.get(k)?.clone(), false))
    });
    let Some((t, list, title, page)) = picked else {
        return;
    };
    with_window(|w| {
        if page
            && play
            && t["id"].as_str() == Some(w.global::<crate::ui::Now>().get_track_id().as_str())
        {
            zp::tray_action("toggle-play");
            return;
        }
        if collection_of(t["id"].as_str().unwrap_or("")).is_some() {
            open_pin(w, &t);
            return;
        }
        crate::play::row(&t, &list, &title, play);
    });
}

/// playCollectionPage: „Odtwórz wszystko” z widocznych wierszy, losowo przez smartShuffle.
fn play_page(mode: &str) {
    let (rows, title) = ST.with(|s| {
        let s = s.borrow();
        (
            s.rows.clone(),
            s.page.as_ref().map(|p| p.1.clone()).unwrap_or_default(),
        )
    });
    let Some(first) = rows.first() else { return };
    if mode == "shuffle" {
        let list = crate::play::smart_shuffle(rows.clone());
        crate::play::tracks(&list[0], &list, Some(&title));
        headless::set_plan_value("shuffle", Value::from(true));
        crate::player::poke();
    } else {
        crate::play::tracks(first, &rows, Some(&title));
    }
}

/// queueCollection przez insertTrack: za bieżącym i dołożonymi wcześniej; pusta kolejka od razu gra.
pub(crate) fn enqueue(tracks: Vec<Value>, title: String) {
    if tracks.is_empty() {
        return;
    }
    let (len, at, current) = headless::with_queue(|q, i| {
        let mut end = i + 1;
        while end < q.len() && q[end]["added"].as_bool().unwrap_or(false) {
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
    toast::push(&tr("ctxQueued").replace("{title}", &title), Tone::Success);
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
        (idx.iter().map(|&i| s.rows[i].clone()).collect(), idx)
    })
}

fn picked(w: &AppWindow) {
    let n = ST.with(|s| s.borrow().picked.len());
    let lib = w.global::<Lib>();
    lib.set_picked(n as i32);
    lib.set_picked_label(tr("pmSelected").replace("{n}", &n.to_string()).into());
}

/// onClickCapture z useSelection: Ctrl przełącza, Shift zaznacza zakres od kotwicy, potem wystarczy klik.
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
        if !is_track_row(t) {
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
            s.rows.get(j).is_some_and(is_track_row) && s.owner.get(j).copied().unwrap_or(0) == k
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
            .filter(|&i| is_track_row(&s.rows[i]) && s.owner.get(i).copied().unwrap_or(0) == k)
            .collect();
        s.picked = all;
    });
    window(w);
    picked(w);
}

/// Usuwa zaznaczone z otwartej listy (collectionRemoval) i mówi, ile ubyło.
fn remove_picked(w: &AppWindow) {
    let (tracks, _) = picked_tracks();
    if !tracks.is_empty() {
        remove_tracks(w, tracks);
        unpick(w);
    }
}

/// collectionRemoval w menu utworu: pobrane i własna kolekcja (serce i wgrane mają w menu własne pozycje).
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
    let done = move || {
        toast::push(
            &tr("pmRemoved").replace("{count}", &tracks_label(n)),
            Tone::Success,
        )
    };
    let ids: Vec<String> = tracks.iter().map(|t| s(t, "id")).collect();
    match (cat.as_str(), coll) {
        ("favorites", _) => {
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.likes
                    .retain(|t| !ids.contains(&t["id"].as_str().unwrap_or("").to_string()));
            });
            crate::favorites::unlike(&tracks);
            done();
        }
        ("downloads", _) => {
            zp::rt::spawn(async move {
                let job = zp::rt::spawn_blocking(move || {
                    // bez tego utwór usunięty ręcznie pobrałby się sam od nowa
                    let auto = zp::prefs::value("zenith_dl_liked").as_deref() == Some("1")
                        || zp::prefs::value("zenith_dl_mix")
                            .is_some_and(|v| v != "0" && !v.is_empty());
                    let mut marks: Value = zp::prefs::value("zenith_dl_auto")
                        .and_then(|v| serde_json::from_str(&v).ok())
                        .unwrap_or_else(|| json!({}));
                    for id in &ids {
                        zp::downloads_delete(id.clone())?;
                        if auto {
                            marks[id] = json!("skip");
                        }
                    }
                    if auto {
                        zp::prefs::put("zenith_dl_auto", &marks.to_string());
                    }
                    Ok::<(), String>(())
                })
                .await;
                let err = job.map_err(|e| e.to_string()).and_then(|r| r).err();
                let _ = slint::invoke_from_event_loop(move || {
                    match err {
                        None => done(),
                        Some(e) => toast::push(&e, Tone::Error),
                    }
                    with_window(load);
                });
            });
        }
        ("collections", Some(id)) => {
            zp::rt::spawn(async move {
                let job = zp::rt::spawn_blocking(move || {
                    ids.into_iter()
                        .try_for_each(|v| zp::lib_collection_remove(id, v))
                })
                .await;
                let err = job.map_err(|e| e.to_string()).and_then(|r| r).err();
                let _ = slint::invoke_from_event_loop(move || {
                    match err {
                        None => done(),
                        Some(e) => toast::push(&e, Tone::Error),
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

/// listTargets: edytowalne playlisty konta (tylko dla utworów z YouTube), kolekcje z tego komputera i nowa kolekcja.
pub(crate) fn add_menu(w: &AppWindow, anchor: [f32; 4], tracks: Vec<Value>, done: impl Fn(&AppWindow) + 'static) {
    let items = add_items(&tracks);
    let names: Vec<(String, String)> = items.iter().map(|i| (i.key.to_string(), i.label.to_string())).collect();
    crate::menu::open(w, "lib-add", anchor, items, move |w, key| {
        let name = names.iter().find(|n| n.0 == key).map(|n| n.1.clone()).unwrap_or_default();
        add_chosen(w, key, &name, tracks.clone());
        // okno nowej kolekcji można anulować, więc zaznaczenie zostaje do zapisu
        if key != "collection:new" {
            done(w);
        }
    });
}

/// Pozycje „Dodaj do”: edytowalne listy konta (tylko utwory z YouTube), kolekcje i nowa kolekcja, ostatnia na górze.
pub(crate) fn add_items(tracks: &[Value]) -> Vec<MenuItem> {
    let sh = shelf();
    let cols = ST.with(|s| s.borrow().collections.clone());
    let section: SharedString = tr("libCollections").into();
    let last = zp::prefs::value("zenith_last_playlist").unwrap_or_default();
    let online = tracks.iter().all(|t| crate::playerview::video_id(&s(t, "id")));
    let yt: SharedString = "YouTube Music".into();
    let mut items: Vec<MenuItem> = crate::sidebar::user_lists()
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
    items.extend(cols
        .iter()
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
                mark: false,
                danger: false,
            }
        }));
    // lastFirst: ostatnio wybrana na początek
    if let Some(i) = items.iter().position(|x| x.key.as_str() == last) {
        let it = items.remove(i);
        items.insert(0, it);
    }
    items.push(MenuItem {
        key: "collection:new".into(),
        section,
        label: tr("libNewCollection").into(),
        hint: SharedString::new(),
        mark: false,
        danger: false,
    });
    items
}

/// Wybór z `add_items`: `name` to podpis pozycji, czyli nazwa listy konta.
pub(crate) fn add_chosen(w: &AppWindow, key: &str, name: &str, tracks: Vec<Value>) {
    if key == "collection:new" {
        dialog_new(w, tracks);
        return;
    }
    match key.strip_prefix("collection:").and_then(|k| k.parse::<i64>().ok()) {
        Some(id) => add_to_collection(id, collection_name(id), tracks, Some(key.to_string())),
        None => add_to_playlist(key.to_string(), name.to_string(), tracks.iter().map(|t| s(t, "id")).collect()),
    }
}

/// Wiersz utworu z listy biblioteki dla menu utworu.
pub fn track_at(i: usize) -> Option<Value> {
    ST.with(|s| s.borrow().rows.get(i).cloned()).filter(crate::trackmenu::is_track)
}

/// DownloadsBar: „Pobierz bieżący” dla grającego utworu z YouTube, którego jeszcze nie ma wśród `items`.
fn dl_bar(lib: &Lib, items: &[Value]) {
    let id = s(&headless::current_track(), "id");
    lib.set_dl_current(crate::playerview::video_id(&id) && !items.iter().any(|t| t["id"] == id.as_str()));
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
    with_window(render);
}

pub fn on_downloads() -> bool {
    ST.with(|s| s.borrow().cat == "downloads")
}

/// historyRemoval: wpisy historii konta znikają po feedbackTokens; historia wczytuje się od nowa.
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

/// addTracksToPlaylist: brakujące utwory na listę konta; jeden już obecny można dodać drugi raz.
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
                zp::diag::warn(format!("[native] dodanie do playlisty: {e}"));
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
    }
}

/// addTracksToCollection: po kolei, potem kolekcje od nowa i komunikat z nazwą; `remember` to klucz ostatniej listy.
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
                Some(e) => toast::push(&e, Tone::Error),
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
        "folder" => crate::listdlg::folder_move(w, &id),
        "delete" => {
            if let Some(c) = &coll {
                dialog_delete(w, c.clone());
            }
        }
        ext => {
            let list = ST.with(|s| s.borrow().sections.first().and_then(|x| x["items"].as_array().cloned()));
            crate::playlists::save_as(ext, title.clone(), list.unwrap_or_default());
        }
    });
}

/// importM3u: wybrana lista staje się kolekcją i od razu się otwiera.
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
    // PlaylistEditDialog listy z konta: zmiana nazwy albo (true) usunięcie z YouTube Music
    List(Value, bool),
    // uploadsAsk: wgrane utwory do usunięcia z konta
    Uploads(Vec<Value>),
    Ask(Answer),
}

type Answer = Box<dyn FnOnce(&AppWindow, i32)>;

/// ConfirmDialog spoza Biblioteki (wylogowanie, zamykanie do zasobnika, nowa wersja).
#[derive(Default)]
pub struct Ask {
    pub title: String,
    pub text: String,
    pub notes: Vec<String>,
    pub ok: String,
    pub danger: bool,
    pub cancel: String,
    pub other: String,
}

/// `answer` dostaje 1 za główny przycisk, 0 za lewy i 2 za środkowy; Escape i klik w tło zamykają bez odpowiedzi.
pub fn ask(w: &AppWindow, a: Ask, answer: impl FnOnce(&AppWindow, i32) + 'static) {
    let dlg = w.global::<LibDlg>();
    DIALOG.with(|x| *x.borrow_mut() = Some(Dialog::Ask(Box::new(answer))));
    let notes: Vec<SharedString> = a.notes.iter().map(Into::into).collect();
    dlg.set_title(a.title.into());
    dlg.set_label(SharedString::new());
    dlg.set_text(a.text.into());
    dlg.set_notes(ModelRc::new(VecModel::from(notes)));
    dlg.set_ok(a.ok.into());
    dlg.set_danger(a.danger);
    dlg.set_cancel(a.cancel.into());
    dlg.set_other(a.other.into());
    dlg.set_gap(18.0);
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
    let (title, label, text, value, ok, danger, gap) = match &d {
        Dialog::Ask(_) => return,
        Dialog::New(_) => (
            tr("libNewCollection"),
            tr("libCollectionName"),
            String::new(),
            String::new(),
            tr("libSave"),
            false,
            4.0,
        ),
        Dialog::Rename(c) => (
            tr("libRenameCollection"),
            tr("npTitle"),
            String::new(),
            s(c, "name"),
            tr("saveChanges"),
            false,
            18.0,
        ),
        Dialog::Delete(c) => (
            tr("libDeleteCollection"),
            String::new(),
            tr("libDeleteConfirm").replace("{name}", &s(c, "name")),
            String::new(),
            tr("libDeleteCollection"),
            true,
            18.0,
        ),
        Dialog::List(p, false) => (
            tr("renamePlaylist"),
            tr("npTitle"),
            String::new(),
            s(p, "title"),
            tr("saveChanges"),
            false,
            18.0,
        ),
        Dialog::List(p, true) => (
            tr("deletePlaylist"),
            String::new(),
            tr("deletePlaylistConfirm").replace("{name}", &s(p, "title")),
            String::new(),
            tr("deletePlaylist"),
            true,
            18.0,
        ),
        Dialog::Uploads(t) => (
            tr("upDeleteTitle"),
            String::new(),
            tr("upDeleteDesc").replace("{count}", &tracks_label(t.len())),
            String::new(),
            tr("upDelete"),
            true,
            18.0,
        ),
    };
    DIALOG.with(|x| *x.borrow_mut() = Some(d));
    dlg.set_title(title.into());
    dlg.set_label(label.into());
    dlg.set_text(text.into());
    dlg.set_value(value.into());
    dlg.set_ok(ok.into());
    dlg.set_danger(danger);
    dlg.set_gap(gap);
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

/// removeUploads: po jednym, do pierwszego błędu; usunięte znikają z listy bez wczytywania jej od nowa.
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
    dlg.set_notes(ModelRc::default());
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
        d => d,
    };
    if dlg.get_busy() || (!matches!(d, Dialog::Delete(_) | Dialog::List(_, true)) && name.is_empty()) {
        DIALOG.with(|x| *x.borrow_mut() = Some(d));
        return;
    }
    dlg.set_busy(true);
    dlg.set_ok(tr("working").into());
    if let Dialog::List(p, delete) = &d {
        let (id, delete) = (s(p, "id"), *delete);
        let task = zp::rt::spawn(crate::playlists::rename_or_delete(id, (!delete).then(|| name.clone())));
        DIALOG.with(|x| *x.borrow_mut() = Some(d));
        let _ = slint::spawn_local(async move {
            let res = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let Some(d) = DIALOG.with(|x| x.borrow_mut().take()) else { return };
            with_window(|w| match res {
                Ok(_) => {
                    dialog_close(w);
                    toast::push(&tr(if delete { "playlistDeleted" } else { "playlistRenamed" }), Tone::Success);
                    crate::sidebar::load_user();
                    load(w);
                }
                Err(e) => {
                    zp::diag::warn(format!("[native] playlista: {e}"));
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
        Dialog::Delete(c) => {
            let id = c["id"].as_i64().unwrap_or(0);
            Box::new(move || zp::lib_collection_delete(id).map(|_| id))
        }
        Dialog::List(..) | Dialog::Uploads(_) | Dialog::Ask(_) => return,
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
                        zp::diag::warn(format!("[native] kolekcja: {e}"));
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
                    Dialog::Rename(_) => toast::push(&tr("playlistRenamed"), Tone::Success),
                    Dialog::Delete(_) => {
                        let at = ST.with(|s| s.borrow().view.clone());
                        toast::push(&tr("playlistDeleted"), Tone::Success);
                        if at == format!("lib:{id}") {
                            open_library(w, "collections", None);
                        }
                    }
                    Dialog::List(..) | Dialog::Uploads(_) | Dialog::Ask(_) => {}
                }
            });
        });
    });
}

// po błędzie okno zostaje z tym samym stanem i komunikatem, jak setFailed w PlaylistEditDialog
fn dialog_open_again(w: &AppWindow, d: Dialog) {
    let dlg = w.global::<LibDlg>();
    let ok = match &d {
        Dialog::New(_) => tr("libSave"),
        Dialog::Delete(_) => tr("libDeleteCollection"),
        Dialog::List(_, true) => tr("deletePlaylist"),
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
            // wszystkie pobrane, nie tylko pasujące do wyszukiwania (sorted jest pełne tylko przy szukaniu)
            let ids: Vec<String> = ST.with(|st| {
                let st = st.borrow();
                let all = if st.sorted.is_empty() { &st.rows } else { &st.sorted };
                all.iter().map(|t| s(t, "id")).collect()
            });
            crate::downloads::export(ids);
        }
        "folder" => {
            if let Err(e) = zp::downloads_open_native() {
                toast::push(&e, Tone::Error);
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
                    zp::prefs::put("zenith_dl_liked", "0");
                    zp::prefs::put("zenith_dl_mix", "0");
                    zp::prefs::put("zenith_dl_auto", "{}");
                    zp::downloads_clear()
                })
                .await;
                let _ = slint::invoke_from_event_loop(move || {
                    if let Ok(Err(e)) = res {
                        toast::push(&e, Tone::Error);
                    }
                    with_window(load);
                });
            });
        }
        _ => {}
    }
}

/// Szerokość treści albo przewinięcie: chipy i okno wierszy od nowa.
fn layout(w: &AppWindow, width: f32) {
    let old = ST.with(|s| std::mem::replace(&mut s.borrow_mut().width, width));
    if (old - width).abs() > 0.5 {
        render(w);
    }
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
        enqueue(tracks, title);
        unpick(w);
    }));
    lib.on_download(|| {
        let (items, list) = ST.with(|s| {
            let s = s.borrow();
            let items = s.sections.first().and_then(|x| x["items"].as_array().cloned()).unwrap_or_default();
            (items, s.page.as_ref().map(|p| p.0.clone()).unwrap_or_default())
        });
        crate::downloads::toggle(list, items);
    });
    lib.on_enqueue(|| {
        let (items, title) = ST.with(|s| {
            let s = s.borrow();
            let items = s
                .sections
                .first()
                .and_then(|x| x["items"].as_array().cloned())
                .unwrap_or_default();
            (
                items,
                s.page.as_ref().map(|p| p.1.clone()).unwrap_or_default(),
            )
        });
        enqueue(items, title);
    });
    let weak = w.as_weak();
    lib.on_layout(move |width| {
        if let Some(w) = weak.upgrade() {
            layout(&w, width);
        }
    });
    let weak = w.as_weak();
    lib.on_scrolled(move |top, h| {
        let old = ST.with(|s| std::mem::replace(&mut s.borrow_mut().vis, (top, h)));
        let (from, to) = ST.with(|s| s.borrow().window);
        let need = (top - old.0).abs() > 1.0 || (h - old.1).abs() > 1.0;
        // okno wierszy przelicza się dopiero, gdy zapas nad albo pod widokiem się kończy
        let edge = ST.with(|s| {
            let s = s.borrow();
            let first = s.tops.get(from).copied().unwrap_or(0.0);
            let last = to
                .checked_sub(1)
                .and_then(|i| s.tops.get(i))
                .copied()
                .unwrap_or(0.0);
            (from > 0 && top - OVERSCAN / 2.0 < first)
                || (to < s.tops.len() && top + h + OVERSCAN / 2.0 > last)
        });
        if need && (edge || to == from) {
            if let Some(w) = weak.upgrade() {
                window(&w);
            }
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
    fn fold_drops_marks_and_the_polish_l() {
        assert_eq!(fold("Łódź Café"), "lodz cafe");
    }

    #[test]
    fn natural_order_and_missing_fields_last() {
        let items = vec![
            json!({ "id": "a", "title": "b2" }),
            json!({ "id": "b", "title": "" }),
            json!({ "id": "c", "title": "B10" }),
        ];
        let ids = |v: Vec<Value>| v.iter().map(|t| s(t, "id")).collect::<Vec<_>>();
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
    fn filter_needs_every_word() {
        let items = vec![
            json!({ "title": "Żółć", "artist": "Ana", "album": "X" }),
            json!({ "title": "Other", "artist": "Ana" }),
        ];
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
        assert_eq!(format_bytes(900), "900 B");
        assert_eq!(format_bytes(5 * 1024 * 1024 + 1), "5.0 MB");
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
