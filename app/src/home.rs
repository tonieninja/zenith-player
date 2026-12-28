// Główna: FEmusic_home, półki przewijane stronami, okładki w rozmiarze miniatury.
use crate::covers::{self, CoverKey, Size};
use crate::ui::{AppWindow, Card, Home, Shelf, Theme};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use zenith_player_lib::{self as zp, cover_cache, innertube, prefs};

// YTM zmienia nazwę tej półki; samo „składanki” złapałoby też „Składanki dla Ciebie”
const QUICK_PICK_TITLES: [&str; 33] = [
    "quick picks",
    "song mixes",
    "szybki wybór",
    "szybkie wybory",
    "składanki na bazie utworu",
    "song-mixe",
    "mixes de canciones",
    "selecciones rápidas",
    "mix de titres",
    "mix brani",
    "scelte rapide",
    "mixes de músicas",
    "escolhas rápidas",
    "曲のミックス",
    "노래 믹스",
    "歌曲合辑",
    "歌曲合輯",
    "tuyển tập bài hát",
    "गानों के मिक्स",
    "mix lagu",
    "миксы из треков",
    "мікси з пісень",
    "มิกซ์เพลง",
    "şarkı mix'leri",
    "mixen voor nummer",
    "ميكسات الأغاني",
    "mixy skladeb",
    "egyvelegek",
    "mixaje de melodii",
    "låtmixar",
    "sang-mix",
    "sangmikser",
    "mixit",
];
const QUICK_PICKS_SHELF: &str = "quick-picks";
pub const MIXES_SHELF: &str = "own-mixes";
const HIDDEN_KEY: &str = "zenith_home_hidden";
const PINS_KEY: &str = "zenith_home_pins";
const SNAPSHOT_KEY: &str = "zenith_home_cache_v1";
const SHELF_IDS: usize = 6;

struct ShelfData {
    // Szybki wybór ma stały klucz
    key: String,
    title: String,
    strap: String,
    more: Value,
    items: Vec<Value>,
    video: bool,
    start: usize,
    cols: usize,
    thumb: f32,
    reach: bool,
    epoch: i32,
    dir: i32,
    pinned: bool,
    page: Rc<VecModel<Card>>,
}

#[derive(Default)]
struct State {
    shelves: Vec<ShelfData>,
    // sekcje i szybki wybór bez filtrów: „Cofnij” ukrycia ma z czego przywrócić
    raw: (Vec<Value>, Vec<Value>),
    chips: Vec<(String, String)>,
    next: Option<(String, Option<String>)>,
    // miksy z własnej historii; stoją między pierwszą a drugą półką z sieci
    mixes: Option<Value>,
    hero: Option<Value>,
    hero_box: (f32, f32, f32),
    // rozmyta okładka 40 px z pamięci podręcznej; tło karty liczy się z niej przy każdej zmianie rozmiaru
    hero_src: Option<image::RgbImage>,
    covers: HashMap<CoverKey, Image>,
    /// okładki oddane w zasobniku (`rest`)
    rested: bool,
    pending: HashSet<CoverKey>,
    loaded: bool,
    more_busy: bool,
    // przypięte półki z dalszych stron w wersji z poprzedniego razu, dopóki ta strona nie przyjdzie
    stale: HashSet<String>,
    // półki spoza YouTube, które dopiero się liczą (`late`); koniec kanału ich nie zdejmuje
    awaited: HashSet<String>,
    gen: u64,
}

thread_local! {
    static STATE: Box<RefCell<State>> = Box::default();
    static MODEL: Rc<VecModel<Shelf>> = Rc::new(VecModel::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
    static FILL: slint::Timer = slint::Timer::default();
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn items(s: &Value) -> &[Value] {
    s["items"].as_array().map_or(&[], Vec::as_slice)
}

fn items_of(page: &Value) -> Vec<Value> {
    page["sections"].as_array().cloned().unwrap_or_default()
}

fn title_key(s: &Value) -> String {
    s["title"].as_str().unwrap_or("").trim().to_lowercase()
}

/// Półka Szybkiego wyboru idzie osobno, przed resztą.
pub fn split_quick_picks(mut sections: Vec<Value>) -> (Vec<Value>, Vec<Value>) {
    let at = sections.iter().position(|s| {
        let t = s["title"].as_str().unwrap_or("").to_lowercase();
        QUICK_PICK_TITLES.iter().any(|k| t.contains(k))
            && items(s).iter().any(|i| i["type"] == "track")
    });
    let Some(at) = at else {
        return (sections, Vec::new());
    };
    let shelf = sections.remove(at);
    let picks = items(&shelf)
        .iter()
        .filter(|i| i["type"] == "track")
        .cloned()
        .collect();
    (sections, picks)
}

/// Półka o powtórzonym tytule znika, a zdublowany utwór w półce zostaje raz.
pub fn dedupe(sections: Vec<Value>) -> Vec<Value> {
    let mut seen = HashSet::new();
    sections
        .into_iter()
        .filter_map(|mut s| {
            let key = s["title"].as_str().unwrap_or("").trim().to_lowercase();
            if key.is_empty() || !seen.insert(key) {
                return None;
            }
            let mut ids = HashSet::new();
            if let Some(list) = s["items"].as_array_mut() {
                list.retain(|i| ids.insert(i["id"].as_str().unwrap_or("").to_string()));
            }
            Some(s)
        })
        .collect()
}

/// Łamanie wierszy na spacjach, a słowo dłuższe niż wiersz wystaje.
pub fn wrap(text: &str, max: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let cand = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if cur.is_empty() || measure(&cand) <= max {
            cur = cand;
        } else {
            lines.push(std::mem::replace(&mut cur, word.to_string()));
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Dwa wiersze możliwie równej długości: samotne „You” pod długim tytułem wyglądało jak błąd.
pub fn even(lines: Vec<String>, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let [a, b] = &lines[..] else { return lines };
    let words: Vec<&str> = a.split(' ').chain(b.split(' ')).collect();
    let split = |i: usize| vec![words[..i].join(" "), words[i..].join(" ")];
    let wide = |s: &Vec<String>| measure(&s[0]).max(measure(&s[1]));
    let all = (1..words.len()).map(split);
    all.min_by(|x, y| wide(x).total_cmp(&wide(y))).unwrap_or_default()
}

pub fn shelf_key(s: &Value) -> String {
    if let Some(id) = s["id"].as_str() {
        return id.to_string();
    }
    match s["more"]["browseId"].as_str() {
        Some(b) => match s["more"]["params"].as_str() {
            Some(p) => format!("{b}::{p}"),
            None => b.to_string(),
        },
        None => s["title"].as_str().unwrap_or("").trim().to_lowercase(),
    }
}

/// Klucze półek przypiętych na górze, ostatnio przypięta pierwsza.
fn pins() -> Vec<String> {
    prefs::value(PINS_KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

/// Przypięte idą na początek w swojej kolejności, reszta zostaje tak, jak przyszła.
fn pinned_first<T>(list: &mut [T], pins: &[String], key: impl Fn(&T) -> String) {
    list.sort_by_cached_key(|s| {
        let key = key(s);
        pins.iter().position(|p| *p == key).unwrap_or(pins.len())
    });
}

/// Przypięte półki, których nie ma na pierwszej stronie, w wersji z ostatniego razu.
fn missing_pins(was: &[Value], now: &[Value], pins: &[String]) -> Vec<Value> {
    let have: HashSet<String> = now.iter().map(shelf_key).collect();
    let lost = |s: &&Value| Some(shelf_key(s)).is_some_and(|k| pins.contains(&k) && !have.contains(&k));
    was.iter().filter(lost).cloned().collect()
}

/// Półkę z kluczem z tytułu poznaje też po większości zapamiętanych utworów.
pub fn is_hidden(hidden: &Value, s: &Value) -> bool {
    if hidden.get(shelf_key(s)).is_some() {
        return true;
    }
    if s.get("id").is_some() || s.get("more").is_some_and(|m| !m.is_null()) {
        return false;
    }
    let ids: HashSet<&str> = items(s).iter().filter_map(|t| t["id"].as_str()).collect();
    hidden.as_object().is_some_and(|all| {
        all.values().any(|h| {
            let Some(list) = h["ids"].as_array().filter(|l| !l.is_empty()) else {
                return false;
            };
            let hits = list
                .iter()
                .filter(|id| id.as_str().is_some_and(|i| ids.contains(i)));
            hits.count() * 2 > list.len()
        })
    })
}

fn load_hidden() -> Value {
    let v = prefs::value(HIDDEN_KEY)
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    // Szybki wybór miał kiedyś klucz z przetłumaczonego tytułu
    let mut out = serde_json::Map::new();
    for (k, raw) in v.as_object().into_iter().flatten() {
        let h = if raw.is_string() {
            json!({ "title": raw })
        } else {
            raw.clone()
        };
        if !h["title"].is_string() {
            continue;
        }
        let key = if k == "quick picks" || k == "szybki wybór" {
            QUICK_PICKS_SHELF
        } else {
            k
        };
        out.insert(key.to_string(), h);
    }
    Value::Object(out)
}

/// Ukryte półki do ustawień: klucz i tytuł; Szybki wybór dostaje nazwę w bieżącym języku.
pub fn hidden_shelves() -> Vec<(String, String)> {
    load_hidden()
        .as_object()
        .into_iter()
        .flatten()
        .map(|(k, h)| {
            let title = if k == QUICK_PICKS_SHELF {
                zp::i18n::current().get("quickPicks").to_string()
            } else {
                h["title"].as_str().unwrap_or_default().to_string()
            };
            (k.clone(), title)
        })
        .collect()
}

/// Półka wraca od razu, więc Główna ładuje się od nowa.
pub fn show_shelf(key: &str) {
    show_key(key);
    load();
}

fn row_hidden(title: &str) -> bool {
    is_hidden(&load_hidden(), &json!({ "title": title }))
}

/// Półka spoza listy z sieci (recent.rs) chowa się tym samym spisem, więc wraca z tych samych ustawień.
pub fn hides(key: &str) -> bool {
    load_hidden().get(key).is_some()
}

pub fn hide_key(key: &str, title: &str) {
    let mut hidden = load_hidden();
    hidden[key] = json!({ "title": title });
    prefs::put(HIDDEN_KEY, &hidden.to_string());
}

pub fn show_key(key: &str) {
    let mut hidden = load_hidden();
    if let Some(m) = hidden.as_object_mut() {
        m.remove(key);
        if m.is_empty() {
            prefs::clear(HIDDEN_KEY);
        } else {
            prefs::put(HIDDEN_KEY, &hidden.to_string());
        }
    }
}

pub fn is_video(list: &[Value]) -> bool {
    !list.is_empty()
        && list.iter().all(|i| {
            i["cover"]
                .as_str()
                .is_some_and(|c| c.contains("i.ytimg.com/vi/"))
        })
}

pub fn sub_of(t: &Value) -> String {
    let artist = t["artist"].as_str().unwrap_or("");
    match t["note"].as_str().filter(|n| !n.is_empty()) {
        Some(n) if t.get("show").is_none() => format!("{artist} • {n}"),
        _ => artist.to_string() + &crate::episode::note(t, false),
    }
}

fn snapshot_key() -> String {
    let authed = if innertube::native_signed_in() { 1 } else { 0 };
    format!("FEmusic_home:{}:{authed}", innertube::native_lang())
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// Sieć wróciła, a strona jeszcze się nie wczytała.
pub fn online() {
    if !STATE.with(|s| s.borrow().loaded) {
        load();
    }
}

/// Strona główna z sieci albo, przed odpowiedzią, z migawki ostatniego wejścia.
pub fn load() {
    let gen = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.gen += 1;
        s.gen
    });
    let mut kept = Vec::new();
    if let Some(snap) =
        prefs::value(SNAPSHOT_KEY).and_then(|s| serde_json::from_str::<Value>(&s).ok())
    {
        if snap["key"].as_str() == Some(&snapshot_key()) {
            let sections = snap["sections"].as_array().cloned().unwrap_or_default();
            let quick = snap["quickPicks"].as_array().cloned().unwrap_or_default();
            let chips = snap["chips"].as_array().cloned().unwrap_or_default();
            kept.clone_from(&quick);
            show(sections, quick, chips_of(&chips), None);
        }
    }
    zp::rt::spawn(async move {
        let page = innertube::home_native().await;
        let _ = slint::invoke_from_event_loop(move || {
            if STATE.with(|s| s.borrow().gen) != gen {
                return;
            }
            match page {
                Ok(p) => {
                    let (mut sections, quick) = split_quick_picks(dedupe(items_of(&p)));
                    // gość dostaje szybki wybór dopiero z dalszą stroną, więc do tego czasu zostaje poprzedni
                    let quick = if quick.is_empty() { kept } else { quick };
                    let next = p["next"]
                        .as_str()
                        .map(|t| (t.to_string(), p["visitor"].as_str().map(str::to_string)));
                    let chips = chips_of(p["chips"].as_array().map_or(&[][..], Vec::as_slice));
                    let wanted = crate::settings::plugin_on("discover");
                    let ready = zp::discover_ready();
                    let friends = zp::friends_ready();
                    // te dwie nie przychodzą z YouTube, więc ich brak na stronie nic nie znaczy
                    let fresh = [&ready, &friends].map(|r| r.iter().flatten().map(shelf_key).next());
                    let mut old = STATE.with(|s| missing_pins(&s.borrow().raw.0, &sections, &pins()));
                    old.retain(|s| !fresh.contains(&Some(shelf_key(s))));
                    let discover = wanted && ready.is_none();
                    // bez połączonego Last.fm i ListenBrainz odpowiada pusto i nie rusza sieci
                    let listened = friends.is_none() && !row_hidden(&tr("friendsRow"));
                    let rows = [(discover, "discoverRow"), (listened, "friendsRow")];
                    let awaited: HashSet<String> = rows.iter().filter(|r| r.0).map(|r| late_key(r.1)).collect();
                    let stale: HashSet<String> = old.iter().map(shelf_key).collect();
                    let behind = !stale.is_subset(&awaited);
                    STATE.with(|s| {
                        let mut s = s.borrow_mut();
                        (s.stale, s.awaited) = (stale, awaited);
                    });
                    sections.extend(old);
                    save_snapshot(&sections, &quick, &chips);
                    if let (true, Some(Some(row))) = (wanted, &ready) {
                        sections.insert(sections.len().min(2), row.clone());
                    }
                    if let Some(Some(row)) = &friends {
                        sections.insert(sections.len().min(1), row.clone());
                    }
                    show(sections, quick, chips, next);
                    if behind {
                        load_more();
                    }
                    if discover {
                        late(gen, "discoverRow", zp::discover_section());
                    }
                    if listened {
                        late(gen, "friendsRow", zp::friends_section());
                    }
                }
                Err(e) => {
                    zp::diag::warn(format!("[app] home: {e}"));
                    if !STATE.with(|s| s.borrow().loaded) {
                        let state = if e == innertube::EMPTY_PAGE { 3 } else { 2 };
                        with_window(|w| w.global::<Home>().set_state(state));
                        // router bez internetu: system nie zgłosi powrotu, więc strona próbuje razem z okładkami
                        crate::covers::later(online);
                    }
                }
            }
        });
    });
}

// na końcu, żeby wiersz policzony po kilku sekundach nie przesunął tego, na co ktoś patrzy
fn late(gen: u64, name: &'static str, row: impl std::future::Future<Output = Option<Value>> + Send + 'static) {
    zp::rt::spawn(async move {
        let row = row.await;
        let _ = slint::invoke_from_event_loop(move || {
            if STATE.with(|s| s.borrow().gen) != gen {
                return;
            }
            let (next, pinned) = STATE.with(|s| {
                let mut s = s.borrow_mut();
                let key = late_key(name);
                s.awaited.remove(&key);
                (s.next.clone(), s.stale.contains(&key))
            });
            // pusta odpowiedź: przypięta wersja z ostatniego razu schodzi na końcu kanału
            if row.is_some() || pinned {
                append(row.into_iter().collect(), Vec::new(), next);
            }
        });
    });
}

/// Klucz (`shelf_key`) półki, która ma sam tytuł.
fn late_key(name: &str) -> String {
    tr(name).trim().to_lowercase()
}

fn chips_of(list: &[Value]) -> Vec<(String, String)> {
    let off = zp::filters::hide_podcasts();
    list.iter()
        // params chipu „Podcasty” we wszystkich językach: nastrój 12 w stanie 3 (włączony)
        .filter(|c| !(off && c["params"].as_str().is_some_and(|p| p.contains("SgQIDBAD"))))
        .filter_map(|c| {
            Some((
                c["title"].as_str()?.to_string(),
                c["params"].as_str().unwrap_or("").to_string(),
            ))
        })
        .collect()
}

fn save_snapshot(sections: &[Value], quick: &[Value], chips: &[(String, String)]) {
    // 8 półek po 12 pozycji wystarcza na pierwszy ekran
    let mut sections: Vec<&Value> = sections.iter().collect();
    pinned_first(&mut sections, &pins(), |s| shelf_key(s));
    let sections: Vec<Value> = sections
        .into_iter()
        .take(8)
        .map(|s| {
            let mut s = s.clone();
            if let Some(list) = s["items"].as_array_mut() {
                list.truncate(12);
            }
            s
        })
        .collect();
    let chips: Vec<Value> = chips
        .iter()
        .map(|(t, p)| json!({ "title": t, "params": p }))
        .collect();
    let snap =
        json!({ "key": snapshot_key(), "sections": sections, "quickPicks": quick, "chips": chips });
    prefs::put(SNAPSHOT_KEY, &snap.to_string());
}

fn shelf_from(s: &Value, key: String) -> ShelfData {
    let list = items(s).to_vec();
    ShelfData {
        pinned: pins().contains(&key),
        key,
        title: s["title"].as_str().unwrap_or("").to_string(),
        strap: zp::i18n::upper(s["strapline"].as_str().unwrap_or("")),
        more: s["more"].clone(),
        video: is_video(&list),
        items: list,
        start: 0,
        cols: 0,
        thumb: 0.0,
        reach: true,
        epoch: 0,
        dir: 0,
        page: Rc::new(VecModel::default()),
    }
}

/// Ukryty albo zablokowany znika z półek bez wczytywania strony od nowa.
pub fn refilter() {
    let raw = STATE.with(|st| {
        let st = st.borrow();
        st.loaded.then(|| (st.raw.clone(), st.chips.clone(), st.next.clone()))
    });
    if let Some(((sections, quick), chips, next)) = raw {
        show(sections, quick, chips, next);
    }
}

/// Inny język, region albo tryb ograniczony: migawka pokazałaby jeszcze starą stronę.
pub fn reload() {
    prefs::clear(SNAPSHOT_KEY);
    load();
}

fn show(
    sections: Vec<Value>,
    quick: Vec<Value>,
    chips: Vec<(String, String)>,
    next: Option<(String, Option<String>)>,
) {
    let keep = zp::filters::Keep::now();
    STATE.with(|st| st.borrow_mut().raw = (sections.clone(), quick.clone()));
    let sections = keep.sections(sections);
    let quick: Vec<Value> = quick.into_iter().filter(|t| keep.shows(t, None)).collect();
    let hidden = load_hidden();
    let mut shelves = Vec::new();
    if !quick.is_empty() && hidden.get(QUICK_PICKS_SHELF).is_none() {
        let s = json!({ "title": tr("quickPicks"), "items": quick });
        shelves.push(shelf_from(&s, QUICK_PICKS_SHELF.into()));
    }
    let mix_at = shelves.len() + 1;
    for s in sections
        .iter()
        .filter(|s| !is_hidden(&hidden, s) && !items(s).is_empty())
    {
        shelves.push(shelf_from(s, shelf_key(s)));
    }
    if let Some(m) = mixes_shown(&keep, &hidden) {
        shelves.insert(mix_at.min(shelves.len()), m);
    }
    pinned_first(&mut shelves, &pins(), |s| s.key.clone());
    let hero = quick
        .first()
        .or_else(|| sections.iter().find(|s| !is_hidden(&hidden, s) && !items(s).is_empty()).and_then(|s| items(s).first()))
        .cloned();
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        // półki z tym samym kluczem trzymają stronę pagera i kolumny po odświeżeniu z sieci
        for s in &mut shelves {
            if let Some(old) = st.shelves.iter().find(|o| o.key == s.key) {
                (s.start, s.cols, s.thumb, s.reach) = (old.start, old.cols, old.thumb, old.reach);
            }
        }
        st.shelves = shelves;
        st.chips = chips;
        st.next = next;
        st.hero = hero;
        st.loaded = true;
    });
    with_window(|w| {
        let home = w.global::<Home>();
        let chips: Vec<slint::SharedString> = STATE.with(|s| {
            s.borrow()
                .chips
                .iter()
                .map(|c| c.0.as_str().into())
                .collect()
        });
        home.set_chips(ModelRc::new(VecModel::from(chips)));
        home.set_hero_eyebrow(zp::i18n::upper(&tr("featured")).into());
        show_hero(w);
        MODEL.with(|m| {
            let rows: Vec<Shelf> = STATE.with(|s| s.borrow().shelves.iter().map(row_of).collect());
            m.set_vec(rows);
            home.set_shelves(ModelRc::from(m.clone()));
        });
        let more = STATE.with(|s| s.borrow().next.is_some());
        home.set_more(if more { 1 } else { 0 });
        FILL.with(slint::Timer::stop);
        home.set_missing(0);
        home.set_state(1);
        // licznik osobno: pożyczka w nagłówku pętli trwałaby do jej końca, a refresh_page pisze do stanu
        let n = STATE.with(|s| s.borrow().shelves.len());
        for i in 0..n {
            refresh_page(w, i);
        }
    });
}

fn mixes_shown(keep: &zp::filters::Keep, hidden: &Value) -> Option<ShelfData> {
    let m = STATE.with(|s| s.borrow().mixes.clone())?;
    let m = keep.sections(vec![m]).pop().filter(|m| !is_hidden(hidden, m))?;
    Some(shelf_from(&m, shelf_key(&m)))
}

/// Miksy policzone przy wejściu na Główną: podmieniają swoją półkę albo wchodzą na jej miejsce.
fn put_mixes(w: &AppWindow, mixes: Option<Value>) {
    let old = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let same = s.mixes == mixes;
        s.mixes = mixes;
        // przed pierwszą odpowiedzią Głównej miksy wstawi show()
        (s.loaded && !same).then(|| s.shelves.iter().position(|x| x.key == MIXES_SHELF))
    });
    let Some(old) = old else { return };
    whole(w);
    let mut new = mixes_shown(&zp::filters::Keep::now(), &load_hidden());
    if let (Some(i), Some(new)) = (old, new.take_if(|_| old.is_some())) {
        STATE.with(|s| {
            let r = &mut s.borrow_mut().shelves[i];
            (r.items, r.title) = (new.items, new.title);
        });
        return refresh_page(w, i);
    }
    if let Some(i) = old {
        STATE.with(|s| s.borrow_mut().shelves.remove(i));
        MODEL.with(|m| m.remove(i));
    }
    if let Some(new) = new {
        let keys: Vec<String> = STATE.with(|s| s.borrow().shelves.iter().map(|x| x.key.clone()).collect());
        insert(w, mixes_at(&keys, &pins()), new);
    }
}

/// Miksy stoją za pierwszą półką z sieci, a przypięte tam, gdzie ich miejsce wśród przypiętych.
fn mixes_at(shelves: &[String], pins: &[String]) -> usize {
    let rank = |k: &str| pins.iter().position(|p| p == k).unwrap_or(pins.len());
    let before = |r: usize| shelves.iter().take_while(|k| rank(k) < r).count();
    let mine = rank(MIXES_SHELF);
    if mine < pins.len() {
        return before(mine);
    }
    let top = before(pins.len());
    top + 1 + usize::from(shelves.get(top).is_some_and(|k| k == QUICK_PICKS_SHELF))
}

fn insert(w: &AppWindow, at: usize, s: ShelfData) {
    whole(w);
    let row = row_of(&s);
    let at = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let at = at.min(st.shelves.len());
        st.shelves.insert(at, s);
        at
    });
    MODEL.with(|m| m.insert(at, row));
    refresh_page(w, at);
}

fn row_of(s: &ShelfData) -> Shelf {
    let total = s.items.len();
    Shelf {
        title: s.title.as_str().into(),
        strap: s.strap.as_str().into(),
        more: !s.more.is_null() && s.key != QUICK_PICKS_SHELF,
        video: s.video,
        page: ModelRc::from(s.page.clone()),
        can_prev: s.start > 0,
        can_next: s.cols > 0 && s.start + s.cols < total,
        epoch: s.epoch,
        dir: s.dir,
        pinned: s.pinned,
    }
}

fn card_of(t: &Value, cover: Option<Image>, video: bool) -> Card {
    let kind = t["type"].as_str().unwrap_or("");
    Card {
        id: t["id"].as_str().unwrap_or("").into(),
        title: t["title"].as_str().unwrap_or("").into(),
        sub: sub_of(t).into(),
        explicit: t["explicit"].as_bool().unwrap_or(false),
        has_cover: cover.is_some(),
        cover: cover.unwrap_or_default(),
        round: kind == "artist" || kind == "profile",
        wide: video
            || t["cover"]
                .as_str()
                .is_some_and(|c| c.contains("i.ytimg.com/vi/")),
    }
}

// wymiary miniatury w pikselach ekranu i powiększenie, które wycina pasy z teledysku w półce mieszanej
fn cover_box(s: &ShelfData, t: &Value, scale: f32) -> (u32, u32, f32) {
    let w = (s.thumb * scale).round().max(1.0) as u32;
    let wide = t["cover"]
        .as_str()
        .is_some_and(|c| c.contains("i.ytimg.com/vi/"));
    if s.video {
        (w, (w as f32 * 9.0 / 16.0).round() as u32, 1.0)
    } else {
        (w, w, if wide { 1.34 } else { 1.0 })
    }
}

/// Strona pagera półki `i` do modelu i okładki tylko dla niej; reszta okładek zwalnia pamięć.
fn refresh_page(w: &AppWindow, i: usize) {
    let scale = w.window().scale_factor();
    let big = scale >= 2.0;
    let mut wanted = Vec::new();
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        let State {
            shelves, covers, ..
        } = &mut *st;
        let Some(s) = shelves.get_mut(i) else {
            return;
        };
        if s.cols == 0 {
            return;
        }
        s.start = s.start.min(s.items.len().saturating_sub(s.cols));
        let cards: Vec<Card> = s.items[s.start..(s.start + s.cols).min(s.items.len())]
            .iter()
            .map(|t| {
                let (cw, ch, zoom) = cover_box(s, t, scale);
                let url = covers::url(t, if big { Size::Big } else { Size::Medium });
                let key = (url, cw, ch, (zoom * 100.0) as u32);
                let img = covers::sized(covers, &key).filter(|_| s.reach);
                if s.reach && !covers.contains_key(&key) {
                    wanted.push(key);
                }
                card_of(t, img, s.video)
            })
            .collect();
        crate::explore::put(&s.page, cards);
    });
    MODEL.with(|m| {
        if let Some(row) = STATE.with(|st| st.borrow().shelves.get(i).map(row_of)) {
            if i < m.row_count() {
                m.set_row_data(i, row);
            }
        }
    });
    for key in wanted {
        fetch_cover(key);
    }
    prune_covers(scale);
}

fn prune_covers(scale: f32) {
    let big = scale >= 2.0;
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        let mut keep = HashSet::new();
        for s in st.shelves.iter().filter(|s| s.reach) {
            for t in s.items.iter().skip(s.start).take(s.cols) {
                let (cw, ch, zoom) = cover_box(s, t, scale);
                let url = covers::url(t, if big { Size::Big } else { Size::Medium });
                keep.insert((url, cw, ch, (zoom * 100.0) as u32));
            }
        }
        covers::keep(&mut st.covers, &keep);
    });
}

fn fetch_cover(key: CoverKey) {
    if !STATE.with(|st| st.borrow_mut().pending.insert(key.clone())) {
        return;
    }
    let (url, cw, ch, zoom) = key.clone();
    zp::rt::spawn(async move {
        let px = covers::cache_px((cw.max(ch) as f32 * zoom as f32 / 100.0) as u32);
        let (bytes, lost) = covers::get(px, url).await;
        let fitted = move || {
            let fit = bytes.and_then(|b| covers::fit(&b, cw, ch, zoom as f32 / 100.0));
            fit.unwrap_or_else(|| covers::stub(cw, ch))
        };
        let buf = zp::rt::heavy(fitted).await.ok();
        let _ = slint::invoke_from_event_loop(move || {
            STATE.with(|st| st.borrow_mut().pending.remove(&key));
            let Some(buf) = buf else {
                return;
            };
            STATE.with(|st| {
                st.borrow_mut()
                    .covers
                    .insert(key.clone(), Image::from_rgb8(buf))
            });
            with_window(|w| {
                place_cover(w, &key);
                if STATE.with(|st| st.borrow().pending.is_empty()) {
                    prune_covers(w.window().scale_factor());
                }
            });
            if lost {
                covers::later(move || {
                    if STATE.with(|st| st.borrow().covers.contains_key(&key)) {
                        fetch_cover(key);
                    }
                });
            }
        });
    });
}

// okładka doszła: podstawia ją w kartach widocznych stron, które jej czekają
fn place_cover(w: &AppWindow, key: &CoverKey) {
    let scale = w.window().scale_factor();
    let big = scale >= 2.0;
    STATE.with(|st| {
        let st = st.borrow();
        let Some(img) = st.covers.get(key) else {
            return;
        };
        for s in st.shelves.iter().filter(|s| s.reach) {
            for (j, t) in s.items.iter().skip(s.start).take(s.cols).enumerate() {
                let (cw, ch, zoom) = cover_box(s, t, scale);
                let url = covers::url(t, if big { Size::Big } else { Size::Medium });
                if (url, cw, ch, (zoom * 100.0) as u32) == *key && j < s.page.row_count() {
                    if let Some(mut card) = s.page.row_data(j) {
                        card.cover = img.clone();
                        card.has_cover = true;
                        s.page.set_row_data(j, card);
                    }
                }
            }
        }
    });
}

/// Półka zbliżyła się do okna albo od niego oddaliła, więc jej okładki się wczytują albo zwalniają pamięć.
fn on_reach(i: usize, on: bool) {
    let changed = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let s = st.shelves.get_mut(i);
        s.is_some_and(|s| std::mem::replace(&mut s.reach, on) != on)
    });
    if changed {
        with_window(|w| refresh_page(w, i));
    }
}

fn on_layout(i: usize, cols: usize, thumb: f32) {
    let changed = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let s = st.shelves.get_mut(i)?;
        // te same karty w innej szerokości mają już okładki, które Slint do tej pory skaluje
        let same = s.cols == cols && s.thumb > 0.0;
        let changed = !same || (s.thumb - thumb).abs() > 0.01;
        s.cols = cols;
        s.thumb = thumb;
        changed.then_some(same)
    });
    let Some(same) = changed else { return };
    let fit = move || with_window(|w| refresh_page(w, i));
    if same {
        crate::stretch::settle(("home", i), fit);
    } else {
        fit();
    }
}

fn on_page(i: usize, delta: i32) {
    let moved = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let Some(s) = st.shelves.get_mut(i) else {
            return false;
        };
        let next = crate::rows::turn(s.start, delta, s.cols, s.items.len());
        if next == s.start {
            return false;
        }
        s.start = next;
        s.epoch += 1;
        s.dir = delta.signum();
        true
    });
    if moved {
        with_window(|w| refresh_page(w, i));
    }
}

fn on_hide(i: usize) {
    let entry = STATE.with(|st| {
        let st = st.borrow();
        let s = st.shelves.get(i)?;
        // półka bez stałego klucza zapamiętuje też pierwsze utwory
        let keyed = s.key == QUICK_PICKS_SHELF || s.key == MIXES_SHELF || !s.more.is_null();
        let ids: Vec<&str> = s
            .items
            .iter()
            .take(SHELF_IDS)
            .filter_map(|t| t["id"].as_str())
            .collect();
        let h = if keyed {
            json!({ "title": s.title })
        } else {
            json!({ "title": s.title, "ids": ids })
        };
        Some((s.key.clone(), h))
    });
    let Some((key, h)) = entry else {
        return;
    };
    let mut hidden = load_hidden();
    hidden[&key] = h;
    prefs::put(HIDDEN_KEY, &hidden.to_string());
    let shelf = STATE.with(|st| st.borrow_mut().shelves.remove(i));
    MODEL.with(|m| {
        if i < m.row_count() {
            m.remove(i);
        }
    });
    // oko stoi tuż przy strzałce „dalej”, więc przypadkowe ukrycie musi dać się cofnąć od razu
    let text = tr("shelfHidden").replace("{name}", &shelf.title);
    let kept = RefCell::new(Some(shelf));
    let undo = move |w: &AppWindow| {
        show_key(&key);
        // nowa odpowiedź Głównej mogła już wstawić tę półkę sama
        if let Some(s) = kept.take().filter(|s| STATE.with(|st| st.borrow().shelves.iter().all(|x| x.key != s.key))) {
            if w.global::<crate::ui::Nav>().get_tab() == "home" {
                crate::veil::view(w);
            }
            insert(w, i, s);
        }
    };
    crate::toast::push_action(&text, crate::toast::Tone::Info, 5000, &tr("undo"), undo);
}

/// Przypięcie na górze strony albo odpięcie; po przypięciu strona wraca na górę, bo tam jest teraz półka.
fn on_pin(i: usize) {
    let Some(key) = STATE.with(|st| st.borrow().shelves.get(i).map(|s| s.key.clone())) else {
        return;
    };
    let mut pins = pins();
    let on = !pins.contains(&key);
    pins.retain(|p| *p != key);
    if on {
        pins.insert(0, key);
    }
    prefs::put(PINS_KEY, &json!(pins).to_string());
    STATE.with(|st| {
        let st = st.borrow();
        save_snapshot(&st.raw.0, &st.raw.1, &st.chips);
    });
    with_window(|w| {
        crate::veil::view(w);
        refilter();
        if on {
            let pages = w.global::<crate::ui::Pages>();
            pages.set_top_rev(pages.get_top_rev() + 1);
        }
    });
}

/// Świeża wersja przypiętej półki z dalszej strony zajmuje miejsce starej; true, gdy trzeba szukać dalej.
fn renew(sections: &[Value], keep: &zp::filters::Keep) -> bool {
    for s in sections {
        let key = shelf_key(s);
        let at = STATE.with(|st| {
            let mut st = st.borrow_mut();
            if !st.stale.remove(&key) {
                return None;
            }
            if let Some(old) = st.raw.0.iter_mut().find(|o| shelf_key(o) == key) {
                *old = s.clone();
            }
            let new = keep.sections(vec![s.clone()]).pop()?;
            let at = st.shelves.iter().position(|x| x.key == key)?;
            st.shelves[at].items = items(&new).to_vec();
            Some(at)
        });
        if let Some(at) = at {
            with_window(|w| refresh_page(w, at));
        }
    }
    STATE.with(|st| !st.borrow().stale.is_subset(&st.borrow().awaited))
}

/// Karta półki dla menu pod prawym przyciskiem.
pub fn track_at(i: usize, j: usize) -> Option<Value> {
    STATE
        .with(|st| {
            let st = st.borrow();
            let s = st.shelves.get(i)?;
            s.items.get(s.start + j).cloned()
        })
}

pub fn hero() -> Option<Value> {
    STATE.with(|st| st.borrow().hero.clone())
}

fn on_open(i: usize, j: usize, play: bool) {
    let picked = STATE.with(|st| {
        let st = st.borrow();
        let s = st.shelves.get(i)?;
        let t = s.items.get(s.start + j)?.clone();
        Some((t, s.items.clone(), s.title.clone()))
    });
    let Some((t, list, title)) = picked else {
        return;
    };
    crate::play::row(&t, &list, &title, play);
}

fn play_hero() {
    let picked = STATE.with(|st| {
        let st = st.borrow();
        let hero = st.hero.clone()?;
        let quick = st
            .shelves
            .iter()
            .find(|s| s.key == QUICK_PICKS_SHELF)
            .map(|s| s.items.clone());
        Some((hero, quick))
    });
    // bez „Szybkich typów” kartą bywa wykonawca, album albo playlista
    if let Some((hero, quick)) = picked {
        crate::play::item(&hero, quick.unwrap_or_default(), &tr("quickPicks"), true);
    }
}

fn load_more() {
    let next = STATE.with(|st| {
        let mut st = st.borrow_mut();
        if st.more_busy {
            return None;
        }
        let next = st.next.clone()?;
        st.more_busy = true;
        Some((next, st.gen))
    });
    let Some(((token, visitor), gen)) = next else {
        return;
    };
    with_window(|w| w.global::<Home>().set_more(2));
    zp::rt::spawn(async move {
        let page = innertube::browse_native(None, None, Some(token), visitor).await;
        let _ = slint::invoke_from_event_loop(move || {
            STATE.with(|st| st.borrow_mut().more_busy = false);
            if STATE.with(|st| st.borrow().gen) != gen {
                return;
            }
            let Ok(p) = page else {
                with_window(|w| w.global::<Home>().set_more(3));
                return;
            };
            let next = p["next"]
                .as_str()
                .map(|t| (t.to_string(), p["visitor"].as_str().map(str::to_string)));
            let (sections, quick) = split_quick_picks(dedupe(items_of(&p)));
            append(sections, quick, next);
        });
    });
}

fn append(mut sections: Vec<Value>, quick: Vec<Value>, next: Option<(String, Option<String>)>) {
    with_window(whole);
    let keep = zp::filters::Keep::now();
    let hidden = load_hidden();
    let behind = renew(&sections, &keep);
    let late = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let have: HashSet<String> = st.raw.0.iter().map(title_key).collect();
        sections.retain(|s| !have.contains(&title_key(s)));
        let late = !quick.is_empty() && st.raw.1.is_empty();
        if late {
            save_snapshot(&st.raw.0, &quick, &st.chips);
            st.raw.1.clone_from(&quick);
        }
        st.raw.0.extend(sections.iter().cloned());
        late
    });
    // na końcu, bo półka wstawiona na górę przesunęłaby to, na co ktoś patrzy
    let picks: Vec<Value> = quick.into_iter().filter(|t| late && keep.shows(t, None)).collect();
    let picks = (!picks.is_empty() && hidden.get(QUICK_PICKS_SHELF).is_none()).then(|| {
        shelf_from(&json!({ "title": tr("quickPicks"), "items": picks }), QUICK_PICKS_SHELF.into())
    });
    let sections = keep.sections(sections);
    let added: Vec<ShelfData> = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let have: HashSet<String> = st
            .shelves
            .iter()
            .map(|s| s.title.trim().to_lowercase())
            .collect();
        st.next = next;
        sections
            .iter()
            .filter(|s| {
                let t = s["title"].as_str().unwrap_or("").trim().to_lowercase();
                !have.contains(&t) && !is_hidden(&hidden, s) && !items(s).is_empty()
            })
            .map(|s| shelf_from(s, shelf_key(s)))
            .chain(picks)
            .collect()
    });
    let more = STATE.with(|st| st.borrow().next.is_some());
    MODEL.with(|m| {
        STATE.with(|st| {
            let mut st = st.borrow_mut();
            for s in added {
                m.push(row_of(&s));
                st.shelves.push(s);
            }
        });
    });
    with_window(|w| w.global::<Home>().set_more(if more { 1 } else { 0 }));
    match (behind, more) {
        (true, true) => load_more(),
        (true, false) => with_window(drop_stale),
        _ => {}
    }
}

/// Kanał się skończył, a przypiętej półki w nim nie było: YouTube jej już nie daje.
fn drop_stale(w: &AppWindow) {
    let gone = STATE.with(|st| {
        let mut st = st.borrow_mut();
        let gone: HashSet<String> = st.stale.difference(&st.awaited).cloned().collect();
        st.stale.retain(|k| !gone.contains(k));
        st.raw.0.retain(|s| !gone.contains(&shelf_key(s)));
        save_snapshot(&st.raw.0, &st.raw.1, &st.chips);
        gone
    });
    whole(w);
    while let Some(i) = STATE.with(|st| st.borrow().shelves.iter().position(|s| gone.contains(&s.key))) {
        STATE.with(|st| st.borrow_mut().shelves.remove(i));
        MODEL.with(|m| drop(m.remove(i)));
    }
}

fn show_hero(w: &AppWindow) {
    let home = w.global::<Home>();
    let Some(hero) = STATE.with(|s| s.borrow().hero.clone()) else {
        home.set_has_hero(false);
        return;
    };
    home.set_has_hero(true);
    home.set_hero_id(hero["id"].as_str().unwrap_or("").into());
    home.set_hero_artist(hero["artist"].as_str().unwrap_or("").into());
    home.set_hero_play(crate::play::hero_label(&hero).into());
    home.set_hero_explicit(hero["explicit"].as_bool().unwrap_or(false));
    hero_lines(w);
    let scale = w.window().scale_factor();
    let side = (240.0 * scale).round() as u32;
    let big = covers::url(&hero, Size::Big);
    let small = covers::url(&hero, Size::Small);
    let id = hero["id"].clone();
    zp::rt::spawn(async move {
        let (cover, lost) = covers::get(covers::cache_px(side), big).await;
        let cover = match cover {
            Some(b) => zp::rt::heavy(move || covers::fit(&b, side, side, 1.0))
                .await
                .ok()
                .flatten(),
            None => None,
        };
        let backdrop = cover_cache::get(cover_cache::BACKDROP_PX, small).await.ok();
        let _ = slint::invoke_from_event_loop(move || {
            // sieć podmienia kartę z ostatniego razu, a jej okładka mogła jeszcze nie dojść
            if STATE.with(|s| s.borrow().hero.as_ref().is_none_or(|h| h["id"] != id)) {
                return;
            }
            with_window(|w| {
                let home = w.global::<Home>();
                home.set_has_hero_cover(cover.is_some());
                if let Some(c) = cover {
                    home.set_hero_cover(Image::from_rgb8(c));
                }
                if let Some(b) = backdrop.and_then(|b| image::load_from_memory(&b).ok()) {
                    STATE.with(|s| s.borrow_mut().hero_src = Some(b.into_rgb8()));
                }
                hero_backdrop(w);
            });
            if lost {
                covers::later(move || {
                    if STATE.with(|s| s.borrow().hero.as_ref().is_some_and(|h| h["id"] == id)) {
                        with_window(show_hero);
                    }
                });
            }
        });
    });
}

/// Długi tytuł mierzy się przy każdej zmianie szerokości strony ok. 50 razy, a to 2 ms pierwszej klatki po kliknięciu.
/// Szerokość całego tytułu pilnuje zapasu, bo zmienia się razem z krojem, rozmiarem i skalą.
fn remembered(title: &str, measure: impl Fn(&str) -> f32) -> impl Fn(&str) -> f32 {
    thread_local!(static SEEN: RefCell<(String, f32, HashMap<String, f32>)> = RefCell::default());
    let whole = measure(title);
    SEEN.with_borrow_mut(|s| {
        if s.0 != title || s.1 != whole {
            *s = (title.to_string(), whole, HashMap::new());
        }
    });
    move |t| SEEN.with_borrow_mut(|s| *s.2.entry(t.to_string()).or_insert_with(|| measure(t)))
}

/// Pomiar tytułu krojem nagłówków stylu; po nim `set_probe_head(false)`, bo resztę napisów mierzy krój okna.
pub fn head_probe(w: &AppWindow, size: f32, weight: i32, spacing: f32) {
    let g = w.global::<crate::ui::Theme>();
    w.set_probe_head(true);
    w.set_probe_size(size * g.get_head_k());
    w.set_probe_weight(if g.get_head_on() { g.get_fw_head() } else { weight });
    w.set_probe_spacing(spacing * g.get_head_s());
}

/// Tytuł karty łamany jak h1 z max-width 16ch, a dłuższy na szerokość do okładki, bo karta ma miejsce na dwa wiersze.
pub fn title_lines(w: &AppWindow, title: &str, bw: f32, size: f32) -> ModelRc<slint::SharedString> {
    let vw = w.window().size().to_logical(w.window().scale_factor()).width;
    let pad = (vw * 0.04).clamp(28.0, 48.0);
    head_probe(w, size, 900, 0.0);
    w.set_probe_text("0".into());
    let ch = w.get_probe_w();
    head_probe(w, size, 900, -1.5);
    let measure = remembered(title, |t: &str| {
        w.set_probe_text(t.into());
        w.get_probe_w()
    });
    let measure = &measure;
    // okładka 240 px z odstępem stoi po prawej od 1100 px okna
    let room = bw - 2.0 * pad - if vw > 1100.0 { 272.0 + w.global::<crate::ui::Theme>().get_disc_room() } else { 0.0 };
    let mut lines = wrap(title, (16.0 * ch).min(room), measure);
    if lines.len() > 2 {
        lines = even(wrap(title, room, measure), measure);
    }
    w.set_probe_head(false);
    let lines: Vec<_> = crate::playerview::clamp_lines(lines, 2).into_iter().map(Into::into).collect();
    ModelRc::new(VecModel::from(lines))
}

fn hero_lines(w: &AppWindow) {
    let (bw, _, size) = STATE.with(|s| s.borrow().hero_box);
    let Some(hero) = STATE.with(|s| s.borrow().hero.clone()) else {
        return;
    };
    let title = hero["title"].as_str().unwrap_or("").to_string();
    if size <= 0.0 {
        return;
    }
    w.global::<Home>().set_hero_lines(title_lines(w, &title, bw, size));
}

// rozmyta okładka (skala 1,15, krycie 0,55) i przyciemnienie policzone raz w rozmiarze karty
fn hero_backdrop(w: &AppWindow) {
    let bg = w.global::<Theme>().get_night().bg;
    let px = STATE.with(|s| {
        let s = s.borrow();
        hero_pixels(s.hero_src.as_ref(), s.hero_box, bg)
    });
    let home = w.global::<Home>();
    home.set_has_hero_bg(px.is_some());
    if let Some(px) = px {
        home.set_hero_bg(Image::from_rgb8(px));
    }
}

/// Tło karty w ćwiartce rozdzielczości, jak w kolekcji: to okładka 40 px na całej karcie, a Slint skaluje dwuliniowo.
/// W pełnej rozdzielczości liczyło się 6 ms w wątku okna przy każdej zmianie szerokości.
pub fn hero_pixels(
    src: Option<&image::RgbImage>,
    (bw, bh, _): (f32, f32, f32),
    bg: slint::Color,
) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    let src = src.filter(|_| bw > 1.0 && bh > 1.0)?;
    let bg = [bg.red(), bg.green(), bg.blue()].map(f32::from);
    Some(backdrop_pixels(src, (bw / 4.0).ceil() as u32, (bh / 4.0).ceil() as u32, bg))
}

/// Piksele tła karty: okładka powiększona 1,15 raza, krycie 0,55 i przyciemnienie pod kątem 105°.
fn backdrop_pixels(
    src: &image::RgbImage,
    w: u32,
    h: u32,
    bg: [f32; 3],
) -> SharedPixelBuffer<Rgb8Pixel> {
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(w, h);
    let (sw, sh) = (src.width() as f32, src.height() as f32);
    let side = (w as f32 / sw).max(h as f32 / sh) * 1.15;
    let (dx, dy) = (105f32.to_radians().sin(), -(105f32.to_radians().cos()));
    let len = (w as f32 * dx).abs() + (h as f32 * dy).abs();
    // kolumna źródła i ułamek są te same w każdym wierszu, a wiersze miesza się raz: 45 ms → 3 ms w wątku okna
    let raw = src.as_raw();
    let stride = src.width() as usize * 3;
    let cols: Vec<(usize, usize, f32, f32)> = (0..w)
        .map(|x| {
            let fx = x as f32 + 0.5 - w as f32 / 2.0;
            let u = (fx / side + sw / 2.0 - 0.5).clamp(0.0, sw - 1.0);
            let x0 = u as usize;
            (x0 * 3, ((x0 + 1) * 3).min(stride - 3), u - x0 as f32, fx * dx / len + 0.5)
        })
        .collect();
    let mut line = vec![0f32; stride];
    let scrim = |t: f32| -> f32 {
        if t <= 0.55 {
            0.92 + (0.55 - 0.92) * (t / 0.55)
        } else {
            0.55 + (0.25 - 0.55) * ((t - 0.55) / 0.45)
        }
    };
    let scrim_rgb = [8.0, 10.0, 16.0];
    for (y, row) in buf.make_mut_slice().chunks_exact_mut(w.max(1) as usize).enumerate() {
        let fy = y as f32 + 0.5 - h as f32 / 2.0;
        let v = (fy / side + sh / 2.0 - 0.5).clamp(0.0, sh - 1.0);
        let (y0, y1) = (v as usize, (v as usize + 1).min(src.height() as usize - 1));
        let part = v - y0 as f32;
        let (up, down) = (&raw[y0 * stride..][..stride], &raw[y1 * stride..][..stride]);
        for (l, (&a, &b)) in line.iter_mut().zip(up.iter().zip(down)) {
            *l = f32::from(a) + (f32::from(b) - f32::from(a)) * part;
        }
        let ty = fy * dy / len;
        for (out, &(x0, x1, part, tx)) in row.iter_mut().zip(&cols) {
            let a = scrim((tx + ty).clamp(0.0, 1.0));
            let c = [0, 1, 2].map(|k| {
                let s = line[x0 + k] + (line[x1 + k] - line[x0 + k]) * part;
                let under = bg[k] * 0.45 + s * 0.55;
                (under * (1.0 - a) + scrim_rgb[k] * a + 0.5) as u8
            });
            *out = Rgb8Pixel { r: c[0], g: c[1], b: c[2] };
        }
    }
    buf
}

/// Chipy Głównej (tytuł, params) dla paska chipów strony nastroju; puste, dopóki Główna nie przyszła.
pub fn chips() -> Vec<(String, String)> {
    STATE.with(|s| s.borrow().chips.clone())
}

/// Po zmianie skali ekranu okładki i tło karty trzeba policzyć od nowa w nowych pikselach.
pub fn rescale(w: &AppWindow) {
    let n = STATE.with(|s| s.borrow().shelves.len());
    for i in 0..n {
        refresh_page(w, i);
    }
    hero_backdrop(w);
    crate::recent::covers_for(w);
}

/// Okno długo w zasobniku: okładki wrócą z dysku, gdy strona policzy swój układ od nowa.
pub fn rest(w: &AppWindow) {
    let home = w.global::<Home>();
    STATE.with(|st| {
        let mut st = st.borrow_mut();
        for s in &mut st.shelves {
            s.cols = 0;
            s.page.set_vec(Vec::new());
        }
        st.covers.clear();
        st.hero_src = None;
        st.rested = true;
    });
    home.set_hero_cover(Image::default());
    home.set_has_hero_cover(false);
    home.set_hero_bg(Image::default());
    home.set_has_hero_bg(false);
}

thread_local!(static WAIT: slint::Timer = slint::Timer::default());

/// Główna zniknęła z okna: jej okładki to do 4 MB, a krótka wizyta gdzie indziej ma wracać do gotowych.
pub fn left(w: &AppWindow) {
    const AWAY: std::time::Duration = std::time::Duration::from_secs(300);
    let weak = w.as_weak();
    WAIT.with(|t| {
        if t.running() || STATE.with(|st| st.borrow().rested) {
            return;
        }
        t.start(slint::TimerMode::SingleShot, AWAY, move || {
            if let Some(w) = weak.upgrade().filter(|w| w.global::<crate::ui::Nav>().get_tab() != "home") {
                rest(&w);
            }
        });
    });
}

/// Powrót składa w pierwszej klatce półki z zasięgu okna i nad nim, a dalsze dochodzą po jednej na klatkę.
fn shorten(w: &AppWindow) {
    let (n, all) = STATE.with(|st| {
        let s = &st.borrow().shelves;
        (s.iter().rposition(|s| s.reach).map_or(0, |i| i + 1), s.len())
    });
    MODEL.with(|m| (n..m.row_count()).rev().for_each(|i| drop(m.remove(i))));
    w.global::<Home>().set_missing((all - n) as i32);
    FILL.with(|t| {
        t.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(4), || {
            with_window(|w| {
                if !grow(w) {
                    FILL.with(slint::Timer::stop);
                }
            })
        })
    });
}

/// Następna brakująca półka; false, gdy są już wszystkie.
fn grow(w: &AppWindow) -> bool {
    MODEL.with(|m| {
        let (row, left) = STATE.with(|st| {
            let s = &st.borrow().shelves;
            (s.get(m.row_count()).map(row_of), s.len().saturating_sub(m.row_count() + 1))
        });
        w.global::<Home>().set_missing(left as i32);
        row.map(|r| m.push(r)).is_some()
    })
}

/// Zmiana kolejności półek liczy miejsca w pełnym modelu.
fn whole(w: &AppWindow) {
    while grow(w) {}
}

/// Wejście na Główną: miksy, baner podsumowania i „Dla ciebie” zależą od historii, więc liczą się od nowa.
pub fn entered(w: &AppWindow) {
    WAIT.with(slint::Timer::stop);
    if STATE.with(|st| std::mem::take(&mut st.borrow_mut().rested)) {
        show_hero(w);
    }
    if w.global::<crate::ui::Nav>().get_tab() != "home" {
        shorten(w);
    }
    crate::recs::check_taste(w);
    crate::recap::banner(w);
    crate::recent::fill(w);
    let task = zp::rt::spawn_blocking(crate::recs::own_mix_shelf);
    let weak = w.as_weak();
    let _ = slint::spawn_local(async move {
        if let (Ok(mixes), Some(w)) = (task.await, weak.upgrade()) {
            put_mixes(&w, mixes);
        }
    });
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let home = w.global::<Home>();
    home.on_layout(|i, cols, thumb| on_layout(i as usize, cols.max(1) as usize, thumb));
    home.on_reach(|i, on| on_reach(i as usize, on));
    home.on_page(|i, d| on_page(i as usize, d));
    home.on_hide(|i| on_hide(i as usize));
    home.on_pin(|i| on_pin(i as usize));
    home.on_slid(|x, y, wide, gone| with_window(|w| crate::veil::below(w, [x, y, wide], gone)));
    home.on_open(|i, j, play| on_open(i as usize, j as usize, play));
    home.on_play_hero(play_hero);
    home.on_load_more(load_more);
    home.on_retry(|| {
        with_window(|w| w.global::<Home>().set_state(0));
        load();
    });
    home.on_downloads(|| with_window(|w| w.global::<crate::ui::Nav>().invoke_go("downloads".into())));
    home.on_hero_size(|bw, bh, size| {
        let old = STATE.with(|s| std::mem::replace(&mut s.borrow_mut().hero_box, (bw, bh, size)));
        with_window(|w| {
            if (old.0 - bw).abs() > 0.5 || (old.2 - size).abs() > 0.01 {
                hero_lines(w);
            }
        });
        if (old.0 - bw).abs() > 0.5 || (old.1 - bh).abs() > 0.5 {
            crate::stretch::settle(("home hero", 0), || with_window(hero_backdrop));
        }
    });
    home.on_chip(|i| {
        let chip = STATE.with(|s| s.borrow().chips.get(i as usize).cloned());
        if let Some((title, params)) = chip {
            crate::explore::open_chip(&title, &params);
        }
    });
    let weak = w.as_weak();
    home.on_moods(move || {
        if let Some(w) = weak.upgrade() {
            w.global::<crate::ui::Nav>()
                .invoke_go("moods-genres".into());
        }
    });
    home.on_more_of(|i| {
        let shelf = STATE.with(|s| {
            let s = s.borrow();
            s.shelves
                .get(i as usize)
                .map(|s| (s.more.clone(), s.title.clone()))
        });
        if let Some((more, title)) = shelf {
            crate::explore::open_more(&more, &title);
        }
    });
    load();
    // na starcie policzyła to już szyna, a drugi raz przy długiej historii zajmował bazę na pół sekundy
    if crate::shell::at() != "home" {
        entered(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_picks_split_off_and_shelves_deduped() {
        let sections = vec![
            json!({ "title": "Listen again", "items": [{ "id": "a", "type": "track" }, { "id": "a", "type": "track" }] }),
            json!({ "title": "Quick picks", "items": [{ "id": "b", "type": "track" }, { "id": "p", "type": "playlist" }] }),
            json!({ "title": "listen again ", "items": [] }),
        ];
        let (rest, quick) = split_quick_picks(dedupe(sections));
        assert_eq!(rest.len(), 1);
        assert_eq!(items(&rest[0]).len(), 1);
        assert_eq!(quick, vec![json!({ "id": "b", "type": "track" })]);
    }

    #[test]
    fn wraps_on_spaces_and_lets_long_words_overflow() {
        let measure = |t: &str| t.chars().count() as f32;
        assert_eq!(
            wrap("All I Want for Christmas Is You", 16.0, measure),
            ["All I Want for", "Christmas Is You"]
        );
        assert_eq!(
            wrap("Supercalifragilistic x", 5.0, measure),
            ["Supercalifragilistic", "x"]
        );
    }

    #[test]
    fn two_lines_of_a_title_are_evened_out() {
        let measure = |t: &str| t.chars().count() as f32;
        let even = |t: &str, max: f32| super::even(wrap(t, max, measure), measure);
        assert_eq!(even("All I Want for Christmas Is You", 28.0), ["All I Want for", "Christmas Is You"]);
        assert_eq!(even("Clair de Lune", 28.0), ["Clair de Lune"]);
        // trzy wiersze i tak zostaną skrócone do dwóch pełnych
        assert_eq!(even("one two three four", 5.0), wrap("one two three four", 5.0, measure));
    }

    #[test]
    fn a_title_is_measured_once_until_its_font_changes() {
        let calls = std::cell::Cell::new(0);
        let run = |wide: f32| {
            calls.set(0);
            let m = super::remembered("one two", |t| {
                calls.set(calls.get() + 1);
                t.len() as f32 * wide
            });
            (m("one") + m("one"), calls.get())
        };
        assert_eq!(run(1.0), (6.0, 2));
        assert_eq!(run(1.0), (6.0, 1), "z poprzedniego razu zostaje tylko pomiar całości");
        assert_eq!(run(2.0), (12.0, 2), "inny krój mierzy się od nowa");
    }

    #[test]
    fn backdrop_keeps_cover_centre_under_scrim() {
        let src = image::RgbImage::from_fn(40, 40, |x, _| {
            if x < 20 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 0, 255])
            }
        });
        let px = backdrop_pixels(&src, 400, 100, [10.0, 11.0, 16.0]);
        let s = px.as_slice();
        // lewa połowa czerwona, prawa niebieska; scrim słabnie w prawo, więc prawy brzeg jest jaśniejszy
        let left = s[50 * 400 + 20];
        let right = s[50 * 400 + 380];
        assert!(left.r > left.b && right.b > right.r);
        assert!(right.b as u32 > left.r as u32);
    }

    #[test]
    fn pinned_shelves_go_first_and_the_rest_keep_their_order() {
        let pins = ["charts", "mixy"].map(String::from);
        let mut keys = ["quick-picks", "mixy", "nowe", "charts"].map(String::from);
        pinned_first(&mut keys, &pins, String::clone);
        assert_eq!(keys, ["charts", "mixy", "quick-picks", "nowe"]);
        assert_eq!(mixes_at(&keys, &pins), 4, "za szybkim wyborem i pierwszą półką z sieci");
        assert_eq!(mixes_at(&keys[2..], &[]), 2);
        assert_eq!(mixes_at(&keys, &["charts".into(), MIXES_SHELF.into(), "mixy".into()]), 1);
        let shelf = |t: &str| json!({ "title": t });
        let lost = missing_pins(&[shelf("Charts"), shelf("Mixy")], &[shelf("Mixy"), shelf("Nowe")], &pins);
        assert_eq!(lost, [shelf("Charts")]);
    }

    #[test]
    fn hidden_shelf_found_by_key_or_by_most_tracks() {
        let hidden = json!({
            "FEmusic_x::p": { "title": "Mixes" },
            "old title": { "title": "Old", "ids": ["a", "b", "c"] }
        });
        let keyed = json!({ "title": "Mixy", "more": { "browseId": "FEmusic_x", "params": "p" }, "items": [] });
        let renamed = json!({ "title": "Nowy tytuł", "items": [{ "id": "a" }, { "id": "b" }] });
        let other = json!({ "title": "Inna", "items": [{ "id": "a" }] });
        assert!(is_hidden(&hidden, &keyed));
        assert!(is_hidden(&hidden, &renamed));
        assert!(!is_hidden(&hidden, &other));
    }
}
