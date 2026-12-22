//! Dzwonek na Głównej: premiery obserwowanych, skończone pobierania i przenoszenie muzyki oraz nowa wersja.
//! Sam o nic nie pyta: wpisy dokładają miejsca, które i tak o tym wiedzą.
use crate::ui::{AppWindow, Bell, BellRow, Nav};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::{Cell, RefCell};
use zenith_player_lib::{self as zp, innertube, prefs};

const KEY: &str = "zenith_bell";
const MAX: usize = 50;
// zapamiętane adresy: schowana premiera albo wersja nie wraca przy następnym sprawdzeniu
const KNOWN: usize = 400;
/// Starsza premiera nie jest już nowością, a lista nowo obserwowanego wykonawcy zalałaby dzwonek.
const FRESH_DAYS: i64 = 14;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Kind {
    Release,
    Download,
    Move,
    Update,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Item {
    id: String,
    kind: Kind,
    title: String,
    sub: String,
    at: i64,
    read: bool,
    #[serde(default)]
    data: Value,
}

#[derive(Default, Serialize, Deserialize)]
struct Book {
    items: Vec<Item>,
    known: Vec<String>,
}

thread_local! {
    static BOOK: RefCell<Book> = RefCell::default();
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static PLACE: Cell<Option<[f32; 4]>> = const { Cell::new(None) };
}

// cień panelu z bell.slint: 16 px w dół i 40 px rozmycia
const SHADOW: f32 = 56.0;

impl Book {
    /// Nowy wpis na swoje miejsce według czasu; ten sam `id` tylko raz, także po schowaniu.
    fn add(&mut self, item: Item) -> bool {
        if self.known.contains(&item.id) {
            return false;
        }
        self.known.push(item.id.clone());
        let over = self.known.len().saturating_sub(KNOWN);
        self.known.drain(..over);
        // nowsza wersja programu zastępuje poprzednią, a nie stoi obok niej
        if item.kind == Kind::Update {
            self.items.retain(|i| i.kind != Kind::Update);
        }
        let at = self.items.iter().position(|i| i.at <= item.at).unwrap_or(self.items.len());
        self.items.insert(at, item);
        self.items.truncate(MAX);
        true
    }
}

fn save() {
    let text = BOOK.with_borrow(|b| serde_json::to_string(b).unwrap_or_default());
    prefs::put_later(KEY, text);
}

fn changed() {
    save();
    render();
}

fn render() {
    let Some(w) = WINDOW.with_borrow(slint::Weak::upgrade) else { return };
    let bell = w.global::<Bell>();
    let (rows, unread) = BOOK.with_borrow(|b| {
        let row = |i: &Item| BellRow {
            kind: i.kind as i32,
            title: i.title.as_str().into(),
            sub: i.sub.as_str().into(),
            when: crate::ago::ago(i.at).into(),
            fresh: !i.read,
        };
        (b.items.iter().map(row).collect::<Vec<_>>(), b.items.iter().filter(|i| !i.read).count())
    });
    bell.set_rows(ModelRc::new(VecModel::from(rows)));
    bell.set_label(zp::i18n::current().get("bellNew").replace("{n}", &unread.to_string()).into());
    bell.set_unread(unread as i32);
}

/// Wpis z dowolnego miejsca programu; `id` powtarza się tylko przy tym samym zdarzeniu.
pub fn add(kind: Kind, id: &str, title: &str, sub: &str) {
    let item = Item {
        id: id.into(),
        kind,
        title: title.into(),
        sub: sub.into(),
        at: zp::now_ms(),
        read: false,
        data: Value::Null,
    };
    if BOOK.with_borrow_mut(|b| b.add(item)) {
        changed();
    }
}

/// Zdarzenie bez własnego adresu (pobranie, przenoszenie): każde jest nowe.
pub fn note(kind: Kind, title: &str, sub: &str) {
    add(kind, &format!("{kind:?}{}", zp::now_ms()), title, sub);
}

/// Silnik zapisał premiery obserwowanych; czytanie z bazy nie oznacza ich jako pokazanych.
pub fn releases() {
    zp::rt::spawn_blocking(|| {
        let list = innertube::releases::releases_recent(FRESH_DAYS).unwrap_or_default();
        let keep = zp::filters::Keep::now();
        let list: Vec<Value> = list.into_iter().filter(|r| keep.track(r, None)).collect();
        let _ = slint::invoke_from_event_loop(move || {
            let by = zp::i18n::current().get("releaseBy").to_string();
            let text = |r: &Value, k: &str| r[k].as_str().unwrap_or("").to_string();
            let mut any = false;
            for r in list {
                let item = Item {
                    id: text(&r, "id"),
                    kind: Kind::Release,
                    title: text(&r, "title"),
                    sub: by.replace("{artist}", &text(&r, "artist")),
                    at: r["released"].as_i64().unwrap_or(0).min(zp::now_ms()),
                    read: false,
                    data: r,
                };
                any |= BOOK.with_borrow_mut(|b| b.add(item));
            }
            if any {
                changed();
            }
        });
    });
}

/// Otwarcie panelu to przeczytanie: licznik znika, a kropki przy nowych zostają do zamknięcia.
fn toggle(w: &AppWindow) {
    let bell = w.global::<Bell>();
    if bell.get_open() {
        return close(w);
    }
    render();
    let unread = BOOK.with_borrow_mut(|b| {
        let any = b.items.iter().any(|i| !i.read);
        b.items.iter_mut().for_each(|i| i.read = true);
        any
    });
    bell.set_unread(0);
    bell.set_open(true);
    if unread {
        save();
    }
}

fn close(w: &AppWindow) {
    if let Some(area) = PLACE.take() {
        crate::veil::pop(w, area, SHADOW, false);
    }
    w.global::<Bell>().set_open(false);
    // zamknięty panel oddaje klawisze skrótom
    let k = w.global::<crate::ui::Keys>();
    k.set_home_rev(k.get_home_rev() + 1);
}

/// Skrót klawiszowy: dzwonek stoi na Głównej, więc najpierw ona.
pub fn open_home(w: &AppWindow) {
    let nav = w.global::<Nav>();
    if nav.get_tab() != "home" {
        nav.invoke_go("home".into());
    }
    toggle(w);
}

fn pick(w: &AppWindow, i: usize) {
    let Some(item) = BOOK.with_borrow(|b| b.items.get(i).cloned()) else { return };
    close(w);
    let go = |to: &str| w.global::<Nav>().invoke_go(to.into());
    match item.kind {
        Kind::Release => crate::play::item(&item.data, &[], "", false),
        Kind::Download => go("downloads"),
        Kind::Move => crate::transfer::open_move(None),
        Kind::Update => go("settings:system:updates"),
    }
}

fn drop_items(f: impl FnOnce(&mut Vec<Item>)) {
    BOOK.with_borrow_mut(|b| f(&mut b.items));
    changed();
}

pub fn install(w: &AppWindow) {
    WINDOW.set(w.as_weak());
    let saved = prefs::value(KEY).and_then(|v| serde_json::from_str::<Book>(&v).ok()).unwrap_or_default();
    // wersja, która właśnie działa, nie jest już nowa
    let ours = format!("v{}", env!("CARGO_PKG_VERSION"));
    let stale = |i: &Item| i.kind == Kind::Update && i.id.trim_start_matches("update:").trim_start_matches('v') == &ours[1..];
    BOOK.set(Book { items: saved.items.into_iter().filter(|i| !stale(i)).collect(), known: saved.known });
    let bell = w.global::<Bell>();
    let with = |f: fn(&AppWindow)| {
        let weak = w.as_weak();
        move || weak.upgrade().iter().for_each(f)
    };
    bell.on_toggle(with(toggle));
    bell.on_close(with(close));
    let weak = w.as_weak();
    bell.on_placed(move |x, y, wd, h| {
        PLACE.set(Some([x, y, wd, h]));
        if let Some(w) = weak.upgrade() {
            crate::veil::pop(&w, [x, y, wd, h], SHADOW, false);
        }
    });
    bell.on_clear(|| drop_items(Vec::clear));
    bell.on_dismiss(|i| {
        drop_items(|l| {
            if (i as usize) < l.len() {
                l.remove(i as usize);
            }
        })
    });
    let weak = w.as_weak();
    bell.on_pick(move |i| {
        if let Some(w) = weak.upgrade() {
            pick(&w, i.max(0) as usize);
        }
    });
    render();
    releases();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_comes_once_and_a_new_version_replaces_the_old_one() {
        let item = |id: &str, kind: Kind, at: i64| Item {
            id: id.into(),
            kind,
            title: id.into(),
            sub: String::new(),
            at,
            read: false,
            data: Value::Null,
        };
        let mut b = Book::default();
        assert!(b.add(item("a", Kind::Release, 10)));
        assert!(b.add(item("b", Kind::Release, 30)));
        assert!(b.add(item("c", Kind::Download, 20)));
        b.items.remove(0);
        assert!(!b.add(item("b", Kind::Release, 30)), "schowana premiera nie wraca");
        b.add(item("update:v5.1", Kind::Update, 40));
        b.add(item("update:v5.2", Kind::Update, 50));
        let ids: Vec<&str> = b.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["update:v5.2", "c", "a"]);
        let back: Book = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!((back.items.len(), back.known.len()), (3, 5));
    }
}
