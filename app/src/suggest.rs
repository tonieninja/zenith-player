// Podpowiedzi pod polem wyszukiwania, historia i wklejone linki.
// Ctrl+K przełącza tę samą listę w paletę: strony, akcje, playlisty, ustawienia i muzyka.
use crate::covers::{self, Size};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Find, Nav, SuggestRow, SuggestRun};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zenith_player_lib::{self as zp, cover_cache, innertube, prefs};

pub const MAX_LEN: usize = 200;
const HISTORY_KEY: &str = "zenith_search_history";
const HISTORY_MAX: usize = 10;
// tyle co najmniej dzieli dwa pytania do YouTube o podpowiedzi
const DELAY: Duration = Duration::from_millis(120);
// po takiej przerwie w pisaniu zwykle pada Enter; kto pisze wolniej, ma ją dłuższą
const PAUSE: Duration = Duration::from_millis(250);

/// Wklejony adres rozpoznany w polu; Spotify i kanały po @nazwie rozwiązuje dopiero silnik.
#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    Track(String),
    Playlist(String, Option<String>),
    Album(String),
    Artist(String),
    Handle(String),
    Spotify(String),
    /// Inny serwis: jego nazwa, czy to pojedynczy utwór i adres.
    Other(&'static str, bool, String),
    /// Nagranie koncertu z archive.org.
    Concert(String),
}

#[derive(Clone)]
enum Row {
    Recent(String),
    Text(String, Vec<(String, bool)>),
    Item(Value, bool),
    Link(Link),
    Cmd(Box<Cmd>),
}

#[derive(Clone)]
enum Run {
    Go(String),
    Action(&'static str),
    Move,
    Radio,
    Pin(Value),
    Search(String),
}

#[derive(Clone)]
struct Cmd {
    group: String,
    icon: &'static [u8],
    text: String,
    sub: String,
    combo: String,
    run: Run,
}

#[derive(Default)]
struct St {
    text: String,
    open: bool,
    rows: Vec<Row>,
    // odpowiedzi do zapytania: (zapytanie, dane)
    own: Option<(String, Vec<Value>)>,
    hints: Option<(String, Value)>,
    gen: u64,
    // numer pytania, z którego są `hints`, i chwila, od której wolno zadać następne
    answered: u64,
    free: Option<Instant>,
    typed: Option<Instant>,
    thumbs: HashMap<String, Image>,
    palette: bool,
    // tekst pola sprzed Ctrl+K; paleta nie rusza pola szukania
    before: String,
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    static ROWS: Rc<VecModel<SuggestRow>> = Rc::new(VecModel::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn video_like(s: &str) -> bool {
    s.len() == 11
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn word(s: &str, min: usize) -> bool {
    s.len() >= min
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn channel(s: &str) -> bool {
    s.len() == 24 && s.starts_with("UC") && word(s, 24)
}

/// Link do utworu, listy, albumu, kanału lub Spotify; zwykły tekst daje None.
pub fn parse_link(text: &str) -> Option<Link> {
    let raw = text.trim();
    if raw.is_empty() || raw.chars().any(char::is_whitespace) {
        return None;
    }
    if let Some(rest) = raw.strip_prefix("spotify:") {
        let (kind, id) = rest.split_once(':')?;
        let ok = matches!(kind, "track" | "artist" | "album" | "playlist")
            && id.len() == 22
            && id.chars().all(|c| c.is_ascii_alphanumeric());
        return ok.then(|| Link::Spotify(raw.to_string()));
    }
    let lower = raw.to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        &raw[8..]
    } else if lower.starts_with("http://") {
        &raw[7..]
    } else if lower.contains("://") {
        return None;
    } else {
        raw
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..end].to_ascii_lowercase();
    let host = host.split(':').next().unwrap_or("");
    let host = host
        .strip_prefix("www.")
        .or_else(|| host.strip_prefix("m."))
        .unwrap_or(host);
    let tail = &rest[end..];
    let tail = tail.split('#').next().unwrap_or("");
    let (path, query) = tail.split_once('?').unwrap_or((tail, ""));
    let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let param = |k: &str| {
        query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .find(|(a, _)| *a == k)
            .map_or("", |(_, v)| v)
    };
    let first = segs.first().copied().unwrap_or("");
    let second = segs.get(1).copied().unwrap_or("");
    if host == "archive.org" && zp::media_server::is_concert_link(raw) {
        return Some(Link::Concert(raw.into()));
    }
    if host == "youtu.be" {
        return video_like(first).then(|| Link::Track(first.into()));
    }
    if host == "open.spotify.com" || host == "spotify.link" {
        let url = if lower.starts_with("http") {
            raw.to_string()
        } else {
            format!("https://{raw}")
        };
        return Some(Link::Spotify(url));
    }
    if host != "youtube.com" && host != "music.youtube.com" {
        return zp::other_link(raw).map(|(service, song)| Link::Other(service, song, raw.into()));
    }
    match first {
        "watch" => video_like(param("v")).then(|| Link::Track(param("v").into())),
        "shorts" | "embed" | "live" => video_like(second).then(|| Link::Track(second.into())),
        "playlist" => {
            let list = param("list");
            if !word(list, 12) {
                return None;
            }
            if list.starts_with("OLAK5uy_") {
                return Some(Link::Album(list.into()));
            }
            let join = param("jct");
            Some(Link::Playlist(
                list.into(),
                word(join, 1).then(|| join.to_string()),
            ))
        }
        "channel" => channel(second).then(|| Link::Artist(second.into())),
        "browse" if channel(second) => Some(Link::Artist(second.into())),
        "browse" if second.starts_with("MPREb_") && word(second, 7) => {
            Some(Link::Album(second.into()))
        }
        "browse" if second.starts_with("VL") && word(&second[2..], 12) => {
            Some(Link::Playlist(second[2..].into(), None))
        }
        "browse" => None,
        f if f.len() > 1 && f.starts_with('@') => Some(Link::Handle(format!("/{f}"))),
        "c" | "user" if !second.is_empty() => Some(Link::Handle(format!("/{first}/{second}"))),
        _ => None,
    }
}

fn link_plays(l: &Link) -> bool {
    match l {
        Link::Track(_) | Link::Other(_, true, _) => true,
        Link::Spotify(u) => u.contains("/track/") || u.contains(":track:"),
        _ => false,
    }
}

fn link_label(l: &Link) -> String {
    let service = match l {
        Link::Spotify(_) => "Spotify",
        Link::Other(service, ..) => service,
        Link::Concert(_) => "archive.org",
        _ => "YouTube Music",
    };
    let key = match l {
        _ if link_plays(l) => "linkPlay",
        Link::Playlist(_, Some(_)) => "linkJoin",
        _ => "linkOpen",
    };
    tr(key).replace("{service}", service)
}

fn load_history() -> Vec<String> {
    let list: Vec<String> = prefs::value(HISTORY_KEY)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    list.into_iter()
        .filter(|q| !q.is_empty())
        .take(HISTORY_MAX)
        .collect()
}

fn save_history(list: &[String]) {
    let json = serde_json::to_string(list).unwrap_or_default();
    prefs::put_later(HISTORY_KEY, json);
}

/// Na początek, ta sama fraza inną wielkością liter nie robi drugiego wpisu.
fn add_history(list: &[String], query: &str) -> Vec<String> {
    let lower = query.to_lowercase();
    std::iter::once(query.to_string())
        .chain(list.iter().filter(|x| x.to_lowercase() != lower).cloned())
        .take(HISTORY_MAX)
        .collect()
}

const LIBRARY_ICON: &[u8] = include_bytes!("../ui/icons/library.svg");
const SETTINGS_ICON: &[u8] = include_bytes!("../ui/icons/settings.svg");

/// Grupy palety: bez zapytania strony i akcje, z zapytaniem po kilka trafień i muzyka na końcu,
/// bo podpowiedzi przychodzą z sieci i nie mogą przesuwać tego, co już wybrane.
fn palette_rows(st: &St) -> Vec<Row> {
    let q = st.text.trim();
    let fits = |texts: &[&str]| q.is_empty() || crate::settings::fits(q, &texts.iter().map(|t| t.to_string()).collect::<Vec<_>>());
    let cmd = |group: &str, icon: &'static [u8], text: String, sub: String, combo: String, run: Run| Cmd {
        group: group.to_string(),
        icon,
        text,
        sub,
        combo,
        run,
    };
    let (pages_g, actions_g) = (tr("palettePages"), tr("paletteActions"));
    let page = |icon: &'static [u8], text: String, sub: String, run: Run| cmd(&pages_g, icon, text, sub, String::new(), run);
    // te same ikony co w panelu bocznym
    let go = |icon: &'static [u8], key: &str, to: &str| page(icon, tr(key), String::new(), Run::Go(to.into()));
    let signed_in = zp::innertube::signed_in_native();
    let mut pages = vec![
        go(include_bytes!("../ui/icons/house.svg"), "home", "home"),
        go(include_bytes!("../ui/icons/compass.svg"), "explore", "explore"),
    ];
    let (mut taste, mut cats) = (false, Vec::new());
    with_window(|w| {
        taste = w.global::<Nav>().get_has_taste();
        cats = crate::library::CATS.iter().filter(|c| crate::library::has_cat(w, c.0, c.2, signed_in)).collect();
    });
    if signed_in || taste {
        pages.push(go(include_bytes!("../ui/icons/sparkles.svg"), "forYou", "for-you"));
    }
    pages.push(page(include_bytes!("../ui/icons/radio.svg"), tr("radioMany"), String::new(), Run::Radio));
    pages.push(page(include_bytes!("../ui/icons/import.svg"), tr("moveTitle"), String::new(), Run::Move));
    if taste {
        pages.push(go(include_bytes!("../ui/icons/chart-column.svg"), "recapTitle", "recap"));
    }
    pages.extend(
        cats.into_iter()
            .map(|(id, key, _)| page(LIBRARY_ICON, tr(key), tr("library"), Run::Go(format!("library:{id}")))),
    );
    let mut cats = vec![("plugins", tr("plugins"))];
    if !q.is_empty() {
        cats.extend(crate::settings::sections());
    }
    pages.extend(
        cats.into_iter()
            .map(|(id, name)| page(SETTINGS_ICON, name, tr("settings"), Run::Go(format!("settings:{id}")))),
    );
    pages.retain(|p| fits(&[&p.text, &p.sub]));
    let actions: Vec<Cmd> = crate::keys::palette_actions()
        .into_iter()
        .filter(|(_, text, en, _)| fits(&[text, en]))
        .map(|(id, text, _, combo)| {
            cmd(&actions_g, include_bytes!("../ui/icons/zap.svg"), text, String::new(), combo, Run::Action(id))
        })
        .collect();
    let rows = |list: Vec<Cmd>, n: usize| list.into_iter().take(n).map(|c| Row::Cmd(Box::new(c)));
    if q.is_empty() {
        return rows(pages, usize::MAX).chain(rows(actions, usize::MAX)).collect();
    }
    let lists_g = tr("playlistsTitle");
    let lists: Vec<Cmd> = crate::sidebar::all_lists()
        .into_iter()
        .filter(|p| fits(&[p["title"].as_str().unwrap_or("")]))
        .map(|p| {
            let icon: &'static [u8] = if p["id"].as_str().unwrap_or("").starts_with("lib:") {
                include_bytes!("../ui/icons/archive.svg")
            } else {
                include_bytes!("../ui/icons/list-music.svg")
            };
            let title = p["title"].as_str().unwrap_or("").to_string();
            cmd(&lists_g, icon, title, String::new(), String::new(), Run::Pin(p))
        })
        .collect();
    let settings_g = tr("settings");
    let settings: Vec<Cmd> = crate::settings::palette_hits(q)
        .into_iter()
        .map(|(id, name, cat, section)| {
            let icon = include_bytes!("../ui/icons/sliders-horizontal.svg");
            let run = Run::Go(format!("settings:{cat}:{id}"));
            cmd(&settings_g, icon, name, section, String::new(), run)
        })
        .collect();
    let search = cmd(
        "YouTube Music",
        include_bytes!("../ui/icons/search.svg"),
        tr("paletteMusic").replace("{q}", &apart(q)),
        String::new(),
        String::new(),
        Run::Search(q.to_string()),
    );
    let media = build_search(st).into_iter().filter(|r| matches!(r, Row::Item(..)));
    // „ustawienia” pasują do dopisku stron, a Enter ma otworzyć akcję o tej nazwie, nie pierwszą z nich
    let named = pages.iter().any(|p| fits(&[&p.text]));
    let (pages, actions) = (rows(pages, 4), rows(actions, 5));
    let (first, second) = if named { (pages, actions) } else { (actions, pages) };
    first
        .chain(second)
        .chain(rows(lists, 5))
        .chain(rows(settings, 5))
        .chain(rows(vec![search], 1))
        .chain(media)
        .collect()
}

fn build(st: &St) -> Vec<Row> {
    if st.palette {
        palette_rows(st)
    } else {
        build_search(st)
    }
}

/// Odpowiedzi do początku wpisywanego tekstu zostają, do innego zapytania już nie.
fn fits(text: &str, asked: &str) -> bool {
    text.trim().to_lowercase().starts_with(&asked.to_lowercase())
}

fn build_search(st: &St) -> Vec<Row> {
    let q = st.text.trim();
    if q.is_empty() {
        return load_history().into_iter().map(Row::Recent).collect();
    }
    if let Some(l) = parse_link(q) {
        return vec![Row::Link(l)];
    }
    let lower = q.to_lowercase();
    let mine: Vec<Value> = st
        .own
        .as_ref()
        .filter(|(a, _)| fits(q, a))
        .map(|(_, items)| items.clone())
        .unwrap_or_default();
    let keep = zp::filters::Keep::now();
    let mut rows: Vec<Row> =
        mine.iter().filter(|i| keep.shows(i, None)).map(|i| Row::Item(i.clone(), true)).collect();
    let Some((asked, data)) = st.hints.as_ref().filter(|(a, _)| fits(q, a)) else {
        return rows;
    };
    for s in data["texts"].as_array().into_iter().flatten() {
        let query = s["query"].as_str().unwrap_or("").to_string();
        // odpowiedź na to, co już wpisano, zostaje cała: poprawiona literówka nie zaczyna się od wpisanego tekstu
        if asked.as_str() != q && !query.to_lowercase().starts_with(&lower) {
            continue;
        }
        let runs = s["runs"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| {
                (
                    r["text"].as_str().unwrap_or("").to_string(),
                    r["bold"].as_bool().unwrap_or(false),
                )
            })
            .collect();
        rows.push(Row::Text(query, runs));
    }
    let ids: HashSet<&str> = mine.iter().filter_map(|i| i["id"].as_str()).collect();
    for i in data["items"].as_array().into_iter().flatten().filter(|i| keep.shows(i, None)) {
        if !ids.contains(i["id"].as_str().unwrap_or("")) {
            rows.push(Row::Item(i.clone(), false));
        }
    }
    rows
}

/// Nazwa za arabskim słowem ma własny kierunek, inaczej „50 Cent” czyta się tam jako „Cent 50”.
fn apart(name: &str) -> String {
    if i_slint_core::mirrored() && !name.is_empty() { format!("\u{2068}{name}\u{2069}") } else { name.to_string() }
}

pub(crate) fn type_label(t: &Value) -> String {
    let key = match (t.get("show").is_some(), t["type"].as_str().unwrap_or("")) {
        (true, _) => "typeEpisode",
        (_, "album") => "typeAlbum",
        (_, "playlist") => "typePlaylist",
        (_, "artist") => "typeArtist",
        (_, "profile") => "typeProfile",
        (_, "podcast") => "typePodcast",
        _ => "typeTrack",
    };
    tr(key)
}

/// Ikona z pliku wkompilowanego w program; paleta przebudowuje ~45 wierszy przy każdym klawiszu, więc raz na plik.
fn icon(svg: &'static [u8]) -> Image {
    thread_local! {
        static ICONS: RefCell<HashMap<usize, Image>> = RefCell::default();
    }
    ICONS.with(|m| {
        m.borrow_mut()
            .entry(svg.as_ptr() as usize)
            .or_insert_with(|| Image::load_from_svg_data(svg).unwrap_or_default())
            .clone()
    })
}

fn row_of(r: &Row, prev: Option<&Row>, thumbs: &HashMap<String, Image>) -> SuggestRow {
    let media = matches!(r, Row::Item(..));
    // w palecie grupy mają nagłówki zamiast kresek
    let sep = prev.is_some_and(|p| !matches!(p, Row::Cmd(_)) && matches!(p, Row::Item(..)) != media);
    match r {
        Row::Cmd(c) => SuggestRow {
            kind: "cmd".into(),
            group: match prev {
                Some(Row::Cmd(p)) if p.group == c.group => "".into(),
                _ => c.group.as_str().into(),
            },
            text: c.text.as_str().into(),
            sub: c.sub.as_str().into(),
            combo: c.combo.as_str().into(),
            icon: icon(c.icon),
            ..Default::default()
        },
        Row::Recent(q) => SuggestRow {
            kind: "recent".into(),
            text: q.into(),
            icon: icon(include_bytes!("../ui/icons/rotate-ccw-clock.svg")),
            sep,
            ..Default::default()
        },
        Row::Text(q, runs) => SuggestRow {
            kind: "text".into(),
            text: q.into(),
            runs: ModelRc::new(VecModel::from(
                laid(runs, q)
                    .into_iter()
                    .map(|(text, bold)| SuggestRun { text: text.into(), bold })
                    .collect::<Vec<_>>(),
            )),
            icon: icon(include_bytes!("../ui/icons/search.svg")),
            sep,
            ..Default::default()
        },
        Row::Link(l) => SuggestRow {
            kind: "link".into(),
            text: link_label(l).into(),
            icon: if link_plays(l) {
                icon(include_bytes!("../ui/icons/play.svg"))
            } else {
                icon(include_bytes!("../ui/icons/external-link.svg"))
            },
            sep,
            ..Default::default()
        },
        Row::Item(t, own) => {
            let label = if *own { tr("searchOwn") } else { type_label(t) };
            let artist = apart(t["artist"].as_str().unwrap_or(""));
            let sub: Vec<&str> = [label.as_str(), artist.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect();
            let cover = thumbs.get(&covers::url(t, Size::Small));
            SuggestRow {
                kind: "item".into(),
                title: t["title"].as_str().unwrap_or("").into(),
                sub: sub.join(" • ").into(),
                round: matches!(t["type"].as_str(), Some("artist" | "profile")),
                has_cover: cover.is_some(),
                cover: cover.cloned().unwrap_or_default(),
                sep,
                ..Default::default()
            }
        }
    }
}

fn render(w: &AppWindow) {
    let px = (40.0 * w.window().scale_factor()).round().max(1.0) as u32;
    let (rows, open, want) = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.rows = build(&st);
        let rows: Vec<SuggestRow> = st
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| row_of(r, i.checked_sub(1).and_then(|p| st.rows.get(p)), &st.thumbs))
            .collect();
        let want: Vec<String> = st
            .rows
            .iter()
            .filter_map(|r| match r {
                Row::Item(t, _) => Some(covers::url(t, Size::Small)),
                _ => None,
            })
            .filter(|u| !st.thumbs.contains_key(u))
            .collect();
        (rows, st.open, want)
    });
    let f = w.global::<Find>();
    let n = rows.len() as i32;
    ROWS.with(|m| m.set_vec(rows));
    f.set_open(open);
    if f.get_active() >= n {
        f.set_active(n - 1);
    }
    for url in want.into_iter().collect::<HashSet<_>>() {
        fetch(url, px);
    }
}

fn fetch(url: String, px: u32) {
    ST.with(|st| st.borrow_mut().thumbs.insert(url.clone(), Image::default()));
    zp::rt::spawn(async move {
        let bytes = match url.is_empty() {
            true => None,
            false => cover_cache::get(covers::cache_px(px), url.clone())
                .await
                .ok(),
        };
        let fitted = move || {
            let fit = bytes.and_then(|b| covers::fit(&b, px, px, 1.0));
            fit.unwrap_or_else(|| covers::stub(px, px))
        };
        let Ok(buf) = zp::rt::heavy(fitted).await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            let img = Image::from_rgb8(buf);
            let urls: Vec<Option<String>> = ST.with(|st| {
                let mut st = st.borrow_mut();
                // podpowiedzi zmieniają się z każdym znakiem; okładki z dawnych zapytań nie muszą zostawać
                if st.thumbs.len() > 120 {
                    st.thumbs.clear();
                }
                st.thumbs.insert(url.clone(), img.clone());
                st.rows
                    .iter()
                    .map(|r| match r {
                        Row::Item(t, _) => Some(covers::url(t, Size::Small)),
                        _ => None,
                    })
                    .collect()
            });
            ROWS.with(|m| {
                for (i, u) in urls.iter().enumerate() {
                    if u.as_deref() == Some(url.as_str()) {
                        if let Some(mut r) = m.row_data(i) {
                            (r.cover, r.has_cover) = (img.clone(), true);
                            m.set_row_data(i, r);
                        }
                    }
                }
            });
        });
    });
}

fn ask(query: String) {
    static LAST: AtomicU64 = AtomicU64::new(0);
    static ONE: Mutex<()> = Mutex::new(());
    let gen = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.gen += 1;
        st.gen
    });
    LAST.store(gen, Ordering::Relaxed);
    if query.is_empty() || parse_link(&query).is_some() {
        return;
    }
    // każdy znak przestawia licznik, a odpowiedź na starsze zapytanie już nic nie zmienia
    let q = query.clone();
    zp::rt::spawn_blocking(move || {
        // przy 10 000 utworów szukanie trwa ponad 100 ms, a po szybko wpisanych literach liczy się ostatnia
        let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
        if LAST.load(Ordering::Relaxed) != gen {
            return;
        }
        let own = zp::db_known(q.clone()).ok().and_then(|v| serde_json::to_value(v).ok());
        let own = own.and_then(|v| v.as_array().cloned()).unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().gen) != gen {
                return;
            }
            ST.with(|st| st.borrow_mut().own = Some((q, own)));
            with_window(render);
        });
    });
    // Enter i powrót do wyników wpisują w pole frazę, na którą odpowiedź już jest
    if ST.with(|st| st.borrow().hints.as_ref().is_some_and(|h| h.0 == query)) {
        return;
    }
    let q = query.clone();
    let before = ST.with(|st| st.borrow_mut().typed.replace(Instant::now()));
    let pause = before.map_or(PAUSE, |t| (t.elapsed() * 3 / 2).clamp(PAUSE, 3 * PAUSE));
    slint::Timer::single_shot(pause, move || {
        let here = ST.with(|st| {
            let st = st.borrow();
            st.gen == gen && st.open && !st.palette
        });
        // jedna litera łacińska to jeszcze nie fraza, jeden znak chiński już tak
        if here && q.len() > 2 {
            zp::rt::spawn(async move { innertube::near_search(&q) });
        }
    });
    // pierwsza litera i litera po przerwie pytają od razu, szybkie pisanie raz na DELAY o to, co już stoi w polu
    let wait = ST.with(|st| st.borrow().free).map_or(Duration::ZERO, |t| t.saturating_duration_since(Instant::now()));
    slint::Timer::single_shot(wait, move || {
        let last = ST.with(|st| {
            let mut st = st.borrow_mut();
            let last = st.gen == gen;
            if last {
                st.free = Some(Instant::now() + DELAY);
            }
            last
        });
        if !last {
            return;
        }
        let q = query.clone();
        zp::rt::spawn(async move {
            let hints = innertube::suggestions_native(q.clone()).await;
            let _ = slint::invoke_from_event_loop(move || {
                let Ok(data) = hints else { return };
                let new = ST.with(|st| {
                    let mut st = st.borrow_mut();
                    // odpowiedź na początek dłuższego już tekstu też się przyda, o ile nie ma nowszej
                    let new = gen > st.answered && fits(&st.text, &q);
                    if new {
                        st.answered = gen;
                        st.hints = Some((q, data));
                    }
                    new
                });
                if new {
                    with_window(render);
                }
            });
        });
    });
}

fn set_open(w: &AppWindow, open: bool) {
    let was = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.open = open;
        let was = st.palette;
        st.palette &= open;
        was
    });
    let f = w.global::<Find>();
    if !open {
        f.set_active(-1);
        f.set_palette_on(false);
        // zamknięta paleta oddaje polu to, co było w nim przed nią
        if was {
            let before = ST.with(|st| {
                let mut st = st.borrow_mut();
                st.text = std::mem::take(&mut st.before);
                st.text.clone()
            });
            f.set_text(before.into());
        }
    }
    render(w);
}

/// Lista spod pola szukania nad teledyskiem i szyną tekstu (jak menu, id 6).
#[cfg(windows)]
fn lift(w: &AppWindow) {
    let k = w.window().scale_factor();
    let px = |v: f32| (v * k).round().max(0.0) as usize;
    let (x, y, wd, h) = (w.get_sug_x(), w.get_sug_y(), w.get_sug_w(), w.get_sug_h());
    let rect = (h > 0.0).then(|| [px(x), px(y), px(x + wd), px(y + h)]);
    crate::nerd::copy::sync(w, 6, rect, 14.0 * w.global::<crate::ui::Theme>().get_round() * k);
}

/// Ctrl+K: ta sama lista w trybie palety; drugi Ctrl+K ją zamyka.
pub fn palette(w: &AppWindow) {
    let f = w.global::<Find>();
    if ST.with(|st| st.borrow().palette) {
        set_open(w, false);
        f.set_blur_rev(f.get_blur_rev() + 1);
        return;
    }
    let typed = f.get_text().to_string();
    f.set_text("".into());
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.before = typed;
        st.text.clear();
        st.palette = true;
    });
    f.set_palette_on(true);
    let k = w.global::<crate::ui::Keys>();
    k.set_find_in("search".into());
    k.set_find_rev(k.get_find_rev() + 1);
    set_open(w, true);
    f.set_active(0);
}

/// Wybór, który gra albo otwiera stronę, oddaje klawiaturę oknu; inaczej spacja pisałaby dalej w polu.
fn leave(w: &AppWindow) {
    w.global::<Find>().set_text("".into());
    ST.with(|st| st.borrow_mut().text.clear());
    set_open(w, false);
    let k = w.global::<crate::ui::Keys>();
    k.set_home_rev(k.get_home_rev() + 1);
}

/// submit: zapisuje frazę w historii i otwiera wyniki; link otwiera swoją stronę albo gra.
pub(crate) fn submit(w: &AppWindow, raw: &str) {
    let query: String = raw
        .trim()
        .chars()
        .take(MAX_LEN)
        .collect::<String>()
        .trim()
        .to_string();
    if query.is_empty() {
        return;
    }
    if let Some(l) = parse_link(&query) {
        leave(w);
        open_link(l);
        return;
    }
    w.global::<Find>().set_text(query.as_str().into());
    ST.with(|st| st.borrow_mut().text = query.clone());
    save_history(&add_history(&load_history(), &query));
    set_open(w, false);
    w.global::<Nav>()
        .invoke_go(format!("search:{query}").into());
}

/// Podświetlony wiersz: utwór albo strona wraca jako id, wyniki frazy zamawia się od razu tutaj.
pub fn near(i: usize) -> Option<String> {
    match ST.with(|st| st.borrow().rows.get(i).cloned())? {
        Row::Recent(q) | Row::Text(q, _) => {
            zp::rt::spawn(async move { innertube::near_search(&q) });
            None
        }
        Row::Item(t, _) => t["id"].as_str().map(str::to_string),
        _ => None,
    }
}

fn choose(w: &AppWindow, i: usize) {
    let Some(row) = ST.with(|st| st.borrow().rows.get(i).cloned()) else {
        return;
    };
    match row {
        Row::Recent(q) | Row::Text(q, _) => submit(w, &q),
        Row::Link(l) => {
            leave(w);
            open_link(l);
        }
        // podpowiedź bez wykonawcy: pełny opis utworu przychodzi dopiero z jego radiem, jak przy linku
        Row::Item(t, false) if t["type"] == "track" && t["artist"] == "" => {
            leave(w);
            open_link(Link::Track(t["id"].as_str().unwrap_or("").to_string()));
        }
        Row::Item(t, _) => {
            leave(w);
            crate::play::item(&t, std::slice::from_ref(&t), "", false);
        }
        Row::Cmd(c) => {
            if let Run::Search(q) = c.run {
                ST.with(|st| st.borrow_mut().palette = false);
                w.global::<Find>().set_palette_on(false);
                return submit(w, &q);
            }
            set_open(w, false);
            let f = w.global::<Find>();
            f.set_blur_rev(f.get_blur_rev() + 1);
            match c.run {
                Run::Go(to) => w.global::<Nav>().invoke_go(to.into()),
                Run::Action(id) => crate::keys::run(w, id),
                Run::Move => crate::transfer::open_move(None),
                Run::Radio => crate::artist_radio::open(w, Vec::new()),
                Run::Pin(item) => crate::library::open_pin(w, &item),
                Run::Search(_) => {}
            }
        }
    }
}

fn remove(w: &AppWindow, i: usize) {
    let Some(Row::Recent(q)) = ST.with(|st| st.borrow().rows.get(i).cloned()) else {
        return;
    };
    let left: Vec<String> = load_history().into_iter().filter(|x| *x != q).collect();
    save_history(&left);
    // zapis idzie w tle, a lista ma zniknąć od razu
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.rows.retain(|r| !matches!(r, Row::Recent(x) if *x == q));
    });
    let rows: Vec<SuggestRow> = left
        .iter()
        .map(|q| row_of(&Row::Recent(q.clone()), None, &HashMap::new()))
        .collect();
    let f = w.global::<Find>();
    f.set_active(f.get_active().min(rows.len() as i32 - 1));
    ROWS.with(|m| m.set_vec(rows));
}

/// Rozpoznany utwór od razu idzie do wyszukiwania, a błąd do toastu.
pub fn recognized(w: &AppWindow, state: &Value) {
    w.global::<Find>().set_hearing(state["on"].as_bool().unwrap_or(false));
    if let Some(key) = state["error"].as_str() {
        toast::push(&tr(key), Tone::Error);
    }
    let Some((name, query)) = heard(&state["found"]) else { return };
    toast::push(&tr("recFound").replace("{name}", &name), Tone::Success);
    submit(w, &query);
}

/// „wykonawca – tytuł” do pokazania i „tytuł wykonawca” do szukania.
fn heard(found: &Value) -> Option<(String, String)> {
    let part = |k: &str| found[k].as_str().unwrap_or("").trim();
    let (title, artist) = (part("title"), part("artist"));
    let join = |a: &str, b: &str, sep: &str| [a, b].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(sep);
    (!title.is_empty()).then(|| (join(artist, title, " – "), join(title, artist, " ")))
}

/// Ctrl+V poza polem: link do muzyki trafia do pola szukania z podświetlonym „Odtwórz / Otwórz”.
pub fn paste() {
    let read = zp::rt::spawn_blocking(|| arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default());
    let _ = slint::spawn_local(async move {
        let text: String = read.await.unwrap_or_default().trim().chars().take(MAX_LEN).collect();
        if parse_link(&text).is_none() {
            return;
        }
        with_window(|w| {
            set_text(w, &text);
            let k = w.global::<crate::ui::Keys>();
            k.set_find_in("search".into());
            k.set_find_rev(k.get_find_rev() + 1);
            set_open(w, true);
            w.global::<Find>().set_active(0);
        });
    });
}

/// Utwór gra jako radio od siebie, lista i album otwierają stronę, kanał stronę wykonawcy.
pub fn open_link(l: Link) {
    let bare = |id: &str, kind: &str| json!({ "id": id, "type": kind, "title": "", "artist": "", "cover": "" });
    match l {
        Link::Track(id) => {
            let seq = crate::play::claim();
            zp::rt::spawn(async move {
                let list = innertube::radio_native(id.clone(), true, None).await;
                let _ = slint::invoke_from_event_loop(move || {
                    if crate::play::current() != seq {
                        return;
                    }
                    let list: Vec<Value> = list
                        .ok()
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default();
                    let seed = list
                        .iter()
                        .find(|t| t["id"] == id.as_str())
                        .or(list.first())
                        .cloned();
                    match seed {
                        Some(seed) => {
                            crate::play::tracks(&seed, &list, None);
                            crate::radio::load(seed["id"].as_str().unwrap_or(""), None);
                        }
                        None => toast::push(&tr("linkFailed"), Tone::Error),
                    }
                });
            });
        }
        Link::Playlist(id, join) => {
            let mut authed = false;
            with_window(|w| authed = w.global::<Nav>().get_authed());
            match join {
                Some(_) if !authed => return toast::push(&tr("linkJoinAccount"), Tone::Info),
                Some(token) => {
                    let task = zp::rt::spawn(crate::playlists::join(id.clone(), token));
                    let _ = slint::spawn_local(async move {
                        match task.await.map_err(|e| e.to_string()).and_then(|r| r) {
                            Ok(_) => {
                                toast::push(&tr("linkJoined"), Tone::Success);
                                crate::sidebar::load_user();
                            }
                            Err(_) => toast::push_for(&tr("linkJoinFailed"), Tone::Error, 6000),
                        }
                    });
                }
                None => {}
            }
            // lista otwiera się tak czy inaczej, także gdy YouTube odmówił dołączenia
            crate::play::item(&bare(&id, "playlist"), &[], "", false);
        }
        Link::Album(id) => crate::play::item(&bare(&id, "album"), &[], "", false),
        Link::Artist(id) => {
            crate::play::open_page(format!("browse:{id}"), Some(bare(&id, "artist")))
        }
        Link::Handle(path) => {
            zp::rt::spawn(async move {
                let id = innertube::resolve_url_native(path).await;
                let _ = slint::invoke_from_event_loop(move || match id {
                    Ok(Some(id)) if id.starts_with("UC") => {
                        crate::play::open_page(format!("browse:{id}"), Some(bare(&id, "artist")))
                    }
                    _ => toast::push(&tr("linkFailed"), Tone::Error),
                });
            });
        }
        Link::Spotify(url) | Link::Other(_, _, url) => from_service(url),
        Link::Concert(url) => {
            zp::rt::spawn(async move {
                let found = zp::media_server::concerts(&url).await;
                let _ = slint::invoke_from_event_loop(move || match found.ok().and_then(|f| f.into_iter().next()) {
                    Some(c) => crate::play::item(&c, &[], "", false),
                    None => toast::push(&tr("linkFailed"), Tone::Error),
                });
            });
        }
    }
}

/// Link z innego serwisu: utwór gra z dopasowania na YouTube, wykonawca i album idą do szukania, a lista do przenosin.
fn from_service(url: String) {
    let link = url.clone();
    let task = zp::rt::spawn(async move {
        let meta = zp::link_meta_native(url).await?;
        let meta = serde_json::to_value(meta).map_err(|e| e.to_string())?;
        if meta["kind"] != "track" {
            return Ok((meta, None));
        }
        let song = serde_json::from_value(meta.clone()).map_err(|e| e.to_string())?;
        let (sure, _) = innertube::find_on_youtube_native(song).await?;
        Ok::<_, String>((meta, sure.and_then(|t| t["id"].as_str().map(str::to_string))))
    });
    let _ = slint::spawn_local(async move {
        let failed = || toast::push(&tr("linkFailed"), Tone::Error);
        let Some((meta, id)) = task.await.ok().and_then(Result::ok) else {
            return failed();
        };
        match (meta["kind"].as_str().unwrap_or(""), id) {
            ("track", Some(id)) => open_link(Link::Track(id)),
            ("track", None) => failed(),
            ("artist" | "album", _) => {
                let (title, artist) = (meta["title"].as_str().unwrap_or(""), meta["artist"].as_str().unwrap_or(""));
                with_window(|w| submit(w, &format!("{title} {artist}")));
            }
            _ => crate::transfer::open_move(Some(link)),
        }
    });
}

/// Tekst pola ustawiony z zewnątrz (powrót do wyników z historii) zamyka listę
pub fn set_text(w: &AppWindow, text: &str) {
    w.global::<Find>().set_text(text.into());
    ST.with(|st| st.borrow_mut().text = text.to_string());
    set_open(w, false);
    ask(text.trim().to_string());
}

/// Wciśnięcie myszy poza polem i listą zamyka podpowiedzi i zabiera fokus.
pub fn press(w: &AppWindow, x: f32, y: f32) {
    let inside = |b: ModelRc<f32>| {
        let v: Vec<f32> = b.iter().collect();
        v.len() == 4 && x >= v[0] && x < v[0] + v[2] && y >= v[1] && y < v[1] + v[3]
    };
    if inside(w.get_sug_box()) {
        return;
    }
    // klik w pole: lista wraca też wtedy, gdy pole już ma fokus
    if inside(w.get_find_box()) {
        if !ST.with(|st| st.borrow().open) {
            set_open(w, true);
        }
        return;
    }
    let f = w.global::<Find>();
    let was_open = ST.with(|st| st.borrow().open);
    if was_open {
        set_open(w, false);
    }
    // bez fokusu w polu nie ma czego zabierać, a klik w kolejce odebrałby jej strzałki
    if was_open || f.get_has_focus() {
        f.set_blur_rev(f.get_blur_rev() + 1);
    }
}

fn key(w: &AppWindow, k: &str) -> bool {
    let f = w.global::<Find>();
    let (open, n, current) = ST.with(|st| {
        let st = st.borrow();
        let a = f.get_active();
        let cur = (a >= 0 && st.open)
            .then(|| st.rows.get(a as usize).cloned())
            .flatten();
        (st.open && !st.rows.is_empty(), st.rows.len() as i32, cur)
    });
    match k {
        "pgup" | "pgdn" if open => {
            let step = if k == "pgdn" { 8 } else { -8 };
            f.set_active((f.get_active() + step).clamp(0, n - 1));
            true
        }
        "up" | "down" => {
            if n == 0 {
                return false;
            }
            let from = if open { f.get_active() } else { -1 };
            let step = if k == "down" { 1 } else { -1 };
            // -1 to samo pole: po ostatniej pozycji strzałka wraca do wpisanego tekstu, jak w YouTube Music;
            // paleta zawija między wierszami, bo Enter na polu szukałby muzyki
            let next = if ST.with(|st| st.borrow().palette) {
                ((if from < 0 && step < 0 { 0 } else { from }) + step + n) % n
            } else if k == "down" {
                (from + 2) % (n + 1) - 1
            } else {
                (from + n + 1) % (n + 1) - 1
            };
            f.set_active(next);
            // przebudowa modelu tworzy wiersze od nowa, a wtedy lista nie przewija się do wybranego
            if !open {
                set_open(w, true);
            }
            true
        }
        "esc" => {
            if ST.with(|st| st.borrow().palette) {
                set_open(w, false);
                f.set_blur_rev(f.get_blur_rev() + 1);
                return true;
            }
            if open {
                set_open(w, false);
                return true;
            }
            if !f.get_text().is_empty() {
                f.set_text("".into());
                ST.with(|st| st.borrow_mut().text.clear());
                render(w);
                return true;
            }
            false
        }
        // Tab przepisuje podświetloną podpowiedź do pola bez szukania, żeby dało się ją dopisać
        "tab" => match current {
            Some(Row::Recent(q) | Row::Text(q, _)) => {
                f.set_text(q.as_str().into());
                f.set_active(-1);
                ST.with(|st| st.borrow_mut().text = q.clone());
                render(w);
                ask(q);
                true
            }
            // w palecie Tab przeniósłby fokus z pola, a litery odpaliłyby skróty pod otwartą listą
            _ => ST.with(|st| st.borrow().palette),
        },
        "del" => match current {
            Some(Row::Recent(_)) => {
                remove(w, f.get_active() as usize);
                true
            }
            _ => false,
        },
        _ => false,
    }
}

pub fn install(w: &AppWindow) {
    #[cfg(windows)]
    {
        let weak = w.as_weak();
        w.on_sug_moved(move || {
            if let Some(w) = weak.upgrade() {
                lift(&w);
            }
        });
    }
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let f = w.global::<Find>();
    f.set_rows(ModelRc::from(ROWS.with(Rc::clone)));
    let weak = w.as_weak();
    f.on_edited(move |text| {
        let Some(w) = weak.upgrade() else { return };
        let mut t = text.to_string();
        if t.chars().count() > MAX_LEN {
            if ST.with(|st| st.borrow().text.chars().count()) < MAX_LEN {
                toast::push(&tr("searchTooLong"), Tone::Info);
            }
            t = t.chars().take(MAX_LEN).collect();
            w.global::<Find>().set_text(t.as_str().into());
        }
        ST.with(|st| st.borrow_mut().text = t.clone());
        // w palecie Enter bierze pierwszy wiersz
        let first = if ST.with(|st| st.borrow().palette) { 0 } else { -1 };
        w.global::<Find>().set_active(first);
        set_open(&w, true);
        ask(t.trim().to_string());
    });
    let weak = w.as_weak();
    f.on_palette(move || {
        if let Some(w) = weak.upgrade() {
            palette(&w);
        }
    });
    let weak = w.as_weak();
    f.on_focused(move |on| {
        if let Some(w) = weak.upgrade() {
            // Tab wyszedł z pola; okno w tle też zabiera fokus, ale odda go razem z listą
            if on || i_slint_core::window::WindowInner::from_pub(w.window()).active() {
                set_open(&w, on);
            }
        }
    });
    let weak = w.as_weak();
    f.on_key(move |k| weak.upgrade().is_some_and(|w| key(&w, &k)));
    let weak = w.as_weak();
    f.on_choose(move |i| {
        if let Some(w) = weak.upgrade() {
            choose(&w, i.max(0) as usize);
        }
    });
    let weak = w.as_weak();
    f.on_remove(move |i| {
        if let Some(w) = weak.upgrade() {
            remove(&w, i.max(0) as usize);
        }
    });
    let weak = w.as_weak();
    f.on_submit(move |text| {
        let Some(w) = weak.upgrade() else { return };
        let f = w.global::<Find>();
        let a = f.get_active();
        let open = ST.with(|st| st.borrow().open);
        if open && a >= 0 {
            choose(&w, a as usize);
        } else {
            submit(&w, &text);
        }
    });
}

/// Kawałki leżą obok siebie w kierunku okna, więc podpowiedź w piśmie drugiego kierunku idzie od końca.
fn laid(runs: &[(String, bool)], query: &str) -> Vec<(String, bool)> {
    // spacja na brzegu kawałka znika przy pomiarze szerokości, twarda zostaje
    let hard = |t: &str| {
        let inner = t.trim_matches(' ');
        let lead = t.len() - t.trim_start_matches(' ').len();
        let end = if inner.is_empty() { 0 } else { t.len() - lead - inner.len() };
        format!("{}{inner}{}", "\u{a0}".repeat(lead), "\u{a0}".repeat(end))
    };
    let mut out: Vec<_> = runs.iter().map(|(t, b)| (hard(t), *b)).collect();
    if crate::karaoke::rtl_first(query) != i_slint_core::mirrored() {
        out.reverse();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_concert_link_is_known_only_on_its_own_site() {
        let concert = "https://archive.org/details/gd77-05-08.sbd";
        assert_eq!(parse_link(concert), Some(Link::Concert(concert.into())));
        assert_eq!(parse_link("https://zlo.example/archive.org/details/x"), None);
    }

    #[test]
    fn heard_song_becomes_a_search() {
        let found = json!({ "title": " Tytuł ", "artist": "Wykonawca" });
        assert_eq!(heard(&found), Some(("Wykonawca – Tytuł".into(), "Tytuł Wykonawca".into())));
        assert_eq!(heard(&json!({ "title": "Tytuł" })), Some(("Tytuł".into(), "Tytuł".into())));
        // samo „on”: słuchanie się zaczęło albo skończyło bez wyniku
        assert_eq!(heard(&Value::Null), None);
    }

    #[test]
    fn links_like_the_web_parser() {
        let t = |s: &str| parse_link(s);
        assert_eq!(
            t("https://youtu.be/dQw4w9WgXcQ"),
            Some(Link::Track("dQw4w9WgXcQ".into()))
        );
        assert_eq!(
            t("music.youtube.com/watch?v=dQw4w9WgXcQ&list=x"),
            Some(Link::Track("dQw4w9WgXcQ".into()))
        );
        assert_eq!(
            t("https://music.youtube.com/playlist?list=OLAK5uy_abcdefghijk"),
            Some(Link::Album("OLAK5uy_abcdefghijk".into()))
        );
        assert_eq!(
            t("https://www.youtube.com/playlist?list=PLabcdefghijkl&jct=Zx1"),
            Some(Link::Playlist("PLabcdefghijkl".into(), Some("Zx1".into())))
        );
        assert_eq!(
            t("youtube.com/@artist"),
            Some(Link::Handle("/@artist".into()))
        );
        assert_eq!(
            t("https://music.youtube.com/browse/VLPLabcdefghijkl"),
            Some(Link::Playlist("PLabcdefghijkl".into(), None))
        );
        assert!(matches!(
            t("https://open.spotify.com/track/x"),
            Some(Link::Spotify(_))
        ));
        let song = "https://www.shazam.com/song/1787023936/dtmf";
        assert_eq!(t(song), Some(Link::Other("Shazam", true, song.into())));
        assert_eq!(t("bach cello suite"), None);
        assert_eq!(t("example.com/watch?v=dQw4w9WgXcQ"), None);
        assert_eq!(t("ftp://youtu.be/dQw4w9WgXcQ"), None);
    }

    #[test]
    fn history_moves_a_repeat_to_the_top() {
        let list = vec!["a".to_string(), "Bach".to_string()];
        assert_eq!(add_history(&list, "bach"), vec!["bach", "a"]);
    }
}
