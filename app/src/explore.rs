//! Wpisy explore, for-you, charts, new-releases, moods-genres, mood:<browseId> i more:<browseId[::params]>
//! Tytuł nastroju i „Więcej” idzie w karcie z play::open_page, więc zostaje po „Wstecz”.
use crate::covers::{self, CoverKey, Size};
use crate::ui::{
    AppWindow, Card, Explore, GridRow, MenuItem, MoodGroup, MoodTile, Nav, Pages, Rack, ResultItem, Shelf,
    Theme,
};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::rc::Rc;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zenith_player_lib::{self as zp, cover_cache, innertube, prefs};

const CAROUSEL: i32 = 0;
const GRID: i32 = 1;
const LIST: i32 = 2;
const TRENDING: i32 = 3;
const HEAD: i32 = 4;
// strona ma co najmniej 12 pozycji, po trzy rzędy
const TRENDING_MIN: usize = 12;
const LIST_ROWS: usize = 4;
const WORLD: &str = "ZZ";
const NOTIFY_KEY: &str = "zenith_release_notify";
// odpowiedzi ostatnio otwartych stron: powrót pokazuje je od razu
const KEEP_PAGES: usize = 4;
// tyle „Dla ciebie” wraca bez liczenia od nowa: „Wstecz” nie tasuje półek, a pora dnia w miksach się zgadza
const MINE_FRESH: Duration = Duration::from_secs(600);
// tytuł półki rozpoznaje „Na czasie” we wszystkich językach
const TRENDING_WORDS: &str = "trending|trendy|chart|top|na czasie|przeboj|tendenc|tendanc|tendenz\
|angesagt|em alta|classific|classement|paradas";

struct RackData {
    kind: i32,
    title: String,
    strap: String,
    more: Value,
    items: Vec<Value>,
    video: bool,
    // pierwsza pozycja strony pagera; w liście pierwsza kolumna
    start: usize,
    // liczba z układu Slinta: karty strony, kolumny siatki, mieszczące się kolumny listy albo rzędu „Na czasie”
    fit: usize,
    thumb: f32,
    epoch: i32,
    dir: i32,
    near: bool,
    range: (usize, usize),
    // długa lista wchodzi na nową stronę na dwa razy, bo w jednej klatce trwa dłużej niż 5 ms
    half: bool,
    page: Rc<VecModel<Card>>,
    grid: Rc<VecModel<GridRow>>,
    grid_rows: Vec<Rc<VecModel<Card>>>,
    rows: Rc<VecModel<ResultItem>>,
}

impl RackData {
    fn new(kind: i32, s: &Value) -> Self {
        let items = s["items"].as_array().cloned().unwrap_or_default();
        let video = kind != LIST && !items.is_empty() && items.iter().all(wide);
        Self {
            kind,
            title: s["title"].as_str().unwrap_or("").into(),
            strap: zp::i18n::upper(s["strapline"].as_str().unwrap_or("")),
            more: s["more"].clone(),
            items,
            video,
            start: 0,
            fit: 0,
            thumb: 0.0,
            epoch: 0,
            dir: 0,
            near: true,
            range: (0, 0),
            half: false,
            page: Rc::new(VecModel::default()),
            grid: Rc::new(VecModel::default()),
            grid_rows: Vec::new(),
            rows: Rc::new(VecModel::default()),
        }
    }

    /// Podmiana w tym samym układzie: widok zostaje w oknie, więc swojej szerokości drugi raz nie poda.
    fn inherit(&mut self, old: &Self) {
        if self.kind != old.kind {
            return;
        }
        (self.fit, self.thumb, self.near, self.range, self.epoch) = (old.fit, old.thumb, old.near, old.range, old.epoch);
        let (total, per) = self.steps();
        self.start = old.start.min(total.saturating_sub(per));
    }

    // kolumny utworów rozciągają się na całą szerokość, gdy jest ich mniej niż miejsca
    fn cols(&self) -> usize {
        self.fit.min(self.items.len().div_ceil(LIST_ROWS)).max(1)
    }

    /// Kroki pagera całej półki i strony: pozycje, a w liście kolumny po cztery.
    fn steps(&self) -> (usize, usize) {
        match self.kind {
            LIST => (self.items.len().div_ceil(LIST_ROWS), self.cols()),
            TRENDING => (self.items.len(), TRENDING_MIN.max(self.fit * 3)),
            GRID => (self.items.len(), self.items.len()),
            _ => (self.items.len(), self.fit),
        }
    }

    fn visible(&self) -> &[Value] {
        if self.fit == 0 {
            return &[];
        }
        let (_, per) = self.steps();
        let (a, n) = match self.kind {
            LIST => (self.start * LIST_ROWS, per * LIST_ROWS),
            GRID => (0, per),
            _ => (self.start, per),
        };
        let n = if self.half { n.div_ceil(2) } else { n };
        let a = a.min(self.items.len());
        &self.items[a..(a + n).min(self.items.len())]
    }

    // okładki kart trzyma tylko półka przy widoku, a siatka tylko rzędy w zasięgu; małe miniatury list zawsze
    fn wants(&self, j: usize) -> bool {
        match self.kind {
            CAROUSEL => self.near,
            GRID => self.near && j >= self.range.0 && j < self.range.1,
            _ => true,
        }
    }

    fn key(&self, t: &Value, scale: f32) -> CoverKey {
        if self.kind == LIST || self.kind == TRENDING {
            let side = if self.kind == LIST { 50.0 } else { 44.0 };
            let px = (side * scale).round() as u32;
            return (covers::url(t, Size::Small), px, px, 100);
        }
        let w = (self.thumb * scale).round().max(1.0) as u32;
        let size = if scale >= 2.0 {
            Size::Big
        } else {
            Size::Medium
        };
        // teledysk w półce teledysków 16:9, a w mieszanej powiększony 1,34, żeby zgubić pasy
        let (h, zoom) = if self.video {
            ((w as f32 * 9.0 / 16.0).round() as u32, 100)
        } else {
            (w, if wide(t) { 134 } else { 100 })
        };
        (covers::url(t, size), w, h, zoom)
    }
}

fn wide(t: &Value) -> bool {
    t["cover"]
        .as_str()
        .is_some_and(|c| c.contains("i.ytimg.com/vi/"))
}

#[derive(Default)]
struct State {
    entry: String,
    gen: u64,
    racks: Vec<RackData>,
    covers: HashMap<CoverKey, Image>,
    pending: HashSet<CoverKey>,
    // zastępcze nuty: okładka nie doszła, więc następne wejście pyta o nią znowu
    holes: HashSet<CoverKey>,
    // okładki i karta strony opuszczonej przed chwilą: powrót ma je od pierwszej klatki
    aside: HashMap<CoverKey, Image>,
    aside_hero: Option<(Value, Image, Option<image::RgbImage>)>,
    // kiedy sieć ostatnio oddała stronę
    fresh: HashMap<String, Instant>,
    // pozycja karty Odkrywaj z listą i tytułem jej półki
    hero: Option<(Value, Vec<Value>, String)>,
    hero_box: (f32, f32, f32),
    // widoczne półki, które jeszcze dojdą, i czy zasłona czeka na nie ze zdjęciem strony
    unseen: usize,
    veiled: bool,
    hero_src: Option<image::RgbImage>,
    // chipy strony nastroju: tytuł i browseId
    chips: Vec<(String, String)>,
    groups: Vec<Value>,
    // wybrany kraj zostaje na czas działania aplikacji
    country: String,
    countries: Vec<String>,
    // premiery obserwowanych i stan sprawdzania
    follow: &'static str,
    own: Vec<Value>,
    pages: Vec<(String, Rc<Value>)>,
    // „Dla ciebie”: miksy, półki z historii i z konta, to, co przyszło ze źródeł jeszcze liczących,
    // oraz kiedy, w jakim języku i czy z kontem
    mine: [Vec<Value>; 3],
    mine_next: [Option<Vec<Value>>; 3],
    mine_at: Option<(Instant, String, bool)>,
    mine_place: Option<zp::kept::Place>,
    mine_job: Option<tokio::task::JoinHandle<()>>,
}

/// Tyle opuszczona strona wraca bez zmian: z okładkami i bez nowej odpowiedzi, która podmieniłaby kartę.
const SOON: Duration = Duration::from_secs(60);

thread_local! {
    static ST: Box<RefCell<State>> = Box::default();
    static RACKS: RefCell<Rc<VecModel<Rack>>> = RefCell::new(Rc::new(VecModel::default()));
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
    static FILL: slint::Timer = slint::Timer::default();
    // okno, którego klatka z nową półką jeszcze się nie złożyła, i czy na swoją klatkę czekają obrazy karty
    static BUSY: Cell<Option<isize>> = const { Cell::new(None) };
    static HERO_NEXT: Cell<bool> = const { Cell::new(false) };
}

/// Rozmiar karty i kolor, od których zależy jej tło; czyta je też wątek, który to tło liczy.
type Look = ((f32, f32, f32), slint::Color);
static LOOK: Mutex<Option<Look>> = Mutex::new(None);

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn lang() -> String {
    innertube::native_lang()
}

fn gen() -> u64 {
    ST.with(|s| s.borrow().gen)
}

fn racks() -> Rc<VecModel<Rack>> {
    RACKS.with(|m| m.borrow().clone())
}

/// Podmienia pozycje modelu; zmienia tylko inne, a przy innej liczbie kolumn dokłada albo zdejmuje koniec,
/// więc karty zostają i nie migają.
pub(crate) fn put<T: Clone + PartialEq + 'static>(m: &VecModel<T>, new: Vec<T>) {
    while m.row_count() > new.len() {
        m.remove(m.row_count() - 1);
    }
    for (j, v) in new.into_iter().enumerate() {
        match m.row_data(j) {
            None => m.push(v),
            Some(old) if old != v => m.set_row_data(j, v),
            _ => {}
        }
    }
}

fn card_of(t: &Value, cover: Option<Image>, video: bool) -> Card {
    let kind = t["type"].as_str().unwrap_or("");
    let artist = t["artist"].as_str().unwrap_or("");
    let sub = match t["note"].as_str().filter(|n| !n.is_empty()) {
        Some(n) if t.get("show").is_none() => format!("{artist} • {n}"),
        _ => artist.to_string() + &crate::episode::note(t, false),
    };
    Card {
        id: t["id"].as_str().unwrap_or("").into(),
        title: t["title"].as_str().unwrap_or("").into(),
        sub: sub.into(),
        explicit: t["explicit"].as_bool().unwrap_or(false),
        has_cover: cover.is_some(),
        cover: cover.unwrap_or_default(),
        round: kind == "artist" || kind == "profile",
        wide: video || wide(t),
    }
}

pub(crate) fn item_of(t: &Value, cover: Option<Image>) -> ResultItem {
    ResultItem {
        id: t["id"].as_str().unwrap_or("").into(),
        title: t["title"].as_str().unwrap_or("").into(),
        sub: t["artist"].as_str().unwrap_or("").into(),
        kind: t["type"].as_str().unwrap_or("").into(),
        badge: "".into(),
        explicit: t["explicit"].as_bool().unwrap_or(false),
        has_cover: cover.is_some(),
        cover: cover.unwrap_or_default(),
        ..ResultItem::default()
    }
}

fn row_of(r: &RackData) -> Rack {
    let (total, per) = r.steps();
    Rack {
        kind: r.kind,
        shelf: Shelf {
            title: r.title.as_str().into(),
            strap: r.strap.as_str().into(),
            more: !r.more.is_null(),
            video: r.video,
            page: ModelRc::from(r.page.clone()),
            can_prev: r.kind != GRID && r.start > 0,
            can_next: r.kind != GRID && per > 0 && r.start + per < total,
            epoch: r.epoch,
            dir: r.dir,
            pinned: false,
        },
        grid: ModelRc::from(r.grid.clone()),
        rows: ModelRc::from(r.rows.clone()),
        start: r.start as i32,
        cols: r.cols() as i32,
    }
}

/// Modele półki `i` z okładkami tego, co widać; brakujące idą do pobrania, a niepotrzebne zwalniają pamięć.
fn sync(w: &AppWindow, i: usize) {
    let scale = w.window().scale_factor();
    let mut wanted = Vec::new();
    let row = ST.with(|st| {
        let st = st.borrow();
        let r = st.racks.get(i)?;
        let mut cover = |j: usize, t: &Value| -> Option<Image> {
            if !r.wants(j) {
                return None;
            }
            let key = r.key(t, scale);
            let img = covers::sized(&st.covers, &key).or_else(|| st.aside.get(&key).cloned());
            if !st.covers.contains_key(&key) {
                wanted.push(key);
            }
            img
        };
        let vis = r.visible();
        match r.kind {
            CAROUSEL => put(
                &r.page,
                vis.iter()
                    .enumerate()
                    .map(|(j, t)| card_of(t, cover(j, t), r.video))
                    .collect(),
            ),
            LIST | TRENDING => put(
                &r.rows,
                vis.iter()
                    .enumerate()
                    .map(|(j, t)| item_of(t, cover(j, t)))
                    .collect(),
            ),
            GRID => {
                let cards: Vec<Card> = vis
                    .iter()
                    .enumerate()
                    .map(|(j, t)| card_of(t, cover(j, t), r.video))
                    .collect();
                let chunks: Vec<&[Card]> = cards.chunks(r.fit.max(1)).collect();
                let same = r.grid_rows.len() == chunks.len()
                    && r.grid_rows
                        .iter()
                        .zip(&chunks)
                        .all(|(m, c)| m.row_count() == c.len());
                if same {
                    for (m, c) in r.grid_rows.iter().zip(chunks) {
                        put(m, c.to_vec());
                    }
                } else {
                    return Some((row_of(r), Some(chunks.iter().map(|c| c.to_vec()).collect())));
                }
            }
            _ => {}
        }
        Some((row_of(r), None::<Vec<Vec<Card>>>))
    });
    let Some((row, rebuilt)) = row else { return };
    // nowa liczba kolumn siatki: rzędy od nowa, poza pożyczką stanu
    if let Some(chunks) = rebuilt {
        ST.with(|st| {
            let mut st = st.borrow_mut();
            let Some(r) = st.racks.get_mut(i) else { return };
            r.grid_rows = chunks
                .into_iter()
                .map(|c| Rc::new(VecModel::from(c)))
                .collect();
            let rows: Vec<GridRow> = r
                .grid_rows
                .iter()
                .map(|m| GridRow {
                    cards: ModelRc::from(m.clone()),
                })
                .collect();
            r.grid.set_vec(rows);
        });
    }
    let m = racks();
    if i < m.row_count() && m.row_data(i).as_ref() != Some(&row) {
        m.set_row_data(i, row);
    }
    for key in wanted {
        fetch_cover(key);
    }
    prune(scale);
}

fn prune(scale: f32) {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        let mut keep = HashSet::new();
        for r in &st.racks {
            for (j, t) in r.visible().iter().enumerate() {
                if r.wants(j) {
                    keep.insert(r.key(t, scale));
                }
            }
        }
        covers::keep(&mut st.covers, &keep);
    });
}

fn fetch_cover(key: CoverKey) {
    let known = ST.with(|st| {
        let st = &mut *st.borrow_mut();
        if let Some(img) = st.aside.remove(&key) {
            st.covers.insert(key.clone(), img);
            return true;
        }
        !st.pending.insert(key.clone())
    });
    if known {
        return;
    }
    let (url, cw, ch, zoom) = key.clone();
    let gen = gen();
    zp::rt::spawn(async move {
        let px = covers::cache_px((cw.max(ch) as f32 * zoom as f32 / 100.0) as u32);
        let (bytes, lost) = covers::get(px, url).await;
        let fitted = move || {
            let fit = bytes.and_then(|b| covers::fit(&b, cw, ch, zoom as f32 / 100.0));
            (fit.is_none(), fit.unwrap_or_else(|| covers::stub(cw, ch)))
        };
        let buf = zp::rt::heavy(fitted).await.ok();
        let _ = slint::invoke_from_event_loop(move || {
            ST.with(|st| st.borrow_mut().pending.remove(&key));
            let Some((hole, buf)) = buf.filter(|_| gen == self::gen()) else {
                return;
            };
            ST.with(|st| {
                let mut st = st.borrow_mut();
                if hole {
                    st.holes.insert(key.clone());
                }
                st.covers.insert(key.clone(), Image::from_rgb8(buf));
            });
            land(key.clone());
            if lost {
                covers::later(move || {
                    let again = ST.with(|st| {
                        let st = &mut *st.borrow_mut();
                        st.holes.remove(&key) && st.covers.remove(&key).is_some()
                    });
                    if again {
                        fetch_cover(key);
                    }
                });
            }
        });
    });
}

/// Okładki dochodzą po kilka naraz, więc półka składa się raz dla wszystkich, a nie po każdej.
fn land(key: CoverKey) {
    thread_local!(static LANDED: RefCell<Vec<CoverKey>> = const { RefCell::new(Vec::new()) });
    let first = LANDED.with(|l| {
        let mut l = l.borrow_mut();
        l.push(key);
        l.len() == 1
    });
    if first {
        let _ = slint::invoke_from_event_loop(|| {
            let keys = LANDED.with(RefCell::take);
            with_window(|w| place(w, &keys));
        });
    }
}

// odświeża półki, które czekają na te okładki
fn place(w: &AppWindow, keys: &[CoverKey]) {
    let scale = w.window().scale_factor();
    let hit: Vec<usize> = ST.with(|st| {
        let st = st.borrow();
        st.racks
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.visible()
                    .iter()
                    .enumerate()
                    .any(|(j, t)| r.wants(j) && keys.contains(&r.key(t, scale)))
            })
            .map(|(i, _)| i)
            .collect()
    });
    for i in hit {
        sync(w, i);
    }
    catch_up(w);
}

/// Okładki, które nie zdążyły na zdjęcie strony, wchodzą na jadącą warstwę od razu, a nie dopiero po wjeździe.
fn catch_up(w: &AppWindow) {
    let all = ST.with(|st| st.borrow().pending.is_empty());
    if all && !filling() && w.global::<Theme>().get_entering() && crate::veil::running() {
        crate::veil::view(w);
    }
}

/// Półka z odpowiedzi: „Na czasie” po tytule, reszta po układzie z YouTube.
fn kind_of(s: &Value, trending: bool) -> i32 {
    if trending {
        return TRENDING;
    }
    match s["layout"].as_str() {
        Some("list") => LIST,
        Some("grid") => GRID,
        _ => CAROUSEL,
    }
}

fn is_trending(title: &str) -> bool {
    let tl = title.to_lowercase();
    TRENDING_WORDS.split('|').any(|k| tl.contains(k))
}

/// Półka o powtórzonym tytule znika.
fn stable(sections: &[Value]) -> Vec<Value> {
    let mut seen = HashSet::new();
    sections
        .iter()
        .filter(|s| seen.insert(s["title"].as_str().unwrap_or("").trim().to_lowercase()))
        .cloned()
        .collect()
}

/// Czyści półki strony; nowy model tworzy widoki od nowa, więc półki wchodzą z animacją.
fn clear_racks(w: &AppWindow) {
    stop_filling();
    ST.with(|st| st.borrow_mut().racks.clear());
    let m = Rc::new(VecModel::default());
    RACKS.with(|r| *r.borrow_mut() = m.clone());
    w.global::<Explore>().set_racks(ModelRc::from(m));
}

/// Półki strony z jej odpowiedzi, już bez ukrytych i zablokowanych.
fn shelves_of(tab: &str, v: &Value) -> Vec<(i32, Value)> {
    let kind = |i: usize, s: &Value| {
        let top = match tab {
            "explore" => is_trending(s["title"].as_str().unwrap_or("")),
            "charts" => i == 0 && s["items"][0]["type"] == "track",
            _ => false,
        };
        kind_of(s, top)
    };
    let list = sections_of(if tab == "charts" { &v["sections"] } else { v });
    list.into_iter().enumerate().map(|(i, s)| (kind(i, &s), s)).collect()
}

/// Półki od `at` jak w `list`: ta sama po tytule zostaje z pagerem i bez animacji, nowa wchodzi, zbędna znika.
fn patch(w: &AppWindow, at: usize, list: &[(i32, Value)]) {
    stop_filling();
    let m = racks();
    for (n, (kind, s)) in list.iter().enumerate() {
        let i = at + n;
        let new = RackData::new(*kind, s);
        let found = ST.with(|st| st.borrow().racks[i..].iter().position(|r| r.title == new.title && r.kind == *kind));
        let Some(gap) = found else {
            m.insert(i, row_of(&new));
            ST.with(|st| st.borrow_mut().racks.insert(i, new));
            sync(w, i);
            continue;
        };
        ST.with(|st| {
            let mut st = st.borrow_mut();
            st.racks.drain(i..i + gap);
            let r = &mut st.racks[i];
            (r.items, r.strap, r.more, r.video) = (new.items, new.strap, new.more, new.video);
            let (total, per) = r.steps();
            r.start = r.start.min(total.saturating_sub(per));
        });
        for _ in 0..gap {
            m.remove(i);
        }
        sync(w, i);
    }
    let end = at + list.len();
    ST.with(|st| st.borrow_mut().racks.truncate(end));
    while m.row_count() > end {
        m.remove(end);
    }
}

/// Ukryty albo zablokowany znika z otwartej strony od razu, a przywrócony wraca na swoje miejsce.
pub fn refilter() {
    let (entry, country) = ST.with(|s| (s.borrow().entry.clone(), s.borrow().country.clone()));
    let tab = entry.split(':').next().unwrap_or("");
    let raw = match tab {
        "" | "moods-genres" => None,
        "for-you" => Some(Rc::new(mine())),
        "charts" => kept(&format!("charts:{country}")),
        _ => kept(&entry),
    };
    let own = tab == "new-releases";
    with_window(|w| {
        if own {
            show_own(w);
        }
        if let Some(raw) = raw {
            let list = shelves_of(tab, &raw);
            if tab == "explore" || tab == "for-you" {
                set_hero(w, list.first().map(|s| &s.1));
            }
            patch(w, usize::from(own), &list);
        }
    });
}

/// Inna zakładka na wierzchu: okładki i półki zwalniają pamięć, a powrót i tak przechodzi przez `open`.
pub fn hide(w: &AppWindow) {
    if ST.with(|s| std::mem::take(&mut s.borrow_mut().entry)).is_empty() {
        return;
    }
    reset(w);
}

fn reset(w: &AppWindow) {
    thread_local!(static FORGET: slint::Timer = slint::Timer::default());
    let ex = w.global::<Explore>();
    ST.with(|st| {
        let st = &mut *st.borrow_mut();
        st.gen += 1;
        let holes = std::mem::take(&mut st.holes);
        let mut covers = std::mem::take(&mut st.covers);
        covers.retain(|k, _| !holes.contains(k));
        if !covers.is_empty() {
            st.aside = covers;
        }
        if let Some((hero, ..)) = st.hero.take().filter(|_| ex.get_has_hero_cover()) {
            st.aside_hero = Some((hero["id"].clone(), ex.get_hero_cover(), st.hero_src.take()));
        }
        // odpowiedź sprzed resetu odpadnie na `gen`, więc okładkę trzeba móc pobrać jeszcze raz
        st.pending.clear();
        st.hero_src = None;
        if let Some(job) = st.mine_job.take() {
            job.abort();
        }
    });
    FORGET.with(|t| t.start(slint::TimerMode::SingleShot, SOON, || ST.with(|st| {
        let mut st = st.borrow_mut();
        (st.aside, st.aside_hero) = Default::default();
    })));
    ex.set_has_hero(false);
    ex.set_has_hero_bg(false);
    ex.set_has_hero_cover(false);
    ex.set_hero_cover(Image::default());
    ex.set_hero_bg(Image::default());
    clear_racks(w);
}

fn push_rack(w: &AppWindow, r: RackData) {
    let row = row_of(&r);
    let i = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.racks.push(r);
        st.racks.len() - 1
    });
    racks().push(row);
    sync(w, i);
}

fn set_rack(w: &AppWindow, i: usize, mut r: RackData) {
    ST.with(|st| {
        if let Some(old) = st.borrow_mut().racks.get_mut(i) {
            r.inherit(old);
            *old = r;
        }
    });
    sync(w, i);
}

/// Odpowiedź strony; wspólna z pamięcią stron, bo jej kopia przy otwarciu trwała milisekundy.
type Page = Result<Rc<Value>, String>;

fn remember(entry: &str, v: &Rc<Value>) {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.pages.retain(|(e, _)| e != entry);
        st.pages.push((entry.to_string(), v.clone()));
        let over = st.pages.len().saturating_sub(KEEP_PAGES);
        st.pages.drain(..over);
    });
}

fn kept(entry: &str) -> Option<Rc<Value>> {
    ST.with(|st| {
        st.borrow()
            .pages
            .iter()
            .find(|(e, _)| e == entry)
            .map(|(_, v)| v.clone())
    })
}

/// Odpowiedź strony z sieci; zapamiętana pokazuje się od razu, a ta sama po odświeżeniu nic nie zmienia.
fn fetch<F>(entry: &str, again: bool, fut: F, show: fn(&AppWindow, Page))
where
    F: Future<Output = Result<Value, String>> + Send + 'static,
{
    let gen = gen();
    let old = kept(entry);
    // pierwsze wejście w tym uruchomieniu: strona z poprzedniego, póki nie odpowie sieć
    let on_disk = again && !entry.starts_with("more:");
    let place = on_disk.then(|| zp::kept::place(&copy_name(entry)));
    let copy = (on_disk && old.is_none()).then(|| copy_name(entry));
    let copy = copy.map(|n| zp::rt::spawn(async move { zp::kept::load(&n).await }));
    if let Some(v) = old {
        with_window(|w| show(w, Ok(v)));
        let fresh = ST.with(|st| st.borrow().fresh.get(entry).is_some_and(|t| t.elapsed() < SOON));
        if !again || on_disk && fresh {
            return;
        }
    }
    let entry = entry.to_string();
    if let Some(copy) = copy {
        let entry = entry.clone();
        let _ = slint::spawn_local(async move {
            let Ok(Some(v)) = copy.await else { return };
            // szybsza sieć ma już nowszą stronę
            if gen == self::gen() && kept(&entry).is_none() {
                let v = Rc::new(v);
                remember(&entry, &v);
                with_window(|w| show(w, Ok(v)));
            }
        });
    }
    zp::rt::spawn(async move {
        // Odkrywaj bez sieci oddaje pustą listę, a nie błąd
        let res = fut.await.and_then(|v| if on_disk && v == json!([]) { Err(String::new()) } else { Ok(v) });
        if let (Some(place), Ok(v)) = (&place, &res) {
            zp::kept::save(place, v);
        }
        let _ = slint::invoke_from_event_loop(move || {
            if gen != self::gen() {
                return;
            }
            let res = res.map(Rc::new);
            if let Ok(v) = &res {
                ST.with(|st| st.borrow_mut().fresh.insert(entry.clone(), Instant::now()));
                if ST.with(|st| st.borrow().pages.iter().any(|(e, old)| *e == entry && old == v)) {
                    return;
                }
                remember(&entry, v);
            } else if kept(&entry).is_some() {
                return;
            }
            with_window(|w| show(w, res));
        });
    });
}

fn copy_name(entry: &str) -> String {
    format!("page:{entry}")
}

// po tym czasie pusty widok pokazuje komunikat, a spóźniona odpowiedź i tak go zastąpi
fn safety(secs: u64) {
    let gen = gen();
    slint::Timer::single_shot(Duration::from_secs(secs), move || {
        if gen != self::gen() {
            return;
        }
        with_window(|w| {
            let ex = w.global::<Explore>();
            if ex.get_state() == 0 {
                ex.set_state(2);
            }
        });
    });
}

/// Otwiera wpis historii z tej rodziny stron; wołane przez shell::show.
pub fn open(w: &AppWindow, entry: &str) {
    let (tab, arg) = entry.split_once(':').unwrap_or((entry, ""));
    reset(w);
    ST.with(|st| st.borrow_mut().entry = entry.to_string());
    let ex = w.global::<Explore>();
    ex.set_page(tab.into());
    ex.set_top_rev(ex.get_top_rev() + 1);
    ex.set_state(0);
    ex.set_stale(false);
    ex.set_note("".into());
    ex.set_show_heading(false);
    let live = arg.strip_prefix(LIVE).filter(|_| tab == "more");
    ex.set_live(live.is_some());
    ex.set_chip(-1);
    let title = crate::play::card(entry)
        .and_then(|c| c["title"].as_str().map(str::to_string))
        .unwrap_or_default();
    match tab {
        "explore" => {
            ex.set_heading("".into());
            safety(8);
            fetch(entry, true, innertube::explore_native(), show_explore);
        }
        "for-you" => {
            ex.set_heading(tr("forYou").into());
            load_mine(w);
        }
        "charts" => {
            ex.set_heading(tr("charts").into());
            ex.set_country("".into());
            load_charts(w);
        }
        "new-releases" => {
            ex.set_heading(tr("newReleases").into());
            ex.set_can_notify(!cfg!(target_os = "macos"));
            ex.set_notify(prefs::value(NOTIFY_KEY).as_deref() == Some("1"));
            load_releases(w);
        }
        "moods-genres" => {
            ex.set_heading(tr("moodsAndGenres").into());
            ex.set_state(1);
            fetch(entry, false, innertube::mood_groups_native(), show_groups);
        }
        "mood" => {
            ex.set_heading(title.as_str().into());
            show_chips(w, arg, &title);
            safety(8);
            let fut = innertube::mood_page_native(arg.to_string(), title);
            fetch(entry, false, fut, show_sections);
        }
        "more" if live.is_some() => {
            ex.set_heading(tr("liveRadio").into());
            safety(15);
            let query = live.unwrap_or("").trim_start_matches(':').to_string();
            let titles = ["liveRecent", "liveNear", "liveWorld"].map(tr);
            fetch(entry, true, zp::live::page(query, titles), show_live);
        }
        "more" => {
            ex.set_heading(title.as_str().into());
            safety(12);
            let fut = innertube::browse_sections_native(arg.to_string(), title);
            fetch(entry, false, fut, show_more);
        }
        _ => {}
    }
}

fn sections_of(v: &Value) -> Vec<Value> {
    zp::filters::Keep::now().sections(stable(v.as_array().map_or(&[][..], Vec::as_slice)))
}

fn show_explore(w: &AppWindow, res: Page) {
    show_shelves(w, "explore", &res.unwrap_or_default());
}

fn show_sections(w: &AppWindow, res: Page) {
    show_shelves(w, "mood", &res.unwrap_or_default());
}

fn show_shelves(w: &AppWindow, tab: &str, raw: &Value) {
    let list = shelves_of(tab, raw);
    if tab != "mood" {
        set_hero(w, list.first().map(|s| &s.1));
    }
    w.global::<Explore>().set_state(if list.is_empty() { 2 } else { 1 });
    fill(w, 0, list);
}

/// Następna półka wchodzi co 4 ms, a na szybkim ekranie po każdej złożonej klatce, bo dwie w jednej trwają ponad 5 ms.
fn beat(w: &AppWindow, quick: bool) {
    // okno bez klatek nie zatrzymuje półek
    FILL.with(|t| t.set_interval(Duration::from_millis(if quick { 8 } else { 4 })));
    #[cfg(windows)]
    if let Some(h) = crate::chrome::hwnd_of(w).filter(|_| quick) {
        i_slint_backend_winit::after_build(h.0 as isize, || {
            BUSY.set(None);
            FILL.with(|t| t.set_interval(Duration::ZERO));
        });
    }
    #[cfg(not(windows))]
    let _ = w;
}

/// Krój pisma spoza alfabetu łacińskiego system szuka za pierwszym razem 3 ms, więc dzieje się to w klatce przed półką.
/// Tytuł i wykonawca mają inną grubość, a każda to osobny plik i osobna klatka.
fn new_script(w: &AppWindow, shelf: &Value) -> bool {
    thread_local!(static KNOWN: RefCell<HashSet<(u32, i32)>> = RefCell::default());
    let th = w.global::<crate::ui::Theme>();
    [("title", th.get_fw_bold()), ("artist", th.get_fw_medium())].into_iter().any(|(key, weight)| {
        let texts = shelf["items"].as_array().into_iter().flatten().filter_map(|t| t[key].as_str());
        let text: String = KNOWN.with_borrow_mut(|known| {
            texts.flat_map(str::chars).filter(|&c| c > '\u{24f}' && known.insert((script(c), weight))).collect()
        });
        if text.is_empty() {
            return false;
        }
        w.set_probe_weight(weight);
        w.set_probe_text(text.into());
        w.get_probe_w();
        true
    })
}

/// Znaki chińskie i sylaby koreańskie zajmują wiele bloków po 256 znaków, a mają po jednym kroju.
fn script(c: char) -> u32 {
    match u32::from(c) {
        0x3400..=0x9fff => 0x34,
        0xac00..=0xd7af => 0xac,
        c => c >> 8,
    }
}

/// Półki nowej strony od `at`, po jednej na klatkę: klik nie czeka na całą, a zasłona pokazuje widoczne naraz.
fn fill(w: &AppWindow, at: usize, mut list: Vec<(i32, Value)>) {
    if ST.with(|st| st.borrow().racks.len()) > at {
        let hidden = filling();
        patch(w, at, &list);
        if hidden {
            crate::veil::view(w);
        }
        return;
    }
    let want = w.global::<Pages>().get_want();
    let tall = w.window().size().to_logical(w.window().scale_factor()).height;
    let end = crate::veil::page_area(w)[3] + want;
    let seen = above(end, tall, w.global::<Explore>().get_has_hero());
    let seen = seen.saturating_sub(at).clamp(1, list.len().max(1));
    let quick = crate::veil::quick(w);
    // bez zasłony puste miejsce byłoby widać, a przy „Wstecz” w głąb strony miejsce ma się zgadzać od razu
    let first = if want == 0.0 && crate::veil::running() { usize::from(!quick) } else { seen };
    let mut late = list.split_off(first.min(list.len())).into_iter();
    patch(w, at, &list);
    if late.len() == 0 {
        return;
    }
    ST.with(|st| {
        let mut st = st.borrow_mut();
        (st.unseen, st.veiled) = (seen - first, seen > first);
    });
    HERO_NEXT.set(false);
    let (mut shot, mut half) = (None, false);
    let next = move || {
        let mut open = false;
        with_window(|w| {
            open = true;
            beat(w, quick);
            if i_slint_backend_winit::holds_events() {
                return;
            }
            if quick && HERO_NEXT.take() {
                return w.window().request_redraw();
            }
            if shot.is_none() {
                if std::mem::take(&mut half) {
                    rest_of_last(w);
                } else {
                    if quick && late.as_slice().first().is_some_and(|(_, s)| new_script(w, s)) {
                        // samo szukanie kroju nic nie rysuje, a następna tura rusza po klatce
                        w.window().request_redraw();
                        return;
                    }
                    let Some((kind, s)) = late.next() else { return };
                    half = quick && matches!(kind, LIST | TRENDING);
                    push_rack(w, RackData { half, ..RackData::new(kind, &s) });
                }
                #[cfg(windows)]
                BUSY.set(crate::chrome::hwnd_of(w).filter(|_| quick).map(|h| h.0 as isize));
                if half {
                    return;
                }
                let last = ST.with(|st| {
                    let left = &mut st.borrow_mut().unseen;
                    std::mem::replace(left, left.saturating_sub(1)) == 1
                });
                shot = last.then(|| Instant::now() + Duration::from_millis(8));
                // na szybkim ekranie ostatnia półka maluje się obok, a zdjęcie bierze lekka klatka po niej
                if quick {
                    return;
                }
            }
            let ex = w.global::<Explore>();
            // okładka karty czyta się z dysku kilka ms; dłużej tekst na nią nie czeka
            if shot.is_some_and(|t| ex.get_has_hero_cover() || !ex.get_has_hero() || Instant::now() >= t) {
                shot = None;
                reveal(w);
            }
        });
        if !open || late.len() == 0 && shot.is_none() && !half {
            FILL.with(slint::Timer::stop);
        }
    };
    FILL.with(|t| t.start(slint::TimerMode::Repeated, Duration::from_millis(4), next));
    beat(w, quick);
}

/// Tyle najniższych półek sięga do `end` px strony; nad nimi bywa karta z przyciskami, a `tall` to wysokość okna.
fn above(end: f32, tall: f32, hero: bool) -> usize {
    let top = if hero && tall > 600.0 { (tall * 0.28).clamp(220.0, 320.0) + 86.0 } else { 0.0 };
    ((end - top) / 280.0).ceil() as usize
}

/// Strona pod zasłoną ma już treść, ale jeszcze nie całą widoczną.
pub fn filling() -> bool {
    ST.with(|st| st.borrow().veiled)
}

/// Wszystkie widoczne półki są w oknie, więc zasłona bierze ich zdjęcie; false, gdy już je ma.
fn reveal(w: &AppWindow) -> bool {
    let ready = ST.with(|st| {
        let st = &mut *st.borrow_mut();
        st.unseen == 0 && std::mem::take(&mut st.veiled)
    });
    if ready {
        crate::veil::view(w);
    }
    ready
}

/// Druga połowa listy, która weszła jako ostatnia.
fn rest_of_last(w: &AppWindow) {
    let last = ST.with(|st| {
        let racks = &mut st.borrow_mut().racks;
        if let Some(r) = racks.last_mut() {
            r.half = false;
        }
        racks.len()
    });
    if last > 0 {
        sync(w, last - 1);
    }
}

fn stop_filling() {
    FILL.with(slint::Timer::stop);
    BUSY.set(None);
    ST.with(|st| {
        let mut st = st.borrow_mut();
        (st.unseen, st.veiled) = (0, false);
        st.racks.iter_mut().for_each(|r| r.half = false);
    });
}

/// Obrazy karty w klatce bez nowej półki: razem trwały 9 ms, a na ekranie 200 Hz klatka ma 5 ms.
fn apart(f: impl FnOnce() + 'static) {
    HERO_NEXT.set(true);
    #[cfg(windows)]
    if let Some(h) = BUSY.get() {
        return i_slint_backend_winit::after_build(h, || slint::Timer::single_shot(Duration::ZERO, f));
    }
    f();
}

// strona „more” z tym adresem to stacje radiowe, a po dwukropku stoi szukana nazwa
const LIVE: &str = "live";

fn show_live(w: &AppWindow, res: Page) {
    let none = matches!(&res, Ok(v) if v.as_array().is_some_and(Vec::is_empty));
    show_sections(w, res);
    if none {
        let ex = w.global::<Explore>();
        ex.set_note(tr("liveNone").into());
        ex.set_state(1);
    }
}

fn ask_station(w: &AppWindow) {
    let field = crate::form::field("liveName", String::new(), String::new(), false);
    crate::form::show(w, crate::form::Kind::Stations, &Value::Null, tr("liveSearch"), vec![field]);
    let f = w.global::<crate::ui::Form>();
    f.set_left(tr("npCancel").into());
    f.set_ok(tr("liveSearch").into());
    f.set_open(true);
}

pub fn find_station(w: &AppWindow) {
    let name = crate::form::values().first().map(|t| t.trim().to_string()).unwrap_or_default();
    if !name.is_empty() {
        crate::form::close(w);
        go(&format!("more:{LIVE}:{name}"));
    }
}

fn show_more(w: &AppWindow, res: Page) {
    if res.is_err() {
        crate::toast::push(&tr("playlistOpenFailed"), crate::toast::Tone::Error);
    }
    let first = res
        .as_ref()
        .ok()
        .and_then(|v| v[0]["title"].as_str().map(str::to_string));
    let ex = w.global::<Explore>();
    let title = ex.get_heading();
    ex.set_show_heading(!title.is_empty() && first.is_none_or(|t| t != title.as_str()));
    show_sections(w, res);
}

fn mine() -> Value {
    ST.with(|s| json!(s.borrow().mine.concat()))
}

/// Trzy źródła liczą się naraz, a strona rośnie z każdym, które odpowie.
fn load_mine(w: &AppWindow) {
    let (lang, authed) = (lang(), innertube::native_signed_in());
    let fresh = ST.with(|s| {
        let s = s.borrow();
        let same = |(at, l, a): &(Instant, String, bool)| at.elapsed() < MINE_FRESH && *l == lang && *a == authed;
        s.mine_next.iter().all(Option::is_none) && s.mine_at.as_ref().is_some_and(same)
    });
    if fresh {
        return show_mine(w);
    }
    let gen = gen();
    let post = move |k: usize, data: Option<Vec<Value>>| {
        let _ = slint::invoke_from_event_loop(move || mine_arrived(gen, k, data));
    };
    let job = zp::rt::spawn(async move {
        zp::rt::spawn(async move {
            let shelf = zp::rt::spawn_blocking(crate::recs::own_mix_shelf).await.ok().flatten();
            post(0, Some(shelf.into_iter().collect()));
            post(0, None);
        });
        zp::rt::spawn(async move {
            post(1, Some(crate::recs::local_recs().await));
            post(1, None);
        });
        crate::recs::for_you(|data| post(2, Some(data))).await;
        post(2, None);
    });
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.mine = Default::default();
        s.mine_next = [const { Some(Vec::new()) }; 3];
        s.mine_at = Some((Instant::now(), lang, authed));
        s.mine_place = Some(zp::kept::place(&copy_name("for-you")));
        s.mine_job = Some(job);
    });
    let copy = zp::rt::spawn(async { zp::kept::load(&copy_name("for-you")).await });
    let _ = slint::spawn_local(async move {
        let Some(copy) = copy.await.ok().flatten().filter(|_| gen == self::gen()) else { return };
        let copy: [Vec<Value>; 3] = serde_json::from_value(copy).unwrap_or_default();
        ST.with(|s| {
            let s = &mut *s.borrow_mut();
            for (k, old) in copy.into_iter().enumerate() {
                // szybsze źródło ma już nowszą półkę
                if s.mine_next[k].as_ref().is_some_and(Vec::is_empty) {
                    s.mine[k] = old;
                }
            }
        });
        with_window(show_mine);
    });
}

/// Półki z poprzedniego razu stoją, aż źródło policzy wszystko, a bez sieci zostają; bez nich strona rośnie.
fn mine_put(shown: &mut Vec<Value>, next: &mut Option<Vec<Value>>, data: Option<Vec<Value>>, offline: bool) {
    let so_far = next.take().unwrap_or_default();
    match data {
        Some(d) => {
            if *shown == so_far {
                shown.clone_from(&d);
            }
            *next = Some(d);
        }
        None if so_far.is_empty() && offline => {}
        None => *shown = so_far,
    }
}

// `None` to koniec źródła; pusta strona to dopiero trzy puste źródła
fn mine_arrived(gen: u64, k: usize, data: Option<Vec<Value>>) {
    if gen != self::gen() {
        return;
    }
    let offline = crate::net::offline();
    ST.with(|s| {
        let s = &mut *s.borrow_mut();
        mine_put(&mut s.mine[k], &mut s.mine_next[k], data, offline);
        let done = s.mine_next.iter().all(Option::is_none) && s.mine.iter().any(|m| !m.is_empty());
        if let Some(place) = s.mine_place.take_if(|_| done && !offline) {
            zp::kept::save(&place, &json!(s.mine));
        }
    });
    with_window(show_mine);
}

fn show_mine(w: &AppWindow) {
    let offline = crate::net::offline();
    let ready = ST.with(|s| {
        let mut s = s.borrow_mut();
        let done = s.mine_next.iter().all(Option::is_none);
        let empty = s.mine.iter().all(Vec::is_empty);
        // bez sieci strona jest pusta albo z poprzedniego razu, a po jej powrocie ma się wczytać
        if done && (empty || offline) {
            s.mine_at = None;
        }
        done || !empty
    });
    w.global::<Explore>().set_offline(offline);
    if ready {
        show_shelves(w, "for-you", &mine());
    }
}

/// Karta z pierwszej pozycji pierwszej półki; ta sama po odświeżeniu nie rysuje się od nowa.
fn set_hero(w: &AppWindow, section: Option<&Value>) {
    let hero = section.and_then(|s| {
        let list = s["items"].as_array()?;
        Some((list.first()?.clone(), list.clone(), s["title"].as_str()?.to_string()))
    });
    let same = ST.with(|s| {
        let old = std::mem::replace(&mut s.borrow_mut().hero, hero.clone());
        old.map(|h| (h.0, h.2)) == hero.map(|h| (h.0, h.2))
    });
    if !same {
        show_hero(w);
    }
}

fn show_hero(w: &AppWindow) {
    let ex = w.global::<Explore>();
    let Some((hero, _, title)) = ST.with(|s| s.borrow().hero.clone()) else {
        ex.set_has_hero(false);
        return;
    };
    ex.set_has_hero(true);
    let eyebrow = if ex.get_page() == "for-you" { title } else { tr("featured") };
    ex.set_hero_eyebrow(zp::i18n::upper(&eyebrow).into());
    ex.set_hero_id(hero["id"].as_str().unwrap_or("").into());
    ex.set_hero_artist(hero["artist"].as_str().unwrap_or("").into());
    ex.set_hero_play(crate::play::hero_label(&hero).into());
    ex.set_hero_explicit(hero["explicit"].as_bool().unwrap_or(false));
    hero_lines(w);
    let side = (240.0 * w.window().scale_factor()).round() as u32;
    let big = covers::url(&hero, Size::Big);
    let small = covers::url(&hero, Size::Small);
    let id = hero["id"].clone();
    let was = ST.with(|s| s.borrow_mut().aside_hero.take_if(|a| a.0 == id));
    if let Some((_, cover, src)) = was {
        ex.set_has_hero_cover(true);
        ex.set_hero_cover(cover);
        ST.with(|s| s.borrow_mut().hero_src = src);
        return hero_backdrop(w);
    }
    let gen = gen();
    hero_look(w);
    zp::rt::spawn(async move {
        let cover = match cover_cache::get(covers::cache_px(side), big).await {
            Ok(b) => zp::rt::heavy(move || covers::fit(&b, side, side, 1.0))
                .await
                .ok()
                .flatten(),
            Err(_) => None,
        };
        let backdrop = match cover_cache::get(cover_cache::BACKDROP_PX, small).await {
            Ok(b) => zp::rt::heavy(move || {
                let src = image::load_from_memory(&b).ok()?.into_rgb8();
                Some(beside(src))
            })
            .await
            .ok()
            .flatten(),
            Err(_) => None,
        };
        let _ = slint::invoke_from_event_loop(move || {
            apart(move || {
                // na „Dla ciebie” kolejne źródło potrafi zmienić kartę, zanim dojdzie okładka poprzedniej
                if gen == self::gen() && ST.with(|s| s.borrow().hero.as_ref().is_some_and(|h| h.0["id"] == id)) {
                    with_window(|w| hero_art(w, cover, backdrop));
                }
            });
        });
    });
}

/// Tło karty policzone poza wątkiem okna, z rozmiarem i kolorem z tej chwili.
type Backdrop = (image::RgbImage, Option<Look>, Option<SharedPixelBuffer<Rgb8Pixel>>);

fn beside(src: image::RgbImage) -> Backdrop {
    let look = *LOOK.lock().unwrap_or_else(|p| p.into_inner());
    let px = look.and_then(|(size, bg)| crate::home::hero_pixels(Some(&src), size, bg));
    (src, look, px)
}

fn hero_art(w: &AppWindow, cover: Option<SharedPixelBuffer<Rgb8Pixel>>, backdrop: Option<Backdrop>) {
    let ex = w.global::<Explore>();
    ex.set_has_hero_cover(cover.is_some());
    if let Some(c) = cover {
        ex.set_hero_cover(Image::from_rgb8(c));
    }
    let done = backdrop.and_then(|(src, look, px)| {
        ST.with(|s| s.borrow_mut().hero_src = Some(src));
        // okno mogło w tym czasie zmienić szerokość albo motyw
        px.filter(|_| look == Some(hero_look(w)))
    });
    match done {
        Some(px) => set_backdrop(w, Some(px)),
        None => hero_backdrop(w),
    }
    if !reveal(w) && ex.get_has_hero_cover() {
        catch_up(w);
    }
}

fn hero_lines(w: &AppWindow) {
    let (bw, _, size) = ST.with(|s| s.borrow().hero_box);
    let Some(title) = ST.with(|s| {
        s.borrow()
            .hero
            .as_ref()
            .map(|h| h.0["title"].as_str().unwrap_or("").to_string())
    }) else {
        return;
    };
    if size <= 0.0 {
        return;
    }
    w.global::<Explore>().set_hero_lines(crate::home::title_lines(w, &title, bw, size));
}

fn hero_look(w: &AppWindow) -> Look {
    let look = (ST.with(|s| s.borrow().hero_box), w.global::<Theme>().get_night().bg);
    *LOOK.lock().unwrap_or_else(|p| p.into_inner()) = Some(look);
    look
}

fn hero_backdrop(w: &AppWindow) {
    let (size, bg) = hero_look(w);
    set_backdrop(w, ST.with(|s| crate::home::hero_pixels(s.borrow().hero_src.as_ref(), size, bg)));
}

fn set_backdrop(w: &AppWindow, px: Option<SharedPixelBuffer<Rgb8Pixel>>) {
    let ex = w.global::<Explore>();
    ex.set_has_hero_bg(px.is_some());
    if let Some(px) = px {
        ex.set_hero_bg(Image::from_rgb8(px));
    }
}

fn play_hero() {
    if let Some((t, list, title)) = ST.with(|s| s.borrow().hero.clone()) {
        crate::play::item(&t, &list, &title, true);
    }
}


fn load_charts(w: &AppWindow) {
    let country = ST.with(|s| s.borrow().country.clone());
    let entry = format!("charts:{country}");
    let ex = w.global::<Explore>();
    // inny kraj: stare listy zostają półprzezroczyste do odpowiedzi
    if !ST.with(|s| s.borrow().racks.is_empty()) {
        ex.set_stale(true);
    }
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.gen += 1;
        st.pending.clear();
    });
    fetch(&entry, true, innertube::charts_native(country), show_charts);
}

fn show_charts(w: &AppWindow, res: Page) {
    let ex = w.global::<Explore>();
    ex.set_stale(false);
    let page = match res {
        Ok(p) => p,
        Err(e) => {
            zp::diag::warn(format!("[app] charts: {e}"));
            clear_racks(w);
            ex.set_state(2);
            return;
        }
    };
    let countries: Vec<String> = page["countries"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| c.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let shown = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.countries = countries;
        let picked = st.country.clone();
        if picked.is_empty() {
            page["country"].as_str().unwrap_or("").to_string()
        } else {
            picked
        }
    });
    ex.set_country(country_name(&shown).into());
    fill(w, 0, shelves_of("charts", &page));
    ex.set_state(1);
}

fn country_name(code: &str) -> String {
    match code {
        "" => String::new(),
        WORLD => tr("chartsWorld"),
        c => crate::icu::country(c, &lang()),
    }
}

fn pick_country(w: &AppWindow, anchor: [f32; 4]) {
    let (all, picked) = ST.with(|s| {
        let s = s.borrow();
        (s.countries.clone(), s.country.clone())
    });
    let current = w.global::<Explore>().get_country();
    let mut named: Vec<(String, String)> = all
        .iter()
        .filter(|c| c.as_str() != WORLD)
        .map(|c| (c.clone(), country_name(c)))
        .collect();
    crate::icu::sort(&lang(), &mut named);
    if all.iter().any(|c| c == WORLD) {
        named.insert(0, (WORLD.into(), country_name(WORLD)));
    }
    let items = named
        .into_iter()
        .map(|(code, label)| MenuItem {
            mark: if picked.is_empty() {
                label.as_str() == current.as_str()
            } else {
                code == picked
            },
            key: code.into(),
            section: "".into(),
            label: label.into(),
            hint: "".into(),
            danger: false,
        })
        .collect();
    // lista ma się równać do prawej, a menu.rs kładzie lewą krawędź; 200 px to jej minimalna szerokość
    let wide = anchor[2].max(200.0);
    let anchor = [anchor[0] + anchor[2] - wide, anchor[1], wide, anchor[3]];
    crate::menu::open(w, "country", anchor, items, |w, code| {
        ST.with(|s| s.borrow_mut().country = code.to_string());
        load_charts(w);
    });
}


/// Obok subskrypcji konta także przypięci i zapisani bez konta.
fn followed() -> Vec<Value> {
    let mut extra = crate::library::shelf()["pins"].as_array().cloned().unwrap_or_default();
    extra.extend(crate::library::guest_saved());
    extra
}

/// Powiadomienia o premierach: silnik sprawdza je sam, ale musi najpierw znać obserwowanych.
pub fn watch_releases() {
    if prefs::value(NOTIFY_KEY).as_deref() != Some("1") {
        return;
    }
    let extra = followed();
    zp::rt::spawn(async move {
        if let Err(e) = innertube::follow_artists_native(extra).await {
            zp::diag::warn(format!("[app] releases: {e}"));
        }
    });
}

/// Język albo region: strony z pamięci są w starym.
pub fn forget_pages() {
    ST.with(|st| st.borrow_mut().pages.clear());
}

fn load_releases(w: &AppWindow) {
    ST.with(|st| st.borrow_mut().follow = "checking");
    show_own(w);
    fetch(
        "new-releases",
        true,
        innertube::new_releases_native(),
        show_releases,
    );
    let gen = gen();
    let extra = followed();
    let follow = async move {
        let n = innertube::follow_artists_native(extra).await?;
        let own = innertube::releases::releases_list()?;
        let _ = slint::invoke_from_event_loop(move || own_arrived(gen, own, None));
        if n > 0 {
            innertube::releases::releases_check().await?;
        }
        let own = innertube::releases::releases_list()?;
        Ok::<_, String>((own, if n > 0 { "done" } else { "none" }))
    };
    zp::rt::spawn(async move {
        let res = follow.await;
        let _ = slint::invoke_from_event_loop(move || match res {
            Ok((own, state)) => own_arrived(gen, own, Some(state)),
            Err(e) => {
                zp::diag::warn(format!("[app] releases: {e}"));
                own_arrived(gen, Vec::new(), Some("failed"));
            }
        });
    });
}

/// Silnik znalazł nowości obserwowanych; otwarta strona pokazuje je od razu.
pub fn releases_changed() {
    let gen = gen();
    if ST.with(|st| st.borrow().entry != "new-releases") {
        return;
    }
    zp::rt::spawn_blocking(move || {
        if let Ok(own) = innertube::releases::releases_list() {
            let _ = slint::invoke_from_event_loop(move || own_arrived(gen, own, None));
        }
    });
}

fn own_arrived(gen: u64, own: Vec<Value>, state: Option<&'static str>) {
    if gen != self::gen() {
        return;
    }
    ST.with(|st| {
        let mut st = st.borrow_mut();
        // błąd sprawdzania nie kasuje premier, które już przyszły
        if state != Some("failed") || !own.is_empty() {
            st.own = own;
        }
        if let Some(s) = state {
            st.follow = s;
        }
    });
    with_window(show_own);
}

/// rodzaj i dzień w dopisku, osobno od wykonawcy.
fn release_card(r: &Value, now_ms: i64) -> Value {
    let mut t = r.clone();
    let released = r["released"].as_i64().unwrap_or(0);
    let when = crate::ago::ago_at(released, &lang(), now_ms, crate::ago::local_offset());
    let kind = r["kind"].as_str().unwrap_or("");
    let note: Vec<&str> = [kind, when.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    t["note"] = json!(note.join(" • "));
    if let Some(o) = t.as_object_mut() {
        o.remove("kind");
        o.remove("released");
    }
    t
}

fn show_own(w: &AppWindow) {
    let (own, follow) = ST.with(|s| {
        let s = s.borrow();
        (s.own.clone(), s.follow)
    });
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let keep = zp::filters::Keep::now();
    let cards: Vec<Value> = own.iter().filter(|r| keep.track(r, None)).map(|r| release_card(r, now)).collect();
    let section = json!({ "title": tr("releasesFollowed"), "items": cards });
    let rack = RackData::new(
        if cards.is_empty() {
            HEAD
        } else {
            kind_of(&section, false)
        },
        &section,
    );
    let status = match follow {
        "checking" => tr("releasesChecking"),
        "none" => tr("releasesNone"),
        "done" if cards.is_empty() => tr("releasesNothing"),
        "failed" if cards.is_empty() => tr("releasesFailed"),
        _ => String::new(),
    };
    w.global::<Explore>().set_note(status.into());
    if ST.with(|s| s.borrow().racks.is_empty()) {
        push_rack(w, rack);
    } else {
        set_rack(w, 0, rack);
    }
}

fn show_releases(w: &AppWindow, res: Page) {
    // błąd to pusta lista, nie szkielet
    fill(w, 1, shelves_of("new-releases", &res.unwrap_or_default()));
    w.global::<Explore>().set_state(1);
}

fn toggle_notify(w: &AppWindow) {
    let ex = w.global::<Explore>();
    let on = !ex.get_notify();
    ex.set_notify(on);
    let v = if on { "1" } else { "0" };
    prefs::put_later(NOTIFY_KEY, v);
}


fn show_groups(w: &AppWindow, res: Page) {
    let groups = res
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let rows: Vec<MoodGroup> = groups
        .iter()
        .map(|g| {
            let tiles: Vec<MoodTile> = g["items"]
                .as_array()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .map(|c| MoodTile {
                    title: c["title"].as_str().unwrap_or("").into(),
                    color: hex(c["color"].as_str().unwrap_or("")),
                })
                .collect();
            MoodGroup {
                title: g["title"].as_str().unwrap_or("").into(),
                tiles: ModelRc::new(VecModel::from(tiles)),
            }
        })
        .collect();
    ST.with(|s| s.borrow_mut().groups = groups);
    let ex = w.global::<Explore>();
    // bez kategorii szkielet migałby bez końca
    ex.set_state(if rows.is_empty() { 2 } else { 1 });
    ex.set_groups(ModelRc::new(VecModel::from(rows)));
}

fn hex(c: &str) -> slint::Color {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0x9e9e9e);
    slint::Color::from_rgb_u8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn open_tile(g: usize, i: usize) {
    let cat = ST.with(|s| s.borrow().groups.get(g).map(|g| g["items"][i].clone()));
    let Some(cat) = cat.filter(|c| c["browseId"].is_string()) else {
        return;
    };
    let id = cat["browseId"].as_str().unwrap_or("");
    crate::play::open_page(format!("mood:{id}"), Some(json!({ "title": cat["title"] })));
}

// (id, nazwa angielska) z MOODS_AND_MOMENTS; klucz tekstu
const MOODS: [(&str, &str); 12] = [
    ("chill", "Chill"),
    ("christmas", "Christmas"),
    ("commute", "Commute"),
    ("energize", "Energize"),
    ("feelgood", "Feel good"),
    ("focus", "Focus"),
    ("gaming", "Gaming"),
    ("party", "Party"),
    ("romance", "Romance"),
    ("sad", "Sad"),
    ("sleep", "Sleep"),
    ("workout", "Workout"),
];

// chip z Głównej ma w params stały numer (tu „wybrany” w base64), a jego nazwa zależy od języka konta
const CHIP_MOODS: [(&str, &str); 10] = [
    ("SgQIBxAD", "chill"),
    ("SgQIBRAD", "sleep"),
    ("SgQIChAD", "sad"),
    ("SgQIDRAD", "romance"),
    ("SgQICRAD", "energize"),
    ("SgQICBAD", "feelgood"),
    ("SgQIAxAD", "commute"),
    ("SgQIDhAD", "party"),
    ("SgQIBBAD", "workout"),
    ("SgQIBhAD", "focus"),
];

fn mood_label(id: &str, english: &str) -> String {
    let key = if id == "feelgood" { "feelGood" } else { id };
    let own = tr(key);
    if own.is_empty() || own == key {
        english.to_string()
    } else {
        own
    }
}

/// Gość dostaje stronę kategorii, która ma więcej pozycji niż kanał chipu.
pub fn chip_target(params: &str, authed: bool) -> String {
    let mood = CHIP_MOODS.iter().find(|m| params.contains(m.0));
    match mood.and_then(|m| innertube::mood_browse_id(m.1)) {
        Some(id) if !authed => id,
        _ => format!("FEmusic_home::{params}"),
    }
}

/// Chipy Głównej, a bez nich pierwsze 10 nastrojów ze sztywnej listy.
fn show_chips(w: &AppWindow, browse_id: &str, title: &str) {
    let authed = innertube::native_signed_in();
    let mut chips: Vec<(String, String)> = crate::home::chips()
        .iter()
        .map(|(t, p)| (t.clone(), chip_target(p, authed)))
        .collect();
    if chips.is_empty() {
        chips = MOODS[..10]
            .iter()
            .filter_map(|(id, en)| Some((mood_label(id, en), innertube::mood_browse_id(id)?)))
            .collect();
    }
    // „Relax” i kafel „Chill” otwierają tę samą kategorię, ale podświetlony chip z inną nazwą myli
    let active = chips
        .iter()
        .position(|(t, id)| id == browse_id && (title.is_empty() || t == title));
    let ex = w.global::<Explore>();
    let names: Vec<slint::SharedString> = chips.iter().map(|c| c.0.as_str().into()).collect();
    ex.set_chips(ModelRc::new(VecModel::from(names)));
    ex.set_chip(active.map_or(-1, |i| i as i32));
    ST.with(|s| s.borrow_mut().chips = chips);
}

/// Chip Głównej otwiera stronę nastroju.
pub fn open_chip(title: &str, params: &str) {
    let id = chip_target(params, innertube::native_signed_in());
    crate::play::open_page(format!("mood:{id}"), Some(json!({ "title": title })));
}

/// Siatka nastrojów, playlista, kanał albo strona „Więcej”.
pub fn open_more(more: &Value, title: &str) {
    let Some(browse) = more["browseId"].as_str() else {
        return;
    };
    if browse == "FEmusic_moods_and_genres" {
        go("moods-genres");
        return;
    }
    // playlista z „Więcej” (np. „Teledyski”) ładuje się bez params, które dotyczą widoku kanału
    let id = match more["params"].as_str() {
        Some(p) if !browse.starts_with("VL") => format!("{browse}::{p}"),
        _ => browse.to_string(),
    };
    let card = json!({ "id": id, "type": "playlist", "title": title, "artist": "", "cover": "" });
    // kanał z params („Występy na żywo”) to zwykła siatka, a sam kanał to strona wykonawcy
    let entry = if browse.starts_with("VL") {
        format!("collection:{id}")
    } else if id.starts_with("UC") && !id.contains("::") {
        format!("browse:{id}")
    } else {
        format!("more:{id}")
    };
    crate::play::open_page(entry, Some(card));
}

fn go(tab: &str) {
    let tab = tab.to_string();
    with_window(move |w| w.global::<Nav>().invoke_go(tab.into()));
}

/// Karta albo wiersz półki dla menu utworu.
pub fn track_at(i: usize, j: usize) -> Option<Value> {
    ST.with(|st| st.borrow().racks.get(i)?.visible().get(j).cloned())
}

pub fn hero() -> Option<Value> {
    ST.with(|st| st.borrow().hero.as_ref().map(|h| h.0.clone()))
}

fn on_open(i: usize, j: usize, play: bool) {
    let picked = ST.with(|st| {
        let st = st.borrow();
        let r = st.racks.get(i)?;
        let t = r.visible().get(j)?.clone();
        Some((t, r.items.clone(), r.title.clone()))
    });
    if let Some((t, list, title)) = picked {
        crate::play::row(&t, &list, &title, play);
    }
}

fn on_more(i: usize) {
    let picked = ST.with(|st| {
        let st = st.borrow();
        st.racks.get(i).map(|r| (r.more.clone(), r.title.clone()))
    });
    if let Some((more, title)) = picked {
        open_more(&more, &title);
    }
}

fn on_layout(i: usize, fit: usize, thumb: f32) {
    let changed = ST.with(|st| {
        let mut st = st.borrow_mut();
        let r = st.racks.get_mut(i)?;
        // zob. home::on_layout
        let same = r.fit == fit && r.thumb > 0.0;
        let changed = !same || (r.thumb - thumb).abs() > 0.01;
        r.fit = fit;
        r.thumb = thumb;
        // początek strony nie wychodzi poza ostatnią pełną stronę
        let (total, per) = r.steps();
        r.start = r.start.min(total.saturating_sub(per));
        changed.then_some(same)
    });
    let Some(same) = changed else { return };
    let fit = move || with_window(|w| sync(w, i));
    if same {
        crate::stretch::settle(("explore", i), fit);
    } else {
        fit();
    }
}

fn on_turn(i: usize, delta: i32) {
    let moved = ST.with(|st| {
        let mut st = st.borrow_mut();
        let Some(r) = st.racks.get_mut(i) else {
            return false;
        };
        let (total, per) = r.steps();
        let next = crate::rows::turn(r.start, delta, per, total);
        if next == r.start {
            return false;
        }
        r.start = next;
        r.epoch += 1;
        r.dir = delta.signum();
        true
    });
    if moved {
        with_window(|w| sync(w, i));
    }
}

fn on_near(i: usize, near: bool) {
    let changed = ST.with(|st| {
        let mut st = st.borrow_mut();
        let Some(r) = st.racks.get_mut(i) else {
            return false;
        };
        std::mem::replace(&mut r.near, near) != near
    });
    if changed {
        with_window(|w| sync(w, i));
    }
}

fn on_range(i: usize, from: usize, to: usize) {
    let changed = ST.with(|st| {
        let mut st = st.borrow_mut();
        let Some(r) = st.racks.get_mut(i) else {
            return false;
        };
        std::mem::replace(&mut r.range, (from, to)) != (from, to)
    });
    if changed {
        with_window(|w| sync(w, i));
    }
}

fn retry(w: &AppWindow) {
    let entry = ST.with(|s| s.borrow().entry.clone());
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.pages.retain(|(e, _)| *e != entry);
        s.mine_at = None;
    });
    open(w, &entry);
}

/// Po zmianie skali ekranu okładki i tło karty trzeba policzyć od nowa.
pub fn rescale(w: &AppWindow) {
    let n = ST.with(|s| s.borrow().racks.len());
    for i in 0..n {
        sync(w, i);
    }
    hero_backdrop(w);
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let ex = w.global::<Explore>();
    ex.on_layout(|i, fit, thumb| on_layout(i as usize, fit.max(1) as usize, thumb));
    ex.on_turn(|i, d| on_turn(i as usize, d));
    ex.on_open(|i, j, play| on_open(i as usize, j as usize, play));
    ex.on_more_of(|i| on_more(i as usize));
    ex.on_near(|i, near| on_near(i as usize, near));
    ex.on_range(|i, a, b| on_range(i as usize, a.max(0) as usize, b.max(0) as usize));
    ex.on_go(|tab| go(&tab));
    let weak = w.as_weak();
    ex.on_ask_station(move || weak.upgrade().iter().for_each(ask_station));
    ex.on_pick_chip(|i| {
        let chip = ST.with(|s| s.borrow().chips.get(i as usize).cloned());
        if let Some((title, id)) = chip {
            crate::play::open_page(format!("mood:{id}"), Some(json!({ "title": title })));
        }
    });
    ex.on_tile(|g, i| open_tile(g as usize, i as usize));
    let weak = w.as_weak();
    ex.on_pick_country(move |x, y, cw, ch| {
        if let Some(w) = weak.upgrade() {
            pick_country(&w, [x, y, cw, ch]);
        }
    });
    let weak = w.as_weak();
    ex.on_toggle_notify(move || {
        if let Some(w) = weak.upgrade() {
            toggle_notify(&w);
        }
    });
    let weak = w.as_weak();
    ex.on_retry(move || {
        if let Some(w) = weak.upgrade() {
            retry(&w);
        }
    });
    ex.on_play_hero(play_hero);
    ex.on_hero_size(|bw, bh, size| {
        let old = ST.with(|s| std::mem::replace(&mut s.borrow_mut().hero_box, (bw, bh, size)));
        with_window(|w| {
            if (old.0 - bw).abs() > 0.5 || (old.2 - size).abs() > 0.01 {
                hero_lines(w);
            }
        });
        if (old.0 - bw).abs() > 0.5 || (old.1 - bh).abs() > 0.5 {
            crate::stretch::settle(("explore hero", 0), || with_window(hero_backdrop));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_times_shelves_stay_until_their_source_is_done() {
        let l = |s: &str| s.chars().map(|c| json!(c.to_string())).collect::<Vec<_>>();
        let run = |copy: &str, offline: bool| {
            let (mut shown, mut next) = (l(copy), Some(Vec::new()));
            let mut seen = Vec::new();
            for data in [Some(l("a")), Some(l("ab")), None] {
                mine_put(&mut shown, &mut next, data.filter(|_| !offline), offline);
                seen.push(shown.clone());
            }
            seen
        };
        assert_eq!(run("", false), [l("a"), l("ab"), l("ab")]);
        assert_eq!(run("xy", false), [l("xy"), l("xy"), l("ab")]);
        assert_eq!(run("xy", true), [l("xy"), l("xy"), l("xy")]);
    }

    fn shelf(n: usize, layout: Option<&str>) -> RackData {
        let items: Vec<Value> = (0..n).map(|i| json!({ "id": i.to_string() })).collect();
        let mut s = json!({ "title": "x", "items": items });
        if let Some(l) = layout {
            s["layout"] = json!(l);
        }
        RackData::new(kind_of(&s, false), &s)
    }

    #[test]
    fn the_first_frame_holds_every_shelf_in_the_window() {
        assert_eq!(above(935.0, 1080.0, true), 2, "karta, przyciski i dwie półki");
        assert_eq!(above(935.0, 1080.0, false), 4);
        assert_eq!(above(935.0 + 1200.0, 1080.0, true), 7, "powrót w głąb strony");
        assert_eq!(above(420.0, 560.0, true), 2, "w niskim oknie karty nie ma");
    }

    #[test]
    fn one_font_covers_every_block_of_its_script() {
        assert_eq!(script('東'), script('京'));
        assert_eq!(script('가'), script('힣'));
        assert_ne!(script('東'), script('ア'));
        assert_ne!(script('Ж'), script('ع'));
    }

    #[test]
    fn list_pages_move_by_columns_of_four() {
        let mut r = shelf(10, Some("list"));
        r.fit = 4;
        // 10 utworów to 3 kolumny, więc strona ma 3 kolumny i nie ma dalej
        assert_eq!(r.cols(), 3);
        assert_eq!(r.steps(), (3, 3));
        assert_eq!(r.visible().len(), 10);
        r.fit = 2;
        r.start = 1;
        assert_eq!(r.visible()[0]["id"], "4");
        assert_eq!(r.visible().len(), 6);
    }

    #[test]
    fn replaced_shelf_keeps_its_columns_and_page() {
        let mut old = shelf(10, None);
        (old.fit, old.start) = (4, 4);
        let mut new = shelf(6, None);
        new.inherit(&old);
        assert_eq!((new.start, new.visible().len()), (2, 4));
        let mut list = shelf(6, Some("list"));
        list.inherit(&old);
        assert_eq!(list.fit, 0);
    }

    #[test]
    fn trending_page_holds_three_rows_or_twelve() {
        let mut r = RackData::new(
            TRENDING,
            &json!({ "title": "t", "items": (0..40).map(|i| json!({ "id": i })).collect::<Vec<_>>() }),
        );
        r.fit = 3;
        assert_eq!(r.steps().1, 12);
        r.fit = 5;
        assert_eq!(r.steps().1, 15);
        assert!(
            is_trending("Trending 20 Poland")
                && is_trending("Na czasie")
                && !is_trending("New albums")
        );
    }

    #[test]
    fn guest_chips_open_the_category_page() {
        let chill = innertube::mood_browse_id("chill").unwrap();
        // prawdziwe params: „Podcasts” i „Relax” różnią się tylko tym, który numer ma stan 3
        let podcasts = "ggNCSgQIDBADSgQIBxABSgQIBRABSgQIChAB";
        let relax = "ggNCSgQIDBABSgQIBxADSgQIBRABSgQIChAB";
        assert_eq!(chip_target(relax, false), chill);
        assert_eq!(chip_target(relax, true), format!("FEmusic_home::{relax}"));
        assert_eq!(chip_target(podcasts, false), format!("FEmusic_home::{podcasts}"));
        assert!(CHIP_MOODS.iter().all(|m| innertube::mood_browse_id(m.1).is_some()));
    }

    #[test]
    fn grid_keeps_covers_only_in_range() {
        let mut r = shelf(20, Some("grid"));
        r.fit = 5;
        r.range = (5, 10);
        assert_eq!(r.visible().len(), 20);
        assert!(!r.wants(4) && r.wants(5) && !r.wants(10));
        r.near = false;
        assert!(!r.wants(5));
    }
}
