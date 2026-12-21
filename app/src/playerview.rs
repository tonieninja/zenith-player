// Widok „Co gra” (PlayerView.tsx): okładka i poświata liczone w Ruście, opis, lista Następne z kolejki silnika.
use crate::covers::{self, Size};
use crate::ui::{AppWindow, Nav, Playing, RelRow, UpRow};
use image::RgbImage;
use serde_json::Value;
use slint::{ComponentHandle, Image, Model, ModelRc, SharedPixelBuffer, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use zenith_player_lib as zp;
use zenith_player_lib::{cover_cache, native_audio::headless};

/// UpNextItem pokazuje najwyżej 50 następnych utworów (queue.slice(i + 1, i + 51)).
const UP_NEXT: usize = 50;
/// RelatedPanel: section.items.slice(0, 8).
const REL_PER_SECTION: usize = 8;
const REL_LOADING: i32 = 0;
const REL_FAILED: i32 = 1;
const REL_READY: i32 = 2;
/// filter: blur(28px) na .player-view-cover-glow; obraz rozmycia jest w ćwierci rozdzielczości, Slint go powiększa.
const GLOW_BLUR: f32 = 28.0;
const GLOW_RES: f32 = 0.25;

#[derive(Default)]
struct St {
    id: String,
    rev: u64,
    index: usize,
    // bok okładki, szerokość opisu i rozmiar tytułu w px logicznych
    art: f32,
    meta: f32,
    title_fs: f32,
    src: Option<Rc<RgbImage>>,
    src_url: String,
    up_urls: Vec<String>,
    thumbs: HashMap<String, Image>,
    gen: u64,
    // Powiązane: dla którego utworu, sekcje (tytuł, wszystkie pozycje) i wiersz → (sekcja, pozycja)
    rel_id: String,
    rel_gen: u64,
    rel: Vec<(String, Vec<Value>)>,
    rel_at: Vec<(usize, usize)>,
    rel_urls: Vec<String>,
}

impl St {
    fn prune_thumbs(&mut self) {
        let (up, rel) = (&self.up_urls, &self.rel_urls);
        self.thumbs
            .retain(|url, _| up.contains(url) || rel.contains(url));
    }
}

thread_local! {
    static ST: RefCell<St> = RefCell::new(St::default());
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::new(slint::Weak::default());
    static UP: Rc<VecModel<UpRow>> = Rc::new(VecModel::default());
    static REL: Rc<VecModel<RelRow>> = Rc::new(VecModel::default());
}

fn with_window(f: impl FnOnce(&AppWindow)) {
    if let Some(w) = WINDOW.with(|w| w.borrow().upgrade()) {
        f(&w);
    }
}

fn scale(w: &AppWindow) -> f32 {
    w.window().scale_factor()
}

/// formatTime z utils/playback.ts: m:ss, a od godziny h:mm:ss.
fn time(sec: f64) -> String {
    if !sec.is_finite() || sec <= 0.0 {
        return String::new();
    }
    let s = sec.floor() as u64;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// isVideoTrackId: 11 znaków id YouTube, bez plików z dysku (id z „L”).
pub(crate) fn video_id(id: &str) -> bool {
    track_id(id) && !id.ends_with('L')
}

/// isVideoTrackId: 11 znaków, więc też plik z dysku (10 znaków i „L”).
pub(crate) fn track_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub(crate) fn local_id(id: &str) -> bool {
    track_id(id) && id.ends_with('L')
}

/// Tytuł w najwyżej dwóch wierszach (-webkit-line-clamp: 2): wielokropek staje po ostatnim mieszczącym się słowie.
pub fn clamp_lines(mut lines: Vec<String>, max: usize) -> Vec<String> {
    if lines.len() > max {
        lines.truncate(max);
        lines[max - 1].push('…');
    }
    lines
}

/// Pozycja „Dalej” (kolejka za grającym) dla menu utworu.
pub fn up_at(i: usize) -> Option<Value> {
    let index = ST.with(|s| s.borrow().index);
    headless::with_queue(|q, _| q.get(index + 1 + i).cloned())
}

/// Pozycja „Podobne” dla menu utworu.
pub fn related_at(i: usize) -> Option<Value> {
    ST.with(|s| {
        let s = s.borrow();
        let &(si, j) = s.rel_at.get(i)?;
        s.rel.get(si)?.1.get(j).cloned()
    })
    .filter(crate::trackmenu::is_track)
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    let p = w.global::<Playing>();
    p.set_upnext(ModelRc::from(UP.with(Rc::clone)));
    p.set_related(ModelRc::from(REL.with(Rc::clone)));
    p.on_related_open(|| with_window(related));
    p.on_play_related(|i| {
        let picked = ST.with(|s| {
            let s = s.borrow();
            let &(si, j) = s.rel_at.get(i.max(0) as usize)?;
            let (title, items) = s.rel.get(si)?;
            Some((items.get(j)?.clone(), items.clone(), title.clone()))
        });
        if let Some((t, items, title)) = picked {
            crate::play::item(&t, &items, &title, false);
        }
    });
    p.on_layout(|art, meta, fs| {
        let changed = ST.with(|s| {
            let mut s = s.borrow_mut();
            let art_changed = (s.art - art).abs() > 0.5;
            let text_changed = (s.meta - meta).abs() > 0.5 || (s.title_fs - fs).abs() > 0.01;
            (s.art, s.meta, s.title_fs) = (art, meta, fs);
            (art_changed, text_changed)
        });
        with_window(|w| {
            if changed.0 {
                render_art(w);
            }
            if changed.1 {
                title_lines(w);
            }
        });
    });
    p.on_play_up(|i| {
        let index = ST.with(|s| s.borrow().index);
        headless::jump(index + 1 + i.max(0) as usize);
        crate::player::poke();
    });
    p.on_add_to(|x, y, width, height| {
        let track = headless::current_track();
        with_window(|w| crate::library::add_menu(w, [x, y, width, height], vec![track], |_| {}));
    });
    p.on_action(|a| match a.as_str() {
        "save" => crate::favorites::toggle(),
        "video" | "audio" => crate::video::choose(a == "video"),
        "cinema" => with_window(crate::cinema::toggle),
        _ => {}
    });
}

/// Wołane z każdego odświeżenia paska: nowy utwór albo zmiana kolejki przebudowują widok.
pub fn on_tick(w: &AppWindow, track: &Value) {
    let id = track["id"].as_str().unwrap_or("").to_string();
    let rev = headless::queue_rev();
    let (track_changed, queue_changed) = ST.with(|s| {
        let s = s.borrow();
        (s.id != id, s.rev != rev)
    });
    if track_changed {
        crate::comments::on_track(w, &id);
        crate::favorites::on_track(w, track);
        on_track(w, track, id);
        related(w);
    }
    if track_changed || queue_changed {
        ST.with(|s| s.borrow_mut().rev = rev);
        up_next(w);
        crate::vocals::queue_changed();
    }
}

fn on_track(w: &AppWindow, track: &Value, id: String) {
    let p = w.global::<Playing>();
    p.set_explicit(track["explicit"].as_bool().unwrap_or(false));
    p.set_video_id(video_id(&id));
    let url = covers::url(track, Size::Big);
    let gen = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.id = id;
        s.gen += 1;
        s.gen
    });
    title_lines(w);
    if ST.with(|s| s.borrow().src_url == url && s.borrow().src.is_some()) {
        return;
    }
    if url.is_empty() {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.src = Some(Rc::new(covers::placeholder(240)));
            s.src_url = url;
        });
        render_art(w);
        return;
    }
    // bok 544 px wystarcza, a większą okładkę Slint i tak powiększa dwuliniowo
    zp::rt::spawn(async move {
        let bytes = cover_cache::get(covers::cache_px(544), url.clone())
            .await
            .ok();
        let img = bytes.and_then(|b| Some(image::load_from_memory(&b).ok()?.into_rgb8()));
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|s| s.borrow().gen) != gen {
                return;
            }
            ST.with(|s| {
                let mut s = s.borrow_mut();
                s.src = Some(Rc::new(img.unwrap_or_else(|| covers::placeholder(240))));
                s.src_url = url;
            });
            with_window(render_art);
        });
    });
}

/// Okładka w pikselach ekranu (do 544) i poświata w ćwierci rozdzielczości, liczone poza wątkiem UI.
fn render_art(w: &AppWindow) {
    let (src, art, gen) = ST.with(|s| {
        let s = s.borrow();
        (s.src.clone(), s.art, s.gen)
    });
    let Some(src) = src.filter(|_| art >= 1.0) else {
        return;
    };
    let k = scale(w);
    let px = ((art * k).round() as u32).min(544);
    let gw = (art * 0.84 * k * GLOW_RES).round().max(1.0) as u32;
    let gh = (art * 0.86 * k * GLOW_RES).round().max(1.0) as u32;
    let sigma = GLOW_BLUR * k * GLOW_RES;
    let pad = (3.0 * sigma).ceil() as u32;
    let src = (*src).clone();
    zp::rt::spawn_blocking(move || {
        let art_img = covers::fit_img(&src, px, px, 1.0)
            .map(|i| SharedPixelBuffer::clone_from_slice(i.as_raw(), px, px));
        let glow = covers::glow(&src, gw, gh, 0.3, pad, sigma);
        let q = (px / 4).max(1);
        let soft = covers::soft(&src, q, 6.0 * q as f32 / art);
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|s| s.borrow().gen) != gen {
                return;
            }
            with_window(|w| {
                let p = w.global::<Playing>();
                p.set_has_art(art_img.is_some());
                if let Some(b) = art_img {
                    p.set_art(Image::from_rgb8(b));
                }
                if let Some(b) = soft {
                    p.set_soft(Image::from_rgb8(b));
                }
                p.set_has_glow(glow.is_some());
                if let Some(g) = glow {
                    p.set_glow(Image::from_rgba8(g));
                }
                p.set_glow_pad(pad as f32 / (k * GLOW_RES));
            });
        });
    });
}

fn title_lines(w: &AppWindow) {
    let (meta, fs) = ST.with(|s| (s.borrow().meta, s.borrow().title_fs));
    if meta <= 0.0 || fs <= 0.0 {
        return;
    }
    let track = headless::current_track();
    let title = track["title"].as_str().unwrap_or("");
    w.set_probe_size(fs);
    w.set_probe_weight(800);
    w.set_probe_spacing(-0.03 * fs);
    let lines = crate::home::wrap(title, meta, |t| {
        w.set_probe_text(t.into());
        w.get_probe_w()
    });
    let lines: Vec<slint::SharedString> =
        clamp_lines(lines, 2).into_iter().map(Into::into).collect();
    w.global::<Playing>()
        .set_title_lines(ModelRc::new(VecModel::from(lines)));
}

fn up_next(w: &AppWindow) {
    let (index, tracks) = headless::upcoming(UP_NEXT);
    let urls: Vec<String> = tracks.iter().map(|t| covers::url(t, Size::Small)).collect();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.index = index;
        s.up_urls = urls;
        s.prune_thumbs();
    });
    let rows: Vec<UpRow> = tracks.iter().map(|t| up_row(w, t)).collect();
    UP.with(|m| m.set_vec(rows));
}

/// Wiersz UpNextItem; brakującą miniaturę dociąga w tle.
fn up_row(w: &AppWindow, t: &Value) -> UpRow {
    let url = covers::url(t, Size::Small);
    let cover = ST.with(|s| s.borrow().thumbs.get(&url).cloned());
    if cover.is_none() {
        fetch_thumb(url, (44.0 * scale(w)).round() as u32);
    }
    UpRow {
        title: t["title"].as_str().unwrap_or("").into(),
        artist: t["artist"].as_str().unwrap_or("").into(),
        time: time(
            t["durationSec"]
                .as_f64()
                .or(t["duration"].as_f64())
                .unwrap_or(0.0),
        )
        .into(),
        explicit: t["explicit"].as_bool().unwrap_or(false),
        has_cover: cover.is_some(),
        cover: cover.unwrap_or_default(),
        round: matches!(t["type"].as_str(), Some("artist" | "profile")),
    }
}

/// fetchRelatedForTrack: pobiera przy otwartej zakładce; gotowy wynik dla tego samego utworu zostaje.
fn related(w: &AppWindow) {
    let p = w.global::<Playing>();
    let id = ST.with(|s| s.borrow().id.clone());
    if p.get_tab() != "related" || id.is_empty() {
        return;
    }
    let same = ST.with(|s| s.borrow().rel_id == id);
    if same && p.get_rel_state() != REL_FAILED {
        return;
    }
    let gen = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.rel_id = id.clone();
        s.rel_gen += 1;
        s.rel.clear();
        s.rel_at.clear();
        s.rel_urls.clear();
        s.rel_gen
    });
    REL.with(|m| m.set_vec(Vec::new()));
    p.set_about("".into());
    // plik z dysku nie ma powiązanych w YouTube Music
    if !video_id(&id) {
        p.set_rel_state(REL_READY);
        return;
    }
    p.set_rel_state(REL_LOADING);
    zp::rt::spawn(async move {
        let res = zp::innertube::related_native(id).await;
        let _ = slint::invoke_from_event_loop(move || {
            if ST.with(|s| s.borrow().rel_gen) == gen {
                with_window(|w| show_related(w, res.ok()));
            }
        });
    });
}

fn show_related(w: &AppWindow, data: Option<Value>) {
    let p = w.global::<Playing>();
    let Some(data) = data else {
        p.set_rel_state(REL_FAILED);
        return;
    };
    let rel: Vec<(String, Vec<Value>)> = data["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let items = s["items"].as_array().cloned().unwrap_or_default();
            (s["title"].as_str().unwrap_or("").to_string(), items)
        })
        .filter(|(_, items)| !items.is_empty())
        .collect();
    let at: Vec<(usize, usize)> = rel
        .iter()
        .enumerate()
        .flat_map(|(si, (_, items))| (0..items.len().min(REL_PER_SECTION)).map(move |j| (si, j)))
        .collect();
    let rows: Vec<RelRow> = at
        .iter()
        .map(|&(si, j)| RelRow {
            head: if j == 0 {
                rel[si].0.as_str().into()
            } else {
                "".into()
            },
            first: si == 0,
            item: up_row(w, &rel[si].1[j]),
        })
        .collect();
    let urls = at
        .iter()
        .map(|&(si, j)| covers::url(&rel[si].1[j], Size::Small))
        .collect();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        (s.rel, s.rel_at, s.rel_urls) = (rel, at, urls);
        s.prune_thumbs();
    });
    REL.with(|m| m.set_vec(rows));
    p.set_about(data["about"].as_str().unwrap_or("").into());
    p.set_rel_state(REL_READY);
}

fn fetch_thumb(url: String, px: u32) {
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
        let Ok(buf) = zp::rt::spawn_blocking(fitted).await else {
            return;
        };
        let _ = slint::invoke_from_event_loop(move || {
            let img = Image::from_rgb8(buf);
            ST.with(|s| s.borrow_mut().thumbs.insert(url.clone(), img.clone()));
            let (up, rel) = ST.with(|s| {
                let s = s.borrow();
                let at = |urls: &[String]| -> Vec<usize> {
                    (0..urls.len()).filter(|&i| urls[i] == url).collect()
                };
                (at(&s.up_urls), at(&s.rel_urls))
            });
            UP.with(|m| {
                for i in up {
                    if let Some(mut r) = m.row_data(i) {
                        (r.cover, r.has_cover) = (img.clone(), true);
                        m.set_row_data(i, r);
                    }
                }
            });
            REL.with(|m| {
                for i in rel {
                    if let Some(mut r) = m.row_data(i) {
                        (r.item.cover, r.item.has_cover) = (img.clone(), true);
                        m.set_row_data(i, r);
                    }
                }
            });
        });
    });
}

/// Przycisk w pasku i okładka otwierają widok; drugi klik w przycisk wraca tam, skąd przyszliśmy.
pub fn open(w: &AppWindow) {
    w.global::<Nav>().invoke_go("player".into());
}

pub fn toggle(w: &AppWindow) {
    let nav = w.global::<Nav>();
    if nav.get_tab() == "player" {
        nav.invoke_go("back".into());
    } else {
        nav.invoke_go("player".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_keeps_two_lines_and_times_read_like_the_web() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(clamp_lines(l(&["a b", "c", "d e"]), 2), l(&["a b", "c…"]));
        assert_eq!(clamp_lines(l(&["a"]), 2), l(&["a"]));
        assert_eq!(time(125.9), "2:05");
        assert_eq!(time(3725.0), "1:02:05");
        assert_eq!(time(0.0), "");
        assert!(video_id("K4DyBUG242c"));
        assert!(!video_id("abcdefghijL"));
    }
}
