//! Półki pod listą: inne wersje albumu i wydania, które YouTube podaje na jego stronie.
use crate::covers::{self, CoverKey, Size};
use crate::ui::{AppWindow, Card, Coll, Shelf};
use serde_json::Value;
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;
use zenith_player_lib as zp;

struct Row {
    title: String,
    more: Value,
    items: Vec<Value>,
    start: usize,
    cols: usize,
    thumb: f32,
    reach: bool,
    epoch: i32,
    dir: i32,
    page: Rc<VecModel<Card>>,
}

#[derive(Default)]
struct St {
    // półki ze strony przed filtrem ukrytych i zablokowanych
    raw: Value,
    gen: u64,
    rows: Vec<Row>,
    covers: HashMap<CoverKey, Image>,
    asked: HashSet<CoverKey>,
}

thread_local! {
    static ST: RefCell<St> = RefCell::default();
    static SHELVES: Rc<VecModel<Shelf>> = Rc::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

impl Row {
    fn of(s: &Value) -> Self {
        Row {
            title: s["title"].as_str().unwrap_or("").to_string(),
            more: s["more"].clone(),
            items: s["items"].as_array().cloned().unwrap_or_default(),
            start: 0,
            cols: 0,
            thumb: 0.0,
            reach: false,
            epoch: 0,
            dir: 0,
            page: Rc::default(),
        }
    }

    fn shown(&self) -> &[Value] {
        &self.items[self.start.min(self.items.len())..(self.start + self.cols).min(self.items.len())]
    }

    fn key(&self, t: &Value, scale: f32) -> CoverKey {
        let px = (self.thumb * scale).round().max(1.0) as u32;
        (covers::url(t, if scale >= 2.0 { Size::Big } else { Size::Medium }), px, px, 100)
    }

    fn shelf(&self) -> Shelf {
        Shelf {
            title: self.title.as_str().into(),
            more: !self.more.is_null(),
            page: ModelRc::from(self.page.clone()),
            can_prev: self.start > 0,
            can_next: self.cols > 0 && self.start + self.cols < self.items.len(),
            epoch: self.epoch,
            dir: self.dir,
            ..Shelf::default()
        }
    }
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with_borrow(slint::Weak::upgrade) {
        f(&w);
    }
}

/// `raw` null zdejmuje półki; te same przy odświeżeniu z sieci zostają nietknięte.
pub fn show(raw: &Value) {
    if ST.with_borrow(|st| st.raw == *raw) {
        return;
    }
    ST.with_borrow_mut(|st| st.raw = raw.clone());
    if raw.is_null() {
        return refilter();
    }
    // karty powstałyby w tej samej klatce co lista, w środku przejścia na jej stronę
    let raw = raw.clone();
    slint::Timer::single_shot(Duration::from_millis(400), move || {
        if ST.with_borrow(|st| st.raw == raw) {
            refilter();
        }
    });
}

/// Układa półki od nowa, bez ukrytych i zablokowanych pozycji.
pub fn refilter() {
    let raw = ST.with_borrow(|st| st.raw.as_array().cloned().unwrap_or_default());
    let rows: Vec<Row> = zp::filters::Keep::now().sections(raw).iter().map(Row::of).collect();
    let shelves: Vec<Shelf> = rows.iter().map(Row::shelf).collect();
    ST.with_borrow_mut(|st| *st = St { raw: std::mem::take(&mut st.raw), gen: st.gen + 1, rows, ..St::default() });
    // karty dokłada `layout`, który woła każda ułożona półka
    SHELVES.with(|m| m.set_vec(shelves));
}

/// Karta `j` widocznej strony półki `i`.
pub fn at(i: usize, j: usize) -> Option<Value> {
    ST.with_borrow(|st| st.rows.get(i)?.shown().get(j).cloned())
}

/// Karty widocznej strony i okładki tylko dla półek blisko okna; reszta zwalnia pamięć.
fn refresh(w: &AppWindow, i: usize) {
    let scale = w.window().scale_factor();
    let mut want = Vec::new();
    let shelf = ST.with_borrow_mut(|st| {
        let St { rows, covers, asked, .. } = st;
        let r = rows.get_mut(i).filter(|r| r.cols > 0)?;
        r.start = r.start.min(r.items.len().saturating_sub(r.cols));
        let card = |t: &Value| {
            let key = r.key(t, scale);
            let img = covers::sized(covers, &key).filter(|_| r.reach);
            if r.reach && !covers.contains_key(&key) && asked.insert(key.clone()) {
                want.push(key);
            }
            crate::browse::card_of(t, img, false)
        };
        let cards: Vec<Card> = r.shown().iter().map(card).collect();
        crate::explore::put(&r.page, cards);
        let shelf = r.shelf();
        let keep = rows.iter().filter(|r| r.reach).flat_map(|r| r.shown().iter().map(|t| r.key(t, scale))).collect();
        covers::keep(covers, &keep);
        Some(shelf)
    });
    if let Some(shelf) = shelf {
        SHELVES.with(|m| m.set_row_data(i, shelf));
    }
    want.into_iter().for_each(fetch);
}

fn fetch(key: CoverKey) {
    let gen = ST.with_borrow(|st| st.gen);
    covers::thumb(key.0.clone(), key.1, move |img, lost| {
        let rows = ST.with_borrow_mut(|st| {
            if st.gen != gen {
                return 0;
            }
            st.asked.remove(&key);
            st.covers.insert(key.clone(), img);
            st.rows.len()
        });
        with_window(|w| (0..rows).for_each(|i| refresh(w, i)));
        if lost && rows > 0 {
            covers::later(move || {
                if ST.with_borrow(|st| st.gen == gen && st.covers.contains_key(&key)) {
                    fetch(key);
                }
            });
        }
    });
}

/// Zmienia półkę `i` i pokazuje ją od nowa tylko wtedy, gdy `f` coś w niej zmieniło.
fn change(i: i32, f: impl FnOnce(&mut Row) -> bool) {
    let i = i.max(0) as usize;
    if ST.with_borrow_mut(|st| st.rows.get_mut(i).is_some_and(f)) {
        with_window(|w| refresh(w, i));
    }
}

pub fn install(w: &AppWindow) {
    WINDOW.set(w.as_weak());
    let c = w.global::<Coll>();
    c.set_after(ModelRc::from(SHELVES.with(Rc::clone)));
    c.on_after_reach(|i, on| change(i, |r| std::mem::replace(&mut r.reach, on) != on));
    c.on_after_layout(|i, cols, thumb| {
        change(i, |r| {
            let old = (std::mem::replace(&mut r.cols, cols.max(0) as usize), std::mem::replace(&mut r.thumb, thumb));
            old != (r.cols, r.thumb)
        });
    });
    c.on_after_page(|i, d| {
        change(i, |r| {
            let next = crate::rows::turn(r.start, d, r.cols, r.items.len());
            if next == r.start {
                return false;
            }
            (r.start, r.epoch, r.dir) = (next, r.epoch + 1, d.signum());
            true
        });
    });
    c.on_after_open(|i, j, play| {
        if let Some(t) = at(i.max(0) as usize, j.max(0) as usize) {
            crate::play::item(&t, &[], "", play);
        }
    });
    c.on_after_more(|i| {
        let row = ST.with_borrow(|st| st.rows.get(i.max(0) as usize).map(|r| (r.title.clone(), r.more.clone())));
        if let Some((title, more)) = row {
            crate::browse::shelf_more(&title, &more);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_shelf_shows_one_page_of_cards_and_knows_when_it_ends() {
        let items: Vec<Value> = (0..10).map(|n| json!({ "id": n.to_string(), "title": "x" })).collect();
        let mut r = Row::of(&json!({ "title": "Other versions", "items": items }));
        // przed ułożeniem półki nie wiadomo, ile kart widać
        assert!(r.shown().is_empty() && !r.shelf().can_next);
        r.cols = 7;
        assert_eq!((r.shown().len(), r.shelf().can_prev, r.shelf().can_next), (7, false, true));
        r.start = crate::rows::turn(r.start, 1, r.cols, r.items.len());
        assert_eq!((r.shown()[0]["id"].as_str(), r.shelf().can_prev, r.shelf().can_next), (Some("3"), true, false));
    }
}
