// Klik w pozycję listy: itemClickPlan, handleItemClick i handleCollectionClick z usePlayItems.ts oraz strony z kartą.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Nav};
use serde_json::{json, Value};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, innertube};

// nowy wybór unieważnia kolekcję, która jeszcze się wczytuje
static SEQ: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static CARDS: RefCell<HashMap<String, Value>> = RefCell::default();
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
}

/// Otwiera stronę wpisu historii („browse:UC…”, „collection:VL…”); karta daje nagłówek przed odpowiedzią.
pub fn open_page(entry: String, card: Option<Value>) {
    if let Some(c) = card {
        CARDS.with(|m| {
            let mut m = m.borrow_mut();
            // karty potrzebne są tylko stronom z historii, więc długa sesja nie musi ich trzymać wszystkich
            if m.len() > 300 {
                m.clear();
            }
            m.insert(entry.clone(), c);
        });
    }
    with_window(|w| w.global::<Nav>().invoke_go(entry.into()));
}

/// Karta, z którą otwarto wpis historii; po „Wstecz” strona odtwarza z niej nagłówek.
pub fn card(entry: &str) -> Option<Value> {
    CARDS.with(|m| m.borrow().get(entry).cloned())
}

fn plain(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

/// hasCollectionPage: radia RD… nie mają strony, poza albumami (RDCLAK, RDTMAK) i RDPN.
fn has_page(id: &str) -> bool {
    let p = plain(id);
    !p.starts_with("RD") || p.starts_with("RDCLAK") || p.starts_with("RDTMAK") || p == "RDPN"
}

fn is_video(id: &str) -> bool {
    id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// handleItemClick: wykonawca i profil otwierają stronę, kolekcja stronę albo od razu gra, utwór gra swoją listę.
pub fn item(t: &Value, list: &[Value], title: &str, play: bool) {
    let kind = t["type"].as_str().unwrap_or("");
    let id = t["id"].as_str().unwrap_or("");
    match kind {
        "artist" | "profile" => open_page(format!("browse:{id}"), Some(t.clone())),
        "album" | "playlist" | "podcast" if play || !has_page(id) => collection(t.clone(), false),
        "album" | "playlist" | "podcast" => open_page(format!("collection:{id}"), Some(t.clone())),
        _ if kind == "track" || is_video(id) => tracks(t, list, Some(title)),
        _ => collection(t.clone(), false),
    }
}

/// Utwór gra z kolejką z utworów listy, start od klikniętego; wybór otwiera widok odtwarzacza.
pub fn tracks(t: &Value, list: &[Value], from: Option<&str>) {
    SEQ.fetch_add(1, Ordering::Relaxed);
    let queue: Vec<Value> = list
        .iter()
        .filter(|i| i["type"] == "track" || is_video(i["id"].as_str().unwrap_or("")))
        .cloned()
        .collect();
    let (queue, at, from) = match queue.iter().position(|i| i["id"] == t["id"]) {
        Some(at) => (queue, at, from),
        None => (vec![t.clone()], 0, None),
    };
    start(queue, at, from.map(str::to_string), false);
}

fn start(queue: Vec<Value>, at: usize, from: Option<String>, shuffled: bool) {
    headless::play_queue(queue, at, from.as_deref());
    if shuffled {
        headless::set_plan_value("shuffle", Value::from(true));
    }
    crate::player::poke();
    with_window(crate::playerview::open);
}

/// smartShuffle: losowa kolejność, w której ten sam główny wykonawca nie gra dwa razy z rzędu, jeśli da się inaczej.
pub fn smart_shuffle(mut items: Vec<Value>) -> Vec<Value> {
    let rand = || {
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
    };
    for i in (1..items.len()).rev() {
        items.swap(i, (rand() % (i as u64 + 1)) as usize);
    }
    let main = |t: &Value| {
        let a = t["artist"].as_str().unwrap_or("");
        a.split('•').next().unwrap_or("").trim().to_lowercase()
    };
    for i in 1..items.len() {
        if main(&items[i]) != main(&items[i - 1]) {
            continue;
        }
        if let Some(j) = (i + 1..items.len()).find(|&j| main(&items[j]) != main(&items[i - 1])) {
            items.swap(i, j);
        }
    }
    items
}

/// handleCollectionClick: bez losowania gra już od pierwszej strony, reszta dochodzi na koniec kolejki.
pub fn collection(card: Value, shuffle: bool) {
    let id = card["id"].as_str().unwrap_or("").to_string();
    if plain(&id) == "SE" {
        open_page(format!("collection:{id}"), Some(card));
        return;
    }
    let seq = SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let title = card["title"].as_str().unwrap_or("").to_string();
    // długość pierwszej puszczonej strony; None, póki nic nie gra
    let started: Arc<Mutex<Option<usize>>> = Arc::default();
    let hint = Arc::clone(&started);
    let name = title.clone();
    slint::Timer::single_shot(Duration::from_millis(700), move || {
        if SEQ.load(Ordering::Relaxed) == seq && hint.lock().is_ok_and(|s| s.is_none()) {
            let text = tr("openingPlaylist").replace("{name}", &name);
            toast::push_for(&text, Tone::Info, 2000);
        }
    });
    let first = Arc::clone(&started);
    let from = title.clone();
    let on_page = move |page: Value| {
        let items = page["items"].as_array().cloned().unwrap_or_default();
        if shuffle || items.is_empty() || SEQ.load(Ordering::Relaxed) != seq {
            return;
        }
        let Ok(mut f) = first.lock() else { return };
        if f.is_some() {
            return;
        }
        *f = Some(items.len());
        let from = from.clone();
        let _ = slint::invoke_from_event_loop(move || start(items, 0, Some(from), false));
    };
    zp::rt::spawn(async move {
        let res = innertube::collection_native(card.clone(), on_page).await;
        let _ = slint::invoke_from_event_loop(move || {
            if SEQ.load(Ordering::Relaxed) != seq {
                return;
            }
            let all = match res {
                Ok(r) => r["items"].as_array().cloned().unwrap_or_default(),
                Err(e) => {
                    zp::diag::warn(format!("[native] collection: {e}"));
                    toast::push(&tr("playlistOpenFailed"), Tone::Error);
                    return;
                }
            };
            let shown = started.lock().ok().and_then(|s| *s);
            match shown {
                Some(n) => append_tail(&all, n, &title),
                None if all.is_empty() => {
                    open_page(
                        format!("collection:{}", card["id"].as_str().unwrap_or("")),
                        Some(card),
                    );
                }
                None if shuffle => start(smart_shuffle(all), 0, Some(title), true),
                None => start(all, 0, Some(title), false),
            }
        });
    });
}

/// playArtistFrom: radio z radioId, całość albo losowanie z listy utworów, bez niej najpopularniejsze z sekcji.
pub fn artist_from(avatar: &Value, header: &Value, sections: &[Value], mode: &str) {
    let name = header["name"]
        .as_str()
        .filter(|n| !n.is_empty())
        .or(avatar["title"].as_str())
        .unwrap_or("")
        .to_string();
    let card = |id: &str| {
        json!({ "id": id, "type": "artist", "title": name, "artist": name, "cover": avatar["cover"],
            "coverSmall": avatar["coverSmall"], "coverLarge": avatar["coverLarge"] })
    };
    if let (true, Some(radio)) = (mode == "radio", header["radioId"].as_str()) {
        collection(card(radio), false);
        return;
    }
    if let Some(songs) = header["songsId"].as_str() {
        collection(card(songs), mode == "shuffle");
        return;
    }
    // wykonawca z kilkoma utworami nie ma listy „Pokaż wszystkie”, zostają najpopularniejsze
    let top: Vec<Value> = sections
        .iter()
        .find(|s| s["title"] == header["songsTitle"])
        .and_then(|s| s["items"].as_array().cloned())
        .unwrap_or_default();
    let list = if mode == "shuffle" {
        smart_shuffle(top)
    } else {
        top
    };
    let Some(first) = list.first().cloned() else {
        return;
    };
    tracks(&first, &list, Some(&name));
    if mode == "shuffle" {
        headless::set_plan_value("shuffle", Value::from(true));
    }
}

/// playArtistItem: najlepszy wynik gra wykonawcę bez wchodzenia na jego stronę, jak w YouTube Music.
pub fn artist(avatar: Value, mode: &'static str) {
    let id = avatar["id"].as_str().unwrap_or("").to_string();
    zp::rt::spawn(async move {
        let page = innertube::artist_native(id).await;
        let _ = slint::invoke_from_event_loop(move || match page {
            Ok(p) if !p["header"].is_null() => {
                let sections = p["sections"].as_array().cloned().unwrap_or_default();
                artist_from(&avatar, &p["header"], &sections, mode);
            }
            Ok(_) => {}
            Err(_) => toast::push(&tr("loadFailed"), Tone::Error),
        });
    });
}

// reszta kolekcji na koniec kolejki, póki gra nadal ta kolekcja; utwory dodane w międzyczasie zostają
fn append_tail(all: &[Value], first: usize, title: &str) {
    if all.len() <= first || headless::plan_value("playingFrom").as_str() != Some(title) {
        return;
    }
    let (len, have) = headless::with_queue(|q, _| {
        let ids: std::collections::HashSet<String> = q
            .iter()
            .filter_map(|t| t["id"].as_str().map(str::to_string))
            .collect();
        (q.len(), ids)
    });
    let tail: Vec<Value> = all[first..]
        .iter()
        .filter(|t| !have.contains(t["id"].as_str().unwrap_or("")))
        .cloned()
        .collect();
    let _ = headless::edit_queue(headless::QueueEdit {
        base: headless::queue_rev(),
        full: false,
        start: len,
        delete: 0,
        insert: tail,
        index: None,
    });
    crate::player::poke();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn radios_play_and_albums_open_a_page() {
        assert!(!has_page("RDAMVMabc"));
        assert!(has_page("VLRDCLAK5uy_x"));
        assert!(has_page("OLAK5uy_x"));
        assert!(has_page("RDPN"));
    }

    #[test]
    fn shuffle_keeps_every_track() {
        let items: Vec<Value> = ["A", "A", "B", "B", "C", "C"]
            .iter()
            .enumerate()
            .map(|(i, a)| json!({ "id": i, "artist": a }))
            .collect();
        let mut out = smart_shuffle(items.clone());
        out.sort_by_key(|t| t["id"].as_u64());
        assert_eq!(out, items);
    }
}
