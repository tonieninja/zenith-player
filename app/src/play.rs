// Klik w pozycję listy: itemClickPlan, handleItemClick i handleCollectionClick z usePlayItems.ts oraz strony z kartą.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Nav};
use serde_json::{json, Value};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp, innertube};

// nowy wybór unieważnia kolekcję, która jeszcze się wczytuje
static SEQ: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static CARDS: RefCell<HashMap<String, Value>> = RefCell::default();
    // originalQueueRef: kolejność sprzed tasowania, do której wraca wyłączenie
    static ORIGINAL: RefCell<Option<Vec<Value>>> = RefCell::default();
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// openPlayingFrom: strona wykonawcy, albumu albo playlisty, z której gra kolejka.
pub fn open_from() {
    let (id, title) = (headless::plan_value("playingFromId"), headless::plan_value("playingFrom"));
    let Some(id) = id.as_str().filter(|id| !id.is_empty()) else { return };
    let kind = if id.starts_with("UC") {
        "artist"
    } else if id.starts_with("MPRE") || id.starts_with("OLAK5uy") {
        "album"
    } else {
        "playlist"
    };
    item(&json!({ "id": id, "type": kind, "title": title, "artist": "", "cover": "" }), &[], "", false);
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

// tyle Windows daje domyślnie na drugie kliknięcie
const DOUBLE: Duration = Duration::from_millis(500);

/// Kliknięcie wiersza; gdy użytkownik woli podwójne, pierwsze kliknięcie utworu nic nie robi.
pub fn row(t: &Value, list: &[Value], title: &str, play: bool) {
    thread_local! {
        static LAST: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) };
    }
    let id = t["id"].as_str().unwrap_or("");
    if !play && t["type"] == "track" && crate::plugin_opts::flag("zenith_double_click", false) {
        let now = Instant::now();
        let first = LAST.take().filter(|(was, at)| was == id && now - *at < DOUBLE).is_none();
        if first {
            LAST.set(Some((id.to_string(), now)));
            return;
        }
    }
    item(t, list, title, play);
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
    start(queue, at, from.map(str::to_string), None, None);
}

/// `page` to id strony, z której puszczono kolejkę: prowadzi do niej „Gra z” w odtwarzaczu.
fn start(queue: Vec<Value>, at: usize, from: Option<String>, page: Option<&str>, original: Option<Vec<Value>>) {
    crate::radio::reset();
    headless::set_plan_value("playingFromId", page.map_or(Value::Null, |p| plain(p).into()));
    headless::play_queue(queue, at, from.as_deref());
    if original.is_some() {
        headless::set_plan_value("shuffle", Value::from(true));
    }
    keep_original(original);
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

/// Zatrzymuje dociąganie reszty kolekcji, żeby nie dokleiła się za nową kolejką.
pub fn drop_tail() {
    SEQ.fetch_add(1, Ordering::Relaxed);
}

fn added_end(q: &[Value], i: usize) -> usize {
    let mut e = i + 1;
    while e < q.len() && q[e]["added"] == true {
        e += 1;
    }
    e.min(q.len())
}

/// shuffleUpcoming: bieżący i dołożone ręcznie zostają na górze, cała reszta (też zagrane) idzie losowo.
fn shuffle_upcoming(q: &[Value], i: usize) -> Vec<Value> {
    let end = added_end(q, i);
    let rest = q[..i].iter().chain(&q[end..]).cloned().collect();
    q[i..end]
        .iter()
        .cloned()
        .chain(smart_shuffle(rest))
        .collect()
}

/// unshuffle: pierwotna kolejność z tym, co gra, i dołożonymi za nim; propozycje miksu wypadają.
fn unshuffle(all: &[Value], at0: usize, original: &[Value]) -> (Vec<Value>, usize) {
    let id = |t: &Value| t["id"].as_str().unwrap_or("").to_string();
    let keep: Vec<usize> = (0..all.len())
        .filter(|&i| all[i]["suggested"] != true || i == at0)
        .collect();
    let queue: Vec<Value> = keep.iter().map(|&i| all[i].clone()).collect();
    let index = keep.iter().position(|&i| i == at0).unwrap_or(0);
    let run: Vec<Value> = queue[(index + 1).min(queue.len())..added_end(&queue, index)].to_vec();
    let run_ids: HashSet<String> = run.iter().map(id).collect();
    let now: HashSet<String> = queue.iter().map(id).collect();
    let kept: Vec<Value> = original
        .iter()
        .filter(|t| now.contains(&id(t)) && !run_ids.contains(&id(t)))
        .cloned()
        .collect();
    let kept_ids: HashSet<String> = kept.iter().map(id).collect();
    let rest = queue
        .iter()
        .filter(|t| {
            !kept_ids.contains(&id(t)) && !run_ids.contains(&id(t)) && t["suggested"] != true
        })
        .cloned();
    let mut merged: Vec<Value> = kept.into_iter().chain(rest).collect();
    let current = queue.get(index);
    let suggested = current.is_some_and(|t| t["suggested"] == true);
    // grająca propozycja nie ma miejsca na liście, więc zostaje za utworem, po którym weszła
    let from = if suggested {
        index.checked_sub(1).and_then(|p| queue.get(p))
    } else {
        current
    };
    let mut at = from
        .and_then(|f| merged.iter().position(|t| id(t) == id(f)))
        .map_or(-1, |p| p as isize);
    if let Some(cur) = current.filter(|_| suggested) {
        at += 1;
        merged.insert(at as usize, cur.clone());
    }
    let at = at.max(0) as usize;
    let tail = merged.split_off((at + 1).min(merged.len()));
    merged.extend(run);
    merged.extend(tail);
    (merged, at)
}

/// toggleShuffle: bieżący utwór gra dalej, zmienia się tylko kolejność reszty kolejki.
pub fn toggle_shuffle() {
    let on = headless::plan_value("shuffle").as_bool().unwrap_or(false);
    let saved = headless::plan_value("unshuffled");
    let original = ORIGINAL.with(|o| o.borrow_mut().take());
    let next = headless::with_queue(|q, i| match (q.is_empty(), on) {
        (true, _) => None,
        (_, true) => Some((
            original
                .or_else(|| from_ids(q, &saved))
                .filter(|o| !o.is_empty())
                .map(|o| unshuffle(q, i, &o)),
            None,
        )),
        (_, false) => Some((Some((shuffle_upcoming(q, i), 0)), Some(q.to_vec()))),
    });
    let Some((order, keep)) = next else { return };
    // grająca propozycja sprzed wyłączenia nie może sama przywrócić trybu z propozycjami
    MIX.with(|m| *m.borrow_mut() = Mix { on: Some(false), ..Mix::default() });
    keep_original(keep);
    if let Some((queue, at)) = order {
        headless::reorder_queue(queue, at);
    }
    headless::set_plan_value("shuffle", Value::from(!on));
    crate::player::poke();
}

// co tyle utworów źródła wchodzi jedna propozycja (MIX_EVERY) i tyle propozycji na raz
const MIX_EVERY: usize = 4;
const MIX_PICKS: usize = 5;

#[derive(Default)]
struct Mix {
    /// None po starcie: odtworzona kolejka z propozycjami wraca od razu w tym trybie (hasMix).
    on: Option<bool>,
    /// Kolejka i miejsce przy ostatnim sprawdzeniu oraz utwór, dla którego już pytano o propozycje.
    seen: (u64, usize),
    asked: String,
}

thread_local! {
    static MIX: RefCell<Mix> = RefCell::default();
}

/// Klik w losowanie: wyłączone → losowanie → losowanie z propozycjami → wyłączone.
pub fn press_shuffle() {
    let on = headless::plan_value("shuffle").as_bool().unwrap_or(false);
    if on && !mix(on) {
        MIX.with(|m| *m.borrow_mut() = Mix { on: Some(true), ..Mix::default() });
        crate::player::poke();
    } else {
        toggle_shuffle();
    }
}

/// Stan trybu z propozycjami przy odświeżaniu paska; nowe dobiera tylko po zmianie kolejki albo utworu.
pub fn mix(shuffle: bool) -> bool {
    let on = MIX.with(|m| {
        let mut m = m.borrow_mut();
        if !shuffle {
            *m = Mix::default();
            return false;
        }
        *m.on.get_or_insert_with(|| headless::with_queue(|q, _| q.iter().any(|t| t["suggested"] == true)))
    });
    if on {
        mix_more();
    }
    on
}

fn mix_more() {
    let now = (headless::queue_rev(), headless::upcoming(0).0);
    if MIX.with(|m| std::mem::replace(&mut m.borrow_mut().seen, now)) == now {
        return;
    }
    let Some(cur) = headless::with_queue(|q, i| q.get(i).filter(|_| wants_mix(q, i)).cloned()) else { return };
    let id = cur["id"].as_str().unwrap_or("").to_string();
    if MIX.with(|m| std::mem::replace(&mut m.borrow_mut().asked, id.clone())) == id {
        return;
    }
    let task = zp::rt::spawn(headless::similar_to(cur, innertube::native_lang()));
    let _ = slint::spawn_local(async move {
        let Ok(Ok(picks)) = task.await else { return };
        if MIX.with(|m| m.borrow().on) != Some(true) {
            return;
        }
        let next = headless::with_queue(|q, i| {
            let has = |id: &Value| q.iter().any(|t| t["id"] == *id);
            // w trakcie pobierania mogła ruszyć inna kolejka
            has(&Value::from(id.as_str())).then(|| {
                let fresh = picks.iter().filter(|t| !has(&t["id"])).take(MIX_PICKS).cloned();
                (mix_in(q, i, fresh.collect()), i)
            })
        });
        if let Some((q, i)) = next {
            crate::queue::edit(0, 0, q, i, true);
            crate::player::poke();
        }
    });
}

/// wantsMix: poprzednie propozycje już zagrały, a przed końcem źródła jest miejsce na nowe.
fn wants_mix(q: &[Value], i: usize) -> bool {
    let left: Vec<&Value> = q[added_end(q, i).min(q.len())..].iter().filter(|t| t["similar"] != true).collect();
    left.len() >= MIX_EVERY && !left.iter().any(|t| t["suggested"] == true)
}

/// mixIn: propozycje co kilka utworów źródła, za dołożonymi przez użytkownika; radio na końcu zostaje całe.
fn mix_in(q: &[Value], i: usize, picks: Vec<Value>) -> Vec<Value> {
    let end = added_end(q, i);
    let mut fresh = picks.into_iter();
    let mut run = 0;
    let mut out = Vec::with_capacity(q.len() + MIX_PICKS);
    for (n, t) in q.iter().enumerate() {
        out.push(t.clone());
        if n < end || t["similar"] == true {
            continue;
        }
        run = if t["suggested"] == true { 0 } else { run + 1 };
        if run < MIX_EVERY || q.get(n + 1).is_some_and(|t| t["suggested"] == true) {
            continue;
        }
        if let Some(mut p) = fresh.next() {
            run = 0;
            p["suggested"] = true.into();
            out.push(p);
        }
    }
    out
}

/// Kolejność sprzed tasowania: w pamięci i jako id w planie, bo plan przeżywa zamknięcie (queuePersist `shuffle`).
fn keep_original(original: Option<Vec<Value>>) {
    let ids = original.as_ref().map_or(Value::Null, |o| {
        o.iter()
            .filter_map(|t| t["id"].as_str())
            .map(Value::from)
            .collect()
    });
    headless::set_plan_value("unshuffled", ids);
    ORIGINAL.with(|o| *o.borrow_mut() = original);
}

/// unshuffledOrder: utwory obecnej kolejki ułożone po zapisanych id; nieznane id odpadają.
fn from_ids(queue: &[Value], ids: &Value) -> Option<Vec<Value>> {
    let list: Vec<Value> = ids
        .as_array()?
        .iter()
        .filter_map(|id| queue.iter().find(|t| t["id"] == *id).cloned())
        .collect();
    (!list.is_empty()).then_some(list)
}

/// Start bez zapamiętanego tasowania: kolejka wraca do kolejności sprzed niego.
pub fn forget_shuffle() {
    if headless::plan_value("shuffle").as_bool() == Some(true) {
        toggle_shuffle();
    }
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
    let page_id = id.clone();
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
        let (from, id) = (from.clone(), page_id.clone());
        let _ = slint::invoke_from_event_loop(move || start(items, 0, Some(from), Some(&id), None));
    };
    zp::rt::spawn(async move {
        let res = crate::recs::collection(card.clone(), on_page).await;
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
            let mix = plain(card["id"].as_str().unwrap_or("")).to_string();
            let first = all.first().and_then(|t| t["id"].as_str()).unwrap_or("").to_string();
            match shown {
                Some(n) => append_tail(&all, n, &title),
                None if all.is_empty() => {
                    open_page(
                        format!("collection:{}", card["id"].as_str().unwrap_or("")),
                        Some(card),
                    );
                }
                None if shuffle => start(smart_shuffle(all.clone()), 0, Some(title), Some(&id), Some(all)),
                None => start(all, 0, Some(title), Some(&id), None),
            }
            // miks z YouTube ma przełączniki strojenia, jak radio od utworu
            if innertube::is_generated_mix_id(&mix) {
                crate::radio::load(&first, Some(&mix));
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
    let shuffle = mode == "shuffle";
    let list = if shuffle {
        smart_shuffle(top.clone())
    } else {
        top.clone()
    };
    let Some(first) = list.first().cloned() else {
        return;
    };
    tracks(&first, &list, Some(&name));
    if shuffle {
        headless::set_plan_value("shuffle", Value::from(true));
        keep_original(Some(top));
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
    fn unshuffle_restores_order_around_the_playing_track() {
        let t = |id: &str| json!({ "id": id });
        let original: Vec<Value> = ["a", "b", "c", "d"].map(t).to_vec();
        let mut added = t("x");
        added["added"] = json!(true);
        // tasowanie przy „b”: b, dołożone x, potem reszta losowo
        let shuffled = vec![t("b"), added.clone(), t("d"), t("a"), t("c")];
        let up = shuffle_upcoming(&shuffled, 0);
        assert_eq!(up[..2], shuffled[..2]);
        let (back, at) = unshuffle(&shuffled, 0, &original);
        let ids: Vec<&str> = back.iter().map(|v| v["id"].as_str().unwrap()).collect();
        assert_eq!((ids, at), (vec!["a", "b", "x", "c", "d"], 1));
    }

    #[test]
    fn suggestions_come_every_four_source_tracks() {
        let t = |id: String| json!({ "id": id });
        let mut q: Vec<Value> = (0..12).map(|i| t(format!("s{i}"))).collect();
        q[1]["added"] = json!(true);
        q[11]["similar"] = json!(true);
        assert!(wants_mix(&q, 0));
        let out = mix_in(&q, 0, (0..5).map(|i| t(format!("p{i}"))).collect());
        let ids: Vec<&str> = out.iter().map(|v| v["id"].as_str().unwrap()).collect();
        // dołożony s1 gra przed propozycjami, a radio s11 zostaje na końcu nietknięte
        assert_eq!(ids, ["s0", "s1", "s2", "s3", "s4", "s5", "p0", "s6", "s7", "s8", "s9", "p1", "s10", "s11"]);
        assert_eq!(out[6]["suggested"], true);
        assert!(!wants_mix(&out, 0));
        // za ostatnią propozycją zostało mniej niż cztery utwory źródła
        assert!(!wants_mix(&out, 11));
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
