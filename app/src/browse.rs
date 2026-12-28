// Strona browse: wykonawca, kanał i strony „Więcej”.
use crate::covers::{self, CoverKey, Size};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Browse, BrowseRow, Card, Nav, Now, ResultItem, Section, Shelf, Song};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use zenith_player_lib::{self as zp, cover_cache, innertube};

// kolumna półki-listy ma cztery utwory
const LIST_ROWS: usize = 4;

struct ShelfData {
    title: String,
    strap: String,
    more: Value,
    items: Vec<Value>,
    video: bool,
    grid: bool,
    list: bool,
    // pierwsza karta strony pagera; w liście pierwsza kolumna
    start: usize,
    cols: usize,
    thumb: f32,
    reach: bool,
    epoch: i32,
    dir: i32,
    page: Rc<VecModel<Card>>,
    rows: Rc<VecModel<BrowseRow>>,
    songs: Rc<VecModel<ResultItem>>,
}

impl ShelfData {
    /// Kroki pagera i ile ich widać naraz: karty, a w liście kolumny, których może być mniej niż miejsca.
    fn steps(&self) -> (usize, usize) {
        if self.list {
            let n = self.items.len().div_ceil(LIST_ROWS);
            return (n, self.cols.min(n));
        }
        (self.items.len(), self.cols)
    }

    /// Pozycja w `items` dla `j`-tej widocznej karty.
    fn at(&self, j: usize) -> usize {
        match (self.grid, self.list) {
            (true, _) => j,
            (_, true) => self.start * LIST_ROWS + j,
            _ => self.start + j,
        }
    }
}

#[derive(Default)]
struct St {
    id: String,
    seq: u64,
    // 0 szkielet, 1 gotowe, 2 błąd; jak Browse.state
    state: i32,
    avatar: Value,
    header: Value,
    // sekcje strony przed filtrem ukrytych i zablokowanych
    raw: Vec<Value>,
    top_title: String,
    top: Vec<Value>,
    shelves: Vec<ShelfData>,
    covers: HashMap<CoverKey, Image>,
    pending: HashSet<CoverKey>,
    // baner w JPEG z pamięci podręcznej; dopasowanie do karty liczy się od nowa przy zmianie jej rozmiaru
    banner: Option<Rc<Vec<u8>>>,
    hero: (f32, f32),
    fit_seq: u64,
}

thread_local! {
    static ST: Box<RefCell<St>> = Box::default();
    static SECTIONS: Rc<VecModel<Section>> = Rc::new(VecModel::default());
    static TOP: Rc<VecModel<Song>> = Rc::new(VecModel::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

/// Własne odtworzenia doszły z bazy.
pub fn own_ready() {
    TOP.with(|m| crate::own::fill(m));
    let any = TOP.with(|m| m.iter().any(|r| !r.own.is_empty()));
    with_window(|w| w.global::<Browse>().set_top_own(any));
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

/// Kanał bez `::params` to strona wykonawcy; z params („Występy na żywo”, „Playlisty”) zwykła siatka.
fn is_artist(id: &str) -> bool {
    id.starts_with("UC") && !id.contains("::") || id.starts_with("spotify:artist:")
}

/// Otwiera wpis „browse:id”; ta sama gotowa strona po „Wstecz” zostaje, jak była.
pub fn open(w: &AppWindow, id: &str) {
    let same = ST.with(|st| {
        let st = st.borrow();
        st.id == id && st.state == 1
    });
    if !same {
        load(w, id.to_string());
    }
}

fn load(w: &AppWindow, id: String) {
    crate::own::reset();
    let card = crate::play::card(&format!("browse:{id}")).unwrap_or_default();
    let artist = is_artist(&id);
    let seq = ST.with(|st| {
        let mut st = st.borrow_mut();
        // „Ponów” nie ma karty, więc zostaje awatar z pierwszego wejścia na ten sam kanał
        let avatar = if card.is_null() && st.id == id {
            std::mem::take(&mut st.avatar)
        } else {
            card.clone()
        };
        let avatar = if artist { with_photo(avatar, &id) } else { avatar };
        *st = St {
            id: id.clone(),
            seq: st.seq + 1,
            avatar,
            ..St::default()
        };
        st.seq
    });
    let b = w.global::<Browse>();
    b.set_state(0);
    b.set_artist(artist);
    b.set_title("".into());
    b.set_yours("".into());
    b.set_has_banner(false);
    b.set_banner(Image::default());
    b.set_avatar_loaded(false);
    b.set_avatar(Image::default());
    b.set_top_rev(b.get_top_rev() + 1);
    SECTIONS.with(|m| m.set_vec(Vec::new()));
    TOP.with(|m| m.set_vec(Vec::new()));
    // nazwa i zdjęcie są już na klikniętej karcie, więc nie czekają na sieć
    let avatar = ST.with(|st| st.borrow().avatar.clone());
    let name = s(&avatar, "title");
    b.set_known(artist && !name.is_empty());
    b.set_name(name.into());
    if artist && has_cover(&avatar) {
        let px = (clamp_av(w) * w.window().scale_factor()).round() as u32;
        let clicked = crate::flight::preview().filter(|_| has_cover(&card));
        if let Some(img) = clicked.and_then(|i| covers::square(&i, px)) {
            b.set_avatar(img);
            b.set_avatar_loaded(true);
        }
        fetch_avatar(&avatar, px, seq);
    }
    let title = s(&card, "title");
    let last = move |p: Value| {
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) == seq {
                with_window(|w| show_artist(w, p));
            }
        });
    };
    zp::rt::spawn(async move {
        let page = match artist {
            true if id.starts_with("spotify:") => zp::spotify_catalog::artist(&id).await,
            true => innertube::artist_opened_native(id.clone(), last).await,
            false => innertube::browse_sections_native(id.clone(), title.clone()).await,
        };
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) != seq {
                return;
            }
            with_window(|w| match page {
                Ok(p) if artist => show_artist(w, p),
                Ok(p) => show_grid(w, p, &title),
                Err(e) => {
                    zp::diag::warn(format!("[app] browse: {e}"));
                    let why = crate::spotify::error(&e).unwrap_or_else(|| tr("playlistOpenFailed"));
                    toast::push(&why, Tone::Error);
                    set_state(w, 2);
                }
            });
        });
    });
}

fn set_state(w: &AppWindow, state: i32) {
    ST.with(|st| st.borrow_mut().state = state);
    w.global::<Browse>().set_state(state);
}

fn show_grid(w: &AppWindow, page: Value, title: &str) {
    let sections = page.as_array().cloned().unwrap_or_default();
    if sections.is_empty() {
        set_state(w, 2);
        return;
    }
    // tytuł strony nad półkami, chyba że pierwsza półka ma ten sam
    let first = sections.first().map(|x| s(x, "title")).unwrap_or_default();
    let shown = if first == title { "" } else { title };
    w.global::<Browse>().set_title(shown.into());
    ST.with(|st| st.borrow_mut().raw = sections);
    set_shelves(kept().1);
    set_state(w, 1);
}

/// „Najpopularniejsze” i pozostałe półki bez ukrytych i zablokowanych.
fn kept() -> (Vec<Value>, Vec<Value>) {
    let (raw, title) = ST.with(|st| (st.borrow().raw.clone(), st.borrow().top_title.clone()));
    let mut rest = zp::filters::Keep::now().sections(raw);
    let at = rest.iter().position(|x| !title.is_empty() && s(x, "title") == title);
    let top = at.map(|i| rest.remove(i)["items"].take());
    (top.and_then(|t| t.as_array().cloned()).unwrap_or_default(), rest)
}

/// Ukryty albo zablokowany znika z otwartej strony od razu, a przywrócony wraca na swoje miejsce.
pub fn refilter() {
    if ST.with(|st| st.borrow().state) != 1 {
        return;
    }
    let (top, rest) = kept();
    set_top(top);
    set_shelves(rest);
    with_window(|w| {
        let (scale, seq) = (w.window().scale_factor(), ST.with(|st| st.borrow().seq));
        fetch_top_covers((44.0 * scale).round() as u32, seq);
        for i in 0..SECTIONS.with(|m| m.row_count()) {
            refresh(w, i);
        }
    });
}

/// Wiersze „Najpopularniejsze”; utwór, który już był na liście, zachowuje okładkę.
fn set_top(top: Vec<Value>) {
    crate::favorites::seen(&top);
    let old: Vec<Song> = TOP.with(|m| m.iter().collect());
    let rows: Vec<Song> = top
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut row = crate::collection::song(t, i + 1);
            if let Some(o) = old.iter().find(|o| o.id == row.id) {
                (row.cover, row.has_cover) = (o.cover.clone(), o.has_cover);
            }
            row
        })
        .collect();
    TOP.with(|m| m.set_vec(rows));
    ST.with(|st| st.borrow_mut().top = top);
    own_ready();
}

/// Półka przypiętych się zmieniła, także z paska bocznego.
pub fn sync_pin(w: &AppWindow) {
    let id = ST.with(|st| st.borrow().id.clone());
    w.global::<Browse>().set_pinned(crate::library::is_pinned(&crate::library::shelf(), &id));
}

// karta wykonawcy do przypięcia i do „Radia z kilku wykonawców”
fn artist_card() -> Value {
    ST.with(|st| {
        let st = st.borrow();
        let mut card = if st.avatar.is_object() { st.avatar.clone() } else { json!({}) };
        let name = Some(s(&st.header, "name")).filter(|n| !n.is_empty()).unwrap_or_else(|| s(&st.avatar, "title"));
        card["id"] = json!(st.id);
        card["type"] = json!("artist");
        card["title"] = json!(name);
        card
    })
}

fn show_artist(w: &AppWindow, page: Value) {
    let header = page["header"].clone();
    if header.is_null() {
        set_state(w, 2);
        return;
    }
    if page["copy"] == true {
        toast::push(&tr("offlineCopy"), Tone::Info);
    }
    let sections = page["sections"].as_array().cloned().unwrap_or_default();
    // strona z ostatniego otwarcia już stoi, a sieć zwykle potwierdza ją bez zmian
    let again = ST.with(|st| {
        let st = st.borrow();
        (st.state == 1).then(|| st.header == header && st.raw == sections)
    });
    if again == Some(true) {
        return;
    }
    let top_title = s(&header, "songsTitle");
    let avatar = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.raw = sections;
        st.top_title = top_title.clone();
        // baner to to samo zdjęcie, więc bez niego YouTube nie ma żadnego
        if s(&header, "banner").is_empty() && s(&st.avatar, "cover").starts_with(cover_cache::ARTIST) {
            st.avatar["cover"] = "".into();
        }
        st.avatar.clone()
    });
    let (top, sections) = kept();
    let b = w.global::<Browse>();
    let name = Some(s(&header, "name"))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| s(&avatar, "title"));
    let subs = s(&header, "subscribers");
    let meta: Vec<String> = [
        (!subs.is_empty()).then(|| tr("artistSubscribers").replace("{n}", &subs)),
        Some(s(&header, "listeners")).filter(|l| !l.is_empty()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let channel = header["channelId"].as_str().unwrap_or("").to_string();
    b.set_name(name.as_str().into());
    b.set_meta(meta.join(" • ").into());
    let seq = ST.with(|st| st.borrow().seq);
    zp::rt::spawn_blocking(move || {
        let yours = crate::own::of_artist(&name);
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) == seq {
                with_window(|w| w.global::<Browse>().set_yours(yours.into()));
            }
        });
    });
    let about = s(&header, "description");
    let lead: Vec<&str> = about.lines().filter(|l| !l.trim().is_empty()).collect();
    b.set_about_lead(lead.join("\n").into());
    b.set_about(about.into());
    b.set_can_play(header["songsId"].is_string() || !top.is_empty());
    b.set_radio(header["radioId"].is_string());
    b.set_channel(!channel.is_empty());
    b.set_subscribed(crate::collection::saved(
        &channel,
        header["subscribed"].as_bool().unwrap_or(false),
    ));
    b.set_busy(false);
    b.set_concerts(!channel.is_empty() && !s(&header, "name").is_empty());
    b.set_top_title(top_title.as_str().into());
    b.set_show_all(header["songsId"].is_string());
    b.set_has_avatar(has_cover(&avatar));
    set_top(top);
    let banner = s(&header, "banner");
    let old_banner = ST.with(|st| s(&std::mem::replace(&mut st.borrow_mut().header, header), "banner"));
    sync_pin(w);
    set_shelves(sections);
    set_state(w, 1);
    if again.is_some() {
        for i in 0..SECTIONS.with(|m| m.row_count()) {
            refresh(w, i);
        }
    }
    let scale = w.window().scale_factor();
    fetch_top_covers((44.0 * scale).round() as u32, seq);
    if !banner.is_empty() && banner != old_banner {
        fetch_banner(banner, seq);
    }
}

// kafelek wykonawcy z „Ostatnio słuchane” (`video`) niesie okładkę utworu, nie jego zdjęcie
fn has_cover(card: &Value) -> bool {
    card["video"].is_null() && ["cover", "coverLarge", "coverSmall"].iter().any(|k| !s(card, k).is_empty())
}

/// Karta strony wykonawcy; z odnośnika przychodzi bez zdjęcia, więc dostaje to z jego kanału.
fn with_photo(card: Value, id: &str) -> Value {
    if has_cover(&card) || !id.starts_with("UC") {
        return card;
    }
    let mut own = json!({ "id": id, "type": "artist", "title": s(&card, "title") });
    own["cover"] = covers::url(&own, Size::Big).into();
    own
}

// clamp(72px, 9vw, 120px)
fn clamp_av(w: &AppWindow) -> f32 {
    let vw = w
        .window()
        .size()
        .to_logical(w.window().scale_factor())
        .width;
    (vw * 0.09).clamp(72.0, 120.0)
}

fn fetch_avatar(avatar: &Value, px: u32, seq: u64) {
    avatar_from(covers::url(avatar, Size::Big), px, seq);
}

fn avatar_from(url: String, px: u32, seq: u64) {
    zp::rt::spawn(async move {
        let (bytes, lost) = covers::get(covers::cache_px(px), url.clone()).await;
        let fit = zp::rt::heavy(move || bytes.and_then(|b| covers::fit(&b, px, px, 1.0))).await;
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) != seq {
                return;
            }
            with_window(|w| {
                let b = w.global::<Browse>();
                let img = match fit.ok().flatten() {
                    Some(buf) => buf,
                    // zdjęcie z karty jest lepsze niż zastępcza nuta
                    None if b.get_avatar_loaded() => return,
                    None => covers::stub(px, px),
                };
                b.set_avatar(Image::from_rgb8(img));
                b.set_avatar_loaded(true);
            });
            if lost {
                covers::later(move || {
                    if ST.with(|st| st.borrow().seq) == seq {
                        avatar_from(url, px, seq);
                    }
                });
            }
        });
    });
}

fn fetch_top_covers(px: u32, seq: u64) {
    let ready: Vec<bool> = TOP.with(|m| m.iter().map(|r| r.has_cover).collect());
    let urls: Vec<String> = ST.with(|st| {
        st.borrow()
            .top
            .iter()
            .map(|t| covers::url(t, Size::Small))
            .collect()
    });
    for (i, url) in urls.into_iter().enumerate().filter(|(i, _)| !ready[*i]) {
        let id = TOP.with(|m| m.row_data(i).map(|r| r.id)).unwrap_or_default().to_string();
        fetch_top(url, id, px, seq);
    }
}

fn fetch_top(url: String, id: String, px: u32, seq: u64) {
    covers::thumb(url.clone(), px, move |img, lost| {
        if ST.with(|st| st.borrow().seq) != seq {
            return;
        }
        TOP.with(|m| {
            // ukrycie innego utworu mogło przesunąć wiersze, zanim okładka doszła
            if let Some((i, mut r)) = m.iter().enumerate().find(|(_, r)| r.id == id) {
                (r.cover, r.has_cover) = (img, true);
                m.set_row_data(i, r);
            }
        });
        if lost {
            covers::later(move || {
                if ST.with(|st| st.borrow().seq) == seq {
                    fetch_top(url, id, px, seq);
                }
            });
        }
    });
}

/// Baner w rozmiarze ekranu: plik do 2560 px z pamięci podręcznej, kadr liczy `fit_banner`.
fn fetch_banner(url: String, seq: u64) {
    zp::rt::spawn(async move {
        let Ok(bytes) = cover_cache::get(2560, url).await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) != seq {
                return;
            }
            ST.with(|st| st.borrow_mut().banner = Some(Rc::new(bytes)));
            with_window(fit_banner);
        });
    });
}

/// Kadr wypełnia kartę, w pionie od 30% wysokości zdjęcia; zmiana rozmiaru liczy go od nowa.
fn fit_banner(w: &AppWindow) {
    let scale = w.window().scale_factor();
    let (bytes, (hw, hh), seq) = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.fit_seq += 1;
        (st.banner.clone(), st.hero, st.fit_seq)
    });
    let Some(bytes) = bytes.filter(|_| hw > 1.0 && hh > 1.0) else {
        return;
    };
    let (pw, ph) = ((hw * scale).round() as u32, (hh * scale).round() as u32);
    let bytes = (*bytes).clone();
    zp::rt::spawn(async move {
        let job = move || banner_pixels(&bytes, pw, ph);
        let Ok(Some(buf)) = zp::rt::heavy(job).await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().fit_seq) != seq {
                return;
            }
            with_window(|w| {
                let b = w.global::<Browse>();
                b.set_banner(Image::from_rgb8(buf));
                b.set_has_banner(true);
            });
        });
    });
}

fn banner_pixels(
    bytes: &[u8],
    w: u32,
    h: u32,
) -> Option<slint::SharedPixelBuffer<slint::Rgb8Pixel>> {
    let img = image::load_from_memory(bytes).ok()?.into_rgb8();
    let (iw, ih) = img.dimensions();
    if w == 0 || h == 0 || iw == 0 || ih == 0 {
        return None;
    }
    let k = (w as f32 / iw as f32).max(h as f32 / ih as f32);
    let cw = ((w as f32 / k).round() as u32).clamp(1, iw);
    let ch = ((h as f32 / k).round() as u32).clamp(1, ih);
    let y = ((ih - ch) as f32 * 0.3).round() as u32;
    let out = cover_cache::scaled(&img, ((iw - cw) / 2, y, cw, ch), w, h);
    Some(slint::SharedPixelBuffer::clone_from_slice(
        out.as_raw(),
        w,
        h,
    ))
}

/// Półki w podanej kolejności; te, które już stały na stronie, zachowują układ, stronę pagera i okładki.
fn set_shelves(sections: Vec<Value>) {
    let mut data: Vec<ShelfData> = sections
        .iter()
        .filter(|x| x["items"].as_array().is_some_and(|i| !i.is_empty()))
        .map(|x| {
            let items = x["items"].as_array().cloned().unwrap_or_default();
            ShelfData {
                title: s(x, "title"),
                strap: zp::i18n::upper(&s(x, "strapline")),
                more: x["more"].clone(),
                video: x["layout"] != "list" && crate::home::is_video(&items),
                grid: x["layout"] == "grid",
                list: x["layout"] == "list",
                items,
                start: 0,
                cols: 0,
                thumb: 0.0,
                reach: true,
                epoch: 0,
                dir: 0,
                page: Rc::new(VecModel::default()),
                rows: Rc::new(VecModel::default()),
                songs: Rc::new(VecModel::default()),
            }
        })
        .collect();
    let same = ST.with(|st| {
        let mut st = st.borrow_mut();
        for new in &mut data {
            if let Some(o) = st.shelves.iter().find(|o| o.title == new.title && (o.grid, o.list) == (new.grid, new.list)) {
                (new.start, new.cols, new.thumb, new.reach, new.epoch) = (o.start, o.cols, o.thumb, o.reach, o.epoch);
                (new.page, new.rows, new.songs) = (o.page.clone(), o.rows.clone(), o.songs.clone());
            }
        }
        let same = data.len() == st.shelves.len() && data.iter().zip(&st.shelves).all(|(a, b)| a.title == b.title);
        st.shelves = data;
        same
    });
    if !same {
        let rows: Vec<Section> = ST.with(|st| st.borrow().shelves.iter().map(section_of).collect());
        SECTIONS.with(|m| m.set_vec(rows));
    }
}

fn section_of(s: &ShelfData) -> Section {
    let (total, per) = s.steps();
    Section {
        grid: s.grid,
        list: s.list,
        shelf: Shelf {
            title: s.title.as_str().into(),
            strap: s.strap.as_str().into(),
            more: !s.more.is_null(),
            video: s.video,
            page: ModelRc::from(s.page.clone()),
            can_prev: s.start > 0,
            can_next: per > 0 && s.start + per < total,
            epoch: s.epoch,
            dir: s.dir,
            pinned: false,
        },
        rows: ModelRc::from(s.rows.clone()),
        songs: ModelRc::from(s.songs.clone()),
        cols: per as i32,
    }
}

pub(crate) fn card_of(t: &Value, cover: Option<Image>, video: bool) -> Card {
    let kind = t["type"].as_str().unwrap_or("");
    Card {
        id: t["id"].as_str().unwrap_or("").into(),
        title: t["title"].as_str().unwrap_or("").into(),
        sub: crate::home::sub_of(t).into(),
        explicit: t["explicit"].as_bool().unwrap_or(false),
        has_cover: cover.is_some(),
        cover: cover.unwrap_or_default(),
        round: kind == "artist" || kind == "profile",
        wide: video || is_wide(t),
    }
}

fn is_wide(t: &Value) -> bool {
    t["cover"]
        .as_str()
        .is_some_and(|c| c.contains("i.ytimg.com/vi/"))
}

// miniatura w pikselach ekranu i powiększenie, które wycina pasy z teledysku w półce mieszanej
fn cover_key(s: &ShelfData, t: &Value, scale: f32) -> CoverKey {
    if s.list {
        let px = (50.0 * scale).round() as u32;
        return (covers::url(t, Size::Small), px, px, 100);
    }
    let w = (s.thumb * scale).round().max(1.0) as u32;
    let (h, zoom) = match (s.video, is_wide(t)) {
        (true, _) => ((w as f32 * 9.0 / 16.0).round() as u32, 1.0),
        (false, wide) => (w, if wide { 1.34 } else { 1.0 }),
    };
    let size = if scale >= 2.0 {
        Size::Big
    } else {
        Size::Medium
    };
    (covers::url(t, size), w, h, (zoom * 100.0) as u32)
}

// widoczne pozycje półki: strona pagera albo cała siatka
fn shown(s: &ShelfData) -> std::ops::Range<usize> {
    if s.grid {
        return 0..s.items.len();
    }
    let per = s.steps().1 * if s.list { LIST_ROWS } else { 1 };
    let from = s.at(0).min(s.items.len());
    from..(from + per).min(s.items.len())
}

/// Karty widocznej strony półki `i` do modelu i okładki tylko dla nich; reszta okładek zwalnia pamięć.
fn refresh(w: &AppWindow, i: usize) {
    let scale = w.window().scale_factor();
    let mut wanted = Vec::new();
    let row = ST.with(|st| {
        let mut st = st.borrow_mut();
        let St {
            shelves, covers, ..
        } = &mut *st;
        let s = shelves.get_mut(i)?;
        if s.cols == 0 {
            return None;
        }
        if !s.grid {
            let (total, per) = s.steps();
            s.start = s.start.min(total.saturating_sub(per));
        }
        let mut cover = |t: &Value| {
            let key = cover_key(s, t, scale);
            let img = covers::sized(covers, &key).filter(|_| s.reach);
            if s.reach && !covers.contains_key(&key) {
                wanted.push(key);
            }
            img
        };
        if s.list {
            let songs = s.items[shown(s)].iter().map(|t| crate::explore::item_of(t, cover(t)));
            crate::explore::put(&s.songs, songs.collect());
            return Some(section_of(s));
        }
        let cards: Vec<Card> = s.items[shown(s)].iter().map(|t| card_of(t, cover(t), s.video)).collect();
        if s.grid {
            let rows: Vec<BrowseRow> = cards
                .chunks(s.cols)
                .enumerate()
                .map(|(r, c)| BrowseRow {
                    start: (r * s.cols) as i32,
                    cards: ModelRc::new(VecModel::from(c.to_vec())),
                })
                .collect();
            s.rows.set_vec(rows);
        } else {
            crate::explore::put(&s.page, cards);
        }
        Some(section_of(s))
    });
    if let Some(row) = row {
        SECTIONS.with(|m| {
            if i < m.row_count() {
                m.set_row_data(i, row);
            }
        });
    }
    for key in wanted {
        fetch_cover(key);
    }
    prune(scale);
}

fn prune(scale: f32) {
    ST.with(|st| {
        let mut st = st.borrow_mut();
        let keep: HashSet<CoverKey> = st
            .shelves
            .iter()
            .filter(|s| s.reach)
            .flat_map(|s| s.items[shown(s)].iter().map(|t| cover_key(s, t, scale)))
            .collect();
        covers::keep(&mut st.covers, &keep);
    });
}

fn fetch_cover(key: CoverKey) {
    if !ST.with(|st| st.borrow_mut().pending.insert(key.clone())) {
        return;
    }
    let seq = ST.with(|st| st.borrow().seq);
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
            let live = ST.with(|st| {
                let mut st = st.borrow_mut();
                st.pending.remove(&key);
                st.seq == seq
            });
            let Some(buf) = buf.filter(|_| live) else {
                return;
            };
            ST.with(|st| {
                st.borrow_mut()
                    .covers
                    .insert(key.clone(), Image::from_rgb8(buf))
            });
            with_window(|w| {
                place(w, &key);
                if ST.with(|st| st.borrow().pending.is_empty()) {
                    prune(w.window().scale_factor());
                }
            });
            if lost {
                covers::later(move || {
                    if ST.with(|st| st.borrow().seq == seq && st.borrow().covers.contains_key(&key)) {
                        fetch_cover(key);
                    }
                });
            }
        });
    });
}

// okładka doszła: podstawia ją w widocznych kartach, które na nią czekają
fn place(w: &AppWindow, key: &CoverKey) {
    let scale = w.window().scale_factor();
    ST.with(|st| {
        let st = st.borrow();
        let Some(img) = st.covers.get(key) else {
            return;
        };
        for s in st.shelves.iter().filter(|s| s.reach) {
            for (j, t) in s.items[shown(s)].iter().enumerate() {
                if cover_key(s, t, scale) != *key {
                    continue;
                }
                if s.list {
                    if let Some(mut song) = s.songs.row_data(j) {
                        (song.cover, song.has_cover) = (img.clone(), true);
                        s.songs.set_row_data(j, song);
                    }
                    continue;
                }
                let (model, at) = match s.grid {
                    true => (s.rows.row_data(j / s.cols).map(|r| r.cards), j % s.cols),
                    false => (Some(ModelRc::from(s.page.clone())), j),
                };
                let Some(model) = model else { continue };
                if let Some(mut card) = model.row_data(at) {
                    card.cover = img.clone();
                    card.has_cover = true;
                    model.set_row_data(at, card);
                }
            }
        }
    });
}

/// Półka zbliżyła się do okna albo od niego oddaliła, więc jej okładki się wczytują albo zwalniają pamięć.
fn on_reach(i: usize, on: bool) {
    let changed = ST.with(|st| {
        let mut st = st.borrow_mut();
        let s = st.shelves.get_mut(i);
        s.is_some_and(|s| std::mem::replace(&mut s.reach, on) != on)
    });
    if changed {
        with_window(|w| refresh(w, i));
    }
}

fn on_layout(i: usize, cols: usize, thumb: f32) {
    let changed = ST.with(|st| {
        let mut st = st.borrow_mut();
        let s = st.shelves.get_mut(i)?;
        // zob. home::on_layout
        let same = s.cols == cols && s.thumb > 0.0;
        let changed = !same || (s.thumb - thumb).abs() > 0.01;
        s.cols = cols;
        s.thumb = thumb;
        changed.then_some(same)
    });
    let Some(same) = changed else { return };
    let fit = move || with_window(|w| refresh(w, i));
    if same {
        crate::stretch::settle(("browse", i), fit);
    } else {
        fit();
    }
}

fn on_page(i: usize, delta: i32) {
    let moved = ST.with(|st| {
        let mut st = st.borrow_mut();
        let Some(s) = st.shelves.get_mut(i) else {
            return false;
        };
        let (total, per) = s.steps();
        let next = crate::rows::turn(s.start, delta, per, total);
        if next == s.start {
            return false;
        }
        s.start = next;
        s.epoch += 1;
        s.dir = delta.signum();
        true
    });
    if moved {
        with_window(|w| refresh(w, i));
    }
}

/// Karta półki (siatka liczy od zera, karuzela od pierwszej widocznej) i wiersz „Najpopularniejsze” dla menu utworu.
pub fn track_at(i: usize, j: usize) -> Option<Value> {
    ST.with(|st| {
        let st = st.borrow();
        let s = st.shelves.get(i)?;
        s.items.get(s.at(j)).cloned()
    })
}

pub fn top_at(i: usize) -> Option<Value> {
    ST.with(|st| st.borrow().top.get(i).cloned())
}

fn on_open(i: usize, j: usize, play: bool) {
    let picked = ST.with(|st| {
        let st = st.borrow();
        let s = st.shelves.get(i)?;
        Some((s.items.get(s.at(j))?.clone(), s.items.clone(), s.title.clone()))
    });
    if let Some((t, list, title)) = picked {
        crate::play::row(&t, &list, &title, play);
    }
}

/// „Więcej” prowadzi do nastrojów, do playlisty (VL…) albo do kolejnej strony browse.
pub fn shelf_more(title: &str, more: &Value) {
    let Some(id) = more["browseId"].as_str() else {
        return;
    };
    if id == "FEmusic_moods_and_genres" {
        with_window(|w| w.global::<Nav>().invoke_go("moods-genres".into()));
        return;
    }
    let list = id.starts_with("VL");
    let id = match more["params"].as_str() {
        Some(p) if !list => format!("{id}::{p}"),
        _ => id.to_string(),
    };
    let card = json!({ "id": id, "type": "playlist", "title": title, "artist": "", "cover": "" });
    let tab = if list { "collection" } else { "browse" };
    crate::play::open_page(format!("{tab}:{id}"), Some(card));
}

fn on_more(i: usize) {
    let picked = ST.with(|st| {
        let st = st.borrow();
        let s = st.shelves.get(i)?;
        Some((s.title.clone(), s.more.clone()))
    });
    if let Some((title, more)) = picked {
        shelf_more(&title, &more);
    }
}

fn artist_play(mode: &str) {
    let (avatar, header, top_title, top) = ST.with(|st| {
        let st = st.borrow();
        let avatar = match st.avatar.is_null() {
            true => json!({ "id": st.id }),
            false => st.avatar.clone(),
        };
        (
            avatar,
            st.header.clone(),
            st.top_title.clone(),
            st.top.clone(),
        )
    });
    let sections = [json!({ "title": top_title, "items": top })];
    crate::play::artist_from(&avatar, &header, &sections, mode);
}

/// „Pokaż wszystkie” otwiera listę utworów wykonawcy jako kolekcję.
fn all_songs() {
    let (header, avatar) = ST.with(|st| {
        let st = st.borrow();
        (st.header.clone(), st.avatar.clone())
    });
    let Some(songs) = header["songsId"].as_str() else {
        return;
    };
    let name = Some(s(&header, "name"))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| s(&avatar, "title"));
    let card = json!({ "id": songs, "type": "playlist", "title": name, "artist": name,
        "cover": avatar["cover"], "coverSmall": avatar["coverSmall"], "coverLarge": avatar["coverLarge"] });
    crate::play::open_page(format!("collection:{songs}"), Some(card));
}

fn open_top(i: usize, toggle: bool) {
    if toggle {
        with_window(|w| w.global::<Now>().invoke_action("toggle-play".into()));
        return;
    }
    let picked = ST.with(|st| {
        let st = st.borrow();
        Some((st.top.get(i)?.clone(), st.top.clone(), st.top_title.clone()))
    });
    if let Some((t, list, title)) = picked {
        crate::play::row(&t, &list, &title, false);
    }
}

fn subscribe() {
    let (header, avatar) = ST.with(|st| {
        let st = st.borrow();
        (st.header.clone(), st.avatar.clone())
    });
    let Some(channel) = header["channelId"].as_str().map(str::to_string) else {
        return;
    };
    let was = with_window_get(|w| w.global::<Browse>().get_subscribed()).unwrap_or(false);
    let name = Some(s(&header, "name"))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| s(&avatar, "title"));
    let mut item = avatar.clone();
    // karta prowadzi na stronę wykonawcy, bo strona samego kanału nie ma jego radia
    item["id"] = json!(ST.with(|st| st.borrow().id.clone()));
    if s(&item, "cover").is_empty() {
        item["cover"] = header["banner"].clone();
    }
    item["type"] = json!("artist");
    item["title"] = json!(name);
    with_window(|w| {
        let b = w.global::<Browse>();
        b.set_subscribed(!was);
        b.set_busy(true);
    });
    let seq = ST.with(|st| st.borrow().seq);
    crate::collection::save(channel, !was, item, move |ok| {
        if ST.with(|st| st.borrow().seq) != seq {
            return;
        }
        with_window(|w| {
            let b = w.global::<Browse>();
            b.set_busy(false);
            if !ok {
                b.set_subscribed(was);
            }
        });
    });
}

fn with_window_get<T>(f: impl FnOnce(&AppWindow) -> T) -> Option<T> {
    WINDOW.with(|w| w.borrow().upgrade()).map(|w| f(&w))
}

// tylko strona w przeglądarce: API koncertów wymagają umowy albo odpytywania w tle
fn concerts() {
    let name = ST.with(|st| s(&st.borrow().header, "name"));
    let mut q = String::new();
    for b in name.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                q.push(b as char)
            }
            _ => q.push_str(&format!("%{b:02X}")),
        }
    }
    let url = format!("https://www.songkick.com/search?type=initial&query={q}");
    if let Err(e) = open::that_detached(url) {
        zp::diag::warn(format!("[app] concerts: {e}"));
    }
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let b = w.global::<Browse>();
    b.set_sections(ModelRc::from(SECTIONS.with(Rc::clone)));
    b.set_top(ModelRc::from(TOP.with(Rc::clone)));
    b.on_reach(|i, on| on_reach(i.max(0) as usize, on));
    b.on_layout(|i, cols, thumb| on_layout(i.max(0) as usize, cols.max(1) as usize, thumb));
    b.on_page(|i, d| on_page(i.max(0) as usize, d));
    b.on_open(|i, j, play| on_open(i.max(0) as usize, j.max(0) as usize, play));
    b.on_more_of(|i| on_more(i.max(0) as usize));
    b.on_play(|mode| artist_play(mode.as_str()));
    b.on_all_songs(all_songs);
    b.on_open_top(|i, toggle| open_top(i.max(0) as usize, toggle));
    b.on_subscribe(subscribe);
    b.on_concert(concerts);
    b.on_pin(|| crate::library::pin_and_tell(&artist_card()));
    b.on_radio_many(|| with_window(|w| crate::artist_radio::open(w, vec![artist_card()])));
    b.on_copy_link(|| {
        let id = ST.with(|st| st.borrow().id.clone());
        crate::collection::copy_link(&match id.strip_prefix("spotify:artist:") {
            Some(a) => format!("https://open.spotify.com/artist/{a}"),
            None => format!("https://music.youtube.com/channel/{id}"),
        });
    });
    b.on_retry(|| {
        with_window(|w| {
            let id = ST.with(|st| st.borrow().id.clone());
            load(w, id);
        })
    });
    let weak = w.as_weak();
    b.on_downloads(move || {
        if let Some(w) = weak.upgrade() {
            w.global::<Nav>().invoke_go("downloads".into());
        }
    });
    b.on_hero_size(|hw, hh| {
        let old = ST.with(|st| std::mem::replace(&mut st.borrow_mut().hero, (hw, hh)));
        if (old.0 - hw).abs() > 0.5 || (old.1 - hh).abs() > 0.5 {
            // przeciąganie krawędzi okna: dekodujemy baner 2560 px dopiero, gdy rozmiar stanie
            let seq = ST.with(|st| {
                let mut st = st.borrow_mut();
                st.fit_seq += 1;
                st.fit_seq
            });
            slint::Timer::single_shot(std::time::Duration::from_millis(120), move || {
                if ST.with(|st| st.borrow().fit_seq) == seq {
                    with_window(fit_banner);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_with_params_is_a_grid() {
        assert!(is_artist("UCabc"));
        assert!(!is_artist("UCabc::params"));
        assert!(!is_artist("MPADUCabc"));
    }

    #[test]
    fn list_pages_by_columns_and_keeps_its_page_after_refilter() {
        let items = |n: usize| (0..n).map(|i| json!({ "id": format!("t{i}"), "type": "track", "title": "x" })).collect::<Vec<_>>();
        let page = |n: usize| vec![json!({ "title": "Covers", "layout": "list", "items": items(n) })];
        set_shelves(page(18));
        ST.with(|st| {
            let s = &mut st.borrow_mut().shelves[0];
            (s.cols, s.start) = (2, 3);
            assert_eq!(s.steps(), (5, 2));
            assert_eq!(shown(s), 12..18);
            assert_eq!(s.at(1), 13);
        });
        set_shelves(page(15));
        ST.with(|st| {
            let st = st.borrow();
            assert_eq!((st.shelves[0].cols, st.shelves[0].start), (2, 3));
            assert_eq!(shown(&st.shelves[0]), 12..15);
        });
    }

    #[test]
    fn banner_keeps_upper_part() {
        let mut img = image::RgbImage::from_pixel(100, 100, image::Rgb([0, 0, 0]));
        for x in 0..100 {
            img.put_pixel(x, 20, image::Rgb([255, 255, 255]));
        }
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        // kadr 100×50 zaczyna się od 30% nadmiaru wysokości, czyli od wiersza 15
        let out = banner_pixels(&png, 100, 50).unwrap();
        assert_eq!(out.as_slice()[5 * 100].r, 255);
    }
}
