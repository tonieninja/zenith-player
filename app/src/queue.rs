// Szuflada kolejki: wiersze z kolejki silnika, zmiany przez edit_queue.
pub(crate) use crate::ago::tracks_label;
use crate::covers::{self, Size};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, MenuItem, Now, QRow, Queue};
use crate::veil::Kind as Move;
use serde_json::Value;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;
use zenith_player_lib::native_audio::{self as na, headless};
use zenith_player_lib::{self as zp, cover_cache, prefs};

const AUTOPLAY: &str = "zenith_autoplay_similar";
pub const PINNED: &str = "zenith_queue_pinned";
// przypięta kolejka zamknięta krzyżykiem nie wraca sama po starcie
const PINNED_OPEN: &str = "zenith_queue_pinned_open";
// wysokości z queue.slint: wiersz 60, nagłówek sekcji 30 + 6, odstęp 6 (pierwszy 12 = padding listy)
const ROW: f32 = 60.0;
const HEAD: f32 = 36.0;
// okładki zostają w pamięci jeszcze tyle wierszy poza oknem, żeby krótkie przewinięcie ich nie dekodowało od nowa
const KEEP: usize = 40;
// QUEUE_SORT_MAX: każdy utwór to pobranie minuty dźwięku, więc dalsza część kolejki zostaje jak była
const SORT_MAX: usize = 30;

#[derive(Clone, Copy, PartialEq, Debug)]
enum By {
    Tempo,
    Genre,
}

/// Tempo i gatunek utworu po id, z analizy silnika.
type Feels = HashMap<String, (Option<f64>, Option<String>)>;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Played,
    Now,
    Added,
    Next,
    Similar,
}

/// Wiersz kolejki bez reszty JSON-a; Slint dostaje tylko okno wokół widoku.
struct Lite {
    id: String,
    title: SharedString,
    artist: SharedString,
    explicit: bool,
    suggested: bool,
    url: String,
}

impl Lite {
    fn of(t: &Value) -> Self {
        Lite {
            id: t["id"].as_str().unwrap_or("").to_string(),
            title: t["title"].as_str().unwrap_or("").into(),
            artist: t["artist"].as_str().unwrap_or("").into(),
            explicit: flag(t, "explicit"),
            suggested: flag(t, "suggested"),
            url: covers::url(t, Size::Small),
        }
    }
}

#[derive(Default)]
struct St {
    rev: u64,
    index: usize,
    rows: Vec<Lite>,
    // szukany tekst i numery pokazanych wierszy; bez szukania wszystkie, więc miejsce na liście to numer w kolejce
    query: String,
    shown: Vec<usize>,
    // górna krawędź bloku każdego wiersza (z nagłówkiem sekcji) w px logicznych treści listy
    tops: Vec<f32>,
    heads: HashMap<usize, SharedString>,
    // miejsca od..do wysłane do Slinta
    window: (usize, usize),
    thumbs: HashMap<String, Image>,
    asked: std::collections::HashSet<String>,
    view: (f32, f32),
    // końcowy prostokąt szuflady w px logicznych okna; `slide` do pierwszego ułożenia warstw po otwarciu
    rect: (f32, f32, f32, f32),
    slide: bool,
    // sortowanie w toku: przeanalizowane i wszystkie
    sorting: Option<(usize, usize)>,
    // zaznaczone wiersze z id utworu (przesunięty wiersz unieważnia zaznaczenie) i kotwica Shift
    picked: BTreeMap<usize, String>,
    anchor: usize,
    drag: Option<Drag>,
    // kolejka przypięta zniknęła na czas trybu kinowego
    cinema: bool,
    #[cfg(windows)]
    layers: Option<layers::Layers>,
}

/// Przeciąganie uchwytem: wiersz, miejsce upuszczenia (przed wierszem `over`), y wciśnięcia i czy ruszył dalej niż 4 px.
#[derive(Clone, Copy)]
struct Drag {
    from: usize,
    over: usize,
    start: f32,
    moved: bool,
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
    static ROWS: Rc<VecModel<QRow>> = Rc::new(VecModel::default());
    static SPARE: crate::rows::Spare = crate::rows::Spare::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn flag(t: &Value, key: &str) -> bool {
    t[key].as_bool().unwrap_or(false)
}

/// Początek każdej niepustej sekcji.
fn sections(q: &[Value], index: usize) -> Vec<(usize, Kind)> {
    if index >= q.len() {
        return Vec::new();
    }
    let mut end = index + 1;
    while end < q.len() && flag(&q[end], "added") {
        end += 1;
    }
    let mut similar = q.len();
    while similar > end && flag(&q[similar - 1], "similar") {
        similar -= 1;
    }
    let all = [
        (0, Kind::Played),
        (index, Kind::Now),
        (index + 1, Kind::Added),
        (end, Kind::Next),
        (similar, Kind::Similar),
    ];
    let stops = [index, index + 1, end, similar, q.len()];
    all.into_iter()
        .zip(stops)
        .filter(|((at, _), stop)| at < stop)
        .map(|(s, _)| s)
        .collect()
}

/// Nowy indeks, czy zniknął bieżący i czy coś jest za nim; `gone` tylko z indeksami < len.
fn drop_rows(len: usize, index: usize, gone: &BTreeSet<usize>) -> (usize, bool, bool) {
    let left = len - gone.len();
    let before = index - gone.range(..index).count();
    (
        before.min(left.saturating_sub(1)),
        gone.contains(&index),
        before < left,
    )
}

/// Zaokrąglona całość, bo osobno zaokrąglona reszta z godziny dawała „1 h 60 min”.
pub fn total(sec: f64) -> String {
    let all = (sec / 60.0).round() as u64;
    let (h, m) = (all / 60, all % 60);
    let s = if h > 0 {
        tr("hoursMinutes").replace("{h}", &h.to_string()).replace("{m}", &m.to_string())
    } else {
        tr("recapMin").replace("{n}", &m.to_string())
    };
    // w wierszu od prawej liczba godzin nie może odskoczyć od swojego skrótu, a ten jest arabski
    if i_slint_core::mirrored() { format!("\u{2067}{s}\u{2069}") } else { s }
}

fn duration(t: &Value) -> f64 {
    t["durationSec"]
        .as_f64()
        .or(t["duration"].as_f64())
        .unwrap_or(0.0)
}

fn summary(q: &[Value]) -> String {
    if q.is_empty() {
        return String::new();
    }
    let known: f64 = q.iter().map(duration).sum();
    let unknown = q.iter().any(|t| duration(t) <= 0.0);
    let mut parts = vec![tracks_label(q.len())];
    if known > 0.0 {
        parts.push(total(known) + if unknown { "+" } else { "" });
    }
    parts.join(" • ")
}

/// Podsumowanie albo postęp sortowania (role="status" w nagłówku).
fn status(q: &[Value]) -> String {
    match ST.with(|s| s.borrow().sorting) {
        Some((done, total)) => tr("queueSortProgress")
            .replace("{done}", &done.to_string())
            .replace("{total}", &total.to_string()),
        None => summary(q),
    }
}

fn head(kind: Kind) -> String {
    let t = match kind {
        Kind::Now => tr("nowPlaying"),
        Kind::Played => tr("queuePlayed"),
        Kind::Added => tr("queueAdded"),
        Kind::Similar => tr("queueSimilar"),
        Kind::Next => match headless::plan_value("playingFrom").as_str() {
            Some(s) if !s.is_empty() => tr("queueNextFrom").replace("{source}", s),
            _ => tr("upNext"),
        },
    };
    t.to_uppercase()
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    let g = w.global::<Queue>();
    g.set_rows(ModelRc::from(ROWS.with(|m| m.clone())));
    let on = prefs::value(AUTOPLAY).is_none_or(|v| v == "1");
    g.set_autoplay(on);
    radio(on);
    g.on_close(|| with_window(toggle));
    g.on_select(|i, ctrl, shift| click(i as usize, ctrl, shift));
    g.on_remove(|i| remove(&[i as usize]));
    g.on_unpick(|| unpick(true));
    g.on_pick_all(pick_all);
    g.on_remove_picked(|| {
        let gone: Vec<usize> = ST.with(|s| s.borrow().picked.keys().copied().collect());
        unpick(false);
        remove(&gone);
    });
    g.on_add_picked(|x, y, wd, h| {
        with_window(|w| {
            let tracks = picked().1;
            if tracks.is_empty() {
                return unpick(true);
            }
            crate::library::add_menu(w, [x, y, wd, h], tracks, |_| unpick(true));
        })
    });
    g.on_picked_menu(|x, y, wd, h| {
        with_window(|w| {
            let tracks = picked().1;
            if tracks.is_empty() {
                return unpick(true);
            }
            crate::pickmenu::open(w, "queue", tracks, [x, y, wd, h]);
        })
    });
    g.on_filter(|q| {
        with_window(|w| {
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.query = q.to_string();
                // bez starej listy render nie bierze szukania za usunięcie wierszy i nie gra przejścia
                s.shown.clear();
                s.picked.clear();
            });
            w.global::<Queue>().set_query(q);
            render(w);
        })
    });
    g.set_pinned(crate::sound::flag(PINNED, false));
    g.on_pin(|| {
        with_window(|w| {
            let on = !w.global::<Queue>().get_pinned();
            prefs::put_later(PINNED, if on { "1" } else { "0" });
            set_pinned(on);
        })
    });
    // w wąskim oknie przypięta byłaby szufladą nad treścią, więc sama się nie otwiera; próg jak w app.slint
    slint::Timer::single_shot(std::time::Duration::ZERO, || {
        with_window(|w| {
            let width = w.window().size().to_logical(w.window().scale_factor()).width;
            let g = w.global::<Queue>();
            if g.get_pinned() && !g.get_open() && width >= g.get_dock_from() && crate::sound::flag(PINNED_OPEN, true) {
                open(w);
                crate::rows::forget(w);
            }
        })
    });
    g.on_clear(clear);
    g.on_toggle_autoplay(|| {
        with_window(|w| {
            let g = w.global::<Queue>();
            let on = !g.get_autoplay();
            g.set_autoplay(on);
            radio(on);
            prefs::put_later(AUTOPLAY, if on { "1" } else { "0" });
        })
    });
    g.on_more(|x, y, mw, mh| with_window(|w| more(w, [x, y, mw, mh])));
    g.on_scrolled(|top, h| {
        let edge = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.view = (top, h);
            s.range() != s.window
        });
        if edge {
            with_window(window);
        }
    });
    g.on_drag(|phase, row, y| with_window(|w| drag(w, phase, row, y)));
    g.on_moved(|x, y, dw, dh| {
        ST.with(|s| s.borrow_mut().rect = (x, y, dw, dh));
        with_window(|w| {
            marks(w, dw);
            // przypięta stoi obok treści, więc szyny tekstu ani nie przycina, ani nie przyciemnia;
            // zamykana melduje się jeszcze raz, już bez przypięcia
            #[cfg(windows)]
            if docked(w) || !w.global::<Queue>().get_open() {
                layers::hide();
            } else {
                layers::moved(w);
            }
        });
    });
}

/// Przypięcie z nagłówka kolejki i z ustawień.
pub fn set_pinned(on: bool) {
    with_window(|w| {
        crate::veil::all(w);
        w.global::<Queue>().set_pinned(on);
    });
}

/// Kolejka stoi obok treści, a nie na niej.
fn docked(w: &AppWindow) -> bool {
    w.get_dock_w() > 0.0
}

/// Tryb kinowy chowa przypiętą kolejkę i oddaje ją na wyjściu.
pub fn cinema(w: &AppWindow, on: bool) {
    let hide = on && docked(w);
    let was = ST.with(|s| std::mem::replace(&mut s.borrow_mut().cinema, hide));
    if hide {
        close(w);
    } else if !on && was && !w.global::<Queue>().get_open() {
        open(w);
    }
}

/// Numery zaznaczonych wierszy i ich utwory; autoodtwarzanie mogło przesunąć kolejkę od ostatniego odświeżenia.
pub fn picked() -> (Vec<usize>, Vec<Value>) {
    let picked = ST.with(|s| s.borrow().picked.clone());
    headless::with_queue(|q, _| {
        picked.iter().filter_map(|(i, id)| Some((*i, q.get(*i).filter(|t| t["id"] == id.as_str())?.clone()))).unzip()
    })
}

/// Przełącznik z ustawień: ten sam stan co w panelu kolejki.
pub fn set_autoplay(on: bool) {
    with_window(|w| w.global::<Queue>().set_autoplay(on));
    radio(on);
}

/// Bez okna radio na końcu kolejki dociąga silnik; plan webowy wyłącza je tak samo, flagą autoodtwarzania.
fn radio(on: bool) {
    let cur = headless::plan_value("radio");
    let next = match (on, cur.is_object()) {
        (true, true) => return,
        (true, false) => serde_json::json!({ "lang": zp::innertube::native_lang(), "tune": crate::radio::tuned() }),
        (false, _) => Value::Bool(false),
    };
    headless::set_plan_value("radio", next);
}

pub fn toggle(w: &AppWindow) {
    let on = !w.global::<Queue>().get_open();
    if w.global::<Queue>().get_pinned() {
        prefs::put_later(PINNED_OPEN, if on { "1" } else { "0" });
    }
    if on {
        open(w);
    } else {
        close(w);
    }
}

fn open(w: &AppWindow) {
    render(w);
    let start = ST.with(|s| {
        let s = s.borrow();
        let gap = if s.index == 0 { 12.0 } else { 6.0 };
        // raz na otwarcie do nagłówka „Teraz gra”; przy 12 px odstępu wystawał nad nim pasek poprzedniej okładki
        s.tops
            .get(s.index)
            .map_or(0.0, |t| (t + gap + HEAD - 12.0 - 30.0 - 4.0).max(0.0))
    });
    let g = w.global::<Queue>();
    g.set_start_y(start);
    ST.with(|s| s.borrow_mut().slide = true);
    #[cfg(windows)]
    g.set_layered(layers::over(w));
    // nad szyną tekstu szuflada jedzie razem z jej przycięciem (zob. `moved`)
    let docks = g.get_pinned() && w.window().size().to_logical(w.window().scale_factor()).width >= g.get_dock_from();
    // obok treści nic nie ciemnieje
    let kind = if docks { Move::Slide { from: (380.0, 0.0), fade: false } } else { Move::DrawerIn };
    let slides = !g.get_layered() && crate::veil::drawer(w, kind);
    g.set_ready(slides);
    if !slides {
        crate::veil::all(w);
    }
    g.set_open(true);
    crate::rows::at(w, "queue", -1);
    w.global::<Now>().set_queue_open(true);
}

fn close(w: &AppWindow) {
    let g = w.global::<Queue>();
    // przypięta stoi obok strony, więc nie ma dokąd odjechać
    if g.get_layered() || docked(w) || !crate::veil::drawer(w, Move::DrawerOut) {
        crate::veil::all(w);
    }
    g.set_open(false);
    g.set_query("".into());
    crate::rows::forget(w);
    end_drag(w);
    w.global::<Now>().set_queue_open(false);
    #[cfg(windows)]
    layers::hide();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.thumbs.clear();
        s.asked.clear();
        s.rows = Vec::new();
        s.shown = Vec::new();
        s.query.clear();
        // chowany pasek zaznaczenia jeszcze raz pyta o okno wierszy, a te bez rzędów nie mogą mieć miejsc
        s.tops = Vec::new();
        s.heads.clear();
        s.window = (0, 0);
        s.picked.clear();
    });
    g.set_picked(0);
    ROWS.with(|m| m.set_vec(Vec::new()));
}

/// Co klatkę paska: otwarta szuflada nadąża za kolejką silnika.
pub fn on_tick(w: &AppWindow) {
    if !w.global::<Queue>().get_open() {
        return;
    }
    let (rev, index) = (headless::queue_rev(), headless::upcoming(0).0);
    if ST.with(|s| (s.borrow().rev, s.borrow().index)) != (rev, index) {
        render(w);
    }
    #[cfg(windows)]
    if !docked(w) {
        layers::ensure(w);
    }
}

fn render(w: &AppWindow) {
    let rev = headless::queue_rev();
    let query = ST.with(|s| s.borrow().query.clone());
    let (index, sections, rows, shown, summary) = headless::with_queue(|q, index| {
        let rows: Vec<Lite> = q.iter().map(Lite::of).collect();
        let shown = matching(q, &query);
        // wyniki szukania nie mają sekcji, bo numer wiersza nie jest już jego miejscem na liście
        let sections = if shown.len() == q.len() { sections(q, index) } else { Vec::new() };
        (index, sections, rows, shown, status(q))
    });
    let heads: HashMap<usize, SharedString> = sections
        .into_iter()
        .map(|(i, k)| (i, head(k).into()))
        .collect();
    let mut y = 0.0;
    let tops: Vec<f32> = (0..shown.len())
        .map(|i| {
            let top = y;
            let gap = if i == 0 { 12.0 } else { 6.0 };
            y += gap + ROW + if heads.contains_key(&i) { HEAD } else { 0.0 };
            top
        })
        .collect();
    let len = rows.len();
    if w.global::<Queue>().get_open() {
        let change = ST.with(|s| {
            let s = s.borrow();
            let ids = |r: &[Lite], shown: &[usize]| shown.iter().map(|&i| r[i].id.clone()).collect::<Vec<_>>();
            let at = shift(&ids(&s.rows, &s.shown), &ids(&rows, &shown))?;
            let top = |t: &[f32], i: usize| t.get(i).copied().or(t.last().map(|t| t + ROW)).unwrap_or(0.0);
            let head = |h: &HashMap<usize, SharedString>, i: usize| if h.contains_key(&i) { HEAD } else { 0.0 };
            // nagłówek sekcji przechodzi na następny wiersz, więc stoi w miejscu
            let (was, is) = (head(&s.heads, at.0), head(&heads, at.0));
            let by = at.1.map(|gone| {
                let i = at.0 + gone;
                top(&s.tops, i) + head(&s.heads, i) - top(&s.tops, at.0) - is
            });
            // widoczna część listy od pierwszej zmiany w dół
            let (x, _, dw, _) = s.rect;
            let from = (top(&s.tops, at.0) + was.min(is) - s.view.0).max(0.0);
            Some(([x, w.global::<Queue>().get_list_top() + from, dw, s.view.1 - from], by))
        });
        if let Some((area, by)) = change {
            let kind = by.map_or(Move::Fade, |by| Move::Slide { from: (0.0, by), fade: false });
            crate::veil::start(w, area, kind);
        }
    }
    let picked = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.rev = rev;
        s.index = index;
        s.rows = rows;
        s.shown = shown;
        s.tops = tops;
        s.heads = heads;
        // wiersze mogły się przesunąć (sortowanie, usunięcie), a indeks wskazywałby wtedy inny utwór
        let s = &mut *s;
        if !s
            .picked
            .iter()
            .all(|(i, id)| s.rows.get(*i).is_some_and(|r| r.id == *id))
        {
            s.picked.clear();
        }
        s.picked.len()
    });
    let g = w.global::<Queue>();
    g.set_summary(summary.into());
    g.set_many(len > 1);
    g.set_count(len as i32);
    picked_label(w, picked);
    // padding listy 12 px pod ostatnim wierszem
    g.set_list_h(if y == 0.0 { 0.0 } else { y + 12.0 });
    window(w);
}

/// Numery wierszy, w których są wszystkie słowa szukanego tekstu, jak w ListTools na stronach list.
fn matching(q: &[Value], query: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(crate::library::fold).collect();
    let text = |t: &Value| {
        let f = |k: &str| t[k].as_str().unwrap_or("");
        crate::library::fold(&format!("{} {} {}", f("title"), f("artist"), f("album")))
    };
    let hit = |i: &usize| {
        words.is_empty() || {
            let text = text(&q[*i]);
            words.iter().all(|w| text.contains(w.as_str()))
        }
    };
    (0..q.len()).filter(hit).collect()
}

/// Pierwszy zmieniony wiersz kolejki; z liczbą usuniętych, gdy zniknął jeden ciąg, a reszta tylko podjeżdża.
fn shift(old: &[String], new: &[String]) -> Option<(usize, Option<usize>)> {
    if old == new || old.is_empty() || new.is_empty() {
        return None;
    }
    let at = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let gone = old.len().saturating_sub(new.len());
    let slid = gone > 0 && at < new.len() && old[at + gone..] == new[at..];
    Some((at, slid.then_some(gone)))
}

/// Wiersz, na którym Home i End stawiają klawiaturę.
pub fn edge(combo: &str) -> Option<i32> {
    ST.with(|s| {
        let s = s.borrow();
        let row = match combo {
            "Home" => s.shown.first(),
            "End" => s.shown.last(),
            _ => None,
        };
        row.map(|i| *i as i32)
    })
}

impl St {
    /// Wiersze widoku z zapasem.
    fn range(&self) -> (usize, usize) {
        let ((top, h), spare) = (self.view, SPARE.with(crate::rows::Spare::px));
        let from = self.tops.partition_point(|&t| t <= top - spare).saturating_sub(1);
        (from, self.tops.partition_point(|&t| t < top + h.max(800.0) + spare))
    }
}

/// Do Slinta idą wiersze widoku z zapasem, każdy z dokładnym `y`; okładki tylko dla nich.
fn window(w: &AppWindow) {
    let px = (44.0 * w.window().scale_factor()).round() as u32;
    let (rows, want) = ST.with(|s| {
        let mut s = s.borrow_mut();
        if crate::rows::apart(s.window, s.range()) {
            crate::rows::spread(&SPARE, w, window);
        }
        let (from, to) = s.range();
        s.window = (from, to);
        let keep = from.saturating_sub(KEEP)..(to + KEEP).min(s.shown.len());
        let kept: std::collections::HashSet<String> =
            s.shown[keep].iter().map(|&i| s.rows[i].url.clone()).collect();
        s.thumbs.retain(|u, _| kept.contains(u));
        s.asked.retain(|u| kept.contains(u));
        let mut want = Vec::new();
        let rows: Vec<QRow> = (from..to)
            .map(|at| {
                let i = s.shown[at];
                let r = &s.rows[i];
                let cover = s.thumbs.get(&r.url).cloned();
                if cover.is_none() && !s.asked.contains(&r.url) {
                    want.push(r.url.clone());
                }
                QRow {
                    index: i as i32,
                    y: s.tops[at],
                    up: at.checked_sub(1).map_or(0.0, |i| item_top(&s, i) - item_top(&s, at)),
                    down: if at + 1 < s.tops.len() { item_top(&s, at + 1) - item_top(&s, at) } else { 0.0 },
                    first: at == 0,
                    head: s.heads.get(&at).cloned().unwrap_or_default(),
                    title: r.title.clone(),
                    artist: r.artist.clone(),
                    explicit: r.explicit,
                    suggested: r.suggested,
                    has_cover: cover.is_some(),
                    cover: cover.unwrap_or_default(),
                    active: i == s.index,
                    picked: s.picked.contains_key(&i),
                }
            })
            .collect();
        s.asked.extend(want.iter().cloned());
        (rows, want)
    });
    ROWS.with(|m| crate::rows::sync(m, rows));
    for url in want {
        fetch(url, px);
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
        let Ok(buf) = zp::rt::heavy(fitted).await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            let img = Image::from_rgb8(buf);
            let at: Vec<usize> = ST.with(|s| {
                let mut s = s.borrow_mut();
                // szuflada zamknięta albo wiersz wypadł z okna w trakcie pobierania
                if !s.asked.contains(&url) {
                    return Vec::new();
                }
                s.thumbs.insert(url.clone(), img.clone());
                let (from, to) = s.window;
                (from..to.min(s.shown.len()))
                    .filter(|&i| s.rows[s.shown[i]].url == url)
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

/// Kształt `box-shadow: inset 0 2px` w zaokrąglonym wierszu: wnętrze minus to samo wnętrze niżej o `band`; alfa, 4×4 próbki.
fn crescent(w: usize, r: f32, band: f32) -> (Vec<u8>, usize) {
    const SS: usize = 4;
    let h = (r + band).ceil() as usize;
    let right = w as f32;
    // tylko górne narożniki, bo wiersz jest dużo wyższy niż pas
    let inside = |x: f32, y: f32| {
        let cx = x.clamp(r, right - r);
        (0.0..=right).contains(&x)
            && y >= 0.0
            && (y >= r || (x - cx).powi(2) + (y - r).powi(2) <= r * r)
    };
    let mut out = vec![0u8; w * h];
    for py in 0..h {
        for px in 0..w {
            let mut n = 0;
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = px as f32 + (sx as f32 + 0.5) / SS as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / SS as f32;
                    n += usize::from(inside(x, y) && !inside(x, y - band));
                }
            }
            out[py * w + px] = (n * 255 / (SS * SS)) as u8;
        }
    }
    (out, h)
}

/// Kreski upuszczenia na szerokość wiersza (szuflada − 13 px wcięcia listy − 12 px marginesu), w px fizycznych.
fn marks(w: &AppWindow, drawer_w: f32) {
    let k = w.window().scale_factor();
    let round = w.global::<crate::ui::Theme>().get_round();
    let width = ((drawer_w - 25.0) * k).round().max(1.0) as usize;
    let (alpha, h) = crescent(width, 10.0 * round * k, 2.0 * k);
    let img = |rows: &mut dyn Iterator<Item = &[u8]>| {
        let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(width as u32, h as u32);
        for (dst, a) in buf.make_mut_slice().iter_mut().zip(rows.flatten()) {
            *dst = slint::Rgba8Pixel::new(255, 255, 255, *a);
        }
        Image::from_rgba8(buf)
    };
    let g = w.global::<Queue>();
    g.set_mark_top(img(&mut alpha.chunks(width)));
    g.set_mark_bottom(img(&mut alpha.chunks(width).rev()));
}

fn item_top(s: &St, i: usize) -> f32 {
    let gap = if i == 0 { 12.0 } else { 6.0 };
    s.tops[i] + gap + if s.heads.contains_key(&i) { HEAD } else { 0.0 }
}

/// Upuszczenie bloku `rows` przed wierszem `over` niczego nie zmieni.
fn stays(rows: &[usize], over: usize) -> bool {
    let (Some(&a), Some(&b)) = (rows.first(), rows.last()) else { return true };
    b - a + 1 == rows.len() && (a..=b + 1).contains(&over)
}

/// Wiersze, które jadą razem z `i`: całe zaznaczenie, gdy do niego należy.
fn block(i: usize) -> Vec<usize> {
    ST.with(|s| {
        let s = s.borrow();
        match s.picked.contains_key(&i) {
            true => s.picked.keys().copied().collect(),
            false => vec![i],
        }
    })
}

/// Pierwszy wiersz, którego środek leży pod wskaźnikiem, albo koniec listy.
fn slot(s: &St, y: f32) -> usize {
    (0..s.tops.len())
        .find(|&i| y < item_top(s, i) + ROW / 2.0)
        .unwrap_or(s.tops.len())
}

fn end_drag(w: &AppWindow) {
    ST.with(|s| s.borrow_mut().drag = None);
    let g = w.global::<Queue>();
    g.set_dragging(false);
    g.set_drag_from(-1);
    g.set_drag_over(-1);
}

fn drag(w: &AppWindow, phase: i32, row: i32, y: f32) {
    let g = w.global::<Queue>();
    match phase {
        0 => {
            let from = row.max(0) as usize;
            let d = Drag {
                from,
                over: from,
                start: y,
                moved: false,
            };
            let grab = ST.with(|s| {
                let mut s = s.borrow_mut();
                s.drag = Some(d);
                y - item_top(&s, from.min(s.tops.len().saturating_sub(1)))
            });
            g.set_drag_grab(grab);
            g.set_drag_row(ROWS.with(|m| m.iter().find(|r| r.index == row)).unwrap_or_default());
            g.set_drag_from(row);
            g.set_drag_picked(block(from).len() > 1);
        }
        1 => {
            let next = ST.with(|s| {
                let mut s = s.borrow_mut();
                let d = s.drag?;
                if !d.moved && (y - d.start).abs() <= 4.0 {
                    return None;
                }
                let d = Drag {
                    over: slot(&s, y),
                    moved: true,
                    ..d
                };
                s.drag = Some(d);
                Some(d)
            });
            if let Some(d) = next {
                g.set_dragging(true);
                g.set_drag_over(if stays(&block(d.from), d.over) { -1 } else { d.over as i32 });
            }
        }
        _ => {
            let d = ST.with(|s| s.borrow().drag);
            end_drag(w);
            let Some(d) = d.filter(|d| d.moved && phase == 2) else {
                return;
            };
            let rows = block(d.from);
            if !stays(&rows, d.over) {
                let to = d.over - rows.iter().filter(|&&r| r < d.over).count();
                reorder(&rows, to);
                // strzałki i Alt+strzałka idą dalej od przeciągniętego wiersza
                crate::rows::at(w, "queue", (to + rows.iter().filter(|&&r| r < d.from).count()) as i32);
            } else {
                // odłożony na swoje miejsce: kopia spod kursora gaśnie, zamiast zniknąć
                let (x, _, dw, _) = ST.with(|s| s.borrow().rect);
                let h = ST.with(|s| s.borrow().view.1);
                crate::veil::start(w, [x, g.get_list_top(), dw, h], Move::Fade);
            }
        }
    }
}

/// Alt+strzałka przestawia wiersz `i` (z zaznaczeniem, do którego należy) o jedno miejsce; oddaje jego nowy numer.
pub fn nudge(i: usize, down: bool) -> Option<usize> {
    let rows = block(i);
    let len = ST.with(|s| {
        let s = s.borrow();
        // wśród wyników szukania sąsiad na liście nie jest sąsiadem w kolejce
        (s.shown.len() == s.rows.len()).then_some(s.rows.len())
    })?;
    let first = *rows.first()?;
    let to = if down { first + 1 } else { first.checked_sub(1)? };
    if to + rows.len() > len {
        return None;
    }
    reorder(&rows, to);
    Some(to + rows.iter().position(|&r| r == i)?)
}

/// Bieżący utwór, od którego strzałki zaczynają w świeżo otwartej kolejce.
pub fn current() -> usize {
    ST.with(|s| s.borrow().index)
}

/// Przestawia `rows` (rosnąco) razem na miejsce `to` i ustala, które należą do dołożonych przez użytkownika.
fn move_in(q: &mut Vec<Value>, index: usize, rows: &[usize], to: usize) -> usize {
    let (mut moved, mut rest) = (Vec::with_capacity(rows.len()), Vec::with_capacity(q.len()));
    for (i, t) in q.drain(..).enumerate() {
        match rows.binary_search(&i) {
            Ok(_) => moved.push(t),
            Err(_) => rest.push(t),
        }
    }
    let n = moved.len();
    let at = match rows.binary_search(&index) {
        Ok(k) => to + k,
        // `k` przestawianych stało przed grającym
        Err(k) if index - k >= to => index - k + n,
        Err(k) => index - k,
    };
    rest.splice(to..to, moved);
    *q = rest;
    // upuszczony między dołożone należy do nich, a wyniesiony w resztę źródła już nie
    let joins = q.get(to + n).is_some_and(|t| flag(t, "added"));
    for i in to..to + n {
        let added = i > at && (joins || flag(&q[i], "added") && (i == at + 1 || flag(&q[i - 1], "added")));
        if added != flag(&q[i], "added") {
            if let Some(o) = q[i].as_object_mut() {
                if added {
                    o.insert("added".into(), Value::Bool(true));
                } else {
                    o.remove("added");
                }
            }
        }
    }
    at
}

/// Przestawia `rows` tak, że pierwszy z nich ląduje na `to`; zaznaczenie jedzie z nimi.
fn reorder(rows: &[usize], to: usize) {
    let mut q = headless::plan_value("queue").as_array().cloned().unwrap_or_default();
    if rows.last().is_none_or(|&i| i >= q.len()) || to + rows.len() > q.len() {
        return;
    }
    let at = move_in(&mut q, headless::upcoming(0).0, rows, to);
    if edit(0, 0, q, at, true) {
        ST.with(|s| {
            let s = &mut *s.borrow_mut();
            if rows.iter().all(|i| s.picked.contains_key(i)) {
                s.picked = std::mem::take(&mut s.picked).into_values().enumerate().map(|(k, id)| (to + k, id)).collect();
                s.anchor = to;
            }
        });
        with_window(render);
    }
}

fn playing() -> bool {
    let s = headless::shown_snapshot();
    !s.paused && s.has_source
}

/// select: inny wiersz gra od razu, bieżący wznawia pauzę.
fn pick(i: usize) {
    if i != headless::upcoming(0).0 {
        headless::jump(i);
    } else if !playing() {
        zp::tray_action("toggle-play");
    }
    crate::player::poke();
}

pub fn edit(start: usize, delete: usize, insert: Vec<Value>, index: usize, full: bool) -> bool {
    headless::edit_queue(headless::QueueEdit {
        base: headless::queue_rev(),
        full,
        start,
        delete,
        insert,
        index: Some(index),
    })
    .is_ok()
}

/// remove: usunięty bieżący oddaje miejsce następnemu; bez następnego staje na poprzednim, pusta kolejka cichnie.
fn remove(rows: &[usize]) {
    let (before, index) = headless::with_queue(|q, i| (q.to_vec(), i));
    let len = before.len();
    let gone: BTreeSet<usize> = rows.iter().copied().filter(|&i| i < len).collect();
    let Some(&first) = gone.first() else {
        return;
    };
    let was_playing = playing();
    let text = match gone.len() {
        1 => before[first]["title"].as_str().unwrap_or("").to_string(),
        n => tracks_label(n),
    };
    let (at, swapped, follows) = drop_rows(len, index, &gone);
    if swapped {
        headless::log_removed();
    }
    let ok = if gone.len() == 1 {
        edit(first, 1, Vec::new(), at, false)
    } else {
        let rest = headless::with_queue(|q, _| {
            q.iter()
                .enumerate()
                .filter(|(i, _)| !gone.contains(i))
                .map(|(_, t)| t.clone())
                .collect()
        });
        edit(0, 0, rest, at, true)
    };
    if !ok {
        return;
    }
    if len == gone.len() {
        na::zaudio_cmd(na::Cmd::ClearSrc);
    // telewizor nie umie wczytać następnego na pauzie, a usunięty grałby tam dalej
    } else if swapped && follows && (was_playing || zp::cast_live().is_some()) {
        headless::jump(at);
    } else if swapped {
        headless::load_paused(at);
    }
    crate::player::poke();
    with_window(render);
    let text = tr("pmRemoved").replace("{count}", &text);
    toast::push_action(&text, Tone::Success, 6000, &tr("undo"), move |w| undo(w, &before, &gone, index));
}

/// Usunięte wiersze wracają, także gdy od usunięcia ubył inny utwór albo doszło radio; grający gra dalej.
fn undo(w: &AppWindow, before: &[Value], gone: &BTreeSet<usize>, index: usize) {
    let Some((q, at)) = headless::with_queue(|q, i| put_back(before, gone, q, i)) else { return };
    let empty = headless::with_queue(|q, _| q.is_empty());
    let at = if empty { gone.range(..index).count().min(q.len() - 1) } else { at };
    if edit(0, 0, q, at, true) {
        if empty {
            headless::load_paused(at);
        }
        crate::player::poke();
        render(w);
    }
}

/// Kolejka `now` z wierszami `gone` przed ich dawnymi następcami i nowy numer grającego; None, gdy gra już coś innego.
fn put_back(before: &[Value], gone: &BTreeSet<usize>, now: &[Value], index: usize) -> Option<(Vec<Value>, usize)> {
    let have: std::collections::HashSet<&str> = now.iter().filter_map(|t| t["id"].as_str()).collect();
    let (mut q, mut back) = (Vec::with_capacity(now.len() + gone.len()), Vec::new());
    let (mut from, mut cur, mut found) = (0, index, 0);
    for (i, t) in before.iter().enumerate() {
        if gone.contains(&i) {
            back.push(t.clone());
            continue;
        }
        if !have.contains(t["id"].as_str().unwrap_or("")) {
            continue;
        }
        found += 1;
        let Some(n) = now[from..].iter().position(|x| x["id"] == t["id"]) else { continue };
        let at = from + n;
        q.extend_from_slice(&now[from..at]);
        cur += if at <= index { back.len() } else { 0 };
        q.append(&mut back);
        q.push(now[at].clone());
        from = at + 1;
    }
    cur += if from <= index && !now.is_empty() { back.len() } else { 0 };
    q.append(&mut back);
    q.extend_from_slice(&now[from..]);
    let kept = before.len() - gone.len();
    let ours = now.is_empty() || found > 0 && found * 2 >= kept.min(now.len());
    (ours && !q.is_empty()).then_some((q, cur))
}

fn picked_label(w: &AppWindow, n: usize) {
    let g = w.global::<Queue>();
    g.set_picked(n as i32);
    g.set_picked_label(tr("pmSelected").replace("{n}", &n.to_string()).into());
}

/// Zaznaczenie zmienione bez zmiany kolejki: licznik i tło widocznych wierszy.
fn show_picked() {
    with_window(|w| {
        picked_label(w, ST.with(|s| s.borrow().picked.len()));
        window(w);
    });
}

/// Ctrl+klik przełącza, Shift+klik bierze zakres od kotwicy, potem samo klikanie.
fn click(i: usize, ctrl: bool, shift: bool) {
    let on = ST.with(|s| !s.borrow().picked.is_empty());
    if !(on || ctrl || shift) {
        if !crate::play::first_click(&format!("q{i}")) {
            pick(i);
        }
        return;
    }
    ST.with(|s| {
        let s = &mut *s.borrow_mut();
        if i >= s.rows.len() {
            return;
        }
        let mut next = if shift && !ctrl {
            BTreeMap::new()
        } else {
            std::mem::take(&mut s.picked)
        };
        if shift {
            let from = if on {
                s.anchor.min(s.rows.len() - 1)
            } else {
                i
            };
            let (lo, hi) = (from.min(i), from.max(i));
            for &k in s.shown.iter().filter(|k| (lo..=hi).contains(*k)) {
                next.insert(k, s.rows[k].id.clone());
            }
            s.anchor = from;
        } else {
            if next.remove(&i).is_none() {
                next.insert(i, s.rows[i].id.clone());
            }
            s.anchor = i;
        }
        s.picked = next;
    });
    show_picked();
}

fn pick_all() {
    ST.with(|s| {
        let s = &mut *s.borrow_mut();
        s.picked = s.shown.iter().map(|&i| (i, s.rows[i].id.clone())).collect();
    });
    show_picked();
}

fn unpick(redraw: bool) {
    ST.with(|s| s.borrow_mut().picked.clear());
    if redraw {
        show_picked();
    }
}

/// clear: zostaje sam bieżący utwór.
fn clear() {
    let (before, at) = headless::with_queue(|q, i| (q.to_vec(), i));
    let keep: Vec<Value> = before.get(at).cloned().into_iter().collect();
    let gone: BTreeSet<usize> = (0..before.len()).filter(|i| *i != at).collect();
    if !edit(0, 0, keep, 0, true) {
        return;
    }
    with_window(render);
    toast::push_action(
        &tr("queueCleared"),
        Tone::Success,
        6000,
        &tr("undo"),
        move |w| undo(w, &before, &gone, at),
    );
}

/// Menu „Więcej” w nagłówku szuflady; klik w przycisk przy otwartym menu je zamyka.
fn more(w: &AppWindow, anchor: [f32; 4]) {
    if crate::menu::is_open("queue") {
        return crate::menu::close(w);
    }
    let (len, index) = headless::with_queue(|q, i| (q.len(), i));
    let item = |key: &str, section: &str, label: &str| MenuItem {
        key: key.into(),
        section: section.into(),
        label: tr(label).into(),
        hint: "".into(),
        mark: false,
        danger: false,
    };
    let mut items = Vec::new();
    if len > 0 {
        items.push(item("save", "", "queueSave"));
    }
    if index > 0 {
        items.push(item("played", "", "queueRemovePlayed"));
    }
    if ST.with(|s| s.borrow().sorting.is_none()) && len.saturating_sub(index) > 2 {
        let section = tr("queueSort").to_uppercase();
        items.push(item("tempo", &section, "queueSortTempo"));
        items.push(item("genre", &section, "queueSortGenre"));
    }
    if items.is_empty() {
        return;
    }
    crate::menu::open(w, "queue", anchor, items, |w, key| match key {
        "save" => save(),
        "played" => remove_played(w),
        "tempo" => sort(By::Tempo),
        "genre" => sort(By::Genre),
        _ => {}
    });
}

fn save() {
    let date = zp::today_local()
        .map(|(y, m, d)| crate::ago::long_date(&zp::innertube::native_lang(), y, m, d))
        .unwrap_or_default();
    let name = tr("queueSaveName").replace("{date}", &date);
    let tracks = headless::with_queue(|q, _| q.to_vec());
    zp::rt::spawn(async move {
        let res = zp::innertube::save_queue_native(name.clone(), tracks).await;
        let _ = slint::invoke_from_event_loop(move || match res {
            Ok(()) => {
                toast::push(&tr("recapSaved").replace("{name}", &name), Tone::Success);
                crate::library::reload();
                crate::library::refresh_shelf();
                crate::sidebar::load_user();
            }
            Err(e) => {
                zp::diag::warn(format!("[app] queue not saved: {e}"));
                toast::push(&tr("recapSaveFailed"), Tone::Error);
            }
        });
    });
}

fn remove_played(w: &AppWindow) {
    let (q, at) = headless::with_queue(|q, i| (q.to_vec(), i));
    if at == 0 || at >= q.len() {
        return;
    }
    let (played, rest) = q.split_at(at);
    let (played, current) = (played.to_vec(), rest[0].clone());
    if !edit(0, 0, rest.to_vec(), 0, true) {
        return;
    }
    render(w);
    toast::push_action(
        &tr("queuePlayedRemoved"),
        Tone::Success,
        6000,
        &tr("undo"),
        move |w| {
            // w międzyczasie mogła ruszyć inna kolejka i te utwory już do niej nie należą
            let back = headless::with_queue(|q, i| {
                q.contains(&current)
                    .then(|| ([played.as_slice(), q].concat(), i + played.len()))
            });
            if let Some((full, index)) = back {
                if edit(0, 0, full, index, true) {
                    render(w);
                }
            }
        },
    );
}

/// Zagrane, grany i dołożone ręcznie zostają, resztę kolejki zastępuje `list` bez powtórek.
pub fn replace_upcoming(list: Vec<Value>) -> bool {
    let (mut q, index) = headless::with_queue(|q, i| (q.to_vec(), i));
    q.truncate(added_end(&q, index));
    let have: std::collections::HashSet<String> = q.iter().filter_map(|t| t["id"].as_str().map(str::to_string)).collect();
    let keep = zp::filters::Keep::now();
    q.extend(
        list.into_iter()
            .filter(|t| keep.track(t, None) && t["id"].as_str().is_some_and(|id| !have.contains(id))),
    );
    if !edit(0, 0, q, index, true) {
        return false;
    }
    crate::player::poke();
    with_window(render);
    true
}

/// Gra dalej, a radio zastępuje resztę kolejki.
pub fn radio_here(list: Vec<Value>) {
    if !replace_upcoming(list) {
        return;
    }
    headless::set_plan_value("shuffle", Value::Bool(false));
    headless::set_plan_value("unshuffled", Value::Null);
    headless::set_plan_value("playingFrom", Value::Null);
    crate::player::poke();
    with_window(render);
}

/// Koniec dołożonych zaraz za bieżącym.
fn added_end(q: &[Value], index: usize) -> usize {
    let mut i = index + 1;
    while i < q.len() && flag(&q[i], "added") {
        i += 1;
    }
    i.min(q.len())
}

/// Dołożone zostają na początku; układamy je dopiero, gdy za nimi nic nie ma.
fn sort_from(q: &[Value], index: usize) -> usize {
    let end = added_end(q, index);
    if end < q.len() {
        end - 1
    } else {
        index
    }
}

/// Tempo rosnąco albo gatunkami w kolejności pierwszego wystąpienia; nieznane na koniec.
fn sort_upcoming(q: &[Value], index: usize, feel: &Feels, by: By) -> Vec<Value> {
    let start = (index + 1).min(q.len());
    let end = (start + SORT_MAX).min(q.len());
    let id = |t: &Value| t["id"].as_str().unwrap_or("").to_string();
    let mut genres: Vec<&str> = Vec::new();
    for t in &q[start..end] {
        if let Some(Some(g)) = feel.get(&id(t)).map(|f| f.1.as_deref()) {
            if !genres.contains(&g) {
                genres.push(g);
            }
        }
    }
    let key = |t: &Value| {
        let f = feel.get(&id(t));
        let k = match by {
            By::Tempo => f.and_then(|f| f.0),
            By::Genre => f
                .and_then(|f| f.1.as_deref())
                .and_then(|g| genres.iter().position(|x| *x == g))
                .map(|p| p as f64),
        };
        k.unwrap_or(f64::INFINITY)
    };
    let mut part: Vec<(f64, &Value)> = q[start..end].iter().map(|t| (key(t), t)).collect();
    part.sort_by(|a, b| a.0.total_cmp(&b.0));
    q[..start]
        .iter()
        .chain(part.into_iter().map(|p| p.1))
        .chain(&q[end..])
        .cloned()
        .collect()
}

fn set_sorting(p: Option<(usize, usize)>) {
    ST.with(|s| s.borrow_mut().sorting = p);
    with_window(|w| {
        let text = headless::with_queue(|q, _| status(q));
        w.global::<Queue>().set_summary(text.into());
    });
}

/// Sortowanie następnych utworów: trzy analizy naraz, postęp w nagłówku, na koniec układamy aktualną kolejkę.
fn sort(by: By) {
    let part: Vec<Value> = headless::with_queue(|q, i| {
        q.iter()
            .skip(sort_from(q, i) + 1)
            .take(SORT_MAX)
            .cloned()
            .collect()
    });
    if ST.with(|s| s.borrow().sorting.is_some()) || part.len() < 2 {
        return;
    }
    let total = part.len();
    set_sorting(Some((0, total)));
    let part = std::sync::Arc::new(part);
    let next = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let feel = std::sync::Arc::new(std::sync::Mutex::new(Feels::new()));
    zp::rt::spawn(async move {
        // trzy naraz: każdy utwór to pobranie minuty dźwięku albo dwa zapytania do Deezera
        let workers: Vec<_> = (0..3)
            .map(|_| {
                let (part, next, feel) = (part.clone(), next.clone(), feel.clone());
                zp::rt::spawn(async move {
                    loop {
                        let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(t) = part.get(n) else { break };
                        let id = t["id"].as_str().unwrap_or("").to_string();
                        let artist = t["artist"].as_str().unwrap_or("").to_string();
                        let title = t["title"].as_str().unwrap_or("").to_string();
                        let genre = (by == By::Genre).then_some((artist.as_str(), title.as_str()));
                        let got = na::feel(&id, duration(t), by == By::Tempo, genre, false).await;
                        let done = {
                            let mut f = feel.lock().unwrap_or_else(|p| p.into_inner());
                            if let Ok(g) = got {
                                f.insert(id, (g.bpm, g.genre));
                            }
                            f.len()
                        };
                        let _ =
                            slint::invoke_from_event_loop(move || set_sorting(Some((done, total))));
                    }
                })
            })
            .collect();
        for w in workers {
            let _ = w.await;
        }
        let feel = std::mem::take(&mut *feel.lock().unwrap_or_else(|p| p.into_inner()));
        let _ = slint::invoke_from_event_loop(move || sorted(by, &feel, total));
    });
}

fn sorted(by: By, feel: &Feels, n: usize) {
    set_sorting(None);
    let known = feel.values().any(|f| match by {
        By::Tempo => f.0.is_some(),
        By::Genre => f.1.is_some(),
    });
    if !known {
        return toast::push(&tr("queueSortNone"), Tone::Error);
    }
    // kolejka mogła się zmienić w trakcie analizy, więc układamy tę aktualną
    let (full, index) =
        headless::with_queue(|q, i| (sort_upcoming(q, sort_from(q, i), feel, by), i));
    if edit(0, 0, full, index, true) {
        with_window(render);
    }
    toast::push(
        &tr("queueSorted").replace("{n}", &n.to_string()),
        Tone::Success,
    );
}

#[cfg(windows)]
pub(crate) mod layers {
    use super::{with_window, ST};
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{existing, Node};
    use crate::ui::{AppWindow, Theme};
    use slint::ComponentHandle;

    // box-shadow: -12px 0 40px rgb(0 0 0 / .5·shade); rozmycie CSS to dwie sigmy
    const SHADOW_X: f32 = -12.0;
    const SIGMA: f32 = 20.0;
    // wjazd szuflady z zapasem na klatkę
    const RIDE: std::time::Duration = std::time::Duration::from_millis(320);

    /// Szyna tekstu leży nad oknem, więc szuflada przycina ją i przyciemnia, a cień rysuje kompozytor nad nią.
    pub struct Layers {
        since: std::time::Instant,
        _group: Node,
        // pas cienia na lewo od szuflady i pod nią
        side: Node,
        below: Node,
        size: (usize, usize, usize),
        pad: f32,
    }

    /// Pasy cienia: lewy (od górnej krawędzi szuflady w dół) i dolny; premultiplied czerń.
    fn strips(w: usize, h: usize, k: f32, shade: f32) -> (usize, Vec<u32>, usize, Vec<u32>) {
        let pad = (SIGMA * 3.0 * k).ceil() as usize;
        let profile = |n: usize| {
            let mut m = vec![0.0f32; n + 2 * pad];
            m[pad..pad + n].fill(1.0);
            crate::blur::gauss_row(&m, SIGMA * k)
        };
        let (px, py) = (profile(w), profile(h));
        let a = 0.5 * shade.clamp(0.0, 1.0) * 255.0;
        let off = (-SHADOW_X * k).round() as usize;
        let pix = |x: usize, y: usize| ((px[x] * py[y] * a).round().clamp(0.0, 255.0) as u32) << 24;
        // lewy pas: od lewego brzegu cienia do krawędzi szuflady, od jej góry (pasek tytułu jest nad cieniem)
        let sw = pad + off;
        let sh = h + pad;
        let side = (0..sh)
            .flat_map(|y| (0..sw).map(move |x| (x, y + pad)))
            .map(|(x, y)| pix(x, y))
            .collect();
        // dolny pas: pod szufladą, od jej krawędzi do prawego brzegu cienia
        let bw = (w + pad).saturating_sub(off);
        let below = (0..pad)
            .flat_map(|y| (0..bw).map(move |x| (x + sw, y + pad + h)))
            .map(|(x, y)| pix(x, y))
            .collect();
        (sw, side, bw, below)
    }

    /// Treść kompozytora (tekst, teledysk, widmo) leży nad oknem tylko w odtwarzaczu.
    pub fn over(w: &AppWindow) -> bool {
        existing().is_some() && w.global::<crate::ui::Nav>().get_tab() == "player"
    }

    /// Szyna tekstu mogła powstać dopiero przy otwartej szufladzie.
    pub fn ensure(w: &AppWindow) {
        if ST.with(|s| s.borrow().layers.is_none()) && existing().is_some() {
            moved(w);
        }
    }

    pub fn moved(w: &AppWindow) {
        let (x, y, dw, dh, slide) = ST.with(|s| {
            let mut s = s.borrow_mut();
            let (x, y, dw, dh) = s.rect;
            (x, y, dw, dh, std::mem::take(&mut s.slide))
        });
        let Some(comp) = existing().filter(|_| over(w)) else { return };
        let Some(owner) = crate::chrome::hwnd_of(w) else {
            return;
        };
        w.global::<crate::ui::Queue>().set_layered(true);
        let k = w.window().scale_factor();
        let size = (
            (dw * k).round() as usize,
            (dh * k).round() as usize,
            (w.global::<Theme>().get_shade() * 100.0) as usize,
        );
        let res = ST.with(|s| -> windows::core::Result<()> {
            let mut s = s.borrow_mut();
            let fresh = s.layers.is_none();
            if s.layers.as_ref().is_none_or(|l| l.size != size) {
                s.layers = None;
                let shade = w.global::<Theme>().get_shade();
                let (sw, mut side, bw, mut below) = strips(size.0, size.1, k, shade);
                if i_slint_core::mirrored() {
                    side.chunks_mut(sw).for_each(<[u32]>::reverse);
                    below.chunks_mut(bw).for_each(<[u32]>::reverse);
                }
                let pad = (SIGMA * 3.0 * k).ceil();
                let group = comp.overlay()?;
                let side = comp.layer(
                    owner,
                    Some(&group),
                    &side,
                    sw as i32,
                    (size.1 + pad as usize) as i32,
                )?;
                let below = comp.layer(owner, Some(&group), &below, bw as i32, pad as i32)?;
                s.layers = Some(Layers {
                    since: std::time::Instant::now(),
                    _group: group,
                    side,
                    below,
                    size,
                    pad,
                });
            }
            let l = s.layers.as_ref().expect("ustawione wyżej");
            let (left, top) = ((x * k).round(), (y * k).round());
            let off = (-SHADOW_X * k).round();
            let flip = |x: f32, width: f32| crate::layers::flip_x(w.window(), x, width);
            let (side_w, below_w) = (l.pad + off, size.0 as f32 + l.pad - off);
            l.side.place(flip(left - off - l.pad, side_w), top)?;
            l.below.place(flip(left, below_w), top + size.1 as f32)?;
            // krawędź jedzie od prawego brzegu okna tą samą sprężyną co szuflada w Slincie: spring(0) o czasie 0,28 s
            let from = left + size.0 as f32;
            let ride = |to: f32, width: f32| {
                comp.motion(&[Step {
                    at: 0.0,
                    secs: crate::layers::motion::spring_secs(0.28),
                    from: flip(from + to - left, width),
                    to: flip(to, width),
                    ease: Ease::Spring(0.0),
                }])
            };
            if slide && fresh {
                l.side.move_x(&ride(left - off - l.pad, side_w)?)?;
                l.below.move_x(&ride(left, below_w)?)?;
                comp.clip_content(0.0, Some(&ride(left, 0.0)?))?;
            } else {
                comp.clip_content(flip(left, 0.0), None)?;
            }
            if fresh {
                // przyciemnienie 45% wchodzi przez 0,2 s
                let fade = comp.motion(&[Step {
                    at: 0.0,
                    secs: 0.2,
                    from: 1.0,
                    to: 0.55,
                    ease: Ease::Css(0.25, 0.1, 0.25, 1.0),
                }])?;
                comp.fade_content(&fade)?;
            }
            Ok(())
        });
        if let Err(e) = res.and_then(|_| comp.commit()) {
            zenith_player_lib::diag::warn(format!("[app] queue drawer over lyrics: {e}"));
        }
        slint::Timer::single_shot(RIDE, || with_window(crate::cinema::tick));
    }

    /// Lewa krawędź szuflady, która już wjechała: za nią widać okno, więc nic nie kopiuje jego pikseli na wierzch.
    pub fn edge() -> Option<f32> {
        ST.with(|s| {
            let s = s.borrow();
            s.layers.as_ref().filter(|l| l.since.elapsed() >= RIDE).map(|_| s.rect.0)
        })
    }

    pub fn hide() {
        let had = ST.with(|s| s.borrow_mut().layers.take()).is_some();
        let Some(comp) = existing().filter(|_| had) else {
            return;
        };
        let res = comp
            .clip_content(if i_slint_core::mirrored() { -1e6 } else { 1e6 }, None)
            .and_then(|_| comp.content_opacity(1.0))
            .and_then(|_| comp.commit());
        with_window(crate::cinema::tick);
        if let Err(e) = res {
            zenith_player_lib::diag::warn(format!("[app] queue drawer over lyrics: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn removed_rows_slide_and_other_changes_fade() {
        let v = |s: &str| s.chars().map(String::from).collect::<Vec<_>>();
        assert_eq!(shift(&v("abcd"), &v("abcd")), None);
        assert_eq!(shift(&v("abcd"), &v("acd")), Some((1, Some(1))));
        assert_eq!(shift(&v("abcde"), &v("ade")), Some((1, Some(2))));
        assert_eq!(shift(&v("abcd"), &v("abdc")), Some((2, None)));
        assert_eq!(shift(&v("abc"), &v("abxc")), Some((2, None)));
        assert_eq!(shift(&v("abc"), &v("ab")), Some((2, None)), "ostatni wiersz nie ma czym się zakryć");
    }

    #[test]
    fn sort_keeps_added_and_unknown_last() {
        let t = |id: &str, added: bool| json!({ "id": id, "added": added });
        // bieżący 0, dołożony 1, potem a b c d
        let q = vec![
            t("x", false),
            t("n", true),
            t("a", false),
            t("b", false),
            t("c", false),
            t("d", false),
        ];
        assert_eq!(sort_from(&q, 0), 1);
        let mut feel = Feels::new();
        feel.insert("a".into(), (Some(128.0), Some("rock".into())));
        feel.insert("b".into(), (Some(90.0), Some("pop".into())));
        feel.insert("d".into(), (Some(100.0), Some("rock".into())));
        let ids = |v: Vec<Value>| {
            v.iter()
                .map(|t| t["id"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(sort_upcoming(&q, 1, &feel, By::Tempo)),
            ["x", "n", "b", "d", "a", "c"]
        );
        assert_eq!(
            ids(sort_upcoming(&q, 1, &feel, By::Genre)),
            ["x", "n", "a", "d", "b", "c"]
        );
        // same dołożone za bieżącym: układamy je
        let only = vec![t("x", false), t("n", true), t("m", true)];
        assert_eq!(sort_from(&only, 0), 0);
    }

    #[test]
    fn sections_follow_queue_flags() {
        let q = vec![
            json!({}),
            json!({}),
            json!({ "added": true }),
            json!({}),
            json!({ "similar": true }),
        ];
        let kinds = |i| sections(&q, i);
        assert_eq!(
            kinds(1),
            vec![
                (0, Kind::Played),
                (1, Kind::Now),
                (2, Kind::Added),
                (3, Kind::Next),
                (4, Kind::Similar)
            ]
        );
        assert_eq!(kinds(0)[0], (0, Kind::Now));
        assert!(sections(&q, 9).is_empty());
    }

    #[test]
    fn drop_keeps_current_or_takes_next() {
        // przed bieżącym: indeks w lewo; bieżący: następny wchodzi na jego miejsce
        let set = |v: &[usize]| v.iter().copied().collect::<BTreeSet<_>>();
        assert_eq!(drop_rows(4, 2, &set(&[0])), (1, false, true));
        assert_eq!(drop_rows(4, 2, &set(&[2])), (2, true, true));
        // ostatni i bieżący: zostaje poprzedni, nic za nim
        assert_eq!(drop_rows(3, 2, &set(&[2])), (1, true, false));
        assert_eq!(drop_rows(1, 0, &set(&[0])), (0, true, false));
        // kilka naraz, z bieżącym w środku: następny ocalały wchodzi na jego miejsce
        assert_eq!(drop_rows(6, 3, &set(&[1, 3, 4])), (2, true, true));
        assert_eq!(drop_rows(3, 1, &set(&[0, 1, 2])), (0, true, false));
    }

    #[test]
    fn undo_puts_rows_back_after_other_changes() {
        let q = |s: &str| s.chars().map(|c| json!({ "id": c.to_string() })).collect::<Vec<_>>();
        let back = |before: &str, gone: &[usize], now: &str, index: usize| {
            let gone: BTreeSet<usize> = gone.iter().copied().collect();
            let (q, cur) = put_back(&q(before), &gone, &q(now), index)?;
            Some((q.iter().map(|t| t["id"].as_str().unwrap()).collect::<String>(), cur))
        };
        let is = |s: &str, cur: usize| Some((s.to_string(), cur));
        assert_eq!(back("abcde", &[2], "abde", 1), is("abcde", 1));
        assert_eq!(back("axa", &[0], "xa", 0), is("axa", 1), "ten sam utwór dwa razy");
        // „c”, potem „d”: cofnięte w tej samej kolejności stoją jak na początku
        assert_eq!(back("abcde", &[2], "abe", 2), is("abce", 3));
        assert_eq!(back("abde", &[2], "abce", 3), is("abcde", 4));
        // radio doszło na koniec, a ostatni utwór wraca przed nie
        assert_eq!(back("ab", &[1], "arstu", 0), is("abrstu", 0));
        // pusta kolejka i kolejka, która nie ma już z tamtą nic wspólnego
        assert_eq!(back("ab", &[0], "", 0), is("a", 0));
        assert_eq!(back("abcde", &[1], "arstuvw", 0), None);
    }

    #[test]
    fn move_keeps_index_and_added() {
        let mut q = vec![
            json!({ "id": "a" }),
            json!({ "id": "b" }),
            json!({ "id": "c", "added": true }),
            json!({ "id": "d" }),
        ];
        // d przeniesiony między dołożone za bieżącym staje się dołożony
        assert_eq!(move_in(&mut q, 1, &[3], 2), 1);
        assert_eq!(q[2]["id"], "d");
        assert_eq!(q[2]["added"], true);
        // bieżący przeniesiony na początek zabiera ze sobą indeks
        assert_eq!(move_in(&mut q, 1, &[1], 0), 0);
        assert_eq!(q[0]["id"], "b");
        // dołożony wyniesiony przed bieżący przestaje nim być
        let mut q = vec![json!({ "id": "a" }), json!({ "id": "b", "added": true })];
        assert_eq!(move_in(&mut q, 0, &[1], 0), 1);
        assert!(q[0].get("added").is_none());
    }

    #[test]
    fn a_block_moves_together_and_keeps_the_playing_song() {
        let ids = |q: &[Value]| q.iter().map(|t| t["id"].as_str().unwrap().to_string()).collect::<String>();
        let queue = || "abcdef".chars().map(|c| json!({ "id": c.to_string() })).collect::<Vec<_>>();
        // a i d przed f: grające c cofa się o jedno miejsce, a kolejność w bloku zostaje
        let mut q = queue();
        assert_eq!(move_in(&mut q, 2, &[0, 3], 3), 1);
        assert_eq!(ids(&q), "bceadf");
        // grający w środku bloku jedzie razem z nim
        let mut q = queue();
        assert_eq!(move_in(&mut q, 4, &[2, 4], 0), 1);
        assert_eq!(ids(&q), "ceabdf");
        assert!(stays(&[1, 2], 1) && stays(&[1, 2], 3) && !stays(&[1, 2], 0) && !stays(&[1, 3], 2));
    }

    #[test]
    fn search_in_the_queue_ignores_accents_and_keeps_numbers() {
        let q = [json!({ "title": "Żółw", "artist": "A" }), json!({ "title": "B", "artist": "Zolw" }), json!({ "title": "C" })];
        assert_eq!(matching(&q, " zolw "), [0, 1]);
        assert_eq!(matching(&q, "zolw a"), [0]);
        assert_eq!(matching(&q, ""), [0, 1, 2]);
    }

    #[test]
    fn crescent_hugs_top_edge() {
        let (a, h) = crescent(40, 10.0, 2.0);
        assert_eq!(h, 12);
        // środek: pełne 2 px na samej górze, niżej pusto
        assert_eq!((a[20], a[40 + 20], a[2 * 40 + 20]), (255, 255, 0));
        // przy samym brzegu pas schodzi na wysokość promienia
        assert_eq!(a[0], 0);
        assert!(a[10 * 40] > 0);
    }

    #[test]
    fn total_rounds_whole() {
        assert_eq!(total(3599.0), "1 h 0 min");
        assert_eq!(total(480.0), "8 min");
    }
}
