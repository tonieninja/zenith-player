// Własne odtworzenia z historii na tym komputerze (utils/ownPlays.ts); widoczne wiersze pytają bazę jednym zapytaniem.
use crate::ui::{ResultItem, Song};
use serde_json::Value;
use slint::{Model, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use zenith_player_lib::{self as zp, prefs, Cand, OwnPlays};

// pełny napis i sam licznik (okno do 1100 px chowa .own-plays-when)
type Label = (SharedString, SharedString);

thread_local! {
    // puste napisy: zapytanie w drodze albo utwór nie był grany
    static KNOWN: RefCell<HashMap<String, Label>> = RefCell::new(HashMap::new());
    static WANTED: RefCell<Vec<Cand>> = const { RefCell::new(Vec::new()) };
}

/// Wiersz z napisem, jeśli baza już odpowiedziała; nieznany utwór idzie do wspólnego zapytania.
fn label(t: &Value) -> Label {
    let id = t["id"].as_str().unwrap_or("");
    // wyłączona historia nic nie liczy, więc jej stare liczby tylko by myliły
    if id.is_empty() || t["type"] != "track" || prefs::plugin_flag("play-history") == Some(false) {
        return Label::default();
    }
    if let Some(l) = KNOWN.with(|k| k.borrow().get(id).cloned()) {
        return l;
    }
    KNOWN.with(|k| {
        let mut k = k.borrow_mut();
        if k.len() > 3000 {
            k.clear();
        }
        k.insert(id.to_string(), Label::default());
    });
    let first = WANTED.with(|w| {
        let mut w = w.borrow_mut();
        w.push(Cand {
            id: id.to_string(),
            title: t["title"].as_str().unwrap_or("").to_string(),
            artist: t["artist"].as_str().unwrap_or("").to_string(),
        });
        w.len() == 1
    });
    if first {
        slint::Timer::single_shot(std::time::Duration::ZERO, flush);
    }
    Label::default()
}

pub fn song(t: &Value) -> Song {
    let (own, own_n) = label(t);
    Song {
        own,
        own_n,
        ..Song::default()
    }
}

pub fn result(t: &Value) -> ResultItem {
    let (own, own_n) = label(t);
    ResultItem {
        own,
        own_n,
        ..ResultItem::default()
    }
}

// shortcut: liczby bez separatora tysięcy (toLocaleString), przy 1000+ odtworzeń jednego utworu dopisać grupowanie
fn text(o: &OwnPlays) -> Label {
    if o.plays == 0 {
        return Label::default();
    }
    let n = format!("{}×", o.plays);
    match o.last {
        Some(at) => (format!("{n} • {}", crate::ago::ago(at)).into(), n.into()),
        None => (n.clone().into(), n.into()),
    }
}

fn flush() {
    let songs = WANTED.with(|w| std::mem::take(&mut *w.borrow_mut()));
    let ids: Vec<String> = songs.iter().map(|c| c.id.clone()).collect();
    zp::rt::spawn_blocking(move || {
        let Ok(rows) = zp::db_own_plays(songs) else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            KNOWN.with(|k| {
                let mut k = k.borrow_mut();
                for (id, o) in ids.into_iter().zip(&rows) {
                    k.insert(id, text(o));
                }
            });
            crate::collection::own_ready();
            crate::browse::own_ready();
            crate::results::own_ready();
        });
    });
}

pub trait Owned: Clone + 'static {
    fn slot(&mut self) -> (&str, &mut SharedString, &mut SharedString);
}

impl Owned for Song {
    fn slot(&mut self) -> (&str, &mut SharedString, &mut SharedString) {
        (self.id.as_str(), &mut self.own, &mut self.own_n)
    }
}

impl Owned for ResultItem {
    fn slot(&mut self) -> (&str, &mut SharedString, &mut SharedString) {
        (self.id.as_str(), &mut self.own, &mut self.own_n)
    }
}

/// Wpisuje napisy, które doszły, do wierszy już pokazanych.
pub fn fill<T: Owned>(m: &VecModel<T>) {
    KNOWN.with(|k| {
        let k = k.borrow();
        for i in 0..m.row_count() {
            let Some(mut row) = m.row_data(i) else {
                continue;
            };
            let (id, own, own_n) = row.slot();
            match k.get(id) {
                Some(l) if *own != l.0 => {
                    (*own, *own_n) = l.clone();
                    m.set_row_data(i, row);
                }
                _ => {}
            }
        }
    });
}

/// Nowe wejście na stronę liczy od nowa, bo w międzyczasie mogły dojść odtworzenia.
// shortcut: liczby nie rosną na żywo po zapisaniu odtworzenia, tylko po ponownym otwarciu strony
pub fn reset() {
    KNOWN.with(|k| k.borrow_mut().clear());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unplayed_songs_stay_blank_and_the_short_form_drops_the_date() {
        let none = OwnPlays {
            plays: 0,
            last: Some(1),
        };
        assert_eq!(text(&none), Label::default());
        let undated = OwnPlays {
            plays: 3,
            last: None,
        };
        assert_eq!(text(&undated), ("3×".into(), "3×".into()));
    }
}
