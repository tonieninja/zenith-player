//! Strzałki w listach: fokus przechodzi między wierszami i kartami z ui/rows.slint, także gdy lista rysuje tylko część.

use crate::ui::{AppWindow, Coll, Lib, Queue, Results, Rows};
use serde_json::Value;
use i_slint_core::accessibility::AccessibleStringProperty as Prop;
use i_slint_core::input::FocusReason;
use i_slint_core::item_tree::{ItemRc, ParentItemTraversalMode};
use i_slint_core::lengths::LogicalRect;
use i_slint_core::window::WindowInner;
use slint::{ComponentHandle, Model, SharedString, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::ops::ControlFlow;
use std::time::Duration;
use zenith_player_lib::{self as zp, native_audio::headless};

struct Spot {
    item: ItemRc,
    // `accessible-id` to „row” i nazwa listy z ui/rows.slint
    place: String,
    at: i32,
    rect: LogicalRect,
}

impl Spot {
    fn of(item: &ItemRc) -> Option<Spot> {
        let place = item.accessible_string_property(Prop::Id)?.strip_prefix("row")?.to_string();
        let at = item.accessible_string_property(Prop::ItemIndex)?.parse().ok()?;
        let geo = item.geometry();
        let rect = LogicalRect::new(item.map_to_window(geo.origin), geo.size);
        Some(Spot { item: item.clone(), place, at, rect })
    }

    fn selectable(&self) -> bool {
        self.item.accessible_string_property(Prop::ItemSelectable).is_some_and(|v| v == "true")
    }

    fn focus(&self, w: &AppWindow) {
        let keys = self.item.visit_descendants(|i| match i.downcast::<i_slint_core::items::FocusScope>() {
            Some(_) => ControlFlow::Break(i.clone()),
            None => ControlFlow::Continue(()),
        });
        if let Some(keys) = keys {
            // samo przewija listę, aż wiersz jest cały widoczny
            WindowInner::from_pub(w.window()).set_focus_item(&keys, true, FocusReason::Programmatic);
        }
    }
}

pub fn install(w: &AppWindow) {
    w.global::<Rows>().on_lifted(|place, at, _| {
        let all = dragged(&place, at);
        match all.as_slice() {
            [t] => t["title"].as_str().unwrap_or("").into(),
            [] => SharedString::new(),
            _ => crate::ago::tracks_label(all.len()).into(),
        }
    });
    let weak = w.as_weak();
    w.global::<Rows>().on_dropped(move |place, at, _, over| {
        let Some(w) = weak.upgrade() else { return };
        let all = dragged(&place, at);
        if all.is_empty() {
            return;
        }
        if over == "fav" {
            return crate::pickmenu::like(all, true);
        }
        let key = over.strip_prefix("lib:").map_or_else(|| over.to_string(), |id| format!("collection:{id}"));
        let target = crate::library::add_items(&all).into_iter().find(|m| m.key == key.as_str());
        match target {
            Some(m) => crate::library::add_chosen(&w, &key, &m.label, all),
            // pliku z dysku ani z własnego serwera nie da się dodać do playlisty na koncie
            None => crate::toast::push(zp::i18n::current().get("addToPlaylistFailed"), crate::toast::Tone::Error),
        }
    });
    let weak = w.as_weak();
    w.global::<Rows>().on_free(move || weak.upgrade().is_some_and(|w| !crate::keys::typing(&w)));
    let weak = w.as_weak();
    // od wciśnięcia do puszczenia przycisku mija ok. 90 ms, a YouTube może już szukać adresu
    w.global::<Rows>().on_pressed(move |place, at, song| {
        if song.starts_with("lib:") {
            return crate::library::ahead(&song);
        }
        if let Some(id) = weak.upgrade().and_then(|w| target(&w, &place, at, &song)) {
            headless::press(id);
        }
    });
    let weak = w.as_weak();
    w.global::<Rows>().on_near(move |on, place, at, song| {
        let here = (place, at, song);
        if !on {
            // wejście na sąsiedni wiersz bywa zgłoszone przed zejściem z poprzedniego
            if NEAR.with_borrow(|n| *n == here) {
                REST.with(Timer::stop);
            }
            return;
        }
        NEAR.set(here);
        let weak = weak.clone();
        REST.with(|t| {
            t.start(TimerMode::SingleShot, STILL, move || {
                let (place, at, song) = NEAR.with_borrow(Clone::clone);
                if let Some(id) = weak.upgrade().and_then(|w| target(&w, &place, at, &song)) {
                    headless::near(id);
                }
            });
        });
    });
}

// kursor przejeżdżający po liście stoi na wierszu krócej, a zatrzymany przed kliknięciem dłużej
const STILL: Duration = Duration::from_millis(80);

thread_local! {
    static NEAR: RefCell<(SharedString, i32, SharedString)> = RefCell::default();
    static REST: Timer = Timer::default();
}

/// Utwór, który zagra po kliknięciu, albo strona, która się otworzy; zaznaczanie nie robi żadnej z tych rzeczy.
fn target(w: &AppWindow, place: &str, at: i32, song: &str) -> Option<String> {
    let list = matches!(place, "collection" | "library" | "queue" | "search");
    if list && picked(w, place) > 0 {
        return None;
    }
    let song = match place {
        "suggest" => crate::suggest::near(at.max(0) as usize)?,
        _ => song.to_string(),
    };
    let id = |t: Option<Value>| Some(t?["id"].as_str()?.to_string());
    let track = match list {
        true => id(track(place, at)),
        false => crate::playerview::track_id(&song).then(|| song.clone()),
    };
    let page = || match place {
        "library" => id(crate::library::item_at(at.max(0) as usize)),
        _ => Some(song.clone()),
    };
    track.or_else(|| page().filter(|id| zp::innertube::is_page_id(id)))
}

/// Przeciągany wiersz, a gdy jest jednym z zaznaczonych, to wszystkie zaznaczone.
fn dragged(place: &str, at: i32) -> Vec<Value> {
    let (rows, tracks) = match place {
        "collection" => crate::collection::picked_rows(),
        "library" => crate::library::picked_rows(),
        "search" => crate::results::picked_rows(),
        _ => Default::default(),
    };
    match rows.contains(&(at.max(0) as usize)) {
        true => tracks,
        false => track(place, at).into_iter().collect(),
    }
}

fn track(place: &str, at: i32) -> Option<Value> {
    let at = at.max(0) as usize;
    match place {
        "collection" => crate::collection::track_at(at),
        "library" => crate::library::track_at(at),
        "queue" => headless::with_queue(|q, _| q.get(at).cloned()),
        "search" => crate::results::track_at(at).filter(crate::trackmenu::is_track),
        _ => None,
    }
}

/// Od tego wiersza zaczną strzałki; -1 to początek widocznej części listy.
pub fn at(w: &AppWindow, place: &str, i: i32) {
    let rows = w.global::<Rows>();
    rows.set_on(false);
    rows.set_place(place.into());
    rows.set_at(i);
}

pub fn forget(w: &AppWindow) {
    at(w, "", -1);
}

/// Klawisze idą do kolejki: do szuflady zawsze, do przypiętej, gdy ostatnio ruszany wiersz był w niej.
pub fn in_queue(w: &AppWindow) -> bool {
    w.global::<Queue>().get_open() && (w.get_dock_w() == 0.0 || w.global::<Rows>().get_place() == "queue")
}

/// Klawisz listy; fałsz oddaje go przewijaniu i skrótom.
pub fn press(w: &AppWindow, combo: &str) -> bool {
    match combo {
        "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight" => step(w, combo, false),
        "Shift+ArrowUp" | "Shift+ArrowDown" => step(w, &combo["Shift+".len()..], true),
        "Alt+ArrowUp" | "Alt+ArrowDown" if in_queue(w) => {
            let rows = w.global::<Rows>();
            let from = usize::try_from(rows.get_at()).ok();
            if let Some(to) = from.and_then(|i| crate::queue::nudge(i, combo == "Alt+ArrowDown")) {
                rows.set_at(to as i32);
                rows.set_on(true);
            }
            true
        }
        "Ctrl+Space" => {
            let spots = spots(w);
            let here = current(w, &spots).map(|i| &spots[i]).filter(|s| s.selectable());
            here.inspect(|s| select(w, s, true, false)).is_some()
        }
        "Delete" => remove(w),
        _ => false,
    }
}

fn spots(w: &AppWindow) -> Vec<Spot> {
    let queue = in_queue(w);
    let mut out = Vec::new();
    let root = ItemRc::new_root(WindowInner::from_pub(w.window()).component());
    root.visit_descendants(|i| {
        out.extend(Spot::of(i).filter(|s| (s.place == "queue") == queue));
        ControlFlow::<()>::Continue(())
    });
    out
}

/// Wiersz, na którym stoi klawiatura albo który ostatnio kliknięto; przewinięty poza widok już się nie liczy.
fn current(w: &AppWindow, spots: &[Spot]) -> Option<usize> {
    let rows = w.global::<Rows>();
    let place = rows.get_place();
    let is = |s: &Spot| s.item.is_visible();
    if !place.is_empty() {
        return spots.iter().position(|s| s.place == place.as_str() && s.at == rows.get_at() && is(s));
    }
    let mut item = WindowInner::from_pub(w.window()).focus_item.borrow().upgrade();
    while let Some(i) = item {
        if let Some(at) = spots.iter().position(|s| s.item == i && is(s)) {
            return Some(at);
        }
        item = i.parent_item(ParentItemTraversalMode::StopAtPopups);
    }
    None
}

fn step(w: &AppWindow, key: &str, extend: bool) -> bool {
    let spots = spots(w);
    let Some(from) = current(w, &spots) else {
        // świeżo otwarta kolejka zaczyna od granego utworu
        let playing = spots.iter().filter(|s| s.place == "queue" && w.global::<Rows>().get_at() < 0);
        let playing = playing.into_iter().find(|s| s.at as usize == crate::queue::current());
        let up = |s: &&Spot| (s.rect.min_y().round() as i32, s.rect.min_x().round() as i32);
        let first = playing.or_else(|| spots.iter().filter(|s| s.item.is_visible()).min_by_key(up));
        // w lewo i w prawo nie ma dokąd wejść na stronę, więc te klawisze zostają wolne
        return matches!(key, "ArrowUp" | "ArrowDown") && first.inspect(|s| s.focus(w)).is_some();
    };
    let rects: Vec<LogicalRect> = spots.iter().map(|s| s.rect).collect();
    // strona od prawej do lewej jest odbita dopiero przy rysowaniu
    let key = match key {
        "ArrowLeft" if i_slint_core::mirrored() => "ArrowRight",
        "ArrowRight" if i_slint_core::mirrored() => "ArrowLeft",
        k => k,
    };
    let Some(to) = next(&rects, from, key) else {
        return false;
    };
    let (from, to) = (&spots[from], &spots[to]);
    if extend && from.place == to.place && from.selectable() && to.selectable() {
        if picked(w, &from.place) == 0 {
            select(w, from, true, false);
        }
        select(w, to, false, true);
    }
    to.focus(w);
    true
}

/// Najbliższy prostokąt w stronę strzałki: w pionie z następnego rzędu ten najmniej w bok, w poziomie tylko z tego samego.
fn next(rects: &[LogicalRect], from: usize, key: &str) -> Option<usize> {
    let a = rects[from];
    let score = |b: &LogicalRect| {
        let side = (b.center().x - a.center().x).abs().round() as i32;
        let level = b.min_y() < a.max_y() && b.max_y() > a.min_y();
        // 1 px luzu na zaokrąglenia
        let (gap, ok) = match key {
            "ArrowDown" => (b.min_y() - a.max_y(), true),
            "ArrowUp" => (a.min_y() - b.max_y(), true),
            "ArrowRight" => (b.min_x() - a.max_x(), level),
            _ => (a.min_x() - b.max_x(), level),
        };
        (ok && gap >= -1.0).then_some((gap.round() as i32, side))
    };
    let all = rects.iter().enumerate().filter(|(i, _)| *i != from);
    all.filter_map(|(i, b)| Some((score(b)?, i))).min().map(|(_, i)| i)
}

fn picked(w: &AppWindow, place: &str) -> i32 {
    match place {
        "queue" => w.global::<Queue>().get_picked(),
        "library" => w.global::<Lib>().get_picked(),
        "search" => w.global::<Results>().get_picked(),
        _ => w.global::<Coll>().get_picked(),
    }
}

fn select(w: &AppWindow, s: &Spot, ctrl: bool, shift: bool) {
    match s.place.as_str() {
        "queue" => w.global::<Queue>().invoke_select(s.at, ctrl, shift),
        "library" => w.global::<Lib>().invoke_select(s.at, ctrl, shift),
        "search" => w.global::<Results>().invoke_select(s.at, ctrl, shift),
        _ => w.global::<Coll>().invoke_select(s.at, ctrl, shift),
    }
}

/// Delete tam, gdzie wiersz da się usunąć: zaznaczone, a bez zaznaczenia ten z fokusem.
fn remove(w: &AppWindow) -> bool {
    let rows = w.global::<Rows>();
    let place = if in_queue(w) { "queue".into() } else { rows.get_place() };
    let many = matches!(place.as_str(), "queue" | "library" | "collection") && picked(w, &place) > 0;
    let at = rows.get_at();
    // sam klik w wiersz go nie wskazuje, bo Delete skasowałby właśnie włączony utwór
    if !many && (!rows.get_on() || at < 0) {
        return false;
    }
    match place.as_str() {
        "queue" if many => w.global::<Queue>().invoke_remove_picked(),
        "queue" => w.global::<Queue>().invoke_remove(at),
        "library" if w.global::<Lib>().get_remove_label().is_empty() => return false,
        "library" if many => w.global::<Lib>().invoke_remove_picked(),
        "library" => match crate::library::track_at(at as usize) {
            Some(t) => crate::library::remove_tracks(w, vec![t]),
            None => return false,
        },
        "collection" if crate::collection::remove_label().is_none() => return false,
        "collection" if many => w.global::<Coll>().invoke_remove_picked(),
        "collection" => match crate::collection::track_at(at as usize) {
            Some(t) => crate::collection::remove_tracks(vec![t]),
            None => return false,
        },
        _ => return false,
    }
    true
}

/// Zapas wierszy nad widokiem listy i pod nim.
const SPARE: f32 = 400.0;

/// Po otwarciu listy i dalekim skoku zapas zaczyna od jednego wiersza i rośnie co klatkę, bo 35 nowych wierszy naraz to
/// kilkanaście ms w jednej klatce.
#[derive(Default)]
pub struct Spare {
    short: std::cell::Cell<f32>,
    /// ile tyknięć zegara jeszcze poczekać
    rest: std::cell::Cell<u32>,
    timer: slint::Timer,
}

impl Spare {
    pub fn px(&self) -> f32 {
        SPARE - self.short.get()
    }
}

/// `lay` dokłada wiersze listy, która zaczyna od nowa z małym zapasem.
pub fn spread(spare: &'static std::thread::LocalKey<Spare>, w: &AppWindow, lay: fn(&AppWindow)) {
    const STEP: f32 = 60.0;
    let weak = w.as_weak();
    spare.with(|s| {
        s.short.set(SPARE - STEP);
        // 200 ms: tyle trwa szybka część skoku, a jej klatki i tak budują co chwilę nowe wiersze
        s.rest.set(40);
        s.timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(5), move || {
            let Some(w) = weak.upgrade() else { return };
            if spare.with(|s| s.rest.replace(s.rest.get().saturating_sub(1))) > 0 {
                return;
            }
            spare.with(|s| {
                s.short.set((s.short.get() - STEP).max(0.0));
                if s.short.get() == 0.0 {
                    s.timer.stop();
                }
            });
            lay(&w);
        });
    });
}

/// Pierwsza karta półki po przewinięciu o `pages` stron po `per` kart; ostatnia strona zostaje pełna.
pub fn turn(start: usize, pages: i32, per: usize, total: usize) -> usize {
    let to = start as i64 + i64::from(pages) * per.max(1) as i64;
    to.clamp(0, total.saturating_sub(per) as i64) as usize
}

/// Czy okna wierszy [from, to) `a` i `b` nie mają nic wspólnego, czyli lista zaczyna od nowa.
pub fn apart(a: (usize, usize), b: (usize, usize)) -> bool {
    a.1 <= b.0 || b.1 <= a.0 || a.0 >= a.1
}

/// Część listy widoczna po przewinięciu: wspólne wiersze zostają nietknięte razem z narysowanym tekstem, a gdy nie ma
/// ani jednego, zmieniają się tylko dane, bo nowy wiersz kosztuje więcej niż podmiana.
pub fn sync<T: Clone + PartialEq + 'static>(m: &VecModel<T>, rows: Vec<T>) {
    let first = m.row_data(0);
    if let Some(gone) = m.iter().position(|r| rows.first() == Some(&r)) {
        (0..gone).for_each(|_| drop(m.remove(0)));
    } else if let Some(new) = rows.iter().position(|r| first.as_ref() == Some(r)) {
        rows[..new].iter().rev().for_each(|r| m.insert(0, r.clone()));
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use i_slint_core::lengths::{LogicalPoint, LogicalSize};

    #[test]
    fn a_shelf_turns_by_whole_pages() {
        assert_eq!(turn(0, 1, 5, 20), 5);
        assert_eq!((turn(10, 1, 5, 17), turn(12, -1, 5, 17), turn(3, -1, 5, 17)), (12, 7, 0));
        assert_eq!((turn(0, 1, 5, 4), turn(0, 1, 0, 3)), (0, 1), "krótka półka i półka przed układem");
    }

    #[test]
    fn a_list_starts_over_only_without_common_rows() {
        assert!(apart((0, 0), (0, 14)), "otwarcie");
        assert!(apart((0, 14), (14, 30)) && apart((900, 930), (0, 14)), "skok");
        assert!(!apart((0, 14), (13, 30)) && !apart((13, 30), (0, 14)), "przewinięcie");
        assert_eq!(Spare::default().px(), SPARE);
    }

    #[test]
    fn a_moved_window_keeps_the_rows_it_shares() {
        for (from, to) in [(3, 9), (0, 6), (2, 4), (20, 26), (5, 5), (4, 12)] {
            let m = VecModel::from((3..9).collect::<Vec<_>>());
            sync(&m, (from..to).collect());
            assert_eq!(m.iter().collect::<Vec<_>>(), (from..to).collect::<Vec<_>>());
        }
    }

    #[test]
    fn arrows_go_to_the_next_row_and_the_nearest_card() {
        let r = |x: f32, y: f32| LogicalRect::new(LogicalPoint::new(x, y), LogicalSize::new(100.0, 50.0));
        // dwa rzędy kart, w drugim tylko dwie, i szeroki wiersz pod nimi
        let mut all = vec![r(0.0, 0.0), r(110.0, 0.0), r(220.0, 0.0), r(0.0, 80.0), r(110.0, 80.0)];
        all.push(LogicalRect::new(LogicalPoint::new(0.0, 140.0), LogicalSize::new(320.0, 50.0)));
        assert_eq!(next(&all, 0, "ArrowRight"), Some(1));
        assert_eq!(next(&all, 0, "ArrowLeft"), None);
        assert_eq!(next(&all, 1, "ArrowDown"), Some(4));
        assert_eq!(next(&all, 2, "ArrowDown"), Some(4), "nad pustym miejscem najbliższa karta rzędu");
        assert_eq!(next(&all, 4, "ArrowDown"), Some(5));
        assert_eq!(next(&all, 5, "ArrowUp"), Some(4), "z szerokiego wiersza do środkowej karty");
        assert_eq!(next(&all, 5, "ArrowDown"), None);
    }
}
