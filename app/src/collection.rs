// Strona albumu, playlisty i podcastu z akcjami i narzędziami listy.
use crate::covers::{self, Size};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Coll, MenuItem, Nav, Now, Song};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use zenith_player_lib::{self as zp, cover_cache, innertube, prefs};

// okładki zostają jeszcze tyle wierszy poza oknem, żeby krótkie przewinięcie ich nie dekodowało od nowa
const KEEP: usize = 40;
const GUEST_KEY: &str = "zenith_guest_library";

/// Utwór listy jako zwarty JSON: długa playlista w `Value` zajmowała kilka razy więcej pamięci.
struct Row {
    json: Box<str>,
    id: Box<str>,
    explicit: bool,
    title: Box<str>,
    artist: Box<str>,
    album: Box<str>,
    secs: f64,
}

impl Row {
    fn of(t: &Value) -> Self {
        let s = |k: &str| t[k].as_str().unwrap_or("").into();
        Row {
            json: t.to_string().into(),
            id: s("id"),
            explicit: t["explicit"] == true,
            title: s("title"),
            artist: s("artist"),
            album: s("album"),
            secs: t["durationSec"].as_f64().unwrap_or(0.0),
        }
    }

    fn value(&self) -> Value {
        serde_json::from_str(&self.json).unwrap_or_default()
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum By {
    #[default]
    Order,
    Title,
    Artist,
    Album,
    Time,
}

const SORTS: [(By, &str, &str); 5] = [
    (By::Order, "order", "libSortOrder"),
    (By::Title, "title", "libSortTitle"),
    (By::Artist, "artist", "libSortArtist"),
    (By::Album, "album", "typeAlbum"),
    (By::Time, "time", "sortTime"),
];

#[derive(Default)]
struct St {
    id: String,
    seq: u64,
    // jak Coll.state
    state: i32,
    card: Value,
    album: bool,
    rows: Vec<Row>,
    // każdy utwór ma długość, więc nagłówek podaje łączny czas
    timed: bool,
    // pozycje `rows` po sortowaniu i filtrze
    shown: Vec<usize>,
    query: String,
    by: By,
    desc: bool,
    view: (f32, f32),
    window: (usize, usize),
    thumbs: HashMap<String, Image>,
    asked: HashSet<String>,
    // doszły wszystkie strony; `asking` to pytanie o całą listę w toku
    whole: bool,
    asking: bool,
    // lista puszczona, zanim doszła cała: numer wyboru, do którego kolejki dołożyć resztę
    queued: Option<u64>,
    // okładka nagłówka: z karty albo z pierwszego utworu
    cover_from: String,
    hero: (f32, f32),
    back: Option<image::RgbImage>,
    suggest: Option<String>,
    suggested: Vec<Value>,
    suggest_next: Option<String>,
    // miejsce na pokazanej liście → id; po zmianie listy zostają tylko pozycje z tym samym utworem
    picked: BTreeMap<usize, Box<str>>,
    anchor: usize,
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    static ROWS: Rc<VecModel<Song>> = Rc::new(VecModel::default());
    static SUGGESTED: Rc<VecModel<Song>> = Rc::new(VecModel::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static DONE: RefCell<Pending> = RefCell::default();
    static SPARE: crate::rows::Spare = crate::rows::Spare::default();
}

type Pending = (u64, HashMap<u64, Box<dyn FnOnce(bool)>>);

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

fn plain(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

/// Album YouTube Music albo własny album wgranych plików.
fn is_album_id(id: &str) -> bool {
    let p = plain(id);
    [
        "MPREb",
        "OLAK5uy",
        "spotify:album:",
        "FEmusic_library_privately_owned_release",
        "srv:album:",
        "file:album:",
    ]
    .iter()
    .any(|x| p.starts_with(x))
}

/// Rodzaj kolekcji do nagłówka, wielkimi literami.
fn kind_label(card: &Value) -> String {
    let key = match card["type"].as_str().unwrap_or("") {
        "album" => "typeAlbum",
        "playlist" if card["id"].as_str().is_some_and(|i| i.starts_with(zp::LOCAL_FOLDER)) => "folder",
        "playlist" => "typePlaylist",
        "artist" => "typeArtist",
        "profile" => "typeProfile",
        "podcast" => "typePodcast",
        _ => "typeTrack",
    };
    let from = if zp::spotify_catalog::is_id(card["id"].as_str().unwrap_or("")) { " • SPOTIFY" } else { "" };
    zp::i18n::upper(&tr(key)) + from
}

/// COUNT_PART: liczbę utworów podajemy sami, więc ta z podpisu YouTube byłaby w nagłówku drugi raz.
fn is_count(part: &str) -> bool {
    let mut chars = part.chars().peekable();
    if !chars.peek().is_some_and(char::is_ascii_digit) {
        return false;
    }
    let rest: String = chars
        .skip_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',') || c.is_whitespace())
        .collect::<String>()
        .to_lowercase();
    let word = |w: &str| rest == w || rest == format!("{w}s");
    word("song")
        || word("track")
        || word("episode")
        || rest.starts_with("utw")
        || rest.starts_with("odcink")
}

fn owner(card: &Value) -> String {
    s(card, "artist")
        .split(" • ")
        .map(str::trim)
        .filter(|x| !x.is_empty() && !is_count(x))
        .collect::<Vec<_>>()
        .join(" • ")
}

/// Autor ze strony listy, a póki jej nie ma, podpis karty; odnośnik tylko, gdy ma swoją stronę.
fn set_author(c: &Coll, card: &Value) {
    let by = s(card, "by");
    c.set_who_link(!by.is_empty() && !s(card, "artistId").is_empty());
    c.set_who(if by.is_empty() { owner(card) } else { by }.into());
}

/// Zwinięty opis bez pustych linii, bo dwie widoczne byłyby jedną.
fn set_about(c: &Coll, about: &str) {
    let lead: Vec<&str> = about.lines().filter(|l| !l.trim().is_empty()).collect();
    c.set_about_lead(lead.join("\n").into());
    c.set_about(about.trim().into());
}

/// Wiersz utworu: wykonawca z dopiskiem odcinka (bez długości, którą pokazuje kolumna czasu).
pub fn song(t: &Value, n: usize) -> Song {
    let secs = t["durationSec"].as_f64().unwrap_or(0.0);
    let artist = s(t, "artist") + &crate::episode::note(t, true);
    Song {
        id: s(t, "id").into(),
        title: s(t, "title").into(),
        artist: artist.into(),
        album: s(t, "album").into(),
        count: s(t, "playCount").into(),
        time: if secs > 0.0 {
            crate::player::clock(secs).into()
        } else {
            "".into()
        },
        explicit: t["explicit"].as_bool().unwrap_or(false),
        track: t["type"] == "track",
        n: n as i32,
        ..crate::own::song(t)
    }
}

/// Własne odtworzenia doszły z bazy.
pub fn own_ready() {
    ROWS.with(|m| crate::own::fill(m));
}

/// Otwiera wpis „collection:id”; ta sama gotowa lista po „Wstecz” zostaje, jak była.
pub fn open(w: &AppWindow, id: &str) {
    let same = ST.with(|st| {
        let st = st.borrow();
        st.id == id && st.state == 1
    });
    if !same {
        return load(w, id.to_string());
    }
    // lista mogła w tym czasie przestać grać i mieć już miejsce, do którego warto wrócić
    let at = ST.with(|st| place(&st.borrow()));
    w.global::<Coll>().set_resume(crate::resume::label(at));
}

fn guess_card(id: &str) -> Value {
    let kind = if is_album_id(id) {
        "album"
    } else if plain(id).starts_with("MPSP") {
        "podcast"
    } else {
        "playlist"
    };
    json!({ "id": id, "type": kind, "title": "", "artist": "", "cover": "" })
}

fn load(w: &AppWindow, id: String) {
    crate::own::reset();
    let card = crate::play::card(&format!("collection:{id}")).unwrap_or_else(|| guess_card(&id));
    let album = card["type"] == "album" || is_album_id(&id);
    let kept = crate::sorts::get(plain(&id));
    let by = SORTS.iter().find(|s| s.1 == kept.by && !(album && s.0 == By::Album)).map_or(By::Order, |s| s.0);
    let seq = ST.with(|st| {
        let mut st = st.borrow_mut();
        *st = St {
            by,
            desc: kept.desc,
            id: id.clone(),
            seq: st.seq + 1,
            card: card.clone(),
            album,
            hero: st.hero,
            ..St::default()
        };
        st.seq
    });
    let c = w.global::<Coll>();
    c.set_state(0);
    c.set_kind(kind_label(&card).into());
    c.set_title(s(&card, "title").into());
    c.set_meta(SharedString::new());
    c.set_album(album);
    c.set_save_btn(false);
    c.set_saved(false);
    c.set_busy(false);
    c.set_asking(false);
    c.set_total(0);
    c.set_count(0);
    c.set_query("".into());
    c.set_desc(kept.desc);
    c.set_sort_label(sort_label(by, album).into());
    c.set_has_cover(false);
    c.set_cover_loaded(false);
    c.set_cover_preview(false);
    c.set_has_backdrop(false);
    c.set_suggest(0);
    set_about(&c, "");
    set_author(&c, &card);
    crate::after::show(&Value::Null);
    c.set_can_download(false);
    c.set_dl_progress(crate::downloads::progress(&id).into());
    c.set_top_rev(c.get_top_rev() + 1);
    ROWS.with(|m| m.set_vec(Vec::new()));
    SUGGESTED.with(|m| m.set_vec(Vec::new()));
    // okładka z liter nie jest okładką: YouTube Music pokazuje wtedy pierwszy utwór
    let own = ["coverLarge", "cover"].iter().any(|k| {
        let u = s(&card, k);
        !u.is_empty() && !u.starts_with("data:") && !u.contains("ui-avatars")
    });
    if own {
        header_cover(w, &card);
    }
    let mut sent = 0usize;
    let on_page = move |page: Value| {
        let items = page["items"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        if items.len() <= sent {
            return;
        }
        crate::favorites::seen(&items[sent..]);
        let fresh: Vec<Row> = items[sent..].iter().map(Row::of).collect();
        sent = items.len();
        let keys = ["title", "playlistId", "saved", "suggest", "by", "byId", "year", "about", "shelves", "greyed"];
        let info: Value = keys.iter().map(|k| (k.to_string(), page[*k].clone())).collect::<serde_json::Map<_, _>>().into();
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) == seq {
                with_window(|w| arrived(w, fresh, &info, true));
            }
        });
    };
    zp::rt::spawn(async move {
        let res = crate::recs::opened(card, on_page).await;
        // na wątku okna 5000 wierszy to kilkadziesiąt milisekund
        let items = res.as_ref().ok().and_then(|r| r["items"].as_array());
        crate::favorites::seen(items.map_or(&[], Vec::as_slice));
        let all: Vec<Row> = items.into_iter().flatten().map(Row::of).collect();
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) != seq {
                return;
            }
            with_window(|w| finished(w, res, all));
        });
    });
}

/// Z całej listy to, czego jeszcze nie widać; pokazana z kopii znika, gdy od tamtej pory się zmieniła.
/// `cut`: sieć zerwała się w połowie, więc krótsza lista nie zastępuje dłuższej kopii.
fn rest(shown: &mut Vec<Row>, mut all: Vec<Row>, cut: bool) -> Vec<Row> {
    if cut && all.len() < shown.len() {
        return Vec::new();
    }
    let same = all.len() >= shown.len() && all.iter().zip(shown.iter()).all(|(a, b)| a.json == b.json);
    if !same {
        shown.clear();
    }
    all.split_off(shown.len())
}

fn finished(w: &AppWindow, res: Result<Value, String>, all: Vec<Row>) {
    let episodes = ST.with(|st| plain(&st.borrow().id) == "SE");
    let empty = if episodes { 3 } else { 2 };
    let res = match res {
        Ok(r) => r,
        Err(e) => {
            zp::diag::warn(format!("[app] collection: {e}"));
            let why = crate::spotify::error(&e).unwrap_or_else(|| tr("playlistOpenFailed"));
            toast::push(&why, Tone::Error);
            set_state(w, 4);
            return;
        }
    };
    let failed = res["status"] == "failed";
    // bez dostępu do YouTube Music cudza lista przychodzi pusta; opróżnić można tylko własną
    let own = |id: &str| matches!(plain(id), "LM" | "SE") || crate::playlists::own_list(id);
    let blank = all.is_empty() && !ST.with(|st| own(&st.borrow().id));
    let cut = failed || blank || res["cut"] == true;
    if res["copy"] == true || (failed && ST.with(|st| !st.borrow().rows.is_empty())) {
        toast::push(&tr("offlineCopy"), Tone::Info);
    }
    // strona doszła tylko w wyniku końcowym (np. miks z kolejki „next”)
    let tail = ST.with(|st| rest(&mut st.borrow_mut().rows, all, cut));
    arrived(w, tail, &res, false);
    // dopiero cała lista: „Pobierz całość” w trakcie wczytywania wzięłoby tylko pierwsze strony
    let can = ST.with(|st| st.borrow().rows.iter().any(|r| crate::playerview::can_download(&r.id)));
    w.global::<Coll>().set_can_download(can);
    if ST.with(|st| st.borrow().rows.is_empty()) {
        // numery wierszy skasowanej kopii wywracały program przy pierwszym przewinięciu
        reshow(w, false);
        set_state(w, if failed { 4 } else { empty });
        return;
    }
    if !cut {
        ST.with(|st| st.borrow_mut().whole = true);
        suggestions_ready(w);
    }
    if ST.with(|st| st.borrow_mut().queued.take()) == Some(crate::play::current()) {
        crate::play::loaded(tracks(false), &title());
    }
}

/// Wynik szukania na liście gra sam, więc do niego reszta nie dochodzi.
fn started() {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.queued = (!st.whole && st.query.is_empty()).then(crate::play::current);
    });
    with_window(|w| w.global::<Coll>().set_resume(SharedString::new()));
}

/// Wiersz dla „Od utworu N”; w wynikach filtra numer nic by nie mówił.
fn place(st: &St) -> Option<usize> {
    let find = |track: &str| st.shown.iter().position(|&i| *st.rows[i].id == *track);
    st.query.is_empty().then(|| crate::resume::place(plain(&st.id), st.shown.len(), find)).flatten()
}

fn set_state(w: &AppWindow, state: i32) {
    ST.with(|st| st.borrow_mut().state = state);
    w.global::<Coll>().set_state(state);
}

/// Najkrótszy podpis, od którego zaczynają się wszystkie („Ann” przy „Ann & Bob”); składanka go nie ma.
fn album_artist(rows: &[Row]) -> Option<String> {
    let short = rows.iter().map(|r| &*r.artist).min_by_key(|a| a.len()).unwrap_or("");
    let same = |r: &Row| r.artist.strip_prefix(short).is_some_and(|x| x.is_empty() || x.starts_with([',', ' ']));
    (short.is_empty() || rows.iter().all(same)).then(|| short.to_string())
}

/// Kolejna porcja utworów i to, co strona mówi o liście (nazwa, playlistId, zapis, propozycje).
fn arrived(w: &AppWindow, fresh: Vec<Row>, info: &Value, partial: bool) {
    let c = w.global::<Coll>();
    let first = ST.with(|st| {
        let mut st = st.borrow_mut();
        let first = st.rows.is_empty() && !fresh.is_empty();
        st.timed = (st.rows.is_empty() || st.timed) && fresh.iter().all(|r| r.secs > 0.0);
        st.rows.extend(fresh);
        if let Some(t) = info["title"]
            .as_str()
            .filter(|_| s(&st.card, "title").is_empty())
        {
            st.card["title"] = json!(t);
        }
        // zapis w bibliotece i menu karty znają wykonawcę pod `artistId`
        for (k, from) in [("playlistId", "playlistId"), ("saved", "saved"), ("by", "by"), ("artistId", "byId"), ("year", "year")] {
            if !info[from].is_null() {
                st.card[k] = info[from].clone();
            }
        }
        if st.album && s(&st.card, "artist").is_empty() && !s(info, "by").is_empty() {
            st.card["artist"] = info["by"].clone();
        }
        if !partial {
            st.suggest = info["suggest"].as_str().map(str::to_string);
            if st.album && s(&st.card, "artist").is_empty() {
                st.card["artist"] = album_artist(&st.rows).unwrap_or_else(|| tr("variousArtists")).into();
            }
        }
        first
    });
    let (card, n, total, timed) = ST.with(|st| {
        let st = st.borrow();
        let total: f64 = st.rows.iter().map(|r| r.secs).sum();
        (st.card.clone(), st.rows.len(), total, st.timed)
    });
    if n == 0 {
        return;
    }
    let podcast = card["type"] == "podcast" || s(&card, "id").starts_with("MPSP");
    let count = if podcast { crate::ago::episodes_label(n) } else { crate::queue::tracks_label(n) };
    let mut meta = vec![s(&card, "year"), count];
    if timed {
        meta.push(crate::queue::total(total));
    }
    if let Some(gone) = info["greyed"].as_u64().filter(|n| *n > 0) {
        meta.push(tr("listUnavailable").replace("{count}", &gone.to_string()));
    }
    meta.retain(|m| !m.is_empty());
    c.set_title(s(&card, "title").into());
    c.set_meta(meta.join(" • ").into());
    set_author(&c, &card);
    if let Some(about) = info["about"].as_str() {
        set_about(&c, about);
    }
    crate::after::show(&info["shelves"]);
    let playlist = s(&card, "playlistId");
    c.set_save_btn(!playlist.is_empty() && card["saved"].is_boolean());
    c.set_saved(saved(&playlist, card["saved"].as_bool().unwrap_or(false)));
    c.set_total(n as i32);
    let id = ST.with(|st| st.borrow().id.clone());
    c.set_dl_progress(crate::downloads::progress(&id).into());
    if first {
        set_state(w, 1);
        if ST.with(|st| st.borrow().cover_from.is_empty()) {
            let t = ST.with(|st| st.borrow().rows[0].value());
            header_cover(w, &t);
            ST.with(|st| {
                let card = &mut st.borrow_mut().card;
                // z Podsumowania karta przychodzi bez okładki, a z niej powstaje wpis w bibliotece
                if s(card, "cover").is_empty() {
                    card["cover"] = t["cover"].clone();
                }
            });
        }
    }
    reshow(w, false);
}

/// Okładka nagłówka 216 px i rozmyte tło z miniatury tej samej pozycji.
fn header_cover(w: &AppWindow, t: &Value) {
    let scale = w.window().scale_factor();
    let vw = w.window().size().to_logical(scale).width;
    let px = ((vw * 0.17).clamp(140.0, 216.0) * scale).round() as u32;
    let big = covers::url(t, Size::Big);
    let small = covers::url(t, Size::Small);
    let seq = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.cover_from = big.clone();
        st.seq
    });
    let c = w.global::<Coll>();
    c.set_has_cover(true);
    // mała okładka z klikniętej karty daje od razu nagłówek i tło; ostra podmieni ją, gdy dojdzie
    let known = crate::flight::preview().and_then(|i| {
        let back = covers::fit_img(&i, cover_cache::BACKDROP_PX, cover_cache::BACKDROP_PX, 1.0)?;
        Some((covers::square(&i, px)?, back))
    });
    let preview = known.is_some();
    c.set_cover_preview(preview);
    if let Some((cover, back)) = known {
        c.set_cover(cover);
        ST.with(|st| st.borrow_mut().back = Some(back));
        backdrop(w);
    } else {
        zp::rt::spawn(async move {
            let bytes = match small.is_empty() {
                true => None,
                false => cover_cache::get(cover_cache::BACKDROP_PX, small).await.ok(),
            };
            let back = bytes.and_then(|b| image::load_from_memory(&b).ok()).map(|i| i.into_rgb8());
            let _ = slint::invoke_from_event_loop(move || {
                if ST.with(|st| st.borrow().seq) == seq {
                    ST.with(|st| st.borrow_mut().back = back);
                    with_window(backdrop);
                }
            });
        });
    }
    sharp_cover(big, px, seq);
}

/// Ostra okładka nagłówka.
fn sharp_cover(url: String, px: u32, seq: u64) {
    zp::rt::spawn(async move {
        let (bytes, lost) = covers::get(covers::cache_px(px), url.clone()).await;
        let fit = zp::rt::heavy(move || bytes.and_then(|b| covers::fit(&b, px, px, 1.0))).await;
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) != seq {
                return;
            }
            with_window(|w| {
                let c = w.global::<Coll>();
                match fit.ok().flatten() {
                    Some(buf) => c.set_cover(Image::from_rgb8(buf)),
                    // okładka z karty jest lepsza niż zastępcza nuta
                    None if c.get_cover_preview() => {}
                    None => c.set_cover(Image::from_rgb8(covers::stub(px, px))),
                }
                c.set_cover_loaded(true);
            });
            if lost {
                covers::later(move || {
                    if ST.with(|st| st.borrow().seq) == seq {
                        sharp_cover(url, px, seq);
                    }
                });
            }
        });
    });
}

// tło liczone w ćwiartce rozdzielczości: to rozmycie z 40 px, a Slint skaluje dwuliniowo
fn backdrop(w: &AppWindow) {
    let (src, (bw, bh)) = ST.with(|st| {
        let st = st.borrow();
        (st.back.clone(), st.hero)
    });
    let c = w.global::<Coll>();
    let Some(src) = src.filter(|_| bw > 1.0 && bh > 1.0) else {
        c.set_has_backdrop(false);
        return;
    };
    let (pw, ph) = ((bw / 4.0).ceil() as u32, (bh / 4.0).ceil() as u32);
    c.set_backdrop(Image::from_rgba8(backdrop_pixels(&src, pw, ph)));
    c.set_has_backdrop(true);
}

/// Object-fit cover, saturate(1.4), krycie 0,32 i maska #000 35% → przezroczysty na dole.
pub fn backdrop_pixels(src: &image::RgbImage, w: u32, h: u32) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    let (sw, sh) = (src.width() as f32, src.height() as f32);
    let k = (w as f32 / sw).max(h as f32 / sh);
    let sat = 1.4;
    // macierz saturate z Filter Effects 1
    let m = [
        [
            0.213 + 0.787 * sat,
            0.715 - 0.715 * sat,
            0.072 - 0.072 * sat,
        ],
        [
            0.213 - 0.213 * sat,
            0.715 + 0.285 * sat,
            0.072 - 0.072 * sat,
        ],
        [
            0.213 - 0.213 * sat,
            0.715 - 0.715 * sat,
            0.072 + 0.928 * sat,
        ],
    ];
    let px = buf.make_mut_slice();
    for y in 0..h {
        let fy = y as f32 + 0.5;
        let t = fy / h as f32;
        let mask = if t <= 0.35 { 1.0 } else { (1.0 - t) / 0.65 };
        let a = (0.32 * mask * 255.0).round().clamp(0.0, 255.0) as u8;
        for x in 0..w {
            let u = ((x as f32 + 0.5 - w as f32 / 2.0) / k + sw / 2.0 - 0.5).clamp(0.0, sw - 1.0);
            let v = ((fy - h as f32 / 2.0) / k + sh / 2.0 - 0.5).clamp(0.0, sh - 1.0);
            let (x0, y0) = (u.floor() as u32, v.floor() as u32);
            let (x1, y1) = (
                (x0 + 1).min(src.width() - 1),
                (y0 + 1).min(src.height() - 1),
            );
            let (gx, gy) = (u - x0 as f32, v - y0 as f32);
            let p = |x, y| src.get_pixel(x, y).0.map(f32::from);
            let (p00, p10, p01, p11) = (p(x0, y0), p(x1, y0), p(x0, y1), p(x1, y1));
            let c = [0, 1, 2].map(|i| {
                let top = p00[i] + (p10[i] - p00[i]) * gx;
                top + (p01[i] + (p11[i] - p01[i]) * gx - top) * gy
            });
            let o = [0, 1, 2].map(|i| {
                (m[i][0] * c[0] + m[i][1] * c[1] + m[i][2] * c[2])
                    .round()
                    .clamp(0.0, 255.0) as u8
            });
            px[(y * w + x) as usize] = Rgba8Pixel::new(o[0], o[1], o[2], a);
        }
    }
    buf
}

fn sort_label(by: By, album: bool) -> String {
    match (by, album) {
        (By::Order, true) => tr("sortAlbumOrder"),
        _ => tr(SORTS
            .iter()
            .find(|s| s.0 == by)
            .map_or("libSortOrder", |s| s.2)),
    }
}

/// Brak pola idzie na koniec w obie strony, remis zostawia kolejność listy.
fn order(rows: &[Row], by: By, desc: bool, query: &str, from: &str) -> Vec<usize> {
    let words: Vec<String> = query.split_whitespace().map(crate::library::fold).collect();
    // ukryte w tej playliście, zablokowani wykonawcy i explicit
    let keep = zp::filters::Keep::now();
    let from = Some(from.strip_prefix("VL").unwrap_or(from));
    let mut out: Vec<usize> = (0..rows.len())
        .filter(|&i| {
            let r = &rows[i];
            if !keep.keeps(&r.id, &r.artist, r.explicit, from) {
                return false;
            }
            let text = crate::library::fold(&format!("{} {} {}", r.title, r.artist, r.album));
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .collect();
    if by == By::Order {
        if desc {
            out.reverse();
        }
        return out;
    }
    let name = |t: &str| (t.is_empty(), crate::collate::key(t), 0.0);
    let mut keyed: Vec<_> = out
        .into_iter()
        .map(|i| {
            let r = &rows[i];
            let key = match by {
                By::Title => name(&r.title),
                By::Artist => name(&r.artist),
                By::Album => name(&r.album),
                By::Time | By::Order => (r.secs <= 0.0, Vec::new(), r.secs),
            };
            (key, i)
        })
        .collect();
    keyed.sort_by(|((ea, ta, na), _), ((eb, tb, nb), _)| {
        if *ea || *eb {
            return ea.cmp(eb);
        }
        let ord = ta.cmp(tb).then(na.total_cmp(nb));
        if desc {
            ord.reverse()
        } else {
            ord
        }
    });
    keyed.into_iter().map(|(_, i)| i).collect()
}

/// Liczy pokazane pozycje od nowa (sortowanie, filtr, nowa porcja) i odświeża okno wierszy.
fn reshow(w: &AppWindow, moved: bool) {
    let (count, at) = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.shown = order(&st.rows, st.by, st.desc, &st.query, &st.id);
        st.window = (usize::MAX, 0);
        let st = &mut *st;
        let same = st.picked.iter().all(|(&k, id)| st.shown.get(k).is_some_and(|&i| st.rows[i].id == *id));
        if !same {
            st.picked.clear();
        }
        (st.shown.len(), place(st))
    });
    picked(w);
    let c = w.global::<Coll>();
    c.set_resume(crate::resume::label(at));
    c.set_count(count as i32);
    playing(w);
    if moved {
        ROWS.with(|m| m.set_vec(Vec::new()));
    }
    window(w);
}

/// Wiersz granego utworu, do którego przewija przycisk paska listy.
fn playing(w: &AppWindow) {
    let now = w.global::<Now>();
    let ids = [now.get_track_id(), now.get_from_id()];
    let at = ST.with(|st| {
        let st = st.borrow();
        st.shown.iter().position(|&i| ids.iter().any(|id| !id.is_empty() && *st.rows[i].id == **id))
    });
    w.global::<Coll>().set_playing(at.map_or(-1, |i| i as i32));
}

/// Do Slinta idą wiersze widoku z zapasem, każdy z dokładnym `y`; okładki tylko dla nich.
fn window(w: &AppWindow) {
    lay(w, false);
}

/// `moved`: lista tylko się przewinęła, więc wiersze, które już są w oknie, zostają bez rozpakowywania.
fn lay(w: &AppWindow, moved: bool) {
    let px = (44.0 * w.window().scale_factor()).round() as u32;
    let built = ST.with(|st| {
        let mut st = st.borrow_mut();
        let row_h = if st.album { 60.0 } else { 58.0 };
        let (top, h) = st.view;
        let n = st.shown.len();
        let range = || {
            let spare = SPARE.with(crate::rows::Spare::px);
            let from = (((top - spare) / row_h).floor().max(0.0) as usize).min(n);
            (from, (((top + h.max(800.0) + spare) / row_h).ceil().max(0.0) as usize).min(n))
        };
        let old = st.window;
        if old == range() {
            return None;
        }
        if crate::rows::apart(old, range()) {
            crate::rows::spread(&SPARE, w, |w| lay(w, true));
        }
        let (from, to) = range();
        st.window = (from, to);
        let had: Vec<Song> = if moved { ROWS.with(|m| m.iter().collect()) } else { Vec::new() };
        // rozpakowanie stu wierszy przy każdym nowym kosztowałoby więcej niż on sam, a miniatura to 6 KB
        if st.asked.len() > 2 * (to - from) + 4 * KEEP {
            let keep: HashSet<String> = st.shown[from.saturating_sub(KEEP)..(to + KEEP).min(n)]
                .iter()
                .map(|&i| covers::url(&st.rows[i].value(), Size::Small))
                .collect();
            st.thumbs.retain(|u, _| keep.contains(u));
            st.asked.retain(|u| keep.contains(u));
        }
        let mut want = Vec::new();
        let rows: Vec<Song> = (from..to)
            .map(|k| {
                let same = k.checked_sub(old.0).and_then(|n| had.get(n));
                if let Some(r) = same.filter(|r| r.at == k as i32) {
                    return r.clone();
                }
                let i = st.shown[k];
                let t = st.rows[i].value();
                let n = if st.album { i + 1 } else { k + 1 };
                let mut row = song(&t, n);
                row.at = k as i32;
                row.y = k as f32 * row_h;
                row.picked = st.picked.contains_key(&k);
                if !st.album {
                    let url = covers::url(&t, Size::Small);
                    match st.thumbs.get(&url) {
                        Some(img) => (row.cover, row.has_cover) = (img.clone(), true),
                        None if !st.asked.contains(&url) => want.push(url),
                        None => {}
                    }
                }
                row
            })
            .collect();
        st.asked.extend(want.iter().cloned());
        Some((rows, want))
    });
    let Some((rows, want)) = built else {
        return;
    };
    let top = ST.with(|st| st.borrow().view.0);
    let line = |r: &Song| (r.at, r.id.clone(), r.y);
    let old: Vec<_> = ROWS.with(|m| m.iter().map(|r| line(&r)).collect());
    crate::veil::rows(w, top, &old, &rows.iter().map(line).collect::<Vec<_>>());
    ROWS.with(|m| crate::rows::sync(m, rows));
    for url in want {
        fetch_thumb(url, px);
    }
}

fn fetch_thumb(url: String, px: u32) {
    let seq = ST.with(|st| st.borrow().seq);
    let live = move |url: &String| ST.with(|st| st.borrow().seq == seq && st.borrow().asked.contains(url));
    covers::thumb(url.clone(), px, move |img, lost| {
        if !live(&url) {
            return;
        }
        ST.with(|st| st.borrow_mut().thumbs.insert(url.clone(), img.clone()));
        for model in [ROWS.with(Rc::clone), SUGGESTED.with(Rc::clone)] {
            for i in 0..model.row_count() {
                let Some(mut r) = model.row_data(i) else {
                    continue;
                };
                if row_url(&r, &model) == url {
                    (r.cover, r.has_cover) = (img.clone(), true);
                    model.set_row_data(i, r);
                }
            }
        }
        if lost {
            covers::later(move || {
                if live(&url) {
                    fetch_thumb(url, px);
                }
            });
        }
    });
}

// adres miniatury wiersza modelu: lista trzyma go w JSON utworu, propozycje w swoich kartach
fn row_url(r: &Song, model: &Rc<VecModel<Song>>) -> String {
    ST.with(|st| {
        let st = st.borrow();
        let suggested = SUGGESTED.with(|m| Rc::ptr_eq(m, model));
        let t = match suggested {
            true => st
                .suggested
                .iter()
                .find(|t| t["id"] == r.id.as_str())
                .cloned(),
            false => st
                .shown
                .get(r.at as usize)
                .and_then(|&i| st.rows.get(i))
                .map(Row::value),
        };
        t.map(|t| covers::url(&t, Size::Small)).unwrap_or_default()
    })
}

/// Utwory w pokazanej kolejności; `filtered` bez tych odrzuconych przez szukanie.
fn tracks(filtered: bool) -> Vec<Value> {
    ST.with(|st| {
        let st = st.borrow();
        let ids = match filtered {
            true => st.shown.clone(),
            false => order(&st.rows, st.by, st.desc, "", &st.id),
        };
        ids.iter().map(|&i| st.rows[i].value()).collect()
    })
}

/// Id strony dla „Gra z”; playlisty z tego komputera nie mają strony w YouTube.
fn page_id() -> Option<String> {
    ST.with(|s| Some(s.borrow().id.clone()).filter(|id| !id.is_empty()))
}

fn title() -> String {
    ST.with(|st| s(&st.borrow().card, "title"))
}

/// Strona rośnie w trakcie wczytywania, a kolejka, pobranie i plik mają mieć całą własną listę.
fn with_all(run: impl FnOnce(Vec<Value>) + 'static) {
    let (card, ready) = ST.with(|st| {
        let mut st = st.borrow_mut();
        // miks przy każdym pytaniu jest inny, więc zostaje to, co widać
        let ready = st.whole || !crate::playlists::editable_id(st.card["playlistId"].as_str().unwrap_or(""));
        let card = (!std::mem::replace(&mut st.asking, !ready)).then(|| st.card.clone());
        (card, ready)
    });
    let Some(card) = card else { return };
    with_window(|w| w.global::<Coll>().set_asking(!ready));
    if ready {
        return run(ST.with(|st| st.borrow().rows.iter().map(Row::value).collect()));
    }
    let seq = ST.with(|st| st.borrow().seq);
    let task = zp::rt::spawn(innertube::collection_native(card, |_| {}));
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        ST.with(|st| {
            let mut st = st.borrow_mut();
            if st.seq == seq {
                st.asking = false;
                with_window(|w| w.global::<Coll>().set_asking(false));
            }
        });
        match got {
            Ok(res) => match all_items(res) {
                Some(items) => run(items),
                None => toast::push(&tr("listIncomplete"), Tone::Error),
            },
            Err(e) => toast::push(&toast::error_text(&e), Tone::Error),
        }
    });
}

/// Pełna lista z odpowiedzi; None, gdy pusta albo urwana w połowie.
fn all_items(mut res: Value) -> Option<Vec<Value>> {
    let cut = res["cut"].as_bool() == Some(true);
    match res["items"].take() {
        Value::Array(items) if !cut && !items.is_empty() => Some(items),
        _ => None,
    }
}

/// Do kolejki i pobrania: w pokazanej kolejności, bez ukrytych i zablokowanych.
fn with_kept(run: impl FnOnce(Vec<Value>) + 'static) {
    with_all(move |list| {
        let (by, desc, id) = ST.with(|st| {
            let st = st.borrow();
            (st.by, st.desc, st.id.clone())
        });
        let rows: Vec<Row> = list.iter().map(Row::of).collect();
        run(order(&rows, by, desc, "", &id).into_iter().map(|i| list[i].clone()).collect());
    });
}

/// Wiersz otwartej listy dla menu utworu.
fn picked(w: &AppWindow) {
    let n = ST.with(|st| st.borrow().picked.len());
    let c = w.global::<Coll>();
    c.set_picked(n as i32);
    c.set_picked_label(tr("pmSelected").replace("{n}", &n.to_string()).into());
    c.set_remove_label(if n > 0 { remove_label().unwrap_or_default().into() } else { "".into() });
}

/// Numery zaznaczonych wierszy i ich utwory, dla menu całego zaznaczenia.
pub fn picked_rows() -> (Vec<usize>, Vec<Value>) {
    (ST.with(|st| st.borrow().picked.keys().copied().collect()), picked_tracks())
}

fn picked_tracks() -> Vec<Value> {
    ST.with(|st| {
        let st = st.borrow();
        st.picked.keys().filter_map(|&k| st.shown.get(k)).map(|&i| st.rows[i].value()).collect()
    })
}

fn select(w: &AppWindow, k: usize, ctrl: bool, shift: bool) {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        let st = &mut *st;
        let row = |k: usize| st.shown.get(k).map(|&i| &st.rows[i]).filter(|r| crate::library::is_track_row(&r.value()));
        let old = st.picked.keys().copied().collect();
        let (next, anchor) =
            crate::library::pick_rows(&old, st.anchor, k, (ctrl, shift), |j| row(j).is_some());
        st.picked = next.into_iter().filter_map(|j| Some((j, row(j)?.id.clone()))).collect();
        st.anchor = anchor;
        st.window = (usize::MAX, 0);
    });
    window(w);
    picked(w);
}

fn pick(w: &AppWindow, all: bool) {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        let st = &mut *st;
        st.picked = if all {
            (0..st.shown.len())
                .map(|k| (k, &st.rows[st.shown[k]]))
                .filter(|(_, r)| crate::library::is_track_row(&r.value()))
                .map(|(k, r)| (k, r.id.clone()))
                .collect()
        } else {
            BTreeMap::new()
        };
        st.window = (usize::MAX, 0);
    });
    window(w);
    picked(w);
}

/// Usuwanie na stronie listy: tylko własna playlista z konta.
pub fn remove_label() -> Option<String> {
    let id = ST.with(|st| st.borrow().id.clone());
    crate::playlists::own_list(&id).then(|| tr("pmRemove"))
}

/// Usunięte znikają z widoku od razu, a toast pozwala je dodać z powrotem.
pub fn remove_tracks(tracks: Vec<Value>) {
    let (list, title) = ST.with(|st| {
        let st = st.borrow();
        (st.id.clone(), s(&st.card, "title"))
    });
    remove_from(list, title, tracks);
}

/// Z listy, której strona nie musi być otwarta.
pub fn remove_from(list: String, title: String, tracks: Vec<Value>) {
    let seq = ST.with(|st| {
        let st = st.borrow();
        (plain(&st.id) == plain(&list)).then_some(st.seq)
    });
    let ids: Vec<String> = tracks.iter().map(|t| s(t, "id")).collect();
    let task = zp::rt::spawn(crate::playlists::remove_tracks(list.clone(), ids));
    let _ = slint::spawn_local(async move {
        let (gone, before) = match task.await.map_err(|e| e.to_string()).and_then(|r| r) {
            Ok(g) if !g.0.is_empty() => g,
            _ => return toast::push(&tr("pmActionFailed"), Tone::Error),
        };
        let live = move || seq == Some(ST.with(|st| st.borrow().seq));
        let mut taken: Vec<(usize, Value)> = Vec::new();
        if live() {
            ST.with(|st| {
                let (mut left, mut at) = (gone.clone(), 0);
                st.borrow_mut().rows.retain(|r| {
                    at += 1;
                    let Some(g) = left.iter().position(|g| **g == *r.id) else { return true };
                    left.remove(g);
                    taken.push((at - 1, r.value()));
                    false
                });
            });
            with_window(|w| {
                w.global::<Coll>().set_total(ST.with(|st| st.borrow().rows.len()) as i32);
                reshow(w, false);
            });
        }
        let text = if gone.len() > 1 {
            tr("pmRemoved").replace("{count}", &crate::library::tracks_label(gone.len()))
        } else {
            tr("removedFromPlaylist").replace("{name}", &title)
        };
        let undo = move |_: &AppWindow| {
            let ((was, keys), taken) = (before.clone(), taken.clone());
            let task = zp::rt::spawn(crate::playlists::put_back(list.clone(), was, keys));
            let _ = slint::spawn_local(async move {
                if task.await.map_err(|e| e.to_string()).and_then(|r| r).is_err() {
                    return toast::push(&tr("addToPlaylistFailed"), Tone::Error);
                }
                if live() {
                    ST.with(|st| {
                        let rows = &mut st.borrow_mut().rows;
                        // rosnąco, więc każdy wcześniejszy powrót przesuwa następne na ich dawne numery
                        for (at, t) in &taken {
                            rows.insert((*at).min(rows.len()), Row::of(t));
                        }
                    });
                    with_window(|w| {
                        w.global::<Coll>().set_total(ST.with(|st| st.borrow().rows.len()) as i32);
                        reshow(w, false);
                    });
                }
            });
        };
        toast::push_action(&text, Tone::Success, 6000, &tr("undo"), undo);
    });
}

/// Liczba utworów własnej playlisty, gdy jest wczytana w całości i stoi w swojej kolejności.
pub(crate) fn movable() -> Option<usize> {
    ST.with(|st| {
        let st = st.borrow();
        let plain_order = st.by == By::Order && !st.desc && st.query.trim().is_empty();
        (st.whole && plain_order && crate::playlists::own_list(&st.id)).then_some(st.shown.len())
    })
}

/// Utwór i która to jego kopia od góry: YouTube pozwala dodać go do playlisty wiele razy.
pub(crate) type Spot = (String, usize);

pub(crate) fn copy_at(i: usize) -> usize {
    ST.with(|st| {
        let st = st.borrow();
        let Some(&at) = st.shown.get(i) else { return 0 };
        st.rows[..at].iter().filter(|r| r.id == st.rows[at].id).count()
    })
}

pub(crate) fn move_to(video: Spot, before: Option<Spot>) {
    let (list, seq) = ST.with(|st| (st.borrow().id.clone(), st.borrow().seq));
    let task = zp::rt::spawn(crate::playlists::move_on(list, video.clone(), before.clone()));
    let _ = slint::spawn_local(async move {
        if !matches!(task.await, Ok(Ok(()))) {
            return toast::push(&tr("pmActionFailed"), Tone::Error);
        }
        let same = ST.with(|st| {
            let mut st = st.borrow_mut();
            let at = |(v, n): &Spot| (0..st.rows.len()).filter(|&i| *st.rows[i].id == **v).nth(*n);
            let Some(from) = at(&video).filter(|_| st.seq == seq) else { return false };
            let to = before.and_then(|b| at(&b)).unwrap_or(st.rows.len());
            let row = st.rows.remove(from);
            st.rows.insert(to - usize::from(to > from), row);
            true
        });
        if same {
            with_window(|w| reshow(w, false));
        }
    });
}

pub fn track_at(at: usize) -> Option<Value> {
    ST.with(|st| {
        let st = st.borrow();
        st.shown.get(at).map(|&i| st.rows[i].value())
    })
}

pub fn suggested_at(i: usize) -> Option<Value> {
    let id = SUGGESTED.with(|m| m.row_data(i).map(|r| r.id.to_string()))?;
    ST.with(|st| st.borrow().suggested.iter().find(|t| t["id"] == id.as_str()).cloned())
}

/// Postęp „Pobierz całość” na przycisku otwartej listy.
pub fn bulk_changed() {
    let id = ST.with(|st| st.borrow().id.clone());
    with_window(|w| w.global::<Coll>().set_dl_progress(crate::downloads::progress(&id).into()));
}

/// Otwarta lista dla „Ukryj tutaj”: id bez VL i tytuł.
pub fn list_ref() -> Option<(String, String)> {
    let id = ST.with(|st| plain(&st.borrow().id).to_string());
    (!id.is_empty()).then(|| (id, title()))
}

/// Ukryty albo zablokowany utwór znika z otwartej listy bez wczytywania jej od nowa.
pub fn refilter() {
    with_window(|w| {
        reshow(w, false);
        crate::after::refilter();
    });
}

fn open_row(at: usize, toggle: bool) {
    if toggle {
        with_window(|w| w.global::<Now>().invoke_action("toggle-play".into()));
        return;
    }
    let picked = ST.with(|st| {
        let st = st.borrow();
        let &i = st.shown.get(at)?;
        // gra cała lista, a numer wiersza liczy się po odfiltrowaniu
        let all = order(&st.rows, st.by, st.desc, "", &st.id);
        Some((st.rows[i].value(), all.iter().position(|&x| x == i).unwrap_or(at)))
    });
    if let Some((t, at)) = picked {
        let was = crate::play::current();
        crate::play::row_of(&t, tracks(false), &title(), false, page_id().as_deref(), at);
        // pierwsze z dwóch kliknięć jeszcze nic nie puszcza
        if crate::play::current() != was {
            started();
        }
    }
}

/// Wszystko od pierwszego pokazanego albo losowo bez dwóch utworów wykonawcy z rzędu.
fn play(mode: &str) {
    let list = tracks(true);
    let at = if mode == "resume" { ST.with(|st| place(&st.borrow())).unwrap_or(0) } else { 0 };
    let Some(first) = list.get(at).cloned() else {
        return;
    };
    let page = page_id();
    match mode {
        "shuffle" => crate::play::shuffled(list, &title(), page.as_deref()),
        _ => crate::play::tracks_of(&first, &list, Some(&title()), page.as_deref(), at),
    }
    started();
}

/// inLibrary bez konta: zapisane na tym komputerze (zenith_guest_library) albo stan ze strony.
pub fn saved(id: &str, on_page: bool) -> bool {
    on_page || (!innertube::native_signed_in() && guest().get(id).is_some())
}

/// Klucz wpisu z biblioteki bez konta: strona albumu zapisuje go pod id listy, a karta zna id strony.
pub fn guest_key(id: &str) -> Option<String> {
    if innertube::native_signed_in() {
        return None;
    }
    let all = guest();
    all.iter().find(|(k, v)| plain(k) == plain(id) || v["id"] == id).map(|(k, _)| k.clone())
}

/// Strony, które da się przypiąć na pasku bocznym.
pub fn can_pin(id: &str) -> bool {
    ["VL", "PL", "OLAK5uy", "RDCLAK", "MPREb", "MPSP", "lib:", "mix:", "spotify:", "srv:", "file:"]
        .iter()
        .any(|p| id.starts_with(p))
}

fn guest() -> serde_json::Map<String, Value> {
    read_guest().unwrap_or_default()
}

fn read_guest() -> Result<serde_json::Map<String, Value>, String> {
    let all = prefs::read(GUEST_KEY)?.and_then(|s| serde_json::from_str::<Value>(&s).ok());
    Ok(all.and_then(|v| v.as_object().cloned()).unwrap_or_default())
}

/// Usunięcie przed dodaniem, żeby zapisany ponownie stanął na końcu (lista pokazuje od końca).
fn save_as_guest(id: &str, item: Option<&Value>) {
    // nieczytelna baza to nie pusta biblioteka: zapis skasowałby całą
    let Ok(all) = read_guest() else {
        return toast::push(&tr("dbUnavailable"), Tone::Error);
    };
    let mut rest: serde_json::Map<String, Value> =
        all.into_iter().filter(|(k, _)| k != id).collect();
    if let Some(t) = item {
        let pick = |k: &str| t[k].clone();
        let entry = json!({ "id": pick("id"), "type": pick("type"), "title": pick("title"),
            "artist": pick("artist"), "cover": pick("cover") });
        rest.insert(id.to_string(), entry);
    }
    prefs::put(GUEST_KEY, &Value::Object(rest).to_string());
}

/// Kanał to subskrypcja, reszta „Lubię to” playlisty.
fn save_action(id: &str, on: bool) -> (&'static str, Value) {
    match (id.starts_with("UC"), on) {
        (true, true) => ("subscription/subscribe", json!({ "channelIds": [id] })),
        (true, false) => ("subscription/unsubscribe", json!({ "channelIds": [id] })),
        (false, true) => ("like/like", json!({ "target": { "playlistId": id } })),
        (false, false) => ("like/removelike", json!({ "target": { "playlistId": id } })),
    }
}

/// Po zalogowaniu gościa: propozycja przeniesienia tego, co zapisał na tym komputerze.
pub fn offer_guest_library() {
    let n = guest().len();
    if n == 0 {
        return;
    }
    let text = tr("guestToAccount").replace("{n}", &n.to_string());
    toast::push_action(&text, Tone::Info, 20_000, &tr("guestMove"), |_| {
        let _ = slint::spawn_local(async {
            let send = |endpoint: &'static str, body| async move {
                let task = zp::rt::spawn(innertube::action_native(endpoint.into(), body));
                matches!(task.await, Ok(Ok(_)))
            };
            let ids = guest().into_iter().map(|(id, _)| id).collect();
            match move_to_account(ids, send, |id| save_as_guest(id, None)).await {
                true => toast::push(&tr("guestMoved"), Tone::Success),
                false => toast::push(&tr("pmActionFailed"), Tone::Error),
            }
            crate::sidebar::load_user();
            crate::library::account_changed();
        });
    });
}

/// Po jednym do pierwszego błędu; `gone` dostaje przeniesione, reszta zostaje na tym komputerze.
async fn move_to_account<F: std::future::Future<Output = bool>>(
    ids: Vec<String>,
    send: impl Fn(&'static str, Value) -> F,
    gone: impl Fn(&str),
) -> bool {
    for id in ids {
        let (endpoint, body) = save_action(&id, true);
        if !send(endpoint, body).await {
            return false;
        }
        gone(&id);
    }
    true
}

/// saveToLibrary: bez konta zapis na tym komputerze, z kontem subskrypcja kanału albo zapis listy na koncie.
pub fn save(id: String, on: bool, item: Value, done: impl FnOnce(bool) + 'static) {
    if !innertube::native_signed_in() {
        save_as_guest(&id, on.then_some(&item));
        if on {
            toast::push_action(&tr("guestLibrary"), Tone::Success, 5000, &tr("signIn"), |_| crate::account::open(false));
        }
        done(true);
        return;
    }
    let (endpoint, body) = save_action(&id, on);
    // albumy i wykonawcy nie mają miejsca na pasku bocznym, playlista tak
    let in_sidebar = id.starts_with("PL") || id.starts_with("RD");
    // odpowiedź wraca do wątku okna, a zadanie silnika nie może nieść domknięcia spoza niego
    let key = DONE.with(|d| {
        let mut d = d.borrow_mut();
        d.0 += 1;
        let k = d.0;
        d.1.insert(k, Box::new(done));
        k
    });
    zp::rt::spawn(async move {
        let res = innertube::action_native(endpoint.to_string(), body).await;
        let _ = slint::invoke_from_event_loop(move || {
            let ok = res.is_ok();
            match res {
                Ok(_) if in_sidebar => crate::sidebar::load_user(),
                Ok(_) => {}
                Err(e) if e.contains("session expired") => {
                    toast::push(&tr("sessionExpired"), Tone::Error);
                    crate::library::session_expired();
                }
                Err(_) => toast::push(&tr("pmActionFailed"), Tone::Error),
            }
            if let Some(f) = DONE.with(|d| d.borrow_mut().1.remove(&key)) {
                f(ok);
            }
        });
    });
}

/// copyLink: adres do schowka i toast z wynikiem.
pub fn copy_link(url: &str) {
    let ok = arboard::Clipboard::new()
        .and_then(|mut c| c.set_text(url.to_string()))
        .is_ok();
    if ok {
        toast::push(&tr("linkCopied"), Tone::Success);
    } else {
        toast::push(&tr("linkCopyFailed"), Tone::Error);
    }
}

fn on_save() {
    let (card, id) = ST.with(|st| {
        let st = st.borrow();
        (st.card.clone(), s(&st.card, "playlistId"))
    });
    if id.is_empty() {
        return;
    }
    let mut on = false;
    with_window(|w| {
        let c = w.global::<Coll>();
        on = !c.get_saved();
        c.set_saved(on);
        c.set_busy(true);
    });
    let seq = ST.with(|st| st.borrow().seq);
    save(id, on, card, move |ok| {
        if ST.with(|st| st.borrow().seq) != seq {
            return;
        }
        with_window(|w| {
            let c = w.global::<Coll>();
            c.set_busy(false);
            if !ok {
                c.set_saved(!on);
            }
        });
    });
}

/// Menu „Więcej”: przypięcie, radio z listy, link i eksport.
fn more(w: &AppWindow, anchor: [f32; 4]) {
    if crate::menu::is_open("collection") {
        return crate::menu::close(w);
    }
    let (id, playlist, mut card) = ST.with(|st| {
        let st = st.borrow();
        (st.id.clone(), s(&st.card, "playlistId"), st.card.clone())
    });
    card["id"] = json!(id);
    let item = |key: &str, label: &str| MenuItem {
        key: key.into(),
        section: "".into(),
        label: tr(label).into(),
        hint: "".into(),
        mark: false,
        danger: false,
    };
    let mut items = vec![item("next", "ctxPlayNext"), item("add", "ctxAddToPlaylist")];
    if can_pin(&id) {
        let on = crate::library::is_pinned(&crate::library::shelf(), &id);
        items.push(item("pin", if on { "unpin" } else { "pin" }));
    }
    if ["VL", "PL", "OLAK5uy", "RDCLAK", "MPREb"].iter().any(|p| id.starts_with(p)) {
        items.push(MenuItem { mark: crate::autodl::keeps(&id), ..item("keep", "dlKeepList") });
    }
    // podcast też ma listę PL…, ale radio z odcinków to przypadkowa muzyka
    let radio = ["PL", "OLAK5uy", "RDCLAK"]
        .iter()
        .any(|p| playlist.starts_with(p));
    if radio && !id.starts_with("MPSP") {
        items.push(item("radio", "artistRadio"));
    }
    if !playlist.is_empty() {
        items.push(item("link", "ctxCopyLink"));
    }
    if crate::playlists::own_list(&id) {
        items.push(item("manage", "pmOpen"));
    }
    items.extend(crate::playlists::export_items());
    crate::menu::open(w, "collection", anchor, items, move |w, key| match key {
        "next" => with_kept(|list| crate::library::enqueue(list, title(), true)),
        "add" => {
            let w = w.as_weak();
            // w tej samej turze co zamknięcie tego menu drugie nie dostałoby fokusu klawiatury
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                with_kept(move |list| {
                    if let Some(w) = w.upgrade() {
                        crate::library::add_menu(&w, anchor, list, |_| ());
                    }
                });
            });
        }
        "manage" => crate::playlists::manage(&id),
        "pin" => crate::library::pin_and_tell(&card),
        "keep" => crate::autodl::keep_list(&card),
        "radio" => {
            let card = ST.with(|st| st.borrow().card.clone());
            let radio = json!({ "id": format!("RDAMPL{}", s(&card, "playlistId")), "type": "playlist",
                "title": card["title"], "artist": "", "cover": card["cover"] });
            crate::play::collection(radio, false);
        }
        "link" => {
            let p = ST.with(|st| s(&st.borrow().card, "playlistId"));
            let enc: String = p
                .bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                        (b as char).to_string()
                    }
                    _ => format!("%{b:02X}"),
                })
                .collect();
            copy_link(&format!("https://music.youtube.com/playlist?list={enc}"));
        }
        ext => {
            let (ext, name) = (ext.to_string(), title());
            with_all(move |list| {
                let save = move |_: &AppWindow, list| crate::playlists::save_as(&ext, name, list);
                with_window(|w| crate::spotify::settled(w, list, save));
            });
        }
    });
}

/// Wybrana kolejność wraca przy następnym otwarciu tej samej listy.
fn keep_order() {
    let (id, by, desc) = ST.with(|st| {
        let st = st.borrow();
        (st.id.clone(), st.by, st.desc)
    });
    let by = SORTS.iter().find(|s| s.0 == by).map_or("", |s| s.1).to_string();
    crate::sorts::put(plain(&id), crate::sorts::Saved { by, desc, grid: false });
}

/// Select kolejności z ListTools jako menu z zaznaczoną bieżącą pozycją.
fn sort_menu(w: &AppWindow, anchor: [f32; 4]) {
    if crate::menu::is_open("coll-sort") {
        return crate::menu::close(w);
    }
    let (by, album) = ST.with(|st| {
        let st = st.borrow();
        (st.by, st.album)
    });
    let items: Vec<MenuItem> = SORTS
        .iter()
        .filter(|s| !(album && s.0 == By::Album))
        .map(|s| MenuItem {
            key: s.1.into(),
            section: "".into(),
            label: sort_label(s.0, album).into(),
            hint: "".into(),
            mark: s.0 == by,
            danger: false,
        })
        .collect();
    crate::menu::open(w, "coll-sort", anchor, items, |w, key| {
        let Some(by) = SORTS.iter().find(|s| s.1 == key).map(|s| s.0) else {
            return;
        };
        let album = ST.with(|st| {
            let mut st = st.borrow_mut();
            st.by = by;
            st.desc = false;
            st.album
        });
        let c = w.global::<Coll>();
        c.set_sort_label(sort_label(by, album).into());
        c.set_desc(false);
        keep_order();
        crate::veil::view(w);
        reshow(w, true);
    });
}

/// Propozycje do własnej listy: pierwsza porcja, gdy lista jest cała, a konto zalogowane.
fn suggestions_ready(w: &AppWindow) {
    // własność listy poznajemy po tokenie propozycji, bo YouTube daje go tylko edytowalnym
    let token = ST.with(|st| st.borrow().suggest.clone());
    if token.is_none() || !innertube::native_signed_in() {
        return;
    }
    load_suggestions(w, token);
}

fn load_suggestions(w: &AppWindow, token: Option<String>) {
    let Some(token) = token else { return };
    let c = w.global::<Coll>();
    if c.get_suggest() == 1 {
        return;
    }
    c.set_suggest(1);
    let seq = ST.with(|st| st.borrow().seq);
    zp::rt::spawn(async move {
        let page = innertube::playlist_suggestions_native(token).await;
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) != seq {
                return;
            }
            with_window(|w| match page {
                Ok(p) => {
                    ST.with(|st| {
                        let mut st = st.borrow_mut();
                        st.suggested = p["tracks"].as_array().cloned().unwrap_or_default();
                        st.suggest_next = p["next"].as_str().map(str::to_string);
                    });
                    show_suggestions(w);
                }
                Err(e) => {
                    zp::diag::warn(format!("[app] suggestions: {e}"));
                    w.global::<Coll>().set_suggest(3);
                }
            });
        });
    });
}

fn show_suggestions(w: &AppWindow) {
    let px = (44.0 * w.window().scale_factor()).round() as u32;
    let (rows, next, spent, want) = ST.with(|st| {
        let mut st = st.borrow_mut();
        let have: HashSet<String> = st.rows.iter().map(|r| r.id.to_string()).collect();
        let fresh: Vec<Value> = st
            .suggested
            .iter()
            .filter(|t| !have.contains(t["id"].as_str().unwrap_or("")))
            .cloned()
            .collect();
        let spent = !st.suggested.is_empty() && fresh.is_empty();
        let mut want = Vec::new();
        let rows: Vec<Song> = fresh
            .iter()
            .map(|t| {
                let mut row = song(t, 0);
                // propozycje nie mają liczby odtworzeń ani własnych odsłuchań
                row.track = false;
                row.count = "".into();
                let url = covers::url(t, Size::Small);
                match st.thumbs.get(&url) {
                    Some(img) => (row.cover, row.has_cover) = (img.clone(), true),
                    None => want.push(url),
                }
                row
            })
            .collect();
        st.asked.extend(want.iter().cloned());
        (rows, st.suggest_next.clone(), spent, want)
    });
    let c = w.global::<Coll>();
    c.set_suggest_next(next.is_some());
    c.set_suggest(if rows.is_empty() { 0 } else { 2 });
    SUGGESTED.with(|m| m.set_vec(rows));
    for url in want {
        fetch_thumb(url, px);
    }
    // po dodaniu wszystkich z porcji przychodzi następna; pusta porcja z YouTube kończy temat
    if spent && next.is_some() {
        load_suggestions(w, next);
    }
}

fn suggest_add(i: usize) {
    let picked = ST.with(|st| {
        let st = st.borrow();
        let id = SUGGESTED.with(|m| m.row_data(i).map(|r| r.id.to_string()))?;
        let t = st
            .suggested
            .iter()
            .find(|t| t["id"] == id.as_str())?
            .clone();
        Some((t, s(&st.card, "playlistId"), st.seq))
    });
    let Some((t, playlist, seq)) = picked else {
        return;
    };
    let id = s(&t, "id");
    with_window(|w| w.global::<Coll>().set_adding(id.as_str().into()));
    let body = json!({ "playlistId": playlist,
        "actions": [{ "action": "ACTION_ADD_VIDEO", "addedVideoId": id }] });
    zp::rt::spawn(async move {
        let res = innertube::action_native("browse/edit_playlist".into(), body).await;
        let _ = slint::invoke_from_event_loop(move || {
            with_window(|w| w.global::<Coll>().set_adding("".into()));
            if ST.with(|st| st.borrow().seq) != seq {
                return;
            }
            match res {
                Ok(_) => with_window(|w| {
                    ST.with(|st| st.borrow_mut().rows.push(Row::of(&t)));
                    let n = ST.with(|st| st.borrow().rows.len());
                    w.global::<Coll>().set_total(n as i32);
                    reshow(w, false);
                    show_suggestions(w);
                }),
                Err(e) => {
                    zp::diag::warn(format!("[app] suggestion add: {e}"));
                    toast::push(&tr("pmActionFailed"), Tone::Error);
                }
            }
        });
    });
}

fn suggest_open(i: usize, toggle: bool) {
    if toggle {
        with_window(|w| w.global::<Now>().invoke_action("toggle-play".into()));
        return;
    }
    let picked = ST.with(|st| {
        let st = st.borrow();
        let ids: Vec<String> = SUGGESTED.with(|m| m.iter().map(|r| r.id.to_string()).collect());
        let list: Vec<Value> = ids
            .iter()
            .filter_map(|id| {
                st.suggested
                    .iter()
                    .find(|t| t["id"] == id.as_str())
                    .cloned()
            })
            .collect();
        Some((list.get(i)?.clone(), list))
    });
    if let Some((t, list)) = picked {
        crate::play::row(&t, &list, &tr("suggestTitle"), false);
    }
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let c = w.global::<Coll>();
    c.set_rows(ModelRc::from(ROWS.with(Rc::clone)));
    c.set_suggested(ModelRc::from(SUGGESTED.with(Rc::clone)));
    c.on_scrolled(|top, h| {
        ST.with(|st| st.borrow_mut().view = (top, h));
        with_window(|w| lay(w, true));
    });
    c.on_open(|at, toggle| open_row(at.max(0) as usize, toggle));
    c.on_play(|mode| play(mode.as_str()));
    c.on_queue(|| {
        let name = title();
        with_kept(move |list| crate::library::enqueue(list, name, false));
    });
    c.on_download(|| {
        let id = ST.with(|st| st.borrow().id.clone());
        // przerwanie pobierania nie czeka na całą listę
        if !crate::downloads::progress(&id).is_empty() {
            return crate::downloads::toggle(id, Vec::new());
        }
        with_kept(move |list| crate::downloads::toggle(id, list));
    });
    c.on_save(on_save);
    c.on_more(|x, y, mw, mh| with_window(|w| more(w, [x, y, mw, mh])));
    c.on_sort(|x, y, mw, mh| with_window(|w| sort_menu(w, [x, y, mw, mh])));
    c.on_reverse(|| {
        with_window(|w| {
            let desc = ST.with(|st| {
                let mut st = st.borrow_mut();
                st.desc = !st.desc;
                st.desc
            });
            w.global::<Coll>().set_desc(desc);
            keep_order();
            crate::veil::view(w);
            reshow(w, true);
        })
    });
    c.on_search(|q| {
        with_window(|w| {
            ST.with(|st| st.borrow_mut().query = q.to_string());
            w.global::<Coll>().set_query(q.clone());
            reshow(w, true);
        })
    });
    c.on_track_turned(|| with_window(playing));
    c.on_author(|| {
        let card = ST.with(|st| st.borrow().card.clone());
        crate::trackmenu::go_artist(&json!({ "artist": card["by"], "artistId": card["artistId"] }));
    });
    c.on_retry(|| {
        with_window(|w| {
            let id = ST.with(|st| st.borrow().id.clone());
            load(w, id);
        })
    });
    let weak = w.as_weak();
    c.on_downloads(move || {
        if let Some(w) = weak.upgrade() {
            w.global::<Nav>().invoke_go("downloads".into());
        }
    });
    c.on_hero_size(|hw, hh| {
        let old = ST.with(|st| std::mem::replace(&mut st.borrow_mut().hero, (hw, hh)));
        if (old.0 - hw).abs() > 0.5 || (old.1 - hh).abs() > 0.5 {
            crate::stretch::settle(("collection hero", 0), || with_window(backdrop));
        }
    });
    c.on_suggest_more(|| {
        with_window(|w| {
            let (next, token) = ST.with(|st| {
                let st = st.borrow();
                (st.suggest_next.clone(), st.suggest.clone())
            });
            load_suggestions(w, next.or(token));
        })
    });
    c.on_suggest_open(|i, toggle| suggest_open(i.max(0) as usize, toggle));
    c.on_suggest_add(|i| suggest_add(i.max(0) as usize));
    c.on_select(|k, ctrl, shift| with_window(|w| select(w, k.max(0) as usize, ctrl, shift)));
    c.on_unpick(|| with_window(|w| pick(w, false)));
    c.on_pick_all(|| with_window(|w| pick(w, true)));
    c.on_enqueue_picked(|| {
        let tracks = picked_tracks();
        let title = match tracks.as_slice() {
            [one] => s(one, "title"),
            _ => crate::library::tracks_label(tracks.len()),
        };
        crate::library::enqueue(tracks, title, false);
        with_window(|w| pick(w, false));
    });
    c.on_add_picked(|x, y, mw, mh| {
        with_window(|w| crate::library::add_menu(w, [x, y, mw, mh], picked_tracks(), |w| pick(w, false)));
    });
    c.on_remove_picked(|| {
        remove_tracks(picked_tracks());
        with_window(|w| pick(w, false));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(title: &str, artist: &str, secs: f64) -> Row {
        Row::of(&json!({ "title": title, "artist": artist, "durationSec": secs }))
    }

    #[test]
    fn an_album_is_signed_by_the_artist_its_songs_share() {
        let rows = |all: &[&str]| all.iter().map(|a| Row::of(&json!({ "artist": a }))).collect::<Vec<_>>();
        assert_eq!(album_artist(&rows(&["Ann & Bob", "Ann", "Ann, Cid"])).as_deref(), Some("Ann"));
        assert_eq!(album_artist(&rows(&["Ann & Bob", "Ann & Bob"])).as_deref(), Some("Ann & Bob"));
        assert_eq!(album_artist(&rows(&["Ann", "Anna"])), None);
        assert_eq!(album_artist(&rows(&["Ann", ""])).as_deref(), Some(""));
    }

    #[test]
    fn owner_drops_the_track_count() {
        let card = json!({ "artist": "Someone • 2024 • 12 songs" });
        assert_eq!(owner(&card), "Someone • 2024");
        assert!(is_count("1,234 tracks"));
        assert!(is_count("5 utworów"));
        assert!(!is_count("2024"));
        assert!(!is_count("Songs"));
    }

    #[test]
    fn network_list_extends_the_kept_one_or_replaces_it() {
        let list = |names: &str| names.chars().map(|c| row(&c.to_string(), "X", 1.0)).collect::<Vec<_>>();
        let after = |old: &str, new: &str, cut: bool| {
            let mut shown = list(old);
            let tail = rest(&mut shown, list(new), cut);
            (shown.len(), tail.len())
        };
        let left = |old: &str, new: &str| after(old, new, false);
        assert_eq!(left("", "abc"), (0, 3));
        assert_eq!(left("abc", "abc"), (3, 0));
        assert_eq!(left("ab", "abcd"), (2, 2));
        assert_eq!(left("abc", "xabc"), (0, 4));
        assert_eq!(left("abc", "ab"), (0, 2));
        assert_eq!((after("abc", "ab", true), after("ab", "xyz", true)), ((3, 0), (0, 3)));
        assert_eq!((after("abc", "", true), after("abc", "", false)), ((3, 0), (0, 0)));
    }

    #[test]
    fn sort_puts_blanks_last_and_filter_ignores_accents() {
        let rows = vec![
            row("b", "Beyoncé", 0.0),
            row("a", "X", 200.0),
            row("c", "Y", 100.0),
        ];
        assert_eq!(order(&rows, By::Time, false, "", ""), vec![2, 1, 0]);
        assert_eq!(order(&rows, By::Time, true, "", ""), vec![1, 2, 0]);
        assert_eq!(order(&rows, By::Title, false, "", ""), vec![1, 0, 2]);
        assert_eq!(order(&rows, By::Order, true, "", ""), vec![2, 1, 0]);
        assert_eq!(order(&rows, By::Order, false, "beyonce", ""), vec![0]);
    }

    #[test]
    fn the_guest_library_moves_one_by_one_and_what_fails_stays() {
        let (sent, gone) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
        let send = |endpoint: &'static str, body: Value| {
            let ok = !body.to_string().contains("PLb");
            sent.borrow_mut().push(format!("{endpoint} {body}"));
            async move { ok }
        };
        let ids = ["UCa", "PLb", "PLc"].map(String::from).to_vec();
        let all = zp::rt::block_on(move_to_account(ids, send, |id| gone.borrow_mut().push(id.to_string())));
        assert!(!all);
        assert_eq!(*gone.borrow(), ["UCa"]);
        assert_eq!(
            *sent.borrow(),
            [
                r#"subscription/subscribe {"channelIds":["UCa"]}"#,
                r#"like/like {"target":{"playlistId":"PLb"}}"#
            ]
        );
    }

    #[test]
    fn a_cut_or_empty_list_is_not_the_whole_list() {
        let t = json!({ "id": "a" });
        assert_eq!(all_items(json!({ "items": [t] })), Some(vec![t.clone()]));
        assert_eq!(all_items(json!({ "items": [t], "cut": true })), None);
        assert_eq!(all_items(json!({ "items": [] })), None);
    }

    #[test]
    fn backdrop_fades_to_the_bottom() {
        let src = image::RgbImage::from_pixel(40, 40, image::Rgb([200, 100, 50]));
        let b = backdrop_pixels(&src, 10, 20);
        let px = b.as_slice();
        assert_eq!(px[0].a, 82);
        assert!(px[19 * 10].a < 10);
    }
}
