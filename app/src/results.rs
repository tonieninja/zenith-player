// Wyniki wyszukiwania: filtry, najlepszy wynik i lista.
use crate::covers::{self, Size};
use crate::ui::{AppWindow, Nav, ResultItem, Results, SearchFix};
use serde_json::Value;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use zenith_player_lib as zp;

// chip katalogu Spotify zamiast params z YouTube Music
const SPOTIFY: &str = "spotify";
const CONCERTS: &str = "concerts";

// bez filtra lista pokazuje najwyżej tyle pozycji ze wszystkich sekcji
const ALL_MAX: usize = 48;

#[derive(Default)]
struct St {
    query: String,
    exact: bool,
    // 0 szkielet, 1 wyniki, 2 brak wyników, 3 błąd; jak Results.state
    state: i32,
    seq: u64,
    sections: Vec<Value>,
    // tytuł i params chipa filtra
    chips: Vec<(String, String)>,
    filter: Option<usize>,
    // rodzaj wyników Spotify: 0 wszystkie, dalej jak spotify_catalog::KINDS
    kind: usize,
    items: Vec<Value>,
    next: Option<String>,
    // 0 koniec, 1 jest dalej, 2 wczytuje, 3 błąd; jak PageScroll.more
    more: i32,
    shown: Vec<Value>,
    // strony filtrów (chip, rodzaj) z ich tokenem: powrót do chipa nie pyta drugi raz
    kept: HashMap<(usize, usize), (Vec<Value>, Option<String>)>,
    // zaznaczone wiersze z `shown` i ten, od którego Shift ciągnie zakres
    picked: BTreeSet<usize>,
    anchor: usize,
    hero: Option<Value>,
    thumbs: HashMap<String, Image>,
    hero_box: (f32, f32),
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    static ROWS: Rc<VecModel<ResultItem>> = Rc::new(VecModel::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

/// Własne odtworzenia doszły z bazy.
pub fn own_ready() {
    ROWS.with(|m| crate::own::fill(m));
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

/// Odcinek ma audycję (`show`), reszta etykietę swojego typu.
fn type_label(t: &Value) -> String {
    let key = match (t.get("show").is_some(), t["type"].as_str().unwrap_or("")) {
        (true, _) => "typeEpisode",
        (_, "album") => "typeAlbum",
        (_, "playlist") => "typePlaylist",
        (_, "artist") => "typeArtist",
        (_, "profile") => "typeProfile",
        (_, "podcast") => "typePodcast",
        _ => "typeTrack",
    };
    zp::i18n::upper(&tr(key))
}

/// Podpis wiersza: wykonawca, „ • odtworzenia” (utwór ze Spotify ma w tym miejscu czas) i dopisek odcinka.
fn subtitle(t: &Value) -> String {
    let mut out = s(t, "artist");
    let plays = s(t, "playCount");
    if !plays.is_empty() {
        out.push_str(" • ");
        out.push_str(&plays);
    }
    if let Some(d) = t["durationSec"].as_f64().filter(|_| crate::spotify::is_track(t)) {
        out.push_str(" • ");
        out.push_str(&crate::player::clock(d));
    }
    out.push_str(&crate::episode::note(t, false));
    out
}

/// Wiersze do pokazania: bez filtra spłaszczone sekcje bez najlepszego wyniku, z filtrem jego strony.
fn shown_of(st: &St) -> Vec<Value> {
    let keep = zp::filters::Keep::now();
    if st.filter.is_some() {
        return st.items.iter().filter(|t| keep.shows(t, None)).cloned().collect();
    }
    let hero = st.hero.as_ref().map(|h| s(h, "id"));
    st.sections
        .iter()
        .flat_map(|sec| sec["items"].as_array().into_iter().flatten())
        .filter(|i| keep.shows(i, None))
        .filter(|i| hero.as_deref() != Some(i["id"].as_str().unwrap_or("")))
        .take(ALL_MAX)
        .cloned()
        .collect()
}

/// Plakietka wiersza: rodzaj, gdy lista go miesza, a przy pozycji ze Spotify zawsze źródło.
fn badge(t: &Value, mixed: bool) -> String {
    let spotify = zp::spotify_catalog::is_id(t["id"].as_str().unwrap_or(""));
    match (spotify, mixed && t["type"] != "track") {
        (true, true) => format!("SPOTIFY • {}", type_label(t)),
        (true, false) => "SPOTIFY".into(),
        _ if mixed => type_label(t),
        _ => String::new(),
    }
}

fn item_of(t: &Value, badge: String, thumbs: &HashMap<String, Image>) -> ResultItem {
    let url = covers::url(t, Size::Small);
    let cover = thumbs.get(&url);
    ResultItem {
        id: s(t, "id").into(),
        title: s(t, "title").into(),
        sub: subtitle(t).into(),
        kind: t["type"].as_str().unwrap_or("track").into(),
        badge: badge.into(),
        explicit: t["explicit"].as_bool().unwrap_or(false),
        has_cover: cover.is_some(),
        cover: cover.cloned().unwrap_or_default(),
        ..crate::own::result(t)
    }
}

fn scale() -> f32 {
    let mut f = 1.0;
    with_window(|w| f = w.window().scale_factor());
    f
}

/// Ukryty albo zablokowany znika z wyników bez ponownego szukania.
pub fn refilter() {
    with_window(|w| {
        let hero = best(&ST.with(|st| st.borrow().sections.clone()));
        let new = ST.with(|st| {
            let mut st = st.borrow_mut();
            let new = st.hero.as_ref().map(|h| &h["id"]) != hero.as_ref().map(|h| &h["id"]);
            st.hero.clone_from(&hero);
            new
        });
        render(w);
        if let Some(h) = hero.filter(|_| new) {
            hero_cover(&h);
            hero_lines(w);
        }
    });
}

/// Najlepszy wynik idzie przez te same filtry co wiersze pod nim.
fn best(sections: &[Value]) -> Option<Value> {
    let kept = zp::filters::Keep::now().sections(sections.to_vec());
    kept.first()?["items"].as_array()?.first().cloned()
}

/// Przelicza listę i najlepszy wynik po zmianie stanu, dociąga brakujące okładki.
fn render(w: &AppWindow) {
    let r = w.global::<Results>();
    let px = (50.0 * scale()).round().max(1.0) as u32;
    let (rows, hero, want) = ST.with(|st| {
        let mut st = st.borrow_mut();
        let marked: HashSet<String> = st.picked.iter().filter_map(|&i| st.shown.get(i)).map(|t| s(t, "id")).collect();
        st.shown = shown_of(&st);
        st.picked = (0..st.shown.len()).filter(|&i| marked.contains(&s(&st.shown[i], "id"))).collect();
        // w liście jednego filtra wszystkie wiersze mają ten sam typ, więc plakietka nic by nie mówiła
        let first = st.items.first().map(|i| i["type"].clone());
        let mixed =
            st.filter.is_none() || st.items.iter().any(|i| Some(&i["type"]) != first.as_ref());
        let rows: Vec<ResultItem> = st
            .shown
            .iter()
            .enumerate()
            .map(|(i, t)| ResultItem { picked: st.picked.contains(&i), ..item_of(t, badge(t, mixed), &st.thumbs) })
            .collect();
        let want: Vec<String> = st
            .shown
            .iter()
            .map(|t| covers::url(t, Size::Small))
            .filter(|u| !st.thumbs.contains_key(u))
            .collect();
        let hero = st.hero.clone().filter(|_| st.filter.is_none());
        (rows, hero, want)
    });
    ROWS.with(|m| m.set_vec(rows));
    count_picked(w);
    r.set_has_hero(hero.is_some());
    if let Some(h) = &hero {
        let old = r.get_hero();
        let mut item = item_of(h, String::new(), &HashMap::new());
        item.sub = s(h, "artist").into();
        if old.id == item.id {
            (item.cover, item.has_cover) = (old.cover, old.has_cover);
        }
        r.set_hero(item);
    }
    let mut asked = HashSet::new();
    for url in want {
        if asked.insert(url.clone()) {
            fetch(url, px);
        }
    }
}

fn count_picked(w: &AppWindow) {
    let n = ST.with(|st| st.borrow().picked.len());
    let r = w.global::<Results>();
    r.set_picked(n as i32);
    r.set_picked_label(tr("pmSelected").replace("{n}", &n.to_string()).into());
}

/// Numery zaznaczonych wierszy i ich utwory, dla menu całego zaznaczenia.
pub fn picked_rows() -> (Vec<usize>, Vec<Value>) {
    ST.with(|st| {
        let st = st.borrow();
        st.picked.iter().filter_map(|&i| Some((i, st.shown.get(i)?.clone()))).unzip()
    })
}

fn set_picked(w: &AppWindow, next: BTreeSet<usize>) {
    let old = ST.with(|st| std::mem::replace(&mut st.borrow_mut().picked, next.clone()));
    ROWS.with(|m| {
        for &i in old.symmetric_difference(&next) {
            if let Some(mut r) = m.row_data(i) {
                r.picked = next.contains(&i);
                m.set_row_data(i, r);
            }
        }
    });
    count_picked(w);
}

fn select(w: &AppWindow, i: usize, ctrl: bool, shift: bool) {
    let next = ST.with(|st| {
        let mut st = st.borrow_mut();
        let can = |j: usize| st.shown.get(j).is_some_and(crate::library::is_track_row);
        let (next, anchor) = crate::library::pick_rows(&st.picked, st.anchor, i, (ctrl, shift), can);
        st.anchor = anchor;
        next
    });
    set_picked(w, next);
}

fn pick_all(w: &AppWindow) {
    let all = ST.with(|st| {
        let st = st.borrow();
        (0..st.shown.len()).filter(|&i| crate::library::is_track_row(&st.shown[i])).collect()
    });
    set_picked(w, all);
}

fn unpick(w: &AppWindow) {
    set_picked(w, BTreeSet::new());
}

fn fetch(url: String, px: u32) {
    covers::thumb(url.clone(), px, move |img, lost| {
        let urls: Vec<String> = ST.with(|st| {
            let mut st = st.borrow_mut();
            st.thumbs.insert(url.clone(), img.clone());
            st.shown.iter().map(|t| covers::url(t, Size::Small)).collect()
        });
        ROWS.with(|m| {
            for (i, _) in urls.iter().enumerate().filter(|(_, u)| **u == url) {
                if let Some(mut r) = m.row_data(i) {
                    (r.cover, r.has_cover) = (img.clone(), true);
                    m.set_row_data(i, r);
                }
            }
        });
        if lost {
            covers::later(move || {
                if ST.with(|st| st.borrow().thumbs.contains_key(&url)) {
                    fetch(url, px);
                }
            });
        }
    });
}

fn hero_cover(t: &Value) {
    let t = t.clone();
    let px = (200.0 * scale()).round().max(1.0) as u32;
    covers::thumb(covers::url(&t, Size::Big), px, move |img, lost| {
        let here = |t: &Value| ST.with(|st| st.borrow().hero.as_ref().is_some_and(|h| h["id"] == t["id"]));
        if !here(&t) {
            return;
        }
        with_window(|w| {
            let r = w.global::<Results>();
            let mut h = r.get_hero();
            (h.cover, h.has_cover) = (img, true);
            r.set_hero(h);
        });
        if lost {
            covers::later(move || {
                if here(&t) {
                    hero_cover(&t);
                }
            });
        }
    });
}

// tytuł najlepszego wyniku w dwóch wierszach (-webkit-line-clamp: 2); Text Slinta nie ma line-height 1,05
fn hero_lines(w: &AppWindow) {
    let (bw, size) = ST.with(|st| st.borrow().hero_box);
    let title = ST.with(|st| st.borrow().hero.as_ref().map(|h| s(h, "title")));
    let (Some(title), true) = (title, bw > 0.0 && size > 0.0) else {
        return;
    };
    crate::home::head_probe(w, size, 900, -2.0);
    let lines = crate::home::wrap(&title, bw, |t| {
        w.set_probe_text(t.into());
        w.get_probe_w()
    });
    w.set_probe_head(false);
    let lines: Vec<SharedString> = crate::playerview::clamp_lines(lines, 2)
        .into_iter()
        .map(Into::into)
        .collect();
    w.global::<Results>()
        .set_hero_lines(ModelRc::new(VecModel::from(lines)));
}

fn set_state(w: &AppWindow, state: i32) {
    ST.with(|st| st.borrow_mut().state = state);
    w.global::<Results>().set_state(state);
}

fn set_more(w: &AppWindow, more: i32) {
    ST.with(|st| st.borrow_mut().more = more);
    let r = w.global::<Results>();
    r.set_more(more);
    // „Wszystko” ma swoje wiersze w sekcjach, a `items` to tylko strona filtra
    r.set_filtered_empty(ST.with(|st| st.borrow().filter.is_some() && st.borrow().items.is_empty()));
}

/// Otwiera wyniki zapytania; to samo zapytanie z gotowymi wynikami zostaje bez ponownego pytania.
pub fn open(w: &AppWindow, query: &str) {
    crate::suggest::set_text(w, query);
    let same = ST.with(|st| {
        let st = st.borrow();
        st.query == query && matches!(st.state, 1 | 2)
    });
    if same {
        return;
    }
    search(w, query.to_string(), false);
}

fn search(w: &AppWindow, query: String, exact: bool) {
    crate::own::reset();
    let seq = ST.with(|st| {
        let mut st = st.borrow_mut();
        let thumbs = std::mem::take(&mut st.thumbs);
        *st = St {
            query: query.clone(),
            exact,
            seq: st.seq + 1,
            // okładki tych samych pozycji wracają przy ponownym wyszukiwaniu, reszta odpada z nowym stanem
            thumbs: if thumbs.len() > 400 {
                HashMap::new()
            } else {
                thumbs
            },
            ..St::default()
        };
        st.seq
    });
    let r = w.global::<Results>();
    set_state(w, 0);
    set_more(w, 0);
    r.set_chips(ModelRc::default());
    r.set_fix(Default::default());
    r.set_chip(0);
    set_kinds(w, None);
    r.set_has_hero(false);
    r.set_hero(ResultItem::default());
    r.set_hero_lines(ModelRc::default());
    r.set_top_rev(r.get_top_rev() + 1);
    ROWS.with(|m| m.set_vec(Vec::new()));
    count_picked(w);
    zp::rt::spawn(async move {
        let page = zp::innertube::search_page_native(query, exact).await;
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) != seq {
                return;
            }
            with_window(|w| shown_page(w, page));
        });
    });
}

/// Strona filtra: z YouTube Music, z serwera użytkownika albo z koncertów archive.org.
async fn filter_page(query: String, params: String, token: Option<String>) -> Result<Value, String> {
    let items = match params.as_str() {
        zp::media_server::PAGE => zp::media_server::search(&query).await?,
        CONCERTS => zp::media_server::concerts(&query).await?,
        _ => return zp::innertube::search_filter_native(query, params, token).await,
    };
    Ok(serde_json::json!({ "items": items }))
}

/// YouTube podaje filtry za każdym razem w innej kolejności, a rodzaj zdradza tylko początek params.
fn rank(params: &str) -> usize {
    // utwory, wykonawcy, albumy, filmy, playlisty polecane i społeczności, podcasty, odcinki, profile
    const KINDS: [&str; 9] = [
        "EgWKAQII", "EgWKAQIg", "EgWKAQIY", "EgWKAQIQ", "EgeKAQQoADg", "EgeKAQQoAEA", "EgWKAQJQ", "EgWKAQJI", "EgWKAQJY",
    ];
    KINDS.iter().position(|k| params.starts_with(k)).unwrap_or(KINDS.len())
}

fn shown_page(w: &AppWindow, page: Result<Value, String>) {
    let page = match page {
        Ok(p) => p,
        Err(e) => {
            zp::diag::warn(format!("[app] search: {e}"));
            // odmowa z powodu zbyt wielu zapytań, a nie brak sieci
            set_state(w, if ["403", "429"].iter().any(|c| e.contains(c)) { 4 } else { 3 });
            return;
        }
    };
    let sections: Vec<Value> = page["sections"].as_array().cloned().unwrap_or_default();
    // zaraz po „Wszystko”: koniec pasa przy 1280 px wypada poza okno
    let own = zp::media_server::connected().then(|| (tr("ownServer"), zp::media_server::PAGE.to_string()));
    let theirs = page["chips"].as_array().into_iter().flatten().map(|c| (s(c, "title"), s(c, "params")));
    let spotify = ("Spotify".to_string(), SPOTIFY.to_string());
    let concerts = (tr("searchConcerts"), CONCERTS.to_string());
    let mut theirs: Vec<(String, String)> = theirs.collect();
    theirs.sort_by_key(|c| rank(&c.1));
    if zp::filters::hide_podcasts() {
        theirs.retain(|c| !["EgWKAQJQ", "EgWKAQJI"].iter().any(|k| c.1.starts_with(k)));
    }
    // bez konta Spotify jego filtr to tylko prośba o połączenie, więc czeka na końcu
    let at = if crate::spotify::ready(w) { 0 } else { theirs.len() };
    theirs.insert(at, spotify);
    let chips: Vec<(String, String)> = own.into_iter().chain(theirs).chain([concerts]).collect();
    let hero = best(&sections);
    let label = match sections.first().map(|sec| s(sec, "title")) {
        Some(t) if t == tr("searchGuess") => tr("searchGuess"),
        _ => tr("bestResult"),
    };
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.sections = sections;
        st.chips = chips.clone();
        st.hero = hero.clone();
    });
    let r = w.global::<Results>();
    let fix = &page["fix"];
    r.set_fix(SearchFix {
        label: s(fix, "label").into(),
        query: s(fix, "query").into(),
        instead: s(fix, "instead").into(),
        original: s(fix, "original").into(),
    });
    let titles: Vec<SharedString> = std::iter::once(tr("searchAll"))
        .chain(chips.into_iter().map(|c| c.0))
        .map(Into::into)
        .collect();
    r.set_chips(ModelRc::new(VecModel::from(titles)));
    r.set_hero_label(zp::i18n::upper(&label).into());
    if let Some(h) = &hero {
        hero_cover(h);
    }
    // dwa pierwsze utwory ruszają po kliknięciu bez pytania YouTube o adres
    let first = ST.with(|st| {
        let st = st.borrow();
        let items = st.sections.iter().flat_map(|x| x["items"].as_array().into_iter().flatten());
        items.filter(|t| t["type"] == "track").take(2).filter_map(|t| t["id"].as_str().map(str::to_string)).collect()
    });
    zp::native_audio::headless::warm(first);
    let empty = ST.with(|st| {
        st.borrow()
            .sections
            .iter()
            .all(|s| s["items"].as_array().is_none_or(Vec::is_empty))
    });
    set_state(w, if empty { 2 } else { 1 });
    render(w);
    hero_lines(w);
}

fn on_spotify(st: &St) -> bool {
    st.filter.and_then(|f| st.chips.get(f)).is_some_and(|c| c.1 == SPOTIFY)
}

/// Rząd rodzajów pod chipami; None chowa go razem z prośbą o połączenie.
fn set_kinds(w: &AppWindow, kind: Option<usize>) {
    let r = w.global::<Results>();
    let keys = ["searchAll", "libSongs", "libAlbums", "libArtists", "libPlaylists"];
    let names: Vec<SharedString> = keys.iter().filter(|_| kind.is_some()).map(|k| tr(k).into()).collect();
    if r.get_kinds().row_count() != names.len() {
        r.set_kinds(ModelRc::new(VecModel::from(names)));
    }
    r.set_kind(kind.unwrap_or(0) as i32);
    r.set_connect(false);
}

/// Konto Spotify właśnie się połączyło albo rozłączyło: otwarty filtr pyta od nowa.
pub fn spotify_changed(_: &AppWindow) {
    let kind = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.kept.clear();
        let on = on_spotify(&st);
        if on {
            st.items.clear();
        }
        on.then_some(st.kind)
    });
    if let Some(kind) = kind {
        pick_kind(kind);
    }
}

fn pick_kind(kind: usize) {
    pick_chip(ST.with(|st| st.borrow().filter.map_or(0, |f| f + 1)), kind);
}

/// Odkłada stronę otwartego filtra i podaje tę z pamięci dla nowego; false, gdy trzeba o nią zapytać.
fn turn(st: &mut St, filter: Option<usize>, kind: usize) -> bool {
    let left = (std::mem::take(&mut st.items), st.next.take());
    if let Some(old) = st.filter.filter(|_| !left.0.is_empty()) {
        st.kept.insert((old, st.kind), left);
    }
    (st.filter, st.kind) = (filter, kind);
    let back = filter.and_then(|f| st.kept.remove(&(f, kind)));
    let ready = filter.is_none() || back.is_some();
    (st.items, st.next) = back.unwrap_or_default();
    ready
}

fn pick_chip(i: usize, kind: usize) {
    with_window(|w| {
        let r = w.global::<Results>();
        r.set_chip(i as i32);
        r.set_top_rev(r.get_top_rev() + 1);
        let (kind, ready, next) = ST.with(|st| {
            let mut st = st.borrow_mut();
            st.seq += 1;
            st.picked.clear();
            let ready = turn(&mut st, i.checked_sub(1), kind);
            (on_spotify(&st).then_some(st.kind), ready, st.next.is_some())
        });
        set_kinds(w, kind);
        set_more(w, next as i32);
        render(w);
        if !ready {
            load(w, None);
        }
    });
}

/// Jedna strona filtra; z tokenem dokleja bez powtórzeń.
fn load(w: &AppWindow, token: Option<String>) {
    let Some((query, params, kind, seq)) = ST.with(|st| {
        let mut st = st.borrow_mut();
        let (_, params) = st.chips.get(st.filter?)?.clone();
        st.seq += 1;
        Some((st.query.clone(), params, st.kind, st.seq))
    }) else {
        return;
    };
    let spotify = params == SPOTIFY;
    if spotify && !crate::spotify::ready(w) {
        w.global::<Results>().set_connect(true);
        return set_more(w, 0);
    }
    set_more(w, 2);
    zp::rt::spawn(async move {
        let page = if spotify {
            let kind = kind.checked_sub(1).map(|k| zp::spotify_catalog::KINDS[k]);
            let offset = token.as_deref().and_then(|t| t.parse().ok()).unwrap_or(0);
            zp::spotify_catalog::search(query, kind, offset).await
        } else {
            filter_page(query, params, token.clone()).await
        };
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) != seq {
                return;
            }
            with_window(|w| match page {
                Ok(p) => {
                    let next = ST.with(|st| {
                        let mut st = st.borrow_mut();
                        let seen: HashSet<String> = st.items.iter().map(|i| s(i, "id")).collect();
                        let fresh = p["items"].as_array().into_iter().flatten();
                        let fresh: Vec<Value> = match token {
                            None => fresh.cloned().collect(),
                            Some(_) => fresh
                                .filter(|i| !seen.contains(&s(i, "id")))
                                .cloned()
                                .collect(),
                        };
                        if token.is_none() {
                            st.items = fresh;
                        } else {
                            st.items.extend(fresh);
                        }
                        // ten sam token drugi raz zapętliłby doczytywanie na końcu listy
                        st.next = p["next"]
                            .as_str()
                            .map(str::to_string)
                            .filter(|n| Some(n) != token.as_ref());
                        st.next.is_some()
                    });
                    render(w);
                    set_more(w, if next { 1 } else { 0 });
                }
                Err(e) => {
                    if spotify && e == "connect" {
                        w.global::<Results>().set_connect(true);
                        return set_more(w, 0);
                    }
                    if let Some(why) = crate::spotify::error(&e).filter(|_| spotify) {
                        crate::toast::push(&why, crate::toast::Tone::Error);
                    }
                    zp::diag::warn(format!("[app] search filter: {e}"));
                    set_more(w, 3);
                }
            });
        });
    });
}

fn load_more() {
    with_window(|w| {
        let (more, next, has) = ST.with(|st| {
            let st = st.borrow();
            (st.more, st.next.clone(), !st.items.is_empty())
        });
        match more {
            1 if next.is_some() => load(w, next),
            3 => load(w, if has { next } else { None }),
            _ => {}
        }
    });
}

/// Lista sekcji, do której należy pozycja, albo strona filtra.
/// Wiersz wyników dla menu pod prawym przyciskiem.
pub fn track_at(i: usize) -> Option<Value> {
    ST.with(|st| st.borrow().shown.get(i).cloned())
}

pub fn top() -> Option<Value> {
    ST.with(|st| st.borrow().hero.clone())
}

fn open_row(i: usize, play: bool) {
    let picked = ST.with(|st| {
        let st = st.borrow();
        let t = st.shown.get(i)?.clone();
        if let Some(f) = st.filter {
            return Some((t, st.items.clone(), st.chips.get(f)?.0.clone()));
        }
        let owner = st.sections.iter().find(|sec| {
            sec["items"]
                .as_array()
                .is_some_and(|it| it.iter().any(|x| x["id"] == t["id"]))
        })?;
        let items = owner["items"].as_array().cloned().unwrap_or_default();
        Some((t, items, s(owner, "title")))
    });
    if let Some((t, list, title)) = picked {
        crate::play::row(&t, &list, &title, play);
    }
}

/// Najlepszy wynik: okładka i tytuł otwierają, przycisk gra; wykonawcę gra losowo albo jego radiem.
fn hero(mode: Option<&'static str>) {
    let picked = ST.with(|st| {
        let st = st.borrow();
        let sec = st.sections.first()?;
        Some((
            st.hero.clone()?,
            sec["items"].as_array().cloned().unwrap_or_default(),
            s(sec, "title"),
        ))
    });
    let Some((t, list, title)) = picked else {
        return;
    };
    match mode {
        Some(m) if t["type"] == "artist" => crate::play::artist(t, m),
        Some(_) => crate::play::item(&t, &list, &title, true),
        None => crate::play::item(&t, &list, &title, false),
    }
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let r = w.global::<Results>();
    r.set_rows(ModelRc::from(ROWS.with(Rc::clone)));
    r.on_pick(|i| pick_chip(i.max(0) as usize, ST.with(|st| st.borrow().kind)));
    r.on_pick_kind(|k| pick_kind((k.max(0) as usize).min(zp::spotify_catalog::KINDS.len())));
    r.on_connect_account(crate::transfer::open_connect);
    r.on_open(|i, play| open_row(i.max(0) as usize, play));
    r.on_select(|i, ctrl, shift| with_window(|w| select(w, i.max(0) as usize, ctrl, shift)));
    r.on_unpick(|| with_window(unpick));
    r.on_pick_all(|| with_window(pick_all));
    r.on_enqueue_picked(|| {
        let tracks = picked_rows().1;
        let title = match tracks.as_slice() {
            [one] => s(one, "title"),
            _ => crate::library::tracks_label(tracks.len()),
        };
        crate::library::enqueue(tracks, title, false);
        with_window(unpick);
    });
    r.on_add_picked(|x, y, mw, mh| {
        with_window(|w| crate::library::add_menu(w, [x, y, mw, mh], picked_rows().1, unpick));
    });
    r.on_hero_open(|| hero(None));
    r.on_hero_play(|mode| {
        hero(Some(match mode.as_str() {
            "shuffle" => "shuffle",
            "radio" => "radio",
            _ => "all",
        }))
    });
    r.on_load_more(load_more);
    let weak = w.as_weak();
    r.on_fixed(move |q, exact| {
        if let Some(w) = weak.upgrade() {
            crate::suggest::set_text(&w, &q);
            search(&w, q.into(), exact);
        }
    });
    r.on_retry(|| {
        with_window(|w| {
            let (q, exact) = ST.with(|st| (st.borrow().query.clone(), st.borrow().exact));
            search(w, q, exact);
        })
    });
    let weak = w.as_weak();
    r.on_downloads(move || {
        if let Some(w) = weak.upgrade() {
            w.global::<Nav>().invoke_go("downloads".into());
        }
    });
    r.on_layout(|bw, size| {
        let old = ST.with(|s| std::mem::replace(&mut s.borrow_mut().hero_box, (bw, size)));
        if (old.0 - bw).abs() > 0.5 || (old.1 - size).abs() > 0.01 {
            with_window(hero_lines);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn all_view_skips_the_hero_and_caps_the_list() {
        let items: Vec<Value> = (0..60)
            .map(|i| json!({ "id": format!("v{i}"), "type": "track" }))
            .collect();
        let st = St {
            sections: vec![
                json!({ "title": "Top", "items": items[..1] }),
                json!({ "title": "Songs", "items": items[1..] }),
            ],
            hero: Some(items[0].clone()),
            ..St::default()
        };
        let shown = shown_of(&st);
        assert_eq!(shown.len(), ALL_MAX);
        assert_eq!(shown[0]["id"], "v1");
    }

    #[test]
    fn a_chip_comes_back_with_its_page() {
        let page = |id: &str| vec![json!({ "id": id })];
        let mut st = St::default();
        assert!(!turn(&mut st, Some(0), 0));
        (st.items, st.next) = (page("a"), Some("t".into()));
        assert!(!turn(&mut st, Some(1), 0));
        // pusta strona (błąd albo jeszcze szkielet) nie jest odkładana
        assert!(turn(&mut st, None, 0) && st.items.is_empty());
        assert!(!turn(&mut st, Some(1), 0));
        assert!(turn(&mut st, Some(0), 0));
        assert_eq!((&st.items, st.next.as_deref()), (&page("a"), Some("t")));
        // inny rodzaj tego samego filtra to inna strona
        assert!(!turn(&mut st, Some(0), 2));
        assert!(turn(&mut st, Some(0), 0));
    }

    #[test]
    fn filters_keep_one_order() {
        let mut got = ["EgWKAQJQAWo", "x", "EgWKAQIYAWo", "EgWKAQIIAWo", "EgWKAQIgAWo"];
        got.sort_by_key(|p| rank(p));
        assert_eq!(got, ["EgWKAQIIAWo", "EgWKAQIgAWo", "EgWKAQIYAWo", "EgWKAQJQAWo", "x"]);
    }

    #[test]
    fn subtitle_adds_plays_and_only_an_episode_note() {
        let song = json!({ "artist": "A", "playCount": "1M plays", "note": "x" });
        assert_eq!(subtitle(&song), "A • 1M plays");
        let spotify = json!({ "id": "spotify:track:1", "artist": "A", "durationSec": 200.0 });
        assert_eq!(subtitle(&spotify), "A • 3:20");
        let ep = json!({ "artist": "Show", "note": "Dec 1 • 40 min", "show": "MPSP" });
        assert_eq!(subtitle(&ep), "Show • Dec 1 • 40 min");
    }
}
