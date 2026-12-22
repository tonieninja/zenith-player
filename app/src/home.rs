// Główna: FEmusic_home jak api/ytm/home.ts, półki z pagerem jak FeedCarousel.tsx, okładki w rozmiarze miniatury.
use crate::covers::{self, Size};
use crate::ui::{AppWindow, Card, Home, Shelf, Theme};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use zenith_player_lib::{self as zp, cover_cache, innertube, prefs};

// YTM zmienia nazwę tej półki; samo „składanki” złapałoby też „Składanki dla Ciebie”
const QUICK_PICK_TITLES: [&str; 26] = [
    "quick picks",
    "song mixes",
    "szybki wybór",
    "szybkie wybory",
    "składanki na bazie utworu",
    "song-mixe",
    "mixes de canciones",
    "selecciones rápidas",
    "mix de titres",
    "mix brani",
    "scelte rapide",
    "mixes de músicas",
    "escolhas rápidas",
    "曲のミックス",
    "노래 믹스",
    "歌曲合辑",
    "歌曲合輯",
    "tuyển tập bài hát",
    "गानों के मिक्स",
    "mix lagu",
    "миксы из треков",
    "мікси з пісень",
    "มิกซ์เพลง",
    "şarkı mix'leri",
    "mixen voor nummer",
    "ميكسات الأغاني",
];
const QUICK_PICKS_SHELF: &str = "quick-picks";
pub const MIXES_SHELF: &str = "own-mixes";
const HIDDEN_KEY: &str = "zenith_home_hidden";
const SNAPSHOT_KEY: &str = "zenith_home_cache_v1";
const SHELF_IDS: usize = 6;

type CoverKey = (String, u32, u32, u32);

struct ShelfData {
    // klucz z shelfKey (utils/feed.ts); Szybki wybór ma stały
    key: String,
    title: String,
    strap: String,
    more: Value,
    items: Vec<Value>,
    video: bool,
    start: usize,
    cols: usize,
    thumb: f32,
    epoch: i32,
    dir: i32,
    page: Rc<VecModel<Card>>,
}

#[derive(Default)]
struct State {
    shelves: Vec<ShelfData>,
    chips: Vec<(String, String)>,
    next: Option<(String, Option<String>)>,
    // miksy z własnej historii (ownMixShelf); stoją między pierwszą a drugą półką z sieci
    mixes: Option<Value>,
    hero: Option<Value>,
    hero_box: (f32, f32, f32),
    // rozmyta okładka 40 px z pamięci podręcznej; tło karty liczy się z niej przy każdej zmianie rozmiaru
    hero_src: Option<image::RgbImage>,
    covers: HashMap<CoverKey, Image>,
    pending: HashSet<CoverKey>,
    loaded: bool,
    more_busy: bool,
    gen: u64,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static MODEL: Rc<VecModel<Shelf>> = Rc::new(VecModel::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn items(s: &Value) -> &[Value] {
    s["items"].as_array().map_or(&[], Vec::as_slice)
}

/// splitQuickPicks: półka Szybkiego wyboru idzie osobno, przed resztą.
pub fn split_quick_picks(mut sections: Vec<Value>) -> (Vec<Value>, Vec<Value>) {
    let at = sections.iter().position(|s| {
        let t = s["title"].as_str().unwrap_or("").to_lowercase();
        QUICK_PICK_TITLES.iter().any(|k| t.contains(k))
            && items(s).iter().any(|i| i["type"] == "track")
    });
    let Some(at) = at else {
        return (sections, Vec::new());
    };
    let shelf = sections.remove(at);
    let picks = items(&shelf)
        .iter()
        .filter(|i| i["type"] == "track")
        .cloned()
        .collect();
    (sections, picks)
}

/// dedupeSections: półka o powtórzonym tytule znika, a zdublowany utwór w półce zostaje raz.
pub fn dedupe(sections: Vec<Value>) -> Vec<Value> {
    let mut seen = HashSet::new();
    sections
        .into_iter()
        .filter_map(|mut s| {
            let key = s["title"].as_str().unwrap_or("").trim().to_lowercase();
            if key.is_empty() || !seen.insert(key) {
                return None;
            }
            let mut ids = HashSet::new();
            if let Some(list) = s["items"].as_array_mut() {
                list.retain(|i| ids.insert(i["id"].as_str().unwrap_or("").to_string()));
            }
            Some(s)
        })
        .collect()
}

/// Łamanie wierszy jak w przeglądarce: na spacjach, a słowo dłuższe niż wiersz wystaje.
pub fn wrap(text: &str, max: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let cand = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if cur.is_empty() || measure(&cand) <= max {
            cur = cand;
        } else {
            lines.push(std::mem::replace(&mut cur, word.to_string()));
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// shelfKey z utils/feed.ts.
pub fn shelf_key(s: &Value) -> String {
    if let Some(id) = s["id"].as_str() {
        return id.to_string();
    }
    match s["more"]["browseId"].as_str() {
        Some(b) => match s["more"]["params"].as_str() {
            Some(p) => format!("{b}::{p}"),
            None => b.to_string(),
        },
        None => s["title"].as_str().unwrap_or("").trim().to_lowercase(),
    }
}

/// isShelfHidden: półkę z kluczem z tytułu poznaje też po większości zapamiętanych utworów.
pub fn is_hidden(hidden: &Value, s: &Value) -> bool {
    if hidden.get(shelf_key(s)).is_some() {
        return true;
    }
    if s.get("id").is_some() || s.get("more").is_some_and(|m| !m.is_null()) {
        return false;
    }
    let ids: HashSet<&str> = items(s).iter().filter_map(|t| t["id"].as_str()).collect();
    hidden.as_object().is_some_and(|all| {
        all.values().any(|h| {
            let Some(list) = h["ids"].as_array().filter(|l| !l.is_empty()) else {
                return false;
            };
            let hits = list
                .iter()
                .filter(|id| id.as_str().is_some_and(|i| ids.contains(i)));
            hits.count() * 2 > list.len()
        })
    })
}

fn load_hidden() -> Value {
    let v = prefs::value(HIDDEN_KEY)
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    // Szybki wybór miał kiedyś klucz z przetłumaczonego tytułu
    let mut out = serde_json::Map::new();
    for (k, raw) in v.as_object().into_iter().flatten() {
        let h = if raw.is_string() {
            json!({ "title": raw })
        } else {
            raw.clone()
        };
        if !h["title"].is_string() {
            continue;
        }
        let key = if k == "quick picks" || k == "szybki wybór" {
            QUICK_PICKS_SHELF
        } else {
            k
        };
        out.insert(key.to_string(), h);
    }
    Value::Object(out)
}

/// Ukryte półki do ustawień: klucz i tytuł; Szybki wybór dostaje nazwę w bieżącym języku.
pub fn hidden_shelves() -> Vec<(String, String)> {
    load_hidden()
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, h)| {
            let title = if k == QUICK_PICKS_SHELF {
                zp::i18n::current().get("quickPicks").to_string()
            } else {
                h["title"].as_str().unwrap_or_default().to_string()
            };
            (k.clone(), title)
        })
        .collect()
}

/// onShowShelf: półka wraca od razu, więc Główna ładuje się od nowa.
pub fn show_shelf(key: &str) {
    forget(key);
    load();
}

fn forget(key: &str) {
    let mut hidden = load_hidden();
    if let Some(m) = hidden.as_object_mut() {
        m.remove(key);
        if m.is_empty() {
            prefs::clear(HIDDEN_KEY);
        } else {
            prefs::put(HIDDEN_KEY, &hidden.to_string());
        }
    }
}

pub fn is_video(list: &[Value]) -> bool {
    !list.is_empty()
        && list.iter().all(|i| {
            i["cover"]
                .as_str()
                .is_some_and(|c| c.contains("i.ytimg.com/vi/"))
        })
}

pub fn sub_of(t: &Value) -> String {
    let artist = t["artist"].as_str().unwrap_or("");
    match t["note"].as_str().filter(|n| !n.is_empty()) {
        Some(n) if t.get("show").is_none() => format!("{artist} • {n}"),
        _ => artist.to_string() + &crate::episode::note(t, false),
    }
}

fn snapshot_key() -> String {
    let authed = if innertube::native_signed_in() { 1 } else { 0 };
    format!("FEmusic_home:{}:{authed}", innertube::native_lang())
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// Strona główna z sieci albo, przed odpowiedzią, z migawki ostatniego wejścia.
/// Sieć wróciła, a strona jeszcze się nie wczytała.
pub fn online() {
    if !STATE.with(|s| s.borrow().loaded) {
        load();
    }
}

pub fn load() {
    let gen = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.gen += 1;
        s.gen
    });
    if let Some(snap) =
        prefs::value(SNAPSHOT_KEY).and_then(|s| serde_json::from_str::<Value>(&s).ok())
    {
        if snap["key"].as_str() == Some(&snapshot_key()) {
            let sections = snap["sections"].as_array().cloned().unwrap_or_default();
            let quick = snap["quickPicks"].as_array().cloned().unwrap_or_default();
            let chips = snap["chips"].as_array().cloned().unwrap_or_default();
            show(sections, quick, chips_of(&chips), None);
        }
    }
    zp::rt::spawn(async move {
        let page = innertube::browse_native(Some("FEmusic_home".into()), None, None, None).await;
        let _ = slint::invoke_from_event_loop(move || {
            if STATE.with(|s| s.borrow().gen) != gen {
                return;
            }
            match page {
                Ok(p) => {
                    let (mut sections, quick) = split_quick_picks(dedupe(
                        p["sections"].as_array().cloned().unwrap_or_default(),
                    ));
                    let next = p["next"]
                        .as_str()
                        .map(|t| (t.to_string(), p["visitor"].as_str().map(str::to_string)));
                    let chips = chips_of(p["chips"].as_array().map_or(&[][..], Vec::as_slice));
                    save_snapshot(&sections, &quick, &chips);
                    let wanted = crate::settings::plugin_on("discover");
                    let ready = zp::discover_ready();
                    if let (true, Some(Some(row))) = (wanted, &ready) {
                        sections.insert(sections.len().min(2), row.clone());
                    }
                    show(sections, quick, chips, next);
                    if wanted && ready.is_none() {
                        discover(gen);
                    }
                }
                Err(e) => {
                    zp::diag::warn(format!("[native] home: {e}"));
                    if !STATE.with(|s| s.borrow().loaded) {
                        with_window(|w| w.global::<Home>().set_state(2));
                    }
                }
            }
        });
    });
}

// na końcu, żeby wiersz policzony po kilku sekundach nie przesunął tego, na co ktoś patrzy
fn discover(gen: u64) {
    zp::rt::spawn(async move {
        let Some(row) = zp::discover_section().await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            if STATE.with(|s| s.borrow().gen) == gen {
                let next = STATE.with(|s| s.borrow().next.clone());
                append(vec![row], next);
            }
        });
    });
}

fn chips_of(list: &[Value]) -> Vec<(String, String)> {
    list.iter()
        .filter_map(|c| {
            Some((
                c["title"].as_str()?.to_string(),
                c["params"].as_str().unwrap_or("").to_string(),
            ))
        })
        .collect()
}

fn save_snapshot(sections: &[Value], quick: &[Value], chips: &[(String, String)]) {
    // jak saveHomeSnapshot: 8 półek po 12 pozycji wystarcza na pierwszy ekran
    let sections: Vec<Value> = sections
        .iter()
        .take(8)
        .map(|s| {
            let mut s = s.clone();
            if let Some(list) = s["items"].as_array_mut() {
                list.truncate(12);
            }
            s
        })
        .collect();
    let chips: Vec<Value> = chips
        .iter()
        .map(|(t, p)| json!({ "title": t, "params": p }))
        .collect();
    let snap =
        json!({ "key": snapshot_key(), "sections": sections, "quickPicks": quick, "chips": chips });
    prefs::put(SNAPSHOT_KEY, &snap.to_string());
}

fn shelf_from(s: &Value, key: String) -> ShelfData {
    let list = items(s).to_vec();
    ShelfData {
        key,
        title: s["title"].as_str().unwrap_or("").to_string(),
        strap: s["strapline"].as_str().unwrap_or("").to_uppercase(),
        more: s["more"].clone(),
        video: is_video(&list),
        items: list,
        start: 0,
        cols: 0,
        thumb: 0.0,
        epoch: 0,
        dir: 0,
        page: Rc::new(VecModel::default()),
    }
}

/// filtersChanged: ukryty albo zablokowany znika z półek bez wczytywania strony od nowa.
pub fn refilter() {
    let keep = zp::filters::Keep::now();
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        for s in &mut st.shelves {
            s.items.retain(|t| keep.track(t, None));
        }
        st.shelves.retain(|s| !s.items.is_empty());
    });
    MODEL.with(|m| m.set_vec(STATE.with(|s| s.borrow().shelves.iter().map(row_of).collect::<Vec<Shelf>>())));
}

fn show(
    sections: Vec<Value>,
    quick: Vec<Value>,
    chips: Vec<(String, String)>,
    next: Option<(String, Option<String>)>,
) {
    let keep = zp::filters::Keep::now();
    let sections = keep.sections(sections);
    let quick: Vec<Value> = quick.into_iter().filter(|t| keep.track(t, None)).collect();
    let hidden = load_hidden();
    let mut shelves = Vec::new();
    if !quick.is_empty() && hidden.get(QUICK_PICKS_SHELF).is_none() {
        let s = json!({ "title": tr("quickPicks"), "items": quick });
        shelves.push(shelf_from(&s, QUICK_PICKS_SHELF.into()));
    }
    let mix_at = shelves.len() + 1;
    for s in sections
        .iter()
        .filter(|s| !is_hidden(&hidden, s) && !items(s).is_empty())
    {
        shelves.push(shelf_from(s, shelf_key(s)));
    }
    if let Some(m) = mixes_shown(&keep, &hidden) {
        shelves.insert(mix_at.min(shelves.len()), m);
    }
    let hero = quick
        .first()
        .or_else(|| sections.first().and_then(|s| items(s).first()))
        .cloned();
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        // półki z tym samym kluczem trzymają stronę pagera i kolumny po odświeżeniu z sieci
        for s in &mut shelves {
            if let Some(old) = st.shelves.iter().find(|o| o.key == s.key) {
                s.cols = old.cols;
                s.thumb = old.thumb;
            }
        }
        st.shelves = shelves;
        st.chips = chips;
        st.next = next;
        st.hero = hero;
        st.loaded = true;
    });
    with_window(|w| {
        let home = w.global::<Home>();
        let chips: Vec<slint::SharedString> = STATE.with(|s| {
            s.borrow()
                .chips
                .iter()
                .map(|c| c.0.as_str().into())
                .collect()
        });
        home.set_chips(ModelRc::new(VecModel::from(chips)));
        // text-transform: uppercase
        home.set_hero_eyebrow(tr("featured").to_uppercase().into());
        show_hero(w);
        MODEL.with(|m| {
            let rows: Vec<Shelf> = STATE.with(|s| s.borrow().shelves.iter().map(row_of).collect());
            m.set_vec(rows);
            home.set_shelves(ModelRc::from(m.clone()));
        });
        let more = STATE.with(|s| s.borrow().next.is_some());
        home.set_more(if more { 1 } else { 0 });
        home.set_state(1);
        // licznik osobno: pożyczka w nagłówku pętli trwałaby do jej końca, a refresh_page pisze do stanu
        let n = STATE.with(|s| s.borrow().shelves.len());
        for i in 0..n {
            refresh_page(w, i);
        }
    });
}

fn mixes_shown(keep: &zp::filters::Keep, hidden: &Value) -> Option<ShelfData> {
    let m = STATE.with(|s| s.borrow().mixes.clone())?;
    let m = keep.sections(vec![m]).pop().filter(|m| !is_hidden(hidden, m))?;
    Some(shelf_from(&m, shelf_key(&m)))
}

/// Miksy policzone przy wejściu na Główną: podmieniają swoją półkę albo wchodzą na jej miejsce.
fn put_mixes(w: &AppWindow, mixes: Option<Value>) {
    let old = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let same = s.mixes == mixes;
        s.mixes = mixes;
        // przed pierwszą odpowiedzią Głównej miksy wstawi show()
        (s.loaded && !same).then(|| s.shelves.iter().position(|x| x.key == MIXES_SHELF))
    });
    let Some(old) = old else { return };
    let mut new = mixes_shown(&zp::filters::Keep::now(), &load_hidden());
    if let (Some(i), Some(new)) = (old, new.take_if(|_| old.is_some())) {
        STATE.with(|s| {
            let r = &mut s.borrow_mut().shelves[i];
            (r.items, r.title) = (new.items, new.title);
        });
        return refresh_page(w, i);
    }
    if let Some(i) = old {
        STATE.with(|s| s.borrow_mut().shelves.remove(i));
        MODEL.with(|m| m.remove(i));
    }
    if let Some(new) = new {
        let quick = STATE.with(|s| s.borrow().shelves.first().is_some_and(|x| x.key == QUICK_PICKS_SHELF));
        insert(w, 1 + usize::from(quick), new);
    }
}

fn insert(w: &AppWindow, at: usize, s: ShelfData) {
    let row = row_of(&s);
    let at = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let at = at.min(st.shelves.len());
        st.shelves.insert(at, s);
        at
    });
    MODEL.with(|m| m.insert(at, row));
    refresh_page(w, at);
}

fn row_of(s: &ShelfData) -> Shelf {
    let total = s.items.len();
    Shelf {
        title: s.title.as_str().into(),
        strap: s.strap.as_str().into(),
        more: !s.more.is_null() && s.key != QUICK_PICKS_SHELF,
        video: s.video,
        page: ModelRc::from(s.page.clone()),
        can_prev: s.start > 0,
        can_next: s.cols > 0 && s.start + s.cols < total,
        epoch: s.epoch,
        dir: s.dir,
    }
}

fn card_of(t: &Value, cover: Option<Image>, video: bool) -> Card {
    let kind = t["type"].as_str().unwrap_or("");
    Card {
        title: t["title"].as_str().unwrap_or("").into(),
        sub: sub_of(t).into(),
        explicit: t["explicit"].as_bool().unwrap_or(false),
        has_cover: cover.is_some(),
        cover: cover.unwrap_or_default(),
        round: kind == "artist" || kind == "profile",
        wide: video
            || t["cover"]
                .as_str()
                .is_some_and(|c| c.contains("i.ytimg.com/vi/")),
    }
}

// wymiary miniatury w pikselach ekranu i powiększenie, które wycina pasy z teledysku w półce mieszanej
fn cover_box(s: &ShelfData, t: &Value, scale: f32) -> (u32, u32, f32) {
    let w = (s.thumb * scale).round().max(1.0) as u32;
    let wide = t["cover"]
        .as_str()
        .is_some_and(|c| c.contains("i.ytimg.com/vi/"));
    if s.video {
        (w, (w as f32 * 9.0 / 16.0).round() as u32, 1.0)
    } else {
        (w, w, if wide { 1.34 } else { 1.0 })
    }
}

/// Strona pagera półki `i` do modelu i okładki tylko dla niej; reszta okładek zwalnia pamięć.
fn refresh_page(w: &AppWindow, i: usize) {
    let scale = w.window().scale_factor();
    let big = scale >= 2.0;
    let mut wanted = Vec::new();
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        let State {
            shelves, covers, ..
        } = &mut *st;
        let Some(s) = shelves.get_mut(i) else {
            return;
        };
        if s.cols == 0 {
            return;
        }
        s.start = s.start.min(s.items.len().saturating_sub(s.cols));
        let cards: Vec<Card> = s.items[s.start..(s.start + s.cols).min(s.items.len())]
            .iter()
            .map(|t| {
                let (cw, ch, zoom) = cover_box(s, t, scale);
                let url = covers::url(t, if big { Size::Big } else { Size::Medium });
                let key = (url, cw, ch, (zoom * 100.0) as u32);
                let img = covers.get(&key).cloned();
                if img.is_none() {
                    wanted.push(key);
                }
                card_of(t, img, s.video)
            })
            .collect();
        s.page.set_vec(cards);
    });
    MODEL.with(|m| {
        if let Some(row) = STATE.with(|st| st.borrow().shelves.get(i).map(row_of)) {
            if i < m.row_count() {
                m.set_row_data(i, row);
            }
        }
    });
    for key in wanted {
        fetch_cover(key);
    }
    prune_covers(scale);
}

fn prune_covers(scale: f32) {
    let big = scale >= 2.0;
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        let mut keep = HashSet::new();
        for s in &st.shelves {
            for t in s.items.iter().skip(s.start).take(s.cols) {
                let (cw, ch, zoom) = cover_box(s, t, scale);
                let url = covers::url(t, if big { Size::Big } else { Size::Medium });
                keep.insert((url, cw, ch, (zoom * 100.0) as u32));
            }
        }
        st.covers.retain(|k, _| keep.contains(k));
    });
}

fn fetch_cover(key: CoverKey) {
    if !STATE.with(|st| st.borrow_mut().pending.insert(key.clone())) {
        return;
    }
    let (url, cw, ch, zoom) = key.clone();
    zp::rt::spawn(async move {
        let px = covers::cache_px((cw.max(ch) as f32 * zoom as f32 / 100.0) as u32);
        let bytes = match url.is_empty() {
            true => None,
            false => cover_cache::get(px, url).await.ok(),
        };
        let fitted = move || {
            let fit = bytes.and_then(|b| covers::fit(&b, cw, ch, zoom as f32 / 100.0));
            fit.unwrap_or_else(|| covers::stub(cw, ch))
        };
        let buf = zp::rt::spawn_blocking(fitted).await.ok();
        let _ = slint::invoke_from_event_loop(move || {
            STATE.with(|st| st.borrow_mut().pending.remove(&key));
            let Some(buf) = buf else {
                return;
            };
            STATE.with(|st| {
                st.borrow_mut()
                    .covers
                    .insert(key.clone(), Image::from_rgb8(buf))
            });
            with_window(|w| place_cover(w, &key));
        });
    });
}

// okładka doszła: podstawia ją w kartach widocznych stron, które jej czekają
fn place_cover(w: &AppWindow, key: &CoverKey) {
    let scale = w.window().scale_factor();
    let big = scale >= 2.0;
    STATE.with(|st| {
        let st = st.borrow();
        let Some(img) = st.covers.get(key) else {
            return;
        };
        for s in &st.shelves {
            for (j, t) in s.items.iter().skip(s.start).take(s.cols).enumerate() {
                let (cw, ch, zoom) = cover_box(s, t, scale);
                let url = covers::url(t, if big { Size::Big } else { Size::Medium });
                if (url, cw, ch, (zoom * 100.0) as u32) == *key && j < s.page.row_count() {
                    if let Some(mut card) = s.page.row_data(j) {
                        card.cover = img.clone();
                        card.has_cover = true;
                        s.page.set_row_data(j, card);
                    }
                }
            }
        }
    });
}

fn on_layout(i: usize, cols: usize, thumb: f32) {
    let changed = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let Some(s) = st.shelves.get_mut(i) else {
            return false;
        };
        let changed = s.cols != cols || (s.thumb - thumb).abs() > 0.01;
        s.cols = cols;
        s.thumb = thumb;
        changed
    });
    if changed {
        with_window(|w| refresh_page(w, i));
    }
}

fn on_page(i: usize, delta: i32) {
    let moved = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let Some(s) = st.shelves.get_mut(i) else {
            return false;
        };
        let max = s.items.len().saturating_sub(s.cols);
        let next = (s.start as i64 + delta as i64).clamp(0, max as i64) as usize;
        if next == s.start {
            return false;
        }
        s.start = next;
        s.epoch += 1;
        s.dir = delta.signum();
        true
    });
    if moved {
        with_window(|w| refresh_page(w, i));
    }
}

fn on_hide(i: usize) {
    let entry = STATE.with(|st| {
        let st = st.borrow();
        let s = st.shelves.get(i)?;
        // hiddenShelfEntry: półka bez stałego klucza zapamiętuje też pierwsze utwory
        let keyed = s.key == QUICK_PICKS_SHELF || s.key == MIXES_SHELF || !s.more.is_null();
        let ids: Vec<&str> = s
            .items
            .iter()
            .take(SHELF_IDS)
            .filter_map(|t| t["id"].as_str())
            .collect();
        let h = if keyed {
            json!({ "title": s.title })
        } else {
            json!({ "title": s.title, "ids": ids })
        };
        Some((s.key.clone(), h))
    });
    let Some((key, h)) = entry else {
        return;
    };
    let mut hidden = load_hidden();
    hidden[&key] = h;
    prefs::put(HIDDEN_KEY, &hidden.to_string());
    let shelf = STATE.with(|st| st.borrow_mut().shelves.remove(i));
    MODEL.with(|m| {
        if i < m.row_count() {
            m.remove(i);
        }
    });
    // oko stoi tuż przy strzałce „dalej”, więc przypadkowe ukrycie musi dać się cofnąć od razu
    let text = tr("shelfHidden").replace("{name}", &shelf.title);
    let kept = RefCell::new(Some(shelf));
    let undo = move |w: &AppWindow| {
        forget(&key);
        // nowa odpowiedź Głównej mogła już wstawić tę półkę sama
        if let Some(s) = kept.take().filter(|s| STATE.with(|st| st.borrow().shelves.iter().all(|x| x.key != s.key))) {
            insert(w, i, s);
        }
    };
    crate::toast::push_action(&text, crate::toast::Tone::Info, 5000, &tr("undo"), undo);
}

/// Karta półki dla menu utworu.
pub fn track_at(i: usize, j: usize) -> Option<Value> {
    STATE
        .with(|st| {
            let st = st.borrow();
            let s = st.shelves.get(i)?;
            s.items.get(s.start + j).cloned()
        })
        .filter(crate::trackmenu::is_track)
}

fn on_open(i: usize, j: usize, play: bool) {
    let picked = STATE.with(|st| {
        let st = st.borrow();
        let s = st.shelves.get(i)?;
        let t = s.items.get(s.start + j)?.clone();
        Some((t, s.items.clone(), s.title.clone()))
    });
    let Some((t, list, title)) = picked else {
        return;
    };
    crate::play::row(&t, &list, &title, play);
}

fn play_hero() {
    let picked = STATE.with(|st| {
        let st = st.borrow();
        let hero = st.hero.clone()?;
        let quick = st
            .shelves
            .iter()
            .find(|s| s.key == QUICK_PICKS_SHELF)
            .map(|s| s.items.clone());
        Some((hero, quick))
    });
    if let Some((hero, quick)) = picked {
        let title = tr("quickPicks");
        match quick {
            Some(q) => crate::play::tracks(&hero, &q, Some(&title)),
            None => crate::play::tracks(&hero, &[], None),
        }
    }
}

fn load_more() {
    let next = STATE.with(|st| {
        let mut st = st.borrow_mut();
        if st.more_busy {
            return None;
        }
        let next = st.next.clone()?;
        st.more_busy = true;
        Some((next, st.gen))
    });
    let Some(((token, visitor), gen)) = next else {
        return;
    };
    with_window(|w| w.global::<Home>().set_more(2));
    zp::rt::spawn(async move {
        let page = innertube::browse_native(None, None, Some(token), visitor).await;
        let _ = slint::invoke_from_event_loop(move || {
            STATE.with(|st| st.borrow_mut().more_busy = false);
            if STATE.with(|st| st.borrow().gen) != gen {
                return;
            }
            let Ok(p) = page else {
                with_window(|w| w.global::<Home>().set_more(3));
                return;
            };
            let next = p["next"]
                .as_str()
                .map(|t| (t.to_string(), p["visitor"].as_str().map(str::to_string)));
            let (sections, _) = split_quick_picks(dedupe(
                p["sections"].as_array().cloned().unwrap_or_default(),
            ));
            append(sections, next);
        });
    });
}

fn append(sections: Vec<Value>, next: Option<(String, Option<String>)>) {
    let sections = zp::filters::Keep::now().sections(sections);
    let hidden = load_hidden();
    let added: Vec<ShelfData> = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let have: HashSet<String> = st
            .shelves
            .iter()
            .map(|s| s.title.trim().to_lowercase())
            .collect();
        st.next = next;
        sections
            .iter()
            .filter(|s| {
                let t = s["title"].as_str().unwrap_or("").trim().to_lowercase();
                !have.contains(&t) && !is_hidden(&hidden, s) && !items(s).is_empty()
            })
            .map(|s| shelf_from(s, shelf_key(s)))
            .collect()
    });
    let more = STATE.with(|st| st.borrow().next.is_some());
    MODEL.with(|m| {
        STATE.with(|st| {
            let mut st = st.borrow_mut();
            for s in added {
                m.push(row_of(&s));
                st.shelves.push(s);
            }
        });
    });
    with_window(|w| w.global::<Home>().set_more(if more { 1 } else { 0 }));
}

fn show_hero(w: &AppWindow) {
    let home = w.global::<Home>();
    let Some(hero) = STATE.with(|s| s.borrow().hero.clone()) else {
        home.set_has_hero(false);
        return;
    };
    home.set_has_hero(true);
    home.set_hero_artist(hero["artist"].as_str().unwrap_or("").into());
    home.set_hero_explicit(hero["explicit"].as_bool().unwrap_or(false));
    hero_lines(w);
    let scale = w.window().scale_factor();
    let side = (240.0 * scale).round() as u32;
    let big = covers::url(&hero, Size::Big);
    let small = covers::url(&hero, Size::Small);
    let gen = STATE.with(|s| s.borrow().gen);
    zp::rt::spawn(async move {
        let cover = cover_cache::get(covers::cache_px(side), big).await.ok();
        let cover = match cover {
            Some(b) => zp::rt::spawn_blocking(move || covers::fit(&b, side, side, 1.0))
                .await
                .ok()
                .flatten(),
            None => None,
        };
        let backdrop = cover_cache::get(cover_cache::BACKDROP_PX, small).await.ok();
        let _ = slint::invoke_from_event_loop(move || {
            if STATE.with(|s| s.borrow().gen) != gen {
                return;
            }
            with_window(|w| {
                let home = w.global::<Home>();
                home.set_has_hero_cover(cover.is_some());
                if let Some(c) = cover {
                    home.set_hero_cover(Image::from_rgb8(c));
                }
                if let Some(b) = backdrop.and_then(|b| image::load_from_memory(&b).ok()) {
                    STATE.with(|s| s.borrow_mut().hero_src = Some(b.into_rgb8()));
                }
                hero_backdrop(w);
            });
        });
    });
}

// tytuł karty łamany jak h1 z max-width 16ch; Text Slinta nie ma line-height 1,05
fn hero_lines(w: &AppWindow) {
    let (bw, _, size) = STATE.with(|s| s.borrow().hero_box);
    let Some(hero) = STATE.with(|s| s.borrow().hero.clone()) else {
        return;
    };
    let title = hero["title"].as_str().unwrap_or("").to_string();
    if size <= 0.0 {
        return;
    }
    let vw = w
        .window()
        .size()
        .to_logical(w.window().scale_factor())
        .width;
    let pad = (vw * 0.04).clamp(28.0, 48.0);
    w.set_probe_size(size);
    w.set_probe_weight(900);
    w.set_probe_spacing(0.0);
    w.set_probe_text("0".into());
    let ch = w.get_probe_w();
    w.set_probe_spacing(-1.5);
    let max = (16.0 * ch).min(bw - 2.0 * pad);
    let lines = wrap(&title, max, |t| {
        w.set_probe_text(t.into());
        w.get_probe_w()
    });
    let lines: Vec<slint::SharedString> = lines.into_iter().map(Into::into).collect();
    w.global::<Home>()
        .set_hero_lines(ModelRc::new(VecModel::from(lines)));
}

// .feed-hero-bg (rozmyta okładka, scale 1,15, krycie 0,55) i .feed-hero-scrim policzone raz w rozmiarze karty
fn hero_backdrop(w: &AppWindow) {
    let (bw, bh, _) = STATE.with(|s| s.borrow().hero_box);
    let src = STATE.with(|s| s.borrow().hero_src.clone());
    let home = w.global::<Home>();
    let Some(src) = src.filter(|_| bw > 1.0 && bh > 1.0) else {
        home.set_has_hero_bg(false);
        return;
    };
    let bg = w.global::<Theme>().get_bg();
    let bg = [bg.red() as f32, bg.green() as f32, bg.blue() as f32];
    // tło to rozmycie, więc wystarczą piksele logiczne; Slint powiększy je najwyżej dwukrotnie
    let (pw, ph) = (bw.round() as u32, bh.round() as u32);
    home.set_hero_bg(Image::from_rgb8(backdrop_pixels(&src, pw, ph, bg)));
    home.set_has_hero_bg(true);
}

/// Piksele tła karty: object-fit cover z powiększeniem 1,15, krycie 0,55 na tle i scrim pod kątem 105°.
pub fn backdrop_pixels(
    src: &image::RgbImage,
    w: u32,
    h: u32,
    bg: [f32; 3],
) -> SharedPixelBuffer<Rgb8Pixel> {
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(w, h);
    let (sw, sh) = (src.width() as f32, src.height() as f32);
    let side = (w as f32 / sw).max(h as f32 / sh) * 1.15;
    let (dx, dy) = (105f32.to_radians().sin(), -(105f32.to_radians().cos()));
    let len = (w as f32 * dx).abs() + (h as f32 * dy).abs();
    let sample = |u: f32, v: f32| -> [f32; 3] {
        let u = u.clamp(0.0, sw - 1.0);
        let v = v.clamp(0.0, sh - 1.0);
        let (x0, y0) = (u.floor() as u32, v.floor() as u32);
        let (x1, y1) = (
            (x0 + 1).min(src.width() - 1),
            (y0 + 1).min(src.height() - 1),
        );
        let (fx, fy) = (u - x0 as f32, v - y0 as f32);
        let p = |x, y| src.get_pixel(x, y).0.map(f32::from);
        let (a, b, c, d) = (p(x0, y0), p(x1, y0), p(x0, y1), p(x1, y1));
        [0, 1, 2].map(|k| {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bottom = c[k] + (d[k] - c[k]) * fx;
            top + (bottom - top) * fy
        })
    };
    let scrim = |t: f32| -> f32 {
        if t <= 0.55 {
            0.92 + (0.55 - 0.92) * (t / 0.55)
        } else {
            0.55 + (0.25 - 0.55) * ((t - 0.55) / 0.45)
        }
    };
    let px = buf.make_mut_slice();
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let u = (fx - w as f32 / 2.0) / side + sw / 2.0 - 0.5;
            let v = (fy - h as f32 / 2.0) / side + sh / 2.0 - 0.5;
            let s = sample(u, v);
            let t = (((fx - w as f32 / 2.0) * dx + (fy - h as f32 / 2.0) * dy) / len + 0.5)
                .clamp(0.0, 1.0);
            let a = scrim(t);
            let scrim_rgb = [8.0, 10.0, 16.0];
            let c = [0, 1, 2].map(|k| {
                let under = bg[k] * 0.45 + s[k] * 0.55;
                (under * (1.0 - a) + scrim_rgb[k] * a)
                    .round()
                    .clamp(0.0, 255.0) as u8
            });
            px[(y * w + x) as usize] = Rgb8Pixel {
                r: c[0],
                g: c[1],
                b: c[2],
            };
        }
    }
    buf
}

/// Chipy Głównej (tytuł, params) dla paska chipów strony nastroju; puste, dopóki Główna nie przyszła.
pub fn chips() -> Vec<(String, String)> {
    STATE.with(|s| s.borrow().chips.clone())
}

/// Po zmianie skali ekranu okładki i tło karty trzeba policzyć od nowa w nowych pikselach.
pub fn rescale(w: &AppWindow) {
    let n = STATE.with(|s| s.borrow().shelves.len());
    for i in 0..n {
        refresh_page(w, i);
    }
    hero_backdrop(w);
}

/// Wejście na Główną: miksy, baner podsumowania i „Dla ciebie” zależą od historii, więc liczą się od nowa.
pub fn entered(w: &AppWindow) {
    crate::recs::check_taste(w);
    crate::recap::banner(w);
    let task = zp::rt::spawn_blocking(crate::recs::own_mix_shelf);
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        if let (Ok(mixes), Some(w)) = (task.await, weak.upgrade()) {
            put_mixes(&w, mixes);
        }
    });
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let home = w.global::<Home>();
    home.on_layout(|i, cols, thumb| on_layout(i as usize, cols.max(1) as usize, thumb));
    home.on_page(|i, d| on_page(i as usize, d));
    home.on_hide(|i| on_hide(i as usize));
    home.on_open(|i, j, play| on_open(i as usize, j as usize, play));
    home.on_play_hero(play_hero);
    home.on_load_more(load_more);
    home.on_hero_size(|bw, bh, size| {
        let old = STATE.with(|s| std::mem::replace(&mut s.borrow_mut().hero_box, (bw, bh, size)));
        with_window(|w| {
            if (old.0 - bw).abs() > 0.5 || (old.2 - size).abs() > 0.01 {
                hero_lines(w);
            }
            if (old.0 - bw).abs() > 0.5 || (old.1 - bh).abs() > 0.5 {
                hero_backdrop(w);
            }
        });
    });
    home.on_chip(|i| {
        let chip = STATE.with(|s| s.borrow().chips.get(i as usize).cloned());
        if let Some((title, params)) = chip {
            crate::explore::open_chip(&title, &params);
        }
    });
    let weak = w.as_weak();
    home.on_moods(move || {
        if let Some(w) = weak.upgrade() {
            w.global::<crate::ui::Nav>()
                .invoke_go("moods-genres".into());
        }
    });
    home.on_more_of(|i| {
        let shelf = STATE.with(|s| {
            let s = s.borrow();
            s.shelves
                .get(i as usize)
                .map(|s| (s.more.clone(), s.title.clone()))
        });
        if let Some((more, title)) = shelf {
            crate::explore::open_more(&more, &title);
        }
    });
    load();
    entered(w);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_picks_split_off_and_shelves_deduped() {
        let sections = vec![
            json!({ "title": "Listen again", "items": [{ "id": "a", "type": "track" }, { "id": "a", "type": "track" }] }),
            json!({ "title": "Quick picks", "items": [{ "id": "b", "type": "track" }, { "id": "p", "type": "playlist" }] }),
            json!({ "title": "listen again ", "items": [] }),
        ];
        let (rest, quick) = split_quick_picks(dedupe(sections));
        assert_eq!(rest.len(), 1);
        assert_eq!(items(&rest[0]).len(), 1);
        assert_eq!(quick, vec![json!({ "id": "b", "type": "track" })]);
    }

    #[test]
    fn wraps_on_spaces_and_lets_long_words_overflow() {
        let measure = |t: &str| t.chars().count() as f32;
        assert_eq!(
            wrap("All I Want for Christmas Is You", 16.0, measure),
            ["All I Want for", "Christmas Is You"]
        );
        assert_eq!(
            wrap("Supercalifragilistic x", 5.0, measure),
            ["Supercalifragilistic", "x"]
        );
    }

    #[test]
    fn backdrop_keeps_cover_centre_under_scrim() {
        let src = image::RgbImage::from_fn(40, 40, |x, _| {
            if x < 20 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 0, 255])
            }
        });
        let px = backdrop_pixels(&src, 400, 100, [10.0, 11.0, 16.0]);
        let s = px.as_slice();
        // lewa połowa czerwona, prawa niebieska; scrim słabnie w prawo, więc prawy brzeg jest jaśniejszy
        let left = s[50 * 400 + 20];
        let right = s[50 * 400 + 380];
        assert!(left.r > left.b && right.b > right.r);
        assert!(right.b as u32 > left.r as u32);
    }

    #[test]
    fn hidden_shelf_found_by_key_or_by_most_tracks() {
        let hidden = json!({
            "FEmusic_x::p": { "title": "Mixes" },
            "old title": { "title": "Old", "ids": ["a", "b", "c"] }
        });
        let keyed = json!({ "title": "Mixy", "more": { "browseId": "FEmusic_x", "params": "p" }, "items": [] });
        let renamed = json!({ "title": "Nowy tytuł", "items": [{ "id": "a" }, { "id": "b" }] });
        let other = json!({ "title": "Inna", "items": [{ "id": "a" }] });
        assert!(is_hidden(&hidden, &keyed));
        assert!(is_hidden(&hidden, &renamed));
        assert!(!is_hidden(&hidden, &other));
    }
}
