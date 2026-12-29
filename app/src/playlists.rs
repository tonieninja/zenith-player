// Menedżer playlist.
use crate::collection::Spot;
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, MenuItem, Nav, Pm, PmList, PmTrack};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use zenith_player_lib::{self as zp, innertube};

const COVER_HUES: [f32; 8] = [262.0, 218.0, 330.0, 188.0, 24.0, 145.0, 290.0, 205.0];
const ROW_H: f32 = 50.0;
const SIDE_H: f32 = 58.0;
// wiersze nad i pod widokiem, które Slint dostaje od razu, żeby przewijanie nie pokazywało pustych miejsc
const OVER: usize = 8;
// okładki wierszy poza widokiem z takim zapasem zostają, dalsze idą z pamięci (limit 60 MB)
const KEEP: usize = 30;
const PRIVACY: [&str; 3] = ["PRIVATE", "UNLISTED", "PUBLIC"];

// playlista, wpisy sprzed przesunięcia, skąd, dokąd i pokolenie okna
type Move = (String, Vec<Value>, usize, usize, u64);
type Then = Box<dyn FnOnce(&AppWindow, &[Summary])>;

// rośnie przy zamknięciu i każdej nowej playliście: odpowiedź starego zapytania nie nadpisze nowego widoku
static GEN: AtomicU64 = AtomicU64::new(0);
// rośnie przy każdym otwarciu playlisty: wpisy poprzedniej nie trafią do nowo wybranej
static REQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone)]
struct Summary {
    id: String,
    title: String,
    sub: String,
    cover: String,
    thumb: String,
    count: Option<usize>,
    // 0 polubione, 1 własna, 2 zapisana, 3 od YouTube
    kind: u8,
    editable: bool,
}

struct Details {
    title: String,
    description: String,
    privacy: Option<String>,
    entries: Vec<Value>,
}

impl Details {
    fn of(mut d: Value) -> Self {
        Self {
            title: s(&d, "title"),
            description: s(&d, "description"),
            privacy: d["privacy"].as_str().map(String::from),
            entries: match d["entries"].take() {
                Value::Array(e) => e,
                _ => Vec::new(),
            },
        }
    }
}

#[derive(Default)]
struct State {
    lists: Option<Vec<Summary>>,
    lists_failed: bool,
    shown: Vec<usize>,
    sort: u8,
    kind: u8,
    active: Option<String>,
    details: Option<Details>,
    // 0 gotowe, 1 ładowanie, 2 błąd
    state: i32,
    partial: bool,
    selected: HashSet<String>,
    busy: bool,
    privacy: String,
    checked: HashSet<String>,
    thumbs: HashMap<String, Image>,
    asked: HashSet<String>,
    view: (f32, f32),
    side_view: (f32, f32),
    confirm: bool,
}

thread_local! {
    static ST: Box<RefCell<State>> = Box::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static TRACKS: Rc<VecModel<PmTrack>> = Rc::new(VecModel::default());
    static LISTS: Rc<VecModel<PmList>> = Rc::new(VecModel::default());
    // przesunięcia po kolei: równoległe liczyłyby pozycje z różnych wersji listy
    static MOVES: RefCell<(bool, VecDeque<Move>)> = RefCell::default();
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
    v[k].as_str().unwrap_or_default().to_string()
}

fn plain(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

fn same(a: &str, b: &str) -> bool {
    plain(a) == plain(b)
}

/// Polubione, „Do obejrzenia”, odcinki, radio i własne miksy Zenitha są tylko do odczytu.
pub(crate) fn editable_id(id: &str) -> bool {
    let p = plain(id);
    !id.starts_with("mix:") && !p.is_empty() && !["LM", "WL", "SE", "LL"].contains(&p) && !p.starts_with("RD")
}

fn classify(id: &str, artist: &str, owner: Option<&str>) -> u8 {
    let p = plain(id);
    let artist = artist.to_lowercase();
    if p == "LM" || p == "LL" {
        0
    } else if p.starts_with("RD") || artist.contains("youtube music") {
        3
    } else if owner.is_some_and(|o| !o.is_empty() && artist.contains(&o.to_lowercase())) {
        1
    } else {
        2
    }
}

// słowa z liczników YTM w 7 językach interfejsu (COUNT_RE)
const COUNT_WORDS: [&str; 13] = [
    "track", "song", "utw", "piosen", "pozycj", "episode", "odcin", "titel", "pista", "titre", "tracce", "tracci",
    "iten",
];

/// Liczba przed słowem „utworów”, „songs” itd.; najwcześniejsza w napisie.
fn track_count(sub: &str) -> Option<usize> {
    let low: Vec<char> = sub.to_lowercase().chars().collect();
    let text: String = low.iter().collect();
    let mut best: Option<(usize, usize)> = None;
    for word in COUNT_WORDS {
        for (byte, _) in text.match_indices(word) {
            let at = text[..byte].chars().count();
            let mut i = at;
            while i > 0 && low[i - 1].is_whitespace() {
                i -= 1;
            }
            let end = i;
            while i > 0 && (low[i - 1].is_ascii_digit() || matches!(low[i - 1], ',' | '.') || low[i - 1].is_whitespace()) {
                i -= 1;
            }
            while i < end && !low[i].is_ascii_digit() {
                i += 1;
            }
            let digits: String = low[i..end].iter().filter(|c| c.is_ascii_digit()).collect();
            if let Ok(n) = digits.parse() {
                if best.is_none_or(|(start, _)| i < start) {
                    best = Some((i, n));
                }
            }
        }
    }
    best.map(|(_, n)| n)
}

fn hue_for(seed: &str) -> f32 {
    let h = seed.encode_utf16().fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(c as u32));
    COVER_HUES[h as usize % COVER_HUES.len()]
}

fn owner() -> Option<String> {
    crate::account::owner_name()
}

fn summaries(cards: &Value, owner: Option<&str>) -> Vec<Summary> {
    cards
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|p| {
            let id = s(p, "id");
            let sub = s(p, "artist");
            let kind = classify(&id, &sub, owner);
            let pick = |a: &str, b: &str| Some(s(p, a)).filter(|x| !x.is_empty()).unwrap_or_else(|| s(p, b));
            Summary {
                editable: kind == 1 && editable_id(&id),
                title: s(p, "title"),
                count: track_count(&sub),
                cover: pick("coverLarge", "cover"),
                thumb: pick("coverSmall", "cover"),
                sub,
                kind,
                id,
            }
        })
        .collect()
}

fn mark_owned(list: &mut [Summary], id: &str) {
    for p in list.iter_mut().filter(|p| same(&p.id, id) && editable_id(&p.id)) {
        p.kind = 1;
        p.editable = true;
    }
}

/// Listy rozpoznane wcześniej jako własne nie wracają do „zapisanych” po odświeżeniu.
fn preserve_owned(mut fresh: Vec<Summary>, prev: Option<&[Summary]>, extra: &[String]) -> Vec<Summary> {
    let mut owned: HashSet<String> = extra.iter().map(|i| plain(i).to_string()).collect();
    for p in prev.unwrap_or_default() {
        if p.kind == 1 || p.editable {
            owned.insert(plain(&p.id).to_string());
        }
    }
    for p in fresh.iter_mut() {
        if owned.contains(plain(&p.id)) && editable_id(&p.id) {
            p.kind = 1;
            p.editable = true;
        }
    }
    fresh
}

fn filter_sort(list: &[Summary], query: &str, sort: u8, kind: u8) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let want = match kind {
        1 => Some(1),
        2 => Some(2),
        3 => Some(0),
        4 => Some(3),
        _ => None,
    };
    let mut out: Vec<usize> = (0..list.len())
        .filter(|&i| {
            let p = &list[i];
            want.is_none_or(|k| p.kind == k)
                && (q.is_empty() || p.title.to_lowercase().contains(&q) || p.sub.to_lowercase().contains(&q))
        })
        .collect();
    match sort {
        1 => out.sort_by_cached_key(|&i| crate::collate::key(&list[i].title)),
        2 => out.sort_by_key(|&i| std::cmp::Reverse(list[i].count.map_or(-1, |n| n as i64))),
        _ => {}
    }
    out
}

fn key_of(e: &Value) -> String {
    Some(s(e, "setVideoId"))
        .filter(|k| !k.is_empty())
        .unwrap_or_else(|| s(e, "videoId"))
}

fn fmt_dur(e: &Value) -> String {
    e["durationSec"]
        .as_f64()
        .map(crate::player::clock)
        .unwrap_or_default()
}

fn as_track(e: &Value) -> Value {
    json!({ "id": s(e, "videoId"), "type": "track", "title": s(e, "title"), "artist": s(e, "artist"),
        "cover": s(e, "cover"), "album": e["album"], "durationSec": e["durationSec"] })
}

fn is_active(id: &str) -> bool {
    ST.with(|st| st.borrow().active.as_deref() == Some(id))
}

fn active_summary(st: &State) -> Option<Summary> {
    let id = st.active.as_ref()?;
    st.lists.as_ref()?.iter().find(|p| same(&p.id, id)).cloned()
}

fn form(w: &AppWindow) -> (String, String) {
    let pm = w.global::<Pm>();
    (pm.get_form_title().to_string(), pm.get_form_desc().to_string())
}

/// Te same warunki co przy zapisie; przy niezapisanych zmianach klik obok okna i Escape go nie zamykają.
fn dirty(w: &AppWindow) -> bool {
    let (title, desc) = form(w);
    ST.with(|st| {
        let st = st.borrow();
        let (Some(a), Some(d)) = (active_summary(&st), st.details.as_ref()) else {
            return false;
        };
        let name = if d.title.is_empty() { &a.title } else { &d.title };
        !st.partial
            && (title.trim() != name
                || desc != d.description
                || d.privacy.as_ref().is_some_and(|p| *p != st.privacy))
    })
}

fn kind_name(kind: u8) -> String {
    tr(match kind {
        0 => "pmKindLiked",
        1 => "pmKindOwn",
        2 => "pmKindSaved",
        _ => "pmKindGenerated",
    })
}

fn privacy_name(p: &str) -> String {
    tr(match p {
        "PUBLIC" => "pmPublic",
        "UNLISTED" => "pmUnlisted",
        _ => "pmPrivate",
    })
}

fn sort_name(sort: u8) -> String {
    tr(match sort {
        1 => "pmSortTitle",
        2 => "pmSortCount",
        _ => "pmSortDefault",
    })
}

fn render(w: &AppWindow) {
    let pm = w.global::<Pm>();
    let query = pm.get_query().to_string();
    let (title, _) = form(w);
    let want = ST.with(|st| {
        let mut st = st.borrow_mut();
        let st = &mut *st;
        st.shown = st
            .lists
            .as_ref()
            .map(|l| filter_sort(l, &query, st.sort, st.kind))
            .unwrap_or_default();
        pm.set_lists_ready(st.lists.is_some());
        let empty = match st.lists.as_ref().is_some_and(|l| !l.is_empty()) {
            true => "pmNoMatch",
            false if st.lists_failed => "libraryLoadError",
            false => "pmEmptyList",
        };
        pm.set_lists_empty(tr(empty).into());
        pm.set_lists_failed(empty == "libraryLoadError");
        pm.set_sort_label(sort_name(st.sort).into());
        pm.set_kind(st.kind as i32);
        pm.set_busy(st.busy);
        pm.set_confirm(st.confirm);
        let active = active_summary(st);
        pm.set_lists_count(st.shown.len() as i32);
        let (from, to) = rows_of(st.side_view, SIDE_H, st.shown.len());
        let lists: Vec<PmList> = (from..to)
            .map(|k| {
                let p = &st.lists.as_ref().unwrap()[st.shown[k]];
                let cover = st.thumbs.get(&p.thumb).cloned();
                PmList {
                    id: p.id.as_str().into(),
                    title: p.title.as_str().into(),
                    sub: match p.count {
                        Some(n) => crate::queue::tracks_label(n),
                        None => p.sub.clone(),
                    }
                    .into(),
                    kind: p.kind as i32,
                    has_cover: cover.is_some(),
                    cover: cover.unwrap_or_default(),
                    hue: if p.kind == 0 { 340.0 } else { hue_for(&p.title) },
                    on: active.as_ref().is_some_and(|a| a.id == p.id),
                    at: k as i32,
                    y: k as f32 * SIDE_H,
                }
            })
            .collect();
        LISTS.with(|m| crate::rows::sync(m, lists));
        pm.set_active(active.is_some());
        let Some(a) = active else {
            pm.set_count(0);
            TRACKS.with(|m| m.set_vec(Vec::new()));
            return side_want(st);
        };
        let entries = st.details.as_ref().map(|d| d.entries.as_slice()).unwrap_or_default();
        let total: f64 = entries.iter().filter_map(|e| e["durationSec"].as_f64()).sum();
        let count = if st.state == 1 && entries.is_empty() {
            tr("pmLoading")
        } else {
            crate::queue::tracks_label(if entries.is_empty() { a.count.unwrap_or(0) } else { entries.len() })
        };
        let mut stats = format!("{} · {count}", kind_name(a.kind));
        if total > 0.0 {
            stats.push_str(&format!(" · {}", crate::queue::total(total)));
        }
        pm.set_stats(stats.into());
        pm.set_title(a.title.as_str().into());
        pm.set_desc(st.details.as_ref().map(|d| d.description.as_str()).unwrap_or_default().into());
        pm.set_editable(a.editable);
        pm.set_akind(a.kind as i32);
        pm.set_hue(if a.kind == 0 { 340.0 } else { hue_for(&a.title) });
        let cover = st.thumbs.get(&a.cover).cloned();
        pm.set_has_cover(cover.is_some());
        pm.set_cover(cover.unwrap_or_default());
        // mozaika bierze 4 różne okładki z początku listy, gdy playlista nie ma własnej
        let mut mosaic: Vec<String> = Vec::new();
        for e in entries {
            let c = s(e, "cover");
            if !c.is_empty() && !mosaic.contains(&c) {
                mosaic.push(c);
            }
            if mosaic.len() == 4 {
                break;
            }
        }
        let tiles: Vec<Image> = mosaic.iter().filter_map(|u| st.thumbs.get(u).cloned()).collect();
        pm.set_mosaic(ModelRc::new(VecModel::from(if tiles.len() == 4 { tiles } else { Vec::new() })));
        pm.set_has_privacy(st.details.as_ref().is_some_and(|d| d.privacy.is_some()));
        pm.set_privacy_label(privacy_name(&st.privacy).into());
        pm.set_can_save(!st.busy && !st.partial && st.details.is_some() && !title.trim().is_empty());
        pm.set_state(st.state);
        pm.set_partial(st.partial);
        pm.set_loaded(st.details.is_some());
        let picked = entries.iter().filter(|e| st.selected.contains(&key_of(e))).count();
        pm.set_selected(picked as i32);
        pm.set_sel_label(if picked > 0 {
            tr("pmSelected").replace("{n}", &picked.to_string()).into()
        } else {
            tr("pmSelectAll").into()
        });
        pm.set_count(entries.len() as i32);
        let (from, to) = rows_of(st.view, ROW_H, entries.len());
        let rows: Vec<PmTrack> = (from..to)
            .map(|k| {
                let e = &entries[k];
                let key = key_of(e);
                let cover = st.thumbs.get(&s(e, "cover")).cloned();
                PmTrack {
                    sel: st.selected.contains(&key),
                    key: key.into(),
                    title: s(e, "title").into(),
                    artist: s(e, "artist").into(),
                    album: s(e, "album").into(),
                    dur: fmt_dur(e).into(),
                    has_cover: cover.is_some(),
                    cover: cover.unwrap_or_default(),
                    hue: hue_for(&s(e, "title")),
                    drag: !s(e, "setVideoId").is_empty(),
                    at: k as i32,
                    y: k as f32 * ROW_H,
                }
            })
            .collect();
        TRACKS.with(|m| crate::rows::sync(m, rows));
        let mut want = side_want(st);
        want.extend(track_want(st, &a, &mosaic));
        want
    });
    let px = |logical: f32| (logical * w.window().scale_factor()).round() as u32;
    for (url, size) in want {
        fetch(url, px(size));
    }
}

fn rows_of(view: (f32, f32), row_h: f32, n: usize) -> (usize, usize) {
    let (top, h) = view;
    let from = ((top / row_h).floor().max(0.0) as usize).saturating_sub(OVER).min(n);
    let to = (((top + h.max(800.0)) / row_h).ceil() as usize + OVER).min(n);
    (from, to)
}

fn window_of(view: (f32, f32), n: usize) -> (usize, usize) {
    let (top, h) = view;
    let from = ((top / ROW_H).floor().max(0.0) as usize).saturating_sub(KEEP).min(n);
    let to = (((top + h.max(800.0)) / ROW_H).ceil() as usize + KEEP).min(n);
    (from, to)
}

// okładki listy z lewej: tylko wiersze przy widoku (wiersz 58 px), reszta schodzi z pamięci
fn side_want(st: &mut State) -> Vec<(String, f32)> {
    let Some(lists) = st.lists.as_ref() else {
        return Vec::new();
    };
    let (top, h) = st.side_view;
    let n = st.shown.len();
    let from = ((top / SIDE_H) as usize).saturating_sub(KEEP).min(n);
    let to = (((top + h.max(800.0)) / SIDE_H).ceil() as usize + KEEP).min(n);
    let urls: Vec<String> = st.shown[from..to].iter().map(|&i| lists[i].thumb.clone()).collect();
    urls.into_iter()
        .filter(|u| !u.is_empty() && st.asked.insert(u.clone()))
        .map(|u| (u, 42.0))
        .collect()
}

fn track_want(st: &mut State, a: &Summary, mosaic: &[String]) -> Vec<(String, f32)> {
    let entries = st.details.as_ref().map(|d| d.entries.as_slice()).unwrap_or_default();
    let (from, to) = window_of(st.view, entries.len());
    let mut keep: HashSet<String> = entries[from..to].iter().map(|e| s(e, "cover")).collect();
    keep.extend(mosaic.iter().cloned());
    keep.insert(a.cover.clone());
    if let Some(lists) = st.lists.as_ref() {
        keep.extend(st.shown.iter().map(|&i| lists[i].thumb.clone()));
    }
    st.thumbs.retain(|u, _| keep.contains(u));
    st.asked.retain(|u| keep.contains(u));
    let mut want: Vec<(String, f32)> = Vec::new();
    if !a.cover.is_empty() && st.asked.insert(a.cover.clone()) {
        want.push((a.cover.clone(), 168.0));
    }
    for u in mosaic {
        if st.asked.insert(u.clone()) {
            want.push((u.clone(), 84.0));
        }
    }
    for e in &entries[from..to] {
        let u = s(e, "cover");
        if !u.is_empty() && st.asked.insert(u.clone()) {
            want.push((u, 38.0));
        }
    }
    want
}

fn fetch(url: String, px: u32) {
    let gen = GEN.load(Ordering::Relaxed);
    zp::rt::spawn(async move {
        let Ok(bytes) = zp::cover_cache::get(crate::covers::cache_px(px), url.clone()).await else {
            return;
        };
        let fitted = zp::rt::heavy(move || crate::covers::fit(&bytes, px, px, 1.0)).await;
        let Ok(Some(buf)) = fitted else { return };
        let _ = slint::invoke_from_event_loop(move || {
            if GEN.load(Ordering::Relaxed) != gen {
                return;
            }
            let live = ST.with(|st| {
                let mut st = st.borrow_mut();
                let live = st.asked.contains(&url);
                if live {
                    st.thumbs.insert(url, Image::from_rgb8(buf));
                }
                live
            });
            if live {
                with_window(render);
            }
        });
    });
}

/// Otwiera menedżer (pasek boczny, Ustawienia → Biblioteka).
pub fn open() {
    with_window(show);
    load_lists(None);
}

/// Menedżer od razu na własnej playliście `id`, np. z jej strony.
pub fn manage(id: &str) {
    let id = plain(id).to_string();
    with_window(show);
    load_lists(Some(Box::new(move |w, lists| {
        if let Some(p) = lists.iter().find(|p| plain(&p.id) == id) {
            open_list(w, p.id.clone());
        }
    })));
}

fn show(w: &AppWindow) {
    GEN.fetch_add(1, Ordering::Relaxed);
    ST.with(|st| *st.borrow_mut() = State::default());
    let pm = w.global::<Pm>();
    pm.set_query(SharedString::new());
    pm.set_form_title(SharedString::new());
    pm.set_form_desc(SharedString::new());
    pm.set_open(true);
    render(w);
}

/// Po zapisie przeniesionej muzyki lista z lewej pokazuje nowe playlisty (TRANSFER_SAVED).
pub fn refresh() {
    let open = WINDOW.with(|w| w.borrow().upgrade()).is_some_and(|w| w.global::<Pm>().get_open());
    if open {
        load_lists(None);
    }
}

/// ZENITH_VIEW=playlists:<id>: menedżer od razu z tą playlistą, jako własną, do zrzutów bez konta.
pub fn open_at(id: &str) {
    if id.is_empty() {
        return open();
    }
    with_window(show);
    let id = id.to_string();
    ST.with(|st| {
        st.borrow_mut().lists = Some(vec![Summary {
            id: id.clone(),
            title: id.clone(),
            sub: String::new(),
            cover: String::new(),
            thumb: String::new(),
            count: None,
            kind: 1,
            editable: editable_id(&id),
        }])
    });
    with_window(|w| open_list(w, id));
}

fn close(w: &AppWindow) {
    GEN.fetch_add(1, Ordering::Relaxed);
    REQ.fetch_add(1, Ordering::Relaxed);
    crate::menu::close(w);
    w.global::<Pm>().set_open(false);
    // okładki i wpisy schodzą z pamięci razem z oknem
    ST.with(|st| *st.borrow_mut() = State::default());
    TRACKS.with(|m| m.set_vec(Vec::new()));
    LISTS.with(|m| m.set_vec(Vec::new()));
}

/// Odświeża listę playlist; `then` dostaje świeżą listę po jej wczytaniu.
fn load_lists(then: Option<Then>) {
    let gen = GEN.load(Ordering::Relaxed);
    let task = zp::rt::spawn(innertube::user_playlists_native());
    // spawn_local czeka w wątku okna, więc `then` nie musi przechodzić do zadania silnika
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        {
            if GEN.load(Ordering::Relaxed) != gen {
                return;
            }
            let owner = owner();
            let failed = got.is_err();
            let fresh = match got {
                Ok(v) => summaries(&v, owner.as_deref()),
                // nieudane odświeżenie zostawia listę, którą już widać
                Err(_) => ST.with(|st| st.borrow().lists.clone()).unwrap_or_default(),
            };
            let todo: Vec<String> = ST.with(|st| {
                let mut st = st.borrow_mut();
                let merged = preserve_owned(fresh, st.lists.as_deref(), &[]);
                let todo: Vec<String> = merged
                    .iter()
                    .filter(|p| p.kind == 2 && plain(&p.id).starts_with("PL") && !st.checked.contains(&p.id))
                    .map(|p| p.id.clone())
                    .collect();
                st.checked.extend(todo.iter().cloned());
                st.lists = Some(merged);
                st.lists_failed = failed;
                todo
            });
            with_window(|w| {
                render(w);
                if let Some(f) = then {
                    let lists = ST.with(|st| st.borrow().lists.clone().unwrap_or_default());
                    f(w, &lists);
                }
            });
            check_owners(todo);
        }
    });
}

/// Właściciel zapisanej listy się nie zmienia, więc każdą sprawdzamy raz; trzy naraz, żeby nie wpaść w limit zapytań.
fn check_owners(todo: Vec<String>) {
    if todo.is_empty() {
        return;
    }
    let gen = GEN.load(Ordering::Relaxed);
    let queue = Arc::new(Mutex::new(VecDeque::from(todo)));
    for _ in 0..3 {
        let queue = queue.clone();
        zp::rt::spawn(async move {
            loop {
                if GEN.load(Ordering::Relaxed) != gen {
                    return;
                }
                let Some(id) = queue.lock().ok().and_then(|mut q| q.pop_front()) else {
                    return;
                };
                let got = innertube::playlist_owned_native(id.clone()).await;
                let _ = slint::invoke_from_event_loop(move || {
                    if GEN.load(Ordering::Relaxed) != gen {
                        return;
                    }
                    match got {
                        Ok(true) => {
                            ST.with(|st| {
                                if let Some(l) = st.borrow_mut().lists.as_mut() {
                                    mark_owned(l, &id);
                                }
                            });
                            with_window(render);
                        }
                        Ok(false) => {}
                        Err(_) => {
                            ST.with(|st| st.borrow_mut().checked.remove(&id));
                        }
                    }
                });
            }
        });
    }
}

fn open_list(w: &AppWindow, id: String) {
    let req = REQ.fetch_add(1, Ordering::Relaxed) + 1;
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.active = Some(id.clone());
        st.selected.clear();
        st.confirm = false;
        st.details = None;
        st.state = 1;
        st.partial = true;
        st.privacy = "PRIVATE".into();
        st.view = (0.0, 0.0);
    });
    // formularz poprzedniej playlisty zapisałby jej nazwę i prywatność tej nowej
    let pm = w.global::<Pm>();
    pm.set_form_title(SharedString::new());
    pm.set_form_desc(SharedString::new());
    pm.set_top_rev(pm.get_top_rev() + 1);
    render(w);
    let on_page = move |page: Value| {
        let _ = slint::invoke_from_event_loop(move || {
            if REQ.load(Ordering::Relaxed) == req {
                with_window(|w| page_arrived(w, page));
            }
        });
    };
    zp::rt::spawn(async move {
        let got = innertube::playlist_details_native(id.clone(), on_page).await;
        let _ = slint::invoke_from_event_loop(move || {
            if REQ.load(Ordering::Relaxed) != req {
                return;
            }
            with_window(|w| details_arrived(w, &id, got));
        });
    });
}

/// Kolejna strona długiej listy; edycja czeka na komplet (`partial`).
fn page_arrived(w: &AppWindow, page: Value) {
    let page = Details::of(page);
    ST.with(|st| {
        let mut st = st.borrow_mut();
        match st.details.as_mut() {
            Some(d) => d.entries.extend(page.entries),
            None => st.details = Some(page),
        }
        st.state = 0;
    });
    render(w);
}

fn details_arrived(w: &AppWindow, id: &str, got: Result<Value, String>) {
    let Ok(d) = got else {
        // lista zostaje niepełna, więc eksport, duplikat ani scalanie nie zapiszą jej ucięcia
        ST.with(|st| st.borrow_mut().state = 2);
        return render(w);
    };
    let (title, desc) = ST.with(|st| {
        let mut st = st.borrow_mut();
        if d["owned"].as_bool() == Some(true) {
            if let Some(l) = st.lists.as_mut() {
                mark_owned(l, id);
            }
        }
        let summary = active_summary(&st).map(|a| a.title).unwrap_or_default();
        let details = Details::of(d);
        let title = if details.title.is_empty() { summary } else { details.title.clone() };
        let desc = details.description.clone();
        st.privacy = details.privacy.clone().unwrap_or_else(|| "PRIVATE".into());
        st.details = Some(details);
        st.partial = false;
        st.state = 0;
        (title, desc)
    });
    let pm = w.global::<Pm>();
    pm.set_form_title(title.into());
    pm.set_form_desc(desc.into());
    render(w);
}

fn session_expired(e: &str) -> bool {
    e.contains("session expired")
}

/// Jedna operacja naraz, błąd kończy się toastem, wygasła sesja zamyka okno.
fn run<T: Send + 'static>(
    fail: &'static str,
    fut: impl Future<Output = Result<T, String>> + Send + 'static,
    done: impl FnOnce(&AppWindow, T) + 'static,
) {
    if ST.with(|st| std::mem::replace(&mut st.borrow_mut().busy, true)) {
        return;
    }
    with_window(render);
    let task = zp::rt::spawn(fut);
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        {
            ST.with(|st| st.borrow_mut().busy = false);
            with_window(|w| match got {
                Err(e) if session_expired(&e) => {
                    toast::push(&tr("sessionExpired"), Tone::Error);
                    close(w);
                }
                Err(e) => {
                    zp::diag::warn(format!("[app] playlist manager: {e}"));
                    toast::push(&tr(fail), Tone::Error);
                    render(w);
                }
                // zamknięty w międzyczasie menedżer też musi dać toast i odświeżyć pasek
                Ok(v) => {
                    done(w, v);
                    render(w);
                }
            });
        }
    });
}

/// Lista z konta, edytowalna i założona przez to konto.
pub(crate) fn own_list(id: &str) -> bool {
    let owner = crate::account::owner_name();
    crate::sidebar::user_lists().iter().any(|p| {
        let pid = s(p, "id");
        plain(&pid) == plain(id) && editable_id(&pid) && classify(&pid, &s(p, "artist"), owner.as_deref()) == 1
    })
}

/// Lista sprzed usunięcia i klucze usuniętych, dla `put_back`.
pub(crate) type Before = (Vec<Slot>, HashSet<String>);

/// Każde id tyle razy, ile podano, od początku listy; zwraca videoId faktycznie usuniętych.
pub(crate) async fn remove_tracks(id: String, ids: Vec<String>) -> Result<(Vec<String>, Before), String> {
    let details = innertube::playlist_details_native(id.clone(), |_| {}).await?;
    let mut left: HashMap<String, usize> = HashMap::new();
    for v in &ids {
        *left.entry(v.clone()).or_default() += 1;
    }
    let all = details["entries"].as_array().map(Vec::as_slice).unwrap_or_default();
    let found: Vec<Value> = all
        .iter()
        .filter(|e| match left.get_mut(&s(e, "videoId")) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => false,
        })
        .cloned()
        .collect();
    let gone = remove_entries(id, found).await?;
    let before = (slots(all), gone.iter().map(key_of).collect());
    Ok((gone.iter().map(|e| s(e, "videoId")).collect(), before))
}

/// Nowa nazwa listy z konta, z menu paska bocznego.
pub(crate) async fn rename(id: String, name: String) -> Result<(), String> {
    if !editable_id(&id) {
        return Err("playlist not editable".into());
    }
    let name: String = name.chars().take(150).collect();
    edit(id, vec![json!({ "action": "ACTION_SET_PLAYLIST_NAME", "playlistName": name })]).await.map(|_| ())
}

/// Lista znika od razu, a YouTube usuwa ją po czasie na „Cofnij”, bo usuniętej nic już nie odda.
pub(crate) fn delete_later(id: String) {
    if !editable_id(&id) {
        return toast::push(&tr("pmActionFailed"), Tone::Error);
    }
    let back = |id: &str| {
        innertube::hide_playlist(id, false);
        changed(None);
    };
    innertube::hide_playlist(&id, true);
    changed(Some(&id));
    let kept = id.clone();
    toast::undoable(&tr("playlistDeleted"), move || back(&kept), move || {
        let body = json!({ "playlistId": plain(&id) });
        let task = zp::rt::spawn(innertube::action_native("playlist/delete".into(), body));
        let _ = slint::spawn_local(async move {
            if !matches!(task.await, Ok(Ok(_))) {
                back(&id);
                toast::push(&tr("pmActionFailed"), Tone::Error);
            }
        });
    });
}

/// Dołącza z linku zaproszenia; YouTube odmawia też komuś, kto już należy do listy.
pub(crate) async fn join(id: String, token: String) -> Result<Option<String>, String> {
    edit(id, vec![json!({ "action": "ACTION_JOIN_COLLABORATION", "joinCollaborationToken": token })]).await
}

async fn edit(id: String, actions: Vec<Value>) -> Result<Option<String>, String> {
    if actions.is_empty() {
        return Ok(None);
    }
    if !editable_id(&id) {
        return Err("playlist not editable".into());
    }
    let body = json!({ "playlistId": plain(&id), "actions": actions });
    innertube::action_native("browse/edit_playlist".into(), body).await
}

pub(crate) async fn add_tracks(id: String, ids: Vec<String>) -> Result<(), String> {
    add(id, ids, json!({ "action": "ACTION_ADD_VIDEO" })).await
}

/// „Cofnij” po usunięciu: druga kopia utworu bywa dalej na liście, a wtedy YouTube odrzuciłby zwykłe dodanie.
async fn return_tracks(id: String, ids: Vec<String>) -> Result<(), String> {
    add(id, ids, json!({ "action": "ACTION_ADD_VIDEO", "dedupeOption": "DEDUPE_OPTION_SKIP" })).await
}

// setki zmian w jednym zapytaniu YouTube potrafi odrzucić w całości
async fn add(id: String, ids: Vec<String>, action: Value) -> Result<(), String> {
    for batch in ids.chunks(100) {
        let one = |v: &String| {
            let mut a = action.clone();
            a["addedVideoId"] = json!(v);
            a
        };
        let actions = batch.iter().map(one).collect();
        edit(id.clone(), actions).await?;
    }
    Ok(())
}

fn new_body(title: &str, description: &str, privacy: &str) -> Result<Value, String> {
    let name: String = title.trim().chars().take(150).collect();
    if name.is_empty() {
        return Err("empty title".into());
    }
    let desc: String = description.chars().take(5000).collect();
    Ok(json!({ "title": name, "description": desc, "privacyStatus": privacy }))
}

/// Id bez utworów, żeby przenoszenie zapisało je przed dodawaniem.
pub(crate) async fn new_list(title: &str, description: &str, privacy: &str) -> Result<Option<String>, String> {
    innertube::action_native("playlist/create".into(), new_body(title, description, privacy)?).await
}

/// Jeden utwór, który już jest na liście docelowej, sprawia, że YouTube odrzuca całą paczkę.
pub(crate) async fn add_missing(id: String, ids: Vec<String>) -> Result<usize, String> {
    let have: HashSet<String> = innertube::playlist_details_native(id.clone(), |_| {}).await?["entries"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|e| s(e, "videoId"))
        .collect();
    let mut seen = HashSet::new();
    let missing: Vec<String> = ids.into_iter().filter(|v| !have.contains(v) && seen.insert(v.clone())).collect();
    let n = missing.len();
    add_tracks(id, missing).await?;
    Ok(n)
}

async fn create(title: String, description: String, ids: Vec<String>) -> Result<Option<String>, String> {
    let id = new_list(&title, &description, "PRIVATE").await?;
    if let Some(id) = &id {
        let mut seen = HashSet::new();
        let unique: Vec<String> = ids.into_iter().filter(|v| seen.insert(v.clone())).collect();
        if let Err(e) = add_tracks(id.clone(), unique).await {
            // komunikat mówi o błędzie, a niepełna lista wyglądałaby na gotową
            let _ = innertube::action_native("playlist/delete".into(), json!({ "playlistId": plain(id) })).await;
            return Err(e);
        }
    }
    Ok(id)
}

pub(crate) fn changed(deleted: Option<&str>) {
    crate::sidebar::load_user();
    crate::library::account_changed();
    if let Some(id) = deleted {
        with_window(|w| {
            if crate::shell::at().contains(plain(id)) {
                w.global::<Nav>().invoke_go("library".into());
            }
        });
    }
}

fn entries() -> Vec<Value> {
    ST.with(|st| st.borrow().details.as_ref().map(|d| d.entries.clone()).unwrap_or_default())
}

fn save(w: &AppWindow) {
    let (title, desc) = form(w);
    let change = ST.with(|st| {
        let st = st.borrow();
        let (a, d) = (active_summary(&st)?, st.details.as_ref()?);
        if st.partial {
            return None;
        }
        let name = if d.title.is_empty() { a.title.clone() } else { d.title.clone() };
        let mut actions = Vec::new();
        if title.trim() != name {
            let name: String = title.trim().chars().take(150).collect();
            actions.push(json!({ "action": "ACTION_SET_PLAYLIST_NAME", "playlistName": name }));
        }
        if desc != d.description {
            let desc: String = desc.chars().take(5000).collect();
            actions.push(json!({ "action": "ACTION_SET_PLAYLIST_DESCRIPTION", "playlistDescription": desc }));
        }
        if d.privacy.as_ref().is_some_and(|p| *p != st.privacy) {
            actions.push(json!({ "action": "ACTION_SET_PLAYLIST_PRIVACY", "playlistPrivacy": st.privacy }));
        }
        Some((a.id, actions))
    });
    let Some((id, actions)) = change else { return };
    if actions.is_empty() || title.trim().is_empty() {
        return;
    }
    run("pmSaveFailed", edit(id.clone(), actions), move |w, _| {
        let name = title.trim().to_string();
        let here = is_active(&id);
        ST.with(|st| {
            let mut st = st.borrow_mut();
            let privacy = st.privacy.clone();
            if let Some(d) = st.details.as_mut().filter(|_| here) {
                d.title = name.clone();
                d.description = desc;
                if d.privacy.is_some() {
                    d.privacy = Some(privacy);
                }
            }
            if let Some(l) = st.lists.as_mut() {
                for p in l.iter_mut().filter(|p| p.id == id) {
                    p.title = name.clone();
                }
            }
        });
        if here {
            w.global::<Pm>().set_form_title(name.into());
        }
        toast::push_for(&tr("pmSaved"), Tone::Success, 1800);
        changed(None);
    });
}

fn set_cover(remove: bool) {
    let Some(id) = ST.with(|st| active_summary(&st.borrow()).map(|a| a.id)) else {
        return;
    };
    let fut = async move {
        let file = if remove {
            None
        } else {
            let picked = zp::rt::spawn_blocking(|| {
                zp::pick_file_blocking("JPEG, PNG, WebP", &["jpg", "jpeg", "png", "webp"])
            })
            .await
            .map_err(|e| e.to_string())?;
            match picked {
                Some(p) => Some(p),
                None => return Ok(None),
            }
        };
        innertube::cover::playlist_cover_native(plain(&id).to_string(), file)
            .await
            .map(|c| Some((id, c)))
    };
    run("pmCoverFailed", fut, |_, got| {
        let Some((id, cover)) = got else { return };
        ST.with(|st| {
            if let Some(l) = st.borrow_mut().lists.as_mut() {
                for p in l.iter_mut().filter(|p| p.id == id) {
                    p.cover = cover.clone();
                    p.thumb = cover.clone();
                }
            }
        });
        toast::push_for(&tr("pmSaved"), Tone::Success, 1800);
        changed(None);
    });
}

fn invite() {
    let got = ST.with(|st| {
        let st = st.borrow();
        let a = active_summary(&st)?;
        let d = st.details.as_ref()?;
        (!st.partial).then(|| (a.id, d.privacy.as_deref() == Some("PRIVATE")))
    });
    let Some((id, private)) = got else { return };
    let from = id.clone();
    let fut = async move {
        // prywatnej listy zaproszony nie zobaczy, więc najpierw staje się niepubliczna
        if private {
            let unlist = json!({ "action": "ACTION_SET_PLAYLIST_PRIVACY", "playlistPrivacy": "UNLISTED" });
            edit(id.clone(), vec![unlist]).await?;
        }
        let link = json!({ "action": "ACTION_CREATE_COLLABORATION_INVITE_LINK" });
        let url = edit(id, vec![link]).await?.unwrap_or_default();
        if !url.starts_with("https://") {
            return Err("no invite link".into());
        }
        Ok(url)
    };
    run("pmInviteFailed", fut, move |_, url| {
        if private && is_active(&from) {
            ST.with(|st| {
                let mut st = st.borrow_mut();
                if let Some(d) = st.details.as_mut() {
                    d.privacy = Some("UNLISTED".into());
                }
                st.privacy = "UNLISTED".into();
            });
        }
        let ok = arboard::Clipboard::new()
            .and_then(|mut c| c.set_text(url))
            .is_ok();
        let (key, tone) = if ok {
            ("pmInviteCopied", Tone::Success)
        } else {
            ("linkCopyFailed", Tone::Error)
        };
        toast::push_for(&tr(key), tone, 5000);
    });
}

fn stop_invites() {
    let Some(id) = ST.with(|st| active_summary(&st.borrow()).map(|a| a.id)) else {
        return;
    };
    let close = json!({ "action": "ACTION_SET_CLOSED_TO_CONTRIBUTIONS", "closedToContributions": true });
    run("pmInviteStopFailed", edit(id, vec![close]), |_, _| {
        toast::push(&tr("pmInviteStopped"), Tone::Success);
    });
}

fn create_new() {
    let name = tr("pmNewDefaultName");
    let fut = create(name.clone(), String::new(), Vec::new());
    run("pmActionFailed", fut, move |w, id| {
        let Some(raw) = id else {
            toast::push(&tr("pmActionFailed"), Tone::Error);
            return;
        };
        let id = if raw.starts_with("VL") { raw } else { format!("VL{raw}") };
        toast::push_for(&tr("pmCreated").replace("{name}", &name), Tone::Success, 1800);
        changed(None);
        if !w.global::<Pm>().get_open() {
            return;
        }
        ST.with(|st| st.borrow_mut().busy = true);
        render(w);
        find_new(id, name, 0);
    });
}

/// YouTube pokazuje nową listę z opóźnieniem: do 4 prób co 0,8 s, potem wpis zastępczy, żeby dało się ją edytować.
fn find_new(id: String, name: String, attempt: u32) {
    let gen = GEN.load(Ordering::Relaxed);
    load_lists(Some(Box::new(move |w, lists| {
        if GEN.load(Ordering::Relaxed) != gen {
            return;
        }
        let found = lists.iter().any(|p| same(&p.id, &id));
        if !found && attempt < 3 {
            slint::Timer::single_shot(std::time::Duration::from_millis(800), move || {
                find_new(id, name, attempt + 1)
            });
            return;
        }
        ST.with(|st| {
            let mut st = st.borrow_mut();
            st.busy = false;
            let l = st.lists.get_or_insert_with(Vec::new);
            if found {
                mark_owned(l, &id);
            } else {
                l.insert(
                    0,
                    Summary {
                        id: id.clone(),
                        title: name,
                        sub: String::new(),
                        cover: String::new(),
                        thumb: String::new(),
                        count: Some(0),
                        kind: 1,
                        editable: true,
                    },
                );
            }
        });
        open_list(w, id);
    })));
}

fn duplicate() {
    let Some((title, desc, ids)) = ST.with(|st| {
        let st = st.borrow();
        let a = active_summary(&st)?;
        let d = st.details.as_ref()?;
        (!st.partial).then(|| (a.title, d.description.clone(), d.entries.iter().map(|e| s(e, "videoId")).collect()))
    }) else {
        return;
    };
    let name = tr("pmCopyOf").replace("{name}", &title);
    run("pmActionFailed", create(name.clone(), desc, ids), move |_, _| {
        toast::push(&tr("pmDuplicated").replace("{name}", &name), Tone::Success);
        load_lists(None);
        changed(None);
    });
}

fn merge_with(other: Summary) {
    let Some((title, ids)) = ST.with(|st| {
        let st = st.borrow();
        let a = active_summary(&st)?;
        let d = st.details.as_ref()?;
        (!st.partial).then(|| (a.title, d.entries.iter().map(|e| s(e, "videoId")).collect::<Vec<_>>()))
    }) else {
        return;
    };
    let name: String = tr("pmMergedName")
        .replace("{a}", &title)
        .replace("{b}", &other.title)
        .chars()
        .take(150)
        .collect();
    let label = name.clone();
    let fut = async move {
        let theirs = innertube::playlist_details_native(other.id, |_| {}).await?;
        let mut all = ids;
        all.extend(theirs["entries"].as_array().map(Vec::as_slice).unwrap_or_default().iter().map(|e| s(e, "videoId")));
        create(name, String::new(), all).await
    };
    run("pmActionFailed", fut, move |_, _| {
        toast::push(&tr("pmMerged").replace("{name}", &label), Tone::Success);
        load_lists(None);
        changed(None);
    });
}

fn delete() {
    let Some(id) = ST.with(|st| active_summary(&st.borrow()).map(|a| a.id)) else {
        return;
    };
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.confirm = false;
        st.active = None;
        st.details = None;
        if let Some(l) = st.lists.as_mut() {
            l.retain(|p| p.id != id);
        }
    });
    with_window(render);
    delete_later(id);
}

// zwraca tylko faktycznie usunięte: wpis bez setVideoId YouTube pomija, a komunikat liczyłby i jego
async fn remove_entries(id: String, chosen: Vec<Value>) -> Result<Vec<Value>, String> {
    let with_slot: Vec<Value> = chosen.into_iter().filter(|e| !s(e, "setVideoId").is_empty()).collect();
    let mut removed = Vec::new();
    for batch in with_slot.chunks(100) {
        let actions = batch
            .iter()
            .map(|e| json!({ "action": "ACTION_REMOVE_VIDEO", "setVideoId": s(e, "setVideoId"),
                "removedVideoId": s(e, "videoId") }))
            .collect();
        match edit(id.clone(), actions).await {
            Ok(_) => removed.extend(batch.iter().cloned()),
            // wcześniejsze paczki już zniknęły z konta, więc lista na ekranie musi się o tym dowiedzieć
            Err(e) if removed.is_empty() => return Err(e),
            Err(_) => break,
        }
    }
    Ok(removed)
}

fn selected_entries(st: &State) -> Vec<Value> {
    st.details
        .as_ref()
        .map(|d| d.entries.iter().filter(|e| st.selected.contains(&key_of(e))).cloned().collect())
        .unwrap_or_default()
}

/// Wszystkie kopie poza pierwszą: ten sam film albo ta sama piosenka tej samej długości (audio i teledysk).
fn duplicates(entries: &[Value]) -> HashSet<String> {
    let (mut ids, mut songs, mut out) = (HashSet::new(), HashMap::<_, Vec<f64>>::new(), HashSet::new());
    for e in entries {
        let dur = e["durationSec"].as_f64().unwrap_or(0.0);
        let song = (zp::artist_key(&s(e, "artist")), zp::title_key(&s(e, "title")));
        // tytuł z samych znaków albo nawiasów daje pusty klucz, a brak długości nie odróżnia remiksu od oryginału
        let known = !song.1.is_empty() && dur > 0.0;
        let before = songs.entry(song).or_default();
        let again = !ids.insert(s(e, "videoId")) || known && before.iter().any(|d| (d - dur).abs() <= 2.0);
        if again {
            out.insert(key_of(e));
        } else if known {
            before.push(dur);
        }
    }
    out
}

/// Zaznacza duplikaty, więc usuwa je ten sam przycisk co każde inne zaznaczenie.
fn find_duplicates(w: &AppWindow) {
    let found = duplicates(&entries());
    let text = match found.len() {
        0 => tr("pmNoDuplicates"),
        n => tr("pmDuplicates").replace("{n}", &n.to_string()),
    };
    ST.with(|st| st.borrow_mut().selected = found);
    render(w);
    toast::push(&text, Tone::Info);
}

/// Miejsce wpisu na liście i jego film: (setVideoId, videoId).
pub(crate) type Slot = (String, String);

fn slots(entries: &[Value]) -> Vec<Slot> {
    entries.iter().map(|e| (s(e, "setVideoId"), s(e, "videoId"))).collect()
}

/// Przesunięcia, które stawiają dopisane na końcu utwory na dawnych miejscach; `gone` to usunięte setVideoId.
fn back_moves(before: &[Slot], gone: &HashSet<String>, now: &[Slot]) -> Vec<Value> {
    let old: HashSet<&String> = before.iter().map(|b| &b.0).filter(|x| !gone.contains(*x)).collect();
    let mut fresh: HashMap<&String, Vec<&String>> = HashMap::new();
    for (slot, video) in now.iter().filter(|n| !old.contains(&n.0)) {
        fresh.entry(video).or_default().push(slot);
    }
    let (mut moves, mut next): (Vec<Value>, Option<&String>) = (Vec::new(), None);
    for (slot, video) in before.iter().rev() {
        let mut at = slot;
        if gone.contains(slot) {
            let Some(new) = fresh.get_mut(video).and_then(Vec::pop) else { continue };
            at = new;
            if let Some(n) = next {
                moves.push(json!({ "action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": at, "movedSetVideoIdSuccessor": n }));
            }
        }
        next = Some(at);
    }
    moves
}

/// „Cofnij” po usunięciu: utwory wracają na koniec listy, a potem na swoje miejsca.
pub(crate) async fn put_back(id: String, before: Vec<Slot>, gone: HashSet<String>) -> Result<(), String> {
    let videos = before.iter().filter(|b| gone.contains(&b.0)).map(|b| b.1.clone()).collect();
    return_tracks(id.clone(), videos).await?;
    let now = innertube::playlist_details_native(id.clone(), |_| {}).await?;
    let now = slots(now["entries"].as_array().map(Vec::as_slice).unwrap_or_default());
    for part in back_moves(&before, &gone, &now).chunks(100) {
        edit(id.clone(), part.to_vec()).await?;
    }
    Ok(())
}

fn undo_remove(id: String, before: Vec<Slot>, gone: HashSet<String>) {
    let task = zp::rt::spawn(put_back(id.clone(), before, gone));
    let _ = slint::spawn_local(async move {
        if let Err(e) = task.await.map_err(|e| e.to_string()).and_then(|r| r) {
            zp::diag::warn(format!("[app] playlist undo: {e}"));
            toast::push(&tr("addToPlaylistFailed"), Tone::Error);
        }
        if is_active(&id) {
            with_window(|w| open_list(w, id));
        }
        changed(None);
    });
}

fn remove_selected() {
    let Some((id, chosen, before)) = ST.with(|st| {
        let st = st.borrow();
        let a = active_summary(&st)?;
        let chosen = selected_entries(&st);
        let before = slots(&st.details.as_ref()?.entries);
        (!st.partial && !chosen.is_empty()).then_some((a.id, chosen, before))
    }) else {
        return;
    };
    let from = id.clone();
    let fut = async move {
        let removed = remove_entries(id, chosen).await?;
        if removed.is_empty() {
            return Err("nothing removable".into());
        }
        Ok(removed)
    };
    run("pmActionFailed", fut, move |_, removed| {
        let gone: HashSet<String> = removed.iter().map(key_of).collect();
        ST.with(|st| {
            if !is_active(&from) {
                return;
            }
            let mut st = st.borrow_mut();
            if let Some(d) = st.details.as_mut() {
                d.entries.retain(|e| !gone.contains(&key_of(e)));
            }
            st.selected.clear();
        });
        let label = crate::queue::tracks_label(gone.len());
        let undo = move |_: &AppWindow| undo_remove(from.clone(), before.clone(), gone.clone());
        toast::push_action(&tr("pmRemoved").replace("{count}", &label), Tone::Success, 6000, &tr("undo"), undo);
        changed(None);
    });
}

fn add_selected_to(target: Summary) {
    let ids: Vec<String> = ST.with(|st| {
        let st = st.borrow();
        let chosen = selected_entries(&st);
        if st.partial && chosen.is_empty() {
            return Vec::new();
        }
        let from = if chosen.is_empty() { entries() } else { chosen };
        from.iter().map(|e| s(e, "videoId")).collect()
    });
    if ids.is_empty() {
        return;
    }
    let id = target.id.clone();
    run("pmActionFailed", add_missing(id, ids), move |_, added| {
        if added == 0 {
            toast::push(&tr("alreadyInPlaylist").replace("{name}", &target.title), Tone::Info);
            return;
        }
        let text = tr("pmAdded")
            .replace("{count}", &crate::queue::tracks_label(added))
            .replace("{name}", &target.title);
        toast::push(&text, Tone::Success);
        changed(None);
    });
}

/// ACTION_MOVE_VIDEO_BEFORE z następcą na nowym miejscu; na koniec listy bez następcy.
fn move_action(entries: &[Value], from: usize, to: usize) -> Option<Value> {
    if from == to || from >= entries.len() || to >= entries.len() {
        return None;
    }
    let moved = s(&entries[from], "setVideoId");
    if moved.is_empty() {
        return None;
    }
    let rest: Vec<&Value> = entries.iter().enumerate().filter(|(i, _)| *i != from).map(|(_, e)| e).collect();
    let mut action = json!({ "action": "ACTION_MOVE_VIDEO_BEFORE", "setVideoId": moved });
    if let Some(next) = rest.get(to).map(|e| s(e, "setVideoId")).filter(|n| !n.is_empty()) {
        action["movedSetVideoIdSuccessor"] = json!(next);
    }
    Some(action)
}

/// Indeksy dla `move_action`, gdy utwór ma stanąć przed innym, a bez niego na końcu.
fn move_spot(entries: &[Value], video: &Spot, before: Option<&Spot>) -> Option<(usize, usize)> {
    let at = |(v, n): &Spot| (0..entries.len()).filter(|&i| entries[i]["videoId"] == **v).nth(*n);
    let from = at(video)?;
    let to = match before {
        Some(b) => at(b)?,
        None => entries.len(),
    };
    Some((from, to - usize::from(to > from)))
}

/// Przesunięcie na stronie playlisty: ona nie zna setVideoId, więc lista z menedżera jest pobierana od nowa.
pub(crate) async fn move_on(id: String, video: Spot, before: Option<Spot>) -> Result<(), String> {
    let all = innertube::playlist_details_native(id.clone(), |_| {}).await?;
    let all = all["entries"].as_array().map(Vec::as_slice).unwrap_or_default();
    let (from, to) = move_spot(all, &video, before.as_ref()).ok_or("song not in the playlist")?;
    edit(id, move_action(all, from, to).into_iter().collect()).await.map(drop)
}

fn move_track(w: &AppWindow, from: usize, to: usize) {
    let job = ST.with(|st| {
        let mut st = st.borrow_mut();
        let a = active_summary(&st)?;
        if !a.editable || st.partial {
            return None;
        }
        let d = st.details.as_mut()?;
        if from >= d.entries.len() || to >= d.entries.len() {
            return None;
        }
        let before = d.entries.clone();
        let e = d.entries.remove(from);
        d.entries.insert(to, e);
        Some((a.id, before))
    });
    let Some((id, before)) = job else { return };
    render(w);
    let gen = GEN.load(Ordering::Relaxed);
    MOVES.with(|m| m.borrow_mut().1.push_back((id, before, from, to, gen)));
    next_move();
}

fn next_move() {
    let job = MOVES.with(|m| {
        let mut m = m.borrow_mut();
        if m.0 {
            return None;
        }
        let job = m.1.pop_front()?;
        m.0 = true;
        Some(job)
    });
    let Some((id, before, from, to, gen)) = job else { return };
    zp::rt::spawn(async move {
        let res = match move_action(&before, from, to) {
            Some(a) => edit(id.clone(), vec![a]).await.map(drop),
            None => Ok(()),
        };
        let _ = slint::invoke_from_event_loop(move || {
            MOVES.with(|m| m.borrow_mut().0 = false);
            if res.is_err() {
                toast::push(&tr("pmMoveFailed"), Tone::Error);
                MOVES.with(|m| m.borrow_mut().1.clear());
                if GEN.load(Ordering::Relaxed) == gen && is_active(&id) {
                    with_window(|w| open_list(w, id));
                }
                return;
            }
            next_move();
        });
    });
}

fn export(ext: &'static str) {
    let Some((title, list)) = ST.with(|st| {
        let st = st.borrow();
        let a = active_summary(&st)?;
        let d = st.details.as_ref()?;
        (!st.partial && !d.entries.is_empty()).then(|| (a.title, d.entries.clone()))
    }) else {
        return;
    };
    save_as(ext, title, list);
}

/// Sekcja „Eksport” menu listy.
pub(crate) fn export_items() -> impl Iterator<Item = MenuItem> {
    [("csv", "pmExportCsv"), ("json", "pmExportJson"), ("m3u", "pmExportM3u")].into_iter().map(|(key, label)| MenuItem {
        section: zp::i18n::upper(&tr("pmExport")).into(),
        ..item(key, tr(label), false, String::new(), false)
    })
}

/// Utwory listy (`id` albo `videoId`) do pliku wskazanego w oknie systemu, poza wątkiem okna.
pub(crate) fn save_as(ext: &str, title: String, mut list: Vec<Value>) {
    for t in list.iter_mut().filter(|t| t["videoId"].is_null()) {
        t["videoId"] = t["id"].clone();
    }
    let ext = ext.to_string();
    let task = zp::rt::spawn_blocking(move || zp::playlist_file(&ext, &title, &list));
    let _ = slint::spawn_local(async move {
        match task.await.map_err(|e| e.to_string()).and_then(|r| r) {
            Ok(Some(path)) => {
                toast::push_for(&tr("pmExportSaved").replace("{path}", &path), Tone::Success, 6000);
            }
            Ok(None) => {}
            Err(e) => toast::push(&toast::error_text(&e), Tone::Error),
        }
    });
}

fn export_spotify() {
    let Some((title, desc, list)) = ST.with(|st| {
        let st = st.borrow();
        let a = active_summary(&st)?;
        let d = st.details.as_ref()?;
        (!st.partial && !d.entries.is_empty()).then(|| (a.title, d.description.clone(), d.entries.clone()))
    }) else {
        return;
    };
    crate::transfer::open_export(title, desc, &list);
}

fn play(i: usize) {
    let list = entries();
    let Some(a) = ST.with(|st| active_summary(&st.borrow())) else { return };
    let tracks: Vec<Value> = list.iter().map(as_track).collect();
    if let Some(t) = tracks.get(i) {
        crate::play::tracks_of(t, &tracks, Some(&a.title), Some(&a.id), i);
    }
}

fn item(key: &str, label: String, mark: bool, hint: String, danger: bool) -> MenuItem {
    MenuItem {
        key: key.into(),
        section: SharedString::new(),
        label: label.into(),
        hint: hint.into(),
        mark,
        danger,
    }
}

fn others(editable_only: bool) -> Vec<Summary> {
    ST.with(|st| {
        let st = st.borrow();
        let active = st.active.clone().unwrap_or_default();
        st.lists
            .as_ref()
            .map(|l| {
                l.iter()
                    .filter(|p| p.id != active && (!editable_only || p.editable))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    })
}

fn menu(w: &AppWindow, which: &str, anchor: [f32; 4]) {
    let busy = ST.with(|st| st.borrow().busy);
    let (items, id): (Vec<MenuItem>, &'static str) = match which {
        "sort" => {
            let cur = ST.with(|st| st.borrow().sort);
            let items = (0..3)
                .map(|k| item(&k.to_string(), sort_name(k), k == cur, String::new(), false))
                .collect();
            (items, "pm-sort")
        }
        "privacy" => {
            let cur = ST.with(|st| st.borrow().privacy.clone());
            let items = PRIVACY
                .iter()
                .map(|p| item(p, privacy_name(p), *p == cur, String::new(), false))
                .collect();
            (items, "pm-privacy")
        }
        "cover" => (
            vec![
                item("pick", tr("pmCoverPick"), false, String::new(), false),
                item("remove", tr("pmCoverRemove"), false, String::new(), false),
            ],
            "pm-cover",
        ),
        "invite" => {
            let private = ST.with(|st| {
                st.borrow().details.as_ref().is_some_and(|d| d.privacy.as_deref() == Some("PRIVATE"))
            });
            let hint = if private { tr("pmInviteUnlists") } else { String::new() };
            (
                vec![
                    item("link", tr("pmInviteCopy"), false, hint, false),
                    item("stop", tr("pmInviteStop"), false, String::new(), false),
                ],
                "pm-invite",
            )
        }
        "merge" | "add" => {
            let list = others(which == "add");
            let mut items: Vec<MenuItem> = list
                .iter()
                .map(|p| item(&p.id, p.title.clone(), false, String::new(), false))
                .collect();
            if items.is_empty() {
                items.push(item("", tr("ctxNoPlaylists"), false, String::new(), false));
            }
            (items, if which == "add" { "pm-add" } else { "pm-merge" })
        }
        "export" => (
            vec![
                item("csv", tr("pmExportCsv"), false, String::new(), false),
                item("json", tr("pmExportJson"), false, String::new(), false),
                item("m3u", tr("pmExportM3u"), false, String::new(), false),
                item("spotify", tr("pmSpotify"), false, String::new(), false),
            ],
            "pm-export",
        ),
        _ => return,
    };
    let which = which.to_string();
    crate::menu::open(w, id, anchor, items, move |w, key| {
        crate::menu::close(w);
        if key.is_empty() {
            return;
        }
        let blocked = busy || ST.with(|st| st.borrow().busy);
        match which.as_str() {
            "sort" => {
                ST.with(|st| st.borrow_mut().sort = key.parse().unwrap_or(0));
                render(w);
            }
            "privacy" => {
                ST.with(|st| st.borrow_mut().privacy = key.to_string());
                render(w);
            }
            _ if blocked => {}
            "cover" => set_cover(key == "remove"),
            "invite" if key == "link" => invite(),
            "invite" => stop_invites(),
            "merge" | "add" => {
                if let Some(p) = others(which == "add").into_iter().find(|p| p.id == key) {
                    if which == "add" {
                        add_selected_to(p);
                    } else {
                        merge_with(p);
                    }
                }
            }
            "export" if key == "spotify" => export_spotify(),
            "export" => export(match key {
                "csv" => "csv",
                "json" => "json",
                _ => "m3u",
            }),
            _ => {}
        }
    });
}

fn toggle(w: &AppWindow, i: usize) {
    let Some(key) = entries().get(i).map(key_of) else {
        return;
    };
    ST.with(|st| {
        let mut st = st.borrow_mut();
        if !st.selected.remove(&key) {
            st.selected.insert(key);
        }
    });
    render(w);
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let pm = w.global::<Pm>();
    TRACKS.with(|m| pm.set_tracks(ModelRc::from(m.clone())));
    LISTS.with(|m| pm.set_lists(ModelRc::from(m.clone())));
    let weak = w.as_weak();
    let on = move |f: fn(&AppWindow)| {
        let weak = weak.clone();
        move || {
            if let Some(w) = weak.upgrade() {
                f(&w);
            }
        }
    };
    pm.on_close(on(close));
    pm.on_dismiss(on(|w| {
        if w.global::<Pm>().get_confirm() {
            ST.with(|st| st.borrow_mut().confirm = false);
            render(w);
        } else if !dirty(w) {
            close(w);
        }
    }));
    pm.on_searched(on(render));
    pm.on_edited(on(render));
    pm.on_back(on(|w| {
        ST.with(|st| st.borrow_mut().active = None);
        render(w);
    }));
    pm.on_create(on(|_| create_new()));
    pm.on_import(on(|w| {
        close(w);
        crate::transfer::open_move(None);
    }));
    pm.on_play_all(on(|_| play(0)));
    pm.on_duplicate(on(|_| duplicate()));
    pm.on_delete(on(|w| {
        ST.with(|st| st.borrow_mut().confirm = true);
        let name = ST.with(|st| active_summary(&st.borrow()).map(|a| a.title).unwrap_or_default());
        w.global::<Pm>().set_confirm_text(tr("deletePlaylistConfirm").replace("{name}", &name).into());
        render(w);
    }));
    pm.on_confirm_yes(on(|_| delete()));
    pm.on_confirm_no(on(|w| {
        ST.with(|st| st.borrow_mut().confirm = false);
        render(w);
    }));
    pm.on_save(on(save));
    pm.on_remove_selected(on(|_| remove_selected()));
    pm.on_find_duplicates(on(find_duplicates));
    pm.on_clear_selection(on(|w| {
        ST.with(|st| st.borrow_mut().selected.clear());
        render(w);
    }));
    let weak = w.as_weak();
    pm.on_kind_pick(move |k| {
        ST.with(|st| st.borrow_mut().kind = k as u8);
        if let Some(w) = weak.upgrade() {
            render(&w);
        }
    });
    let weak = w.as_weak();
    pm.on_open_list(move |i| {
        let id = ST.with(|st| {
            let st = st.borrow();
            let &at = st.shown.get(i as usize)?;
            Some(st.lists.as_ref()?.get(at)?.id.clone())
        });
        if let (Some(w), Some(id)) = (weak.upgrade(), id) {
            open_list(&w, id);
        }
    });
    let weak = w.as_weak();
    pm.on_retry(move || {
        // ten sam przycisk stoi przy liście playlist i przy otwartej playliście
        let (lists, id) = ST.with(|st| {
            let st = st.borrow();
            (st.lists_failed, st.active.clone().filter(|_| st.state == 2))
        });
        if lists {
            load_lists(None);
        }
        if let (Some(w), Some(id)) = (weak.upgrade(), id) {
            open_list(&w, id);
        }
    });
    let weak = w.as_weak();
    pm.on_menu(move |which, x, y, wd, h| {
        if let Some(w) = weak.upgrade() {
            menu(&w, &which, [x, y, wd, h]);
        }
    });
    let weak = w.as_weak();
    pm.on_select_all(move |all| {
        ST.with(|st| {
            let mut st = st.borrow_mut();
            st.selected = if all {
                st.details.as_ref().map(|d| d.entries.iter().map(key_of).collect()).unwrap_or_default()
            } else {
                HashSet::new()
            };
        });
        if let Some(w) = weak.upgrade() {
            render(&w);
        }
    });
    let weak = w.as_weak();
    pm.on_toggle(move |i| {
        if let Some(w) = weak.upgrade() {
            toggle(&w, i as usize);
        }
    });
    pm.on_play(|i| play(i as usize));
    let weak = w.as_weak();
    pm.on_move(move |from, to| {
        if let Some(w) = weak.upgrade() {
            move_track(&w, from as usize, to as usize);
        }
    });
    let weak = w.as_weak();
    pm.on_scrolled(move |top, h| {
        let moved = ST.with(|st| {
            let mut st = st.borrow_mut();
            let was = rows_of(st.view, ROW_H, usize::MAX);
            st.view = (top, h);
            rows_of(st.view, ROW_H, usize::MAX) != was
        });
        if moved {
            if let Some(w) = weak.upgrade() {
                render(&w);
            }
        }
    });
    let weak = w.as_weak();
    pm.on_side_scrolled(move |top, h| {
        let moved = ST.with(|st| {
            let mut st = st.borrow_mut();
            let was = rows_of(st.side_view, SIDE_H, usize::MAX);
            st.side_view = (top, h);
            rows_of(st.side_view, SIDE_H, usize::MAX) != was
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
    fn a_new_list_keeps_its_privacy_and_the_length_limits() {
        let b = new_body(&format!("  {}", "ą".repeat(200)), &"x".repeat(6000), "UNLISTED").unwrap();
        assert_eq!(b["title"].as_str().unwrap().chars().count(), 150);
        assert_eq!(b["description"].as_str().unwrap().len(), 5000);
        assert_eq!(b["privacyStatus"], "UNLISTED");
        assert!(new_body("  ", "", "PRIVATE").is_err());
    }

    #[test]
    fn counts_come_from_the_subtitle_in_any_language() {
        assert_eq!(track_count("Playlist • Me • 1,234 songs"), Some(1234));
        assert_eq!(track_count("Playlista • Ja • 12 utworów • 40 min"), Some(12));
        assert_eq!(track_count("Ja • 1 234 utwory"), Some(1234));
        assert_eq!(track_count("Album • 2024"), None);
        assert_eq!(track_count("Podcast • 5 odcinków"), Some(5));
    }

    #[test]
    fn playlists_are_classified_like_the_web_window() {
        assert_eq!(classify("VLLM", "", None), 0);
        assert_eq!(classify("RDCLAK5uy", "", None), 3);
        assert_eq!(classify("VLPL1", "YouTube Music", Some("Ana")), 3);
        assert_eq!(classify("VLPL1", "Playlist • Ana Nowak", Some("ana nowak")), 1);
        assert_eq!(classify("VLPL1", "Playlist • Bob", Some("Ana")), 2);
        assert!(!editable_id("VLLM") && !editable_id("RDAMVM") && !editable_id("mix:1") && editable_id("VLPL1"));
    }

    #[test]
    fn duplicates_are_copies_after_the_first() {
        let e = |slot: &str, id: &str, title: &str, dur: f64| {
            json!({ "videoId": id, "setVideoId": slot, "title": title, "artist": "Air", "durationSec": dur })
        };
        let list = [
            e("1", "a", "Moon", 200.0),
            e("2", "b", "Moon (Official Video)", 201.0),
            e("3", "c", "Moon (Remix)", 340.0),
            e("4", "a", "Moon", 200.0),
            e("5", "d", "???", 200.0),
            e("6", "e", "!!!", 200.0),
        ];
        assert_eq!(duplicates(&list), HashSet::from([key_of(&list[1]), key_of(&list[3])]));
    }

    #[test]
    fn removed_tracks_go_back_to_their_places() {
        let slot = |s: &str, v: &str| (s.to_string(), v.to_string());
        let before = [slot("1", "a"), slot("2", "b"), slot("3", "a"), slot("4", "c"), slot("5", "d")];
        let gone = HashSet::from(["1", "3", "5"].map(String::from));
        let mut now = vec![slot("2", "b"), slot("4", "c"), slot("6", "a"), slot("7", "a"), slot("8", "d")];
        for m in back_moves(&before, &gone, &now) {
            let from = now.iter().position(|n| n.0 == m["setVideoId"].as_str().unwrap()).unwrap();
            let moved = now.remove(from);
            let to = now.iter().position(|n| n.0 == m["movedSetVideoIdSuccessor"].as_str().unwrap()).unwrap();
            now.insert(to, moved);
        }
        let ids = |l: &[Slot]| l.iter().map(|x| x.1.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&now), ids(&before));
    }

    #[test]
    fn a_move_names_the_track_it_lands_before() {
        let e = |slot: &str| json!({ "videoId": slot, "setVideoId": slot });
        let list = [e("a"), e("b"), e("c")];
        let down = move_action(&list, 0, 1).unwrap();
        assert_eq!((down["setVideoId"].as_str(), down["movedSetVideoIdSuccessor"].as_str()), (Some("a"), Some("c")));
        let last = move_action(&list, 0, 2).unwrap();
        assert!(last.get("movedSetVideoIdSuccessor").is_none());
        assert!(move_action(&list, 1, 1).is_none());
        // to samo miejsce z id utworów, jakie zna strona playlisty
        let v = |id: &str, n| (id.to_string(), n);
        assert_eq!(move_spot(&list, &v("a", 0), Some(&v("c", 0))), Some((0, 1)));
        assert_eq!(move_spot(&list, &v("c", 0), Some(&v("a", 0))), Some((2, 0)));
        assert_eq!(move_spot(&list, &v("a", 0), None), Some((0, 2)));
        assert_eq!(move_spot(&list, &v("x", 0), None), None);
        let twice = [list[0].clone(), list[1].clone(), list[0].clone()];
        assert_eq!(move_spot(&twice, &v("a", 1), Some(&v("b", 0))), Some((2, 1)));
        assert_eq!(hue_for("Mix"), hue_for("Mix"));
    }
}
