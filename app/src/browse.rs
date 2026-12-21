// Strona browse w oknie natywnym: openBrowsePage z useBrowse.ts, ArtistView i półki strony „Więcej” z FeedView.
use crate::covers::{self, Size};
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Browse, BrowseRow, Card, Nav, Now, Section, Shelf, Song};
use serde_json::{json, Value};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use zenith_player_lib::{self as zp, cover_cache, innertube};

type CoverKey = (String, u32, u32, u32);

struct ShelfData {
    title: String,
    strap: String,
    more: Value,
    items: Vec<Value>,
    video: bool,
    grid: bool,
    start: usize,
    cols: usize,
    thumb: f32,
    epoch: i32,
    dir: i32,
    page: Rc<VecModel<Card>>,
    rows: Rc<VecModel<BrowseRow>>,
}

#[derive(Default)]
struct St {
    id: String,
    seq: u64,
    // 0 szkielet, 1 gotowe, 2 błąd; jak Browse.state
    state: i32,
    avatar: Value,
    header: Value,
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
    static ST: RefCell<St> = RefCell::default();
    static SECTIONS: Rc<VecModel<Section>> = Rc::new(VecModel::default());
    static TOP: Rc<VecModel<Song>> = Rc::new(VecModel::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
}

/// Własne odtworzenia doszły z bazy.
pub fn own_ready() {
    TOP.with(|m| crate::own::fill(m));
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
    id.starts_with("UC") && !id.contains("::")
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
    b.set_has_banner(false);
    b.set_banner(Image::default());
    b.set_avatar_loaded(false);
    b.set_avatar(Image::default());
    b.set_top_rev(b.get_top_rev() + 1);
    SECTIONS.with(|m| m.set_vec(Vec::new()));
    TOP.with(|m| m.set_vec(Vec::new()));
    let title = s(&card, "title");
    zp::rt::spawn(async move {
        let page = match artist {
            true => innertube::artist_native(id.clone()).await,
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
                    zp::diag::warn(format!("[native] browse: {e}"));
                    toast::push(&tr("playlistOpenFailed"), Tone::Error);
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
    set_shelves(sections);
    set_state(w, 1);
}

fn show_artist(w: &AppWindow, page: Value) {
    let header = page["header"].clone();
    if header.is_null() {
        set_state(w, 2);
        return;
    }
    let mut sections = page["sections"].as_array().cloned().unwrap_or_default();
    let top_title = s(&header, "songsTitle");
    let at = sections
        .iter()
        .position(|x| !top_title.is_empty() && s(x, "title") == top_title);
    let top = at
        .map(|i| {
            sections.remove(i)["items"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let avatar = ST.with(|st| st.borrow().avatar.clone());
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
    b.set_about(s(&header, "description").into());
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
    let has_avatar = ["cover", "coverLarge", "coverSmall"]
        .iter()
        .any(|k| !s(&avatar, k).is_empty());
    b.set_has_avatar(has_avatar);
    let rows: Vec<Song> = top
        .iter()
        .enumerate()
        .map(|(i, t)| crate::collection::song(t, i + 1))
        .collect();
    TOP.with(|m| m.set_vec(rows));
    let banner = s(&header, "banner");
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.header = header;
        st.top = top;
        st.top_title = top_title;
    });
    set_shelves(sections);
    set_state(w, 1);
    let scale = w.window().scale_factor();
    let seq = ST.with(|st| st.borrow().seq);
    if has_avatar {
        fetch_avatar(&avatar, (clamp_av(w) * scale).round() as u32, seq);
    }
    fetch_top_covers((44.0 * scale).round() as u32, seq);
    if !banner.is_empty() {
        fetch_banner(banner, seq);
    }
}

// .artist-hero-avatar: clamp(72px, 9vw, 120px)
fn clamp_av(w: &AppWindow) -> f32 {
    let vw = w
        .window()
        .size()
        .to_logical(w.window().scale_factor())
        .width;
    (vw * 0.09).clamp(72.0, 120.0)
}

fn fetch_avatar(avatar: &Value, px: u32, seq: u64) {
    let url = covers::url(avatar, Size::Big);
    zp::rt::spawn(async move {
        let bytes = cover_cache::get(covers::cache_px(px), url).await.ok();
        let fitted = move || {
            let fit = bytes.and_then(|b| covers::fit(&b, px, px, 1.0));
            fit.unwrap_or_else(|| covers::stub(px, px))
        };
        let Ok(buf) = zp::rt::spawn_blocking(fitted).await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|st| st.borrow().seq) != seq {
                return;
            }
            with_window(|w| {
                let b = w.global::<Browse>();
                b.set_avatar(Image::from_rgb8(buf));
                b.set_avatar_loaded(true);
            });
        });
    });
}

fn fetch_top_covers(px: u32, seq: u64) {
    let urls: Vec<String> = ST.with(|st| {
        st.borrow()
            .top
            .iter()
            .map(|t| covers::url(t, Size::Small))
            .collect()
    });
    for (i, url) in urls.into_iter().enumerate() {
        zp::rt::spawn(async move {
            let bytes = match url.is_empty() {
                true => None,
                false => cover_cache::get(covers::cache_px(px), url).await.ok(),
            };
            let fitted = move || {
                let fit = bytes.and_then(|b| covers::fit(&b, px, px, 1.0));
                fit.unwrap_or_else(|| covers::stub(px, px))
            };
            let Ok(buf) = zp::rt::spawn_blocking(fitted).await else {
                return;
            };
            let _ = slint::invoke_from_event_loop(move || {
                if ST.with(|st| st.borrow().seq) != seq {
                    return;
                }
                TOP.with(|m| {
                    if let Some(mut r) = m.row_data(i) {
                        (r.cover, r.has_cover) = (Image::from_rgb8(buf), true);
                        m.set_row_data(i, r);
                    }
                });
            });
        });
    }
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

/// object-fit: cover z object-position: center 30% w pikselach karty; zmiana rozmiaru liczy kadr od nowa.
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
        let Ok(Some(buf)) = zp::rt::spawn_blocking(job).await else {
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
    let crop = image::imageops::crop_imm(&img, (iw - cw) / 2, y, cw, ch).to_image();
    let out = image::imageops::resize(&crop, w, h, image::imageops::FilterType::Triangle);
    Some(slint::SharedPixelBuffer::clone_from_slice(
        out.as_raw(),
        w,
        h,
    ))
}

fn set_shelves(sections: Vec<Value>) {
    let data: Vec<ShelfData> = sections
        .iter()
        .filter(|x| x["items"].as_array().is_some_and(|i| !i.is_empty()))
        .map(|x| {
            let items = x["items"].as_array().cloned().unwrap_or_default();
            ShelfData {
                title: s(x, "title"),
                strap: s(x, "strapline").to_uppercase(),
                more: x["more"].clone(),
                video: crate::home::is_video(&items),
                // shortcut: sekcja „list” (kolumny po 4 utwory w FeedCarousel) idzie jako karty, do zmiany z półką-listą
                grid: x["layout"] == "grid",
                items,
                start: 0,
                cols: 0,
                thumb: 0.0,
                epoch: 0,
                dir: 0,
                page: Rc::new(VecModel::default()),
                rows: Rc::new(VecModel::default()),
            }
        })
        .collect();
    let rows: Vec<Section> = data.iter().map(section_of).collect();
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.shelves = data;
        st.covers.clear();
    });
    SECTIONS.with(|m| m.set_vec(rows));
}

fn section_of(s: &ShelfData) -> Section {
    let total = s.items.len();
    Section {
        grid: s.grid,
        shelf: Shelf {
            title: s.title.as_str().into(),
            strap: s.strap.as_str().into(),
            more: !s.more.is_null(),
            video: s.video,
            page: ModelRc::from(s.page.clone()),
            can_prev: s.start > 0,
            can_next: s.cols > 0 && s.start + s.cols < total,
            epoch: s.epoch,
            dir: s.dir,
        },
        rows: ModelRc::from(s.rows.clone()),
    }
}

fn card_of(t: &Value, cover: Option<Image>, video: bool) -> Card {
    let kind = t["type"].as_str().unwrap_or("");
    Card {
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
        0..s.items.len()
    } else {
        s.start..(s.start + s.cols).min(s.items.len())
    }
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
            s.start = s.start.min(s.items.len().saturating_sub(s.cols));
        }
        let cards: Vec<Card> = s.items[shown(s)]
            .iter()
            .map(|t| {
                let key = cover_key(s, t, scale);
                let img = covers.get(&key).cloned();
                if img.is_none() {
                    wanted.push(key);
                }
                card_of(t, img, s.video)
            })
            .collect();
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
            s.page.set_vec(cards);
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
            .flat_map(|s| s.items[shown(s)].iter().map(|t| cover_key(s, t, scale)))
            .collect();
        st.covers.retain(|k, _| keep.contains(k));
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
        let bytes = match url.is_empty() {
            true => None,
            false => cover_cache::get(px, url).await.ok(),
        };
        let fitted = move || {
            let fit = bytes.and_then(|b| covers::fit(&b, cw, ch, zoom as f32 / 100.0));
            fit.unwrap_or_else(|| covers::stub(cw, ch))
        };
        let buf = zp::rt::spawn_blocking(fitted).await.ok();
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
            with_window(|w| place(w, &key));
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
        for s in &st.shelves {
            for (j, t) in s.items[shown(s)].iter().enumerate() {
                if cover_key(s, t, scale) != *key {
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

fn on_layout(i: usize, cols: usize, thumb: f32) {
    let changed = ST.with(|st| {
        let mut st = st.borrow_mut();
        let Some(s) = st.shelves.get_mut(i) else {
            return false;
        };
        let changed = s.cols != cols || (s.thumb - thumb).abs() > 0.01;
        s.cols = cols;
        s.thumb = thumb;
        changed
    });
    if changed {
        with_window(|w| refresh(w, i));
    }
}

fn on_page(i: usize, delta: i32) {
    let moved = ST.with(|st| {
        let mut st = st.borrow_mut();
        let Some(s) = st.shelves.get_mut(i) else {
            return false;
        };
        let max = s.items.len().saturating_sub(s.cols);
        let next = (s.start as i64 + delta as i64).clamp(0, max as i64) as usize;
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
        s.items.get(if s.grid { j } else { s.start + j }).cloned()
    })
    .filter(crate::trackmenu::is_track)
}

pub fn top_at(i: usize) -> Option<Value> {
    ST.with(|st| st.borrow().top.get(i).cloned())
}

fn on_open(i: usize, j: usize, play: bool) {
    let picked = ST.with(|st| {
        let st = st.borrow();
        let s = st.shelves.get(i)?;
        let at = if s.grid { j } else { s.start + j };
        Some((s.items.get(at)?.clone(), s.items.clone(), s.title.clone()))
    });
    if let Some((t, list, title)) = picked {
        crate::play::item(&t, &list, &title, play);
    }
}

/// openShelfMore: „Więcej” prowadzi do nastrojów, do playlisty (VL…) albo do kolejnej strony browse.
pub fn shelf_more(title: &str, more: &Value) {
    let Some(id) = more["browseId"].as_str() else {
        return;
    };
    if id == "FEmusic_moods_and_genres" {
        with_window(|w| w.global::<Nav>().invoke_go("moods_genres".into()));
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

/// showArtistSongs: „Pokaż wszystkie” otwiera listę utworów wykonawcy jako kolekcję.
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
    let card = json!({ "id": songs, "type": "artist", "title": name, "artist": name,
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
        crate::play::item(&t, &list, &title, false);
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
    item["id"] = json!(channel);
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
        zp::diag::warn(format!("[native] concerts: {e}"));
    }
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let b = w.global::<Browse>();
    b.set_sections(ModelRc::from(SECTIONS.with(Rc::clone)));
    b.set_top(ModelRc::from(TOP.with(Rc::clone)));
    b.on_layout(|i, cols, thumb| on_layout(i.max(0) as usize, cols.max(1) as usize, thumb));
    b.on_page(|i, d| on_page(i.max(0) as usize, d));
    b.on_open(|i, j, play| on_open(i.max(0) as usize, j.max(0) as usize, play));
    b.on_more_of(|i| on_more(i.max(0) as usize));
    b.on_play(|mode| artist_play(mode.as_str()));
    b.on_all_songs(all_songs);
    b.on_open_top(|i, toggle| open_top(i.max(0) as usize, toggle));
    b.on_subscribe(subscribe);
    b.on_concert(concerts);
    b.on_copy_link(|| {
        let id = ST.with(|st| st.borrow().id.clone());
        crate::collection::copy_link(&format!("https://music.youtube.com/channel/{id}"));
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
