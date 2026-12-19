// Szuflada kolejki (QueueDrawer.tsx i useQueueActions.ts): wiersze z kolejki silnika, zmiany przez edit_queue.
use crate::covers::{self, Size};
use crate::ui::{AppWindow, Now, QRow, Queue};
use serde_json::Value;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use zenith_player_lib::native_audio::{self as na, headless};
use zenith_player_lib::{self as zp, cover_cache, prefs};

const AUTOPLAY: &str = "zenith_autoplay_similar";
// wysokości z queue.slint: wiersz 60, nagłówek sekcji 30 + 6, odstęp 6 (pierwszy 12 = padding listy)
const ROW: f32 = 60.0;
const HEAD: f32 = 36.0;
// wiersze w Slincie: widok i tyle px nad nim i pod nim, jak overscan useWindowedList
const OVERSCAN: f32 = 400.0;
// okładki zostają w pamięci jeszcze tyle wierszy poza oknem, żeby krótkie przewinięcie ich nie dekodowało od nowa
const KEEP: usize = 40;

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
    title: SharedString,
    artist: SharedString,
    explicit: bool,
    suggested: bool,
    url: String,
}

impl Lite {
    fn of(t: &Value) -> Self {
        Lite {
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
    // górna krawędź bloku każdego wiersza (z nagłówkiem sekcji) w px logicznych treści listy
    tops: Vec<f32>,
    heads: HashMap<usize, SharedString>,
    // wiersze od..do wysłane do Slinta
    window: (usize, usize),
    thumbs: HashMap<String, Image>,
    asked: std::collections::HashSet<String>,
    view: (f32, f32),
    // końcowy prostokąt szuflady w px logicznych okna; `slide` do pierwszego ułożenia warstw po otwarciu
    rect: (f32, f32, f32, f32),
    slide: bool,
    drag: Option<Drag>,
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
    static ST: RefCell<St> = RefCell::new(St::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
    static ROWS: Rc<VecModel<QRow>> = Rc::new(VecModel::default());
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

/// queueSections z utils/queue.ts: początek każdej niepustej sekcji.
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

/// dropFromQueue dla jednego wiersza: nowy indeks, czy zniknął bieżący i czy coś jest za nim.
fn drop_at(len: usize, index: usize, gone: usize) -> (usize, bool, bool) {
    let left = len - 1;
    let before = index - usize::from(gone < index);
    (
        before.min(left.saturating_sub(1)),
        gone == index,
        before < left,
    )
}

/// tracksLabel z utils/playlists.ts (polska odmiana „utwory/utworów”).
fn tracks_label(n: usize) -> String {
    if n == 1 {
        return tr("pmTracksOne");
    }
    let tens = n % 100;
    let few = (2..=4).contains(&(n % 10)) && !(12..=14).contains(&tens);
    tr(if few { "pmTracksFew" } else { "pmTracks" }).replace("{n}", &n.to_string())
}

/// fmtTotal: zaokrąglona całość, bo osobno zaokrąglona reszta z godziny dawała „1 h 60 min”.
fn total(sec: f64) -> String {
    let all = (sec / 60.0).round() as u64;
    let (h, m) = (all / 60, all % 60);
    if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min")
    }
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
    g.on_close(|| with_window(close));
    g.on_select(|i| pick(i as usize));
    g.on_remove(|i| remove(i as usize));
    g.on_clear(clear);
    g.on_toggle_autoplay(|| {
        with_window(|w| {
            let g = w.global::<Queue>();
            let on = !g.get_autoplay();
            g.set_autoplay(on);
            radio(on);
            zp::rt::spawn_blocking(move || prefs::put(AUTOPLAY, if on { "1" } else { "0" }));
        })
    });
    // shortcut: menu „Więcej” (zapis, usuń odtworzone, sortowanie) przychodzi w kroku C szuflady
    g.on_more(|_, _, _, _| {});
    g.on_scrolled(|top, h| {
        ST.with(|s| s.borrow_mut().view = (top, h));
        with_window(window);
    });
    g.on_drag(|phase, row, y| with_window(|w| drag(w, phase, row, y)));
    g.on_nav(|delta, alt| with_window(|w| nav(w, delta, alt)));
    g.on_activate(|| {
        with_window(|w| {
            let at = w.global::<Queue>().get_focus_row();
            if at >= 0 {
                pick(at as usize);
            }
        })
    });
    g.on_moved(|x, y, dw, dh| {
        ST.with(|s| s.borrow_mut().rect = (x, y, dw, dh));
        with_window(|w| marks(w, dw));
        #[cfg(windows)]
        with_window(layers::moved);
    });
}

/// Bez okna radio na końcu kolejki dociąga silnik; plan webowy wyłącza je tak samo, flagą autoodtwarzania.
fn radio(on: bool) {
    let cur = headless::plan_value("radio");
    let next = match (on, cur.is_object()) {
        (true, true) => return,
        (true, false) => serde_json::json!({ "lang": zp::innertube::native_lang() }),
        (false, _) => Value::Bool(false),
    };
    headless::set_plan_value("radio", next);
}

pub fn toggle(w: &AppWindow) {
    if w.global::<Queue>().get_open() {
        close(w);
    } else {
        open(w);
    }
}

fn open(w: &AppWindow) {
    render(w);
    let start = ST.with(|s| {
        let s = s.borrow();
        let gap = if s.index == 0 { 12.0 } else { 6.0 };
        // przewijamy raz na otwarcie jak rowTop − 30 − 12; rowTop w wersji webowej liczy się bez paddingu listy
        s.tops
            .get(s.index)
            .map_or(0.0, |t| (t + gap + HEAD - 12.0 - 30.0 - 12.0).max(0.0))
    });
    let g = w.global::<Queue>();
    g.set_start_y(start);
    ST.with(|s| s.borrow_mut().slide = true);
    #[cfg(windows)]
    g.set_layered(crate::layers::windows::existing().is_some());
    g.set_open(true);
    w.global::<Now>().set_queue_open(true);
}

fn close(w: &AppWindow) {
    let g = w.global::<Queue>();
    g.set_open(false);
    g.set_focus_row(-1);
    g.set_focus_ring(false);
    end_drag(w);
    w.global::<Now>().set_queue_open(false);
    #[cfg(windows)]
    layers::hide();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.thumbs.clear();
        s.asked.clear();
        s.rows = Vec::new();
        s.window = (0, 0);
    });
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
    layers::ensure(w);
}

fn render(w: &AppWindow) {
    let rev = headless::queue_rev();
    let (index, sections, rows, summary) = headless::with_queue(|q, index| {
        let rows: Vec<Lite> = q.iter().map(Lite::of).collect();
        (index, sections(q, index), rows, summary(q))
    });
    let heads: HashMap<usize, SharedString> = sections
        .into_iter()
        .map(|(i, k)| (i, head(k).into()))
        .collect();
    let mut y = 0.0;
    let tops: Vec<f32> = (0..rows.len())
        .map(|i| {
            let top = y;
            let gap = if i == 0 { 12.0 } else { 6.0 };
            y += gap + ROW + if heads.contains_key(&i) { HEAD } else { 0.0 };
            top
        })
        .collect();
    let len = rows.len();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.rev = rev;
        s.index = index;
        s.rows = rows;
        s.tops = tops;
        s.heads = heads;
    });
    let g = w.global::<Queue>();
    if g.get_focus_row() >= len as i32 {
        g.set_focus_row(len as i32 - 1);
    }
    g.set_summary(summary.into());
    g.set_many(len > 1);
    g.set_count(len as i32);
    // padding listy 12 px pod ostatnim wierszem
    g.set_list_h(if len == 0 { 0.0 } else { y + 12.0 });
    window(w);
}

/// useWindowedList: do Slinta idą wiersze widoku z zapasem, każdy z dokładnym `y`; okładki tylko dla nich.
fn window(w: &AppWindow) {
    let px = (44.0 * w.window().scale_factor()).round() as u32;
    let (rows, want) = ST.with(|s| {
        let mut s = s.borrow_mut();
        let (top, h) = s.view;
        let from = s
            .tops
            .partition_point(|&t| t <= top - OVERSCAN)
            .saturating_sub(1);
        let to = s
            .tops
            .partition_point(|&t| t < top + h.max(800.0) + OVERSCAN);
        s.window = (from, to);
        let keep = from.saturating_sub(KEEP)..(to + KEEP).min(s.rows.len());
        let kept: std::collections::HashSet<String> =
            s.rows[keep].iter().map(|r| r.url.clone()).collect();
        s.thumbs.retain(|u, _| kept.contains(u));
        s.asked.retain(|u| kept.contains(u));
        let mut want = Vec::new();
        let rows: Vec<QRow> = (from..to)
            .map(|i| {
                let r = &s.rows[i];
                let cover = s.thumbs.get(&r.url).cloned();
                if cover.is_none() && !r.url.is_empty() && !s.asked.contains(&r.url) {
                    want.push(r.url.clone());
                }
                QRow {
                    index: i as i32,
                    y: s.tops[i],
                    head: s.heads.get(&i).cloned().unwrap_or_default(),
                    title: r.title.clone(),
                    artist: r.artist.clone(),
                    explicit: r.explicit,
                    suggested: r.suggested,
                    has_cover: cover.is_some(),
                    cover: cover.unwrap_or_default(),
                    active: i == s.index,
                }
            })
            .collect();
        s.asked.extend(want.iter().cloned());
        (rows, want)
    });
    ROWS.with(|m| sync(m, rows));
    for url in want {
        fetch(url, px);
    }
}

// pozycje modelu zostają, zmieniają się tylko ich dane, więc Slint nie buduje widocznych wierszy od nowa
fn sync(m: &VecModel<QRow>, rows: Vec<QRow>) {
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
        let Ok(bytes) = cover_cache::get(covers::cache_px(px), url.clone()).await else {
            return;
        };
        let Some(buf) = zp::rt::spawn_blocking(move || covers::fit(&bytes, px, px, 1.0))
            .await
            .ok()
            .flatten()
        else {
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
                (from..to.min(s.rows.len()))
                    .filter(|&i| s.rows[i].url == url)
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

/// slotAt z useReorder: pierwszy wiersz, którego środek leży pod wskaźnikiem, albo koniec listy.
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
            ST.with(|s| s.borrow_mut().drag = Some(d));
            g.set_drag_from(row);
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
                g.set_drag_over(d.over as i32);
            }
        }
        _ => {
            let d = ST.with(|s| s.borrow().drag);
            end_drag(w);
            let Some(d) = d.filter(|d| d.moved && phase == 2) else {
                return;
            };
            let len = ST.with(|s| s.borrow().tops.len());
            let to = if d.over > d.from { d.over - 1 } else { d.over };
            let to = to.min(len.saturating_sub(1));
            if to != d.from {
                reorder(d.from, to);
            }
        }
    }
}

/// Strzałki przenoszą fokus między wierszami (pierwsza pokazuje bieżący), z Altem przestawiają wiersz.
fn nav(w: &AppWindow, delta: i32, alt: bool) {
    let g = w.global::<Queue>();
    let len = ST.with(|s| s.borrow().tops.len()) as i32;
    let f = g.get_focus_row();
    let to = if f < 0 {
        ST.with(|s| s.borrow().index) as i32
    } else {
        f + delta
    };
    if !(0..len).contains(&to) {
        return;
    }
    if alt && f >= 0 {
        reorder(f as usize, to as usize);
    }
    g.set_focus_row(to);
    g.set_focus_ring(true);
    let top = ST.with(|s| item_top(&s.borrow(), to as usize));
    g.set_reveal_top(top);
    g.set_reveal_bottom(top + ROW);
    g.set_reveal_seq(g.get_reveal_seq() + 1);
}

/// moveInQueue: przestawia wiersz i ustala, czy należy do dołożonych przez użytkownika.
fn move_in(q: &mut Vec<Value>, index: usize, from: usize, to: usize) -> usize {
    let moved = q.remove(from);
    q.insert(to, moved);
    let at = if from == index {
        to
    } else if from < index && to >= index {
        index - 1
    } else if from > index && to <= index {
        index + 1
    } else {
        index
    };
    // upuszczony między dołożone należy do nich, a wyniesiony w resztę źródła już nie
    let added = to > at
        && (q.get(to + 1).is_some_and(|t| flag(t, "added"))
            || (flag(&q[to], "added") && (to == at + 1 || flag(&q[to - 1], "added"))));
    if added != flag(&q[to], "added") {
        if let Some(o) = q[to].as_object_mut() {
            if added {
                o.insert("added".into(), Value::Bool(true));
            } else {
                o.remove("added");
            }
        }
    }
    at
}

fn reorder(from: usize, to: usize) {
    let mut q = headless::plan_value("queue")
        .as_array()
        .cloned()
        .unwrap_or_default();
    if from == to || from >= q.len() || to >= q.len() {
        return;
    }
    let at = move_in(&mut q, headless::upcoming(0).0, from, to);
    if edit(0, 0, q, at, true) {
        with_window(render);
    }
}

fn playing() -> bool {
    let s = na::zaudio_snapshot();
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

fn edit(start: usize, delete: usize, insert: Vec<Value>, index: usize, full: bool) -> bool {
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
fn remove(i: usize) {
    let (index, len) = (
        headless::upcoming(0).0,
        headless::plan_value("queue").as_array().map_or(0, Vec::len),
    );
    if i >= len {
        return;
    }
    let was_playing = playing();
    let (at, swapped, follows) = drop_at(len, index, i);
    if !edit(i, 1, Vec::new(), at, false) {
        return;
    }
    if len == 1 || (swapped && !(follows && was_playing)) {
        // shortcut: bez wczytania utworu na pauzie; play rusza go od zera z indeksu silnika
        na::zaudio_cmd(na::Cmd::ClearSrc);
    } else if swapped {
        headless::jump(at);
    }
    crate::player::poke();
    with_window(render);
}

/// clear: zostaje sam bieżący utwór.
// shortcut: bez „Cofnij” w powiadomieniu, bo okno natywne nie ma jeszcze powiadomień
fn clear() {
    let cur = headless::current_track();
    let keep = if cur.is_object() {
        vec![cur]
    } else {
        Vec::new()
    };
    if edit(0, 0, keep, 0, true) {
        with_window(render);
    }
}

#[cfg(windows)]
mod layers {
    use super::ST;
    use crate::layers::motion::{Ease, Step};
    use crate::layers::windows::{existing, Node};
    use crate::ui::{AppWindow, Theme};
    use slint::ComponentHandle;

    // box-shadow: -12px 0 40px rgb(0 0 0 / .5·shade); rozmycie CSS to dwie sigmy
    const SHADOW_X: f32 = -12.0;
    const SIGMA: f32 = 20.0;

    /// Szyna tekstu leży nad oknem, więc szuflada przycina ją i przyciemnia, a cień rysuje kompozytor nad nią.
    pub struct Layers {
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
        let Some(comp) = existing() else { return };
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
                let (sw, side, bw, below) = strips(size.0, size.1, k, shade);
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
            l.side.place(left - off - l.pad, top)?;
            l.below.place(left, top + size.1 as f32)?;
            // queueSlideIn: krawędź jedzie od prawego brzegu okna tą samą krzywą co szuflada w Slincie
            let from = left + size.0 as f32;
            let ride = |to: f32| {
                comp.motion(&[Step {
                    at: 0.0,
                    secs: 0.28,
                    from: from + to - left,
                    to,
                    ease: Ease::Css(0.25, 1.0, 0.4, 1.2),
                }])
            };
            if slide && fresh {
                l.side.move_x(&ride(left - off - l.pad)?)?;
                l.below.move_x(&ride(left)?)?;
                comp.clip_content(left, Some(&ride(left)?))?;
            } else {
                comp.clip_content(left, None)?;
            }
            if fresh {
                // backdrop rgba(0,0,0,.45) z fadeIn 0,2 s ease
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
            zenith_player_lib::diag::warn(format!("[native] szuflada kolejki nad tekstem: {e}"));
        }
    }

    pub fn hide() {
        let had = ST.with(|s| s.borrow_mut().layers.take()).is_some();
        let Some(comp) = existing().filter(|_| had) else {
            return;
        };
        let res = comp
            .clip_content(1e6, None)
            .and_then(|_| comp.content_opacity(1.0))
            .and_then(|_| comp.commit());
        if let Err(e) = res {
            zenith_player_lib::diag::warn(format!("[native] szuflada kolejki nad tekstem: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
        assert_eq!(drop_at(4, 2, 0), (1, false, true));
        assert_eq!(drop_at(4, 2, 2), (2, true, true));
        // ostatni i bieżący: zostaje poprzedni, nic za nim
        assert_eq!(drop_at(3, 2, 2), (1, true, false));
        assert_eq!(drop_at(1, 0, 0), (0, true, false));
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
        assert_eq!(move_in(&mut q, 1, 3, 2), 1);
        assert_eq!(q[2]["id"], "d");
        assert_eq!(q[2]["added"], true);
        // bieżący przeniesiony na początek zabiera ze sobą indeks
        assert_eq!(move_in(&mut q, 1, 1, 0), 0);
        assert_eq!(q[0]["id"], "b");
        // dołożony wyniesiony przed bieżący przestaje nim być
        let mut q = vec![json!({ "id": "a" }), json!({ "id": "b", "added": true })];
        assert_eq!(move_in(&mut q, 0, 1, 0), 1);
        assert!(q[0].get("added").is_none());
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
