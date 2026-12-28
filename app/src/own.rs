// Własne odtworzenia z historii na tym komputerze; widoczne wiersze pytają bazę jednym zapytaniem.
use crate::ui::{ResultItem, Song};
use serde_json::Value;
use slint::{Model, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use zenith_player_lib::{self as zp, prefs, Cand, OwnPlays};

// pełny napis i sam licznik (okno do 1100 px chowa datę)
type Label = (SharedString, SharedString);

thread_local! {
    // puste napisy: zapytanie w drodze albo utwór nie był grany; tytuł i wykonawca do ponownego pytania
    static KNOWN: RefCell<HashMap<String, (Label, Cand)>> = RefCell::new(HashMap::new());
    static WANTED: RefCell<Vec<Cand>> = const { RefCell::new(Vec::new()) };
}

/// Wiersz z napisem, jeśli baza już odpowiedziała; nieznany utwór idzie do wspólnego zapytania.
fn label(t: &Value) -> Label {
    let id = t["id"].as_str().unwrap_or("");
    // wyłączona historia nic nie liczy, więc jej stare liczby tylko by myliły
    if id.is_empty() || t["type"] != "track" || prefs::plugin_flag("play-history") == Some(false) {
        return Label::default();
    }
    if let Some(l) = KNOWN.with(|k| k.borrow().get(id).map(|e| e.0.clone())) {
        return l;
    }
    let song = Cand {
        id: id.to_string(),
        title: t["title"].as_str().unwrap_or("").to_string(),
        artist: t["artist"].as_str().unwrap_or("").to_string(),
    };
    KNOWN.with(|k| {
        let mut k = k.borrow_mut();
        if k.len() > 3000 {
            k.clear();
        }
        k.insert(id.to_string(), (Label::default(), song.clone()));
    });
    ask(song);
    Label::default()
}

fn ask(song: Cand) {
    let first = WANTED.with(|w| {
        let mut w = w.borrow_mut();
        w.push(song);
        w.len() == 1
    });
    if first {
        slint::Timer::single_shot(std::time::Duration::ZERO, flush);
    }
}

/// Po zapisaniu odtworzenia; ta sama piosenka bywa na liście pod innym id, więc liczy się też tytuł.
pub fn changed(played: &Value) {
    let (id, title) = (played["id"].as_str().unwrap_or(""), played["title"].as_str().unwrap_or("").to_lowercase());
    let again: Vec<Cand> = KNOWN.with(|k| {
        let k = k.borrow();
        k.values().filter(|(_, c)| c.id == id || c.title.to_lowercase() == title).map(|(_, c)| c.clone()).collect()
    });
    again.into_iter().for_each(ask);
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

fn times(n: i64) -> String {
    format!("{}×", crate::icu::grouped(n.max(0) as u64, &zp::innertube::native_lang()))
}

/// „Ty: 312×, pierwszy raz 3 lata temu”; puste, gdy wykonawca nie grał albo historia jest wyłączona. Czyta bazę.
pub fn of_artist(name: &str) -> String {
    if prefs::plugin_flag("play-history") == Some(false) {
        return String::new();
    }
    match zp::db_artist_plays(name) {
        Ok((n, Some(first))) => {
            let line = zp::i18n::current().get("artistYours").replace("{n}", &times(n));
            line.replace("{ago}", &crate::ago::ago(first))
        }
        _ => String::new(),
    }
}

fn text(o: &OwnPlays) -> Label {
    if o.plays == 0 {
        return Label::default();
    }
    let n = times(o.plays);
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
                for (id, o) in ids.iter().zip(&rows) {
                    if let Some(e) = k.get_mut(id) {
                        e.0 = text(o);
                    }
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
                Some((l, _)) if *own != l.0 => {
                    (*own, *own_n) = l.clone();
                    m.set_row_data(i, row);
                }
                _ => {}
            }
        }
    });
}

/// Nowe wejście na stronę liczy od nowa, bo w międzyczasie mogły dojść odtworzenia.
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

    #[test]
    fn a_saved_play_asks_again_for_every_copy_of_the_song() {
        let t = |id: &str, title: &str| serde_json::json!({ "id": id, "type": "track", "title": title, "artist": "A" });
        for (id, title) in [("a", "Song"), ("b", "SONG"), ("c", "Other")] {
            label(&t(id, title));
        }
        WANTED.with(|w| w.borrow_mut().clear());
        changed(&t("a", "Song"));
        let mut ids: Vec<String> = WANTED.with(|w| w.borrow().iter().map(|c| c.id.clone()).collect());
        ids.sort();
        assert_eq!(ids, ["a", "b"]);
    }
}
