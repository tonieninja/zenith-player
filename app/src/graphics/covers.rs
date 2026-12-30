use image::RgbImage;
use serde_json::Value;
use slint::{Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use zenith_player_lib::cover_cache;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Small,
    Medium,
    Big,
}

const VIDEO: &str = "https://i.ytimg.com/vi/";

fn faceless(card: &Value) -> Option<String> {
    if !matches!(card["type"].as_str(), Some("artist" | "profile")) {
        return None;
    }
    let video = card["video"].as_str();
    let photo = |u: &str| !u.is_empty() && !u.starts_with("data:") && !u.contains("ytimg.com/vi/");
    if video.is_none() && ["cover", "coverLarge", "coverSmall"].iter().any(|k| card[k].as_str().is_some_and(photo)) {
        return None;
    }
    let channel = ["artistId", "id"].iter().find_map(|k| card[k].as_str().filter(|i| i.starts_with("UC")));
    let of = channel.or(video.filter(|v| !v.is_empty()))?;
    Some(format!("{}{of}", cover_cache::ARTIST))
}

pub fn url(track: &Value, size: Size) -> String {
    if let Some(of) = faceless(track) {
        return of;
    }
    let order: [&str; 3] = match size {
        Size::Big => ["coverLarge", "cover", "coverSmall"],
        Size::Medium => ["cover", "coverLarge", "coverSmall"],
        Size::Small => ["coverSmall", "cover", "coverLarge"],
    };
    let own = order
        .iter()
        .find_map(|k| track[k].as_str().filter(|s| !s.is_empty()));
    let url = match (own, track["id"].as_str()) {
        (Some(u), _) => u.to_string(),
        (None, Some(id)) if zenith_player_lib::live_radio::is_id(id) => String::new(),
        (None, Some(id)) if id.len() == 11 && id.ends_with(['L', 'S']) => {
            format!("{}{id}", cover_cache::LOCAL)
        }
        (None, Some(id)) if id.len() == 11 => {
            let file = if size == Size::Big {
                "hq720"
            } else {
                "mqdefault"
            };
            format!("{VIDEO}{id}/{file}.jpg")
        }
        _ => String::new(),
    };
    if let Some((base, _)) = url.split_once("=w120-h120").filter(|_| size != Size::Small) {
        return format!("{base}=w544-h544-l90-rj");
    }
    if let Some(rest) = url.strip_prefix(VIDEO).filter(|_| size == Size::Big) {
        let id = rest.split('/').next().unwrap_or_default();
        return format!("{VIDEO}{id}/hq720.jpg");
    }
    url
}

pub fn sharper(url: &str) -> String {
    url.replace("=w544-h544", "=w1080-h1080")
}

pub fn cache_px(px: u32) -> u32 {
    match px {
        0..=120 => 120,
        121..=240 => 240,
        241..=480 => 480,
        _ => 544,
    }
}

pub async fn get(px: u32, url: String) -> (Option<Vec<u8>>, bool) {
    if url.is_empty() {
        return (None, false);
    }
    let got = cover_cache::get(px, url).await;
    let lost = matches!(got, Err(502));
    (got.ok(), lost)
}

pub fn thumb(url: String, px: u32, then: impl FnOnce(slint::Image, bool) + Send + 'static) {
    thumb_or(url, px, true, move |img, lost| then(img.unwrap_or_default(), lost));
}

pub fn thumb_or(url: String, px: u32, note: bool, then: impl FnOnce(Option<slint::Image>, bool) + Send + 'static) {
    zenith_player_lib::rt::spawn(async move {
        let (bytes, lost) = get(cache_px(px), url).await;
        let fitted = move || bytes.and_then(|b| fit(&b, px, px, 1.0)).or_else(|| note.then(|| stub(px, px)));
        let Ok(buf) = zenith_player_lib::rt::heavy(fitted).await else { return };
        let _ = slint::invoke_from_event_loop(move || then(buf.map(slint::Image::from_rgb8), lost));
    });
}

const TRIES: u32 = 6;

thread_local! {
    static LOST: RefCell<Vec<Box<dyn FnOnce()>>> = RefCell::default();
    static AGAIN: Timer = Timer::default();
    static LAST: Cell<(u32, Option<Instant>)> = const { Cell::new((0, None)) };
}

pub fn later(again: impl FnOnce() + 'static) {
    LOST.with_borrow_mut(|l| l.push(Box::new(again)));
    let (last, at) = LAST.get();
    let n = attempt(last, at.map(|t| t.elapsed()));
    if n < TRIES {
        let wait = Duration::from_secs(15 << n);
        AGAIN.with(|t| {
            if !t.running() || t.interval() > wait {
                t.start(TimerMode::SingleShot, wait, move || ask(n + 1));
            }
        });
    }
}

fn attempt(last: u32, ago: Option<Duration>) -> u32 {
    if ago.is_some_and(|t| t.as_secs() < 30) { last } else { 0 }
}

fn ask(n: u32) {
    LAST.set((n, Some(Instant::now())));
    LOST.take().into_iter().for_each(|again| again());
}

pub fn online() {
    ask(0);
}

pub fn fit(bytes: &[u8], w: u32, h: u32, zoom: f32) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    let out = fit_img(
        &image::load_from_memory(bytes).ok()?.into_rgb8(),
        w,
        h,
        zoom,
    )?;
    Some(SharedPixelBuffer::clone_from_slice(out.as_raw(), w, h))
}

pub fn fit_img(img: &RgbImage, w: u32, h: u32, zoom: f32) -> Option<RgbImage> {
    let (iw, ih) = img.dimensions();
    if w == 0 || h == 0 || iw == 0 || ih == 0 {
        return None;
    }
    let s = (w as f32 / iw as f32).max(h as f32 / ih as f32) * zoom.max(1.0);
    let cw = ((w as f32 / s).round() as u32).clamp(1, iw);
    let ch = ((h as f32 / s).round() as u32).clamp(1, ih);
    Some(cover_cache::scaled(img, ((iw - cw) / 2, (ih - ch) / 2, cw, ch), w, h))
}

pub type CoverKey = (String, u32, u32, u32);

fn same_shape(a: &CoverKey, b: &CoverKey) -> bool {
    a.0 == b.0 && a.3 == b.3 && (a.1 > a.2) == (b.1 > b.2)
}

pub fn sized<T: Clone>(all: &HashMap<CoverKey, T>, key: &CoverKey) -> Option<T> {
    all.get(key).or_else(|| all.iter().find(|(k, _)| same_shape(k, key)).map(|(_, i)| i)).cloned()
}

pub fn keep<T>(all: &mut HashMap<CoverKey, T>, wanted: &HashSet<CoverKey>) {
    let waiting: Vec<&CoverKey> = wanted.iter().filter(|k| !all.contains_key(*k)).collect();
    all.retain(|k, _| wanted.contains(k) || waiting.iter().any(|w| same_shape(k, w)));
}

pub fn square(img: &RgbImage, px: u32) -> Option<slint::Image> {
    let out = fit_img(img, px, px, 1.0)?;
    Some(slint::Image::from_rgb8(SharedPixelBuffer::clone_from_slice(out.as_raw(), px, px)))
}

static EMPTY: std::sync::Mutex<(u32, u32)> = std::sync::Mutex::new((0x161821, 0x6b7280));
type Stub = (u32, u32, SharedPixelBuffer<Rgb8Pixel>);
static STUBS: std::sync::Mutex<Vec<Stub>> = std::sync::Mutex::new(Vec::new());

pub fn dress_empty(own: Option<(u32, u32)>) {
    let own = own.unwrap_or((0x161821, 0x6b7280));
    let mut now = EMPTY.lock().unwrap_or_else(|e| e.into_inner());
    if *now != own {
        *now = own;
        STUBS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

pub fn placeholder(px: u32) -> RgbImage {
    use resvg::{tiny_skia, usvg};
    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" fill="#TLO"/><g transform="translate(32 32) scale(1.5)" fill="none" stroke="#NUTA" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></g></svg>"##;
    let (back, note) = *EMPTY.lock().unwrap_or_else(|e| e.into_inner());
    let svg = SVG.replace("TLO", &format!("{back:06x}")).replace("NUTA", &format!("{note:06x}"));
    let px = px.max(1);
    let mut map = tiny_skia::Pixmap::new(px, px).expect("bok > 0");
    if let Ok(tree) = usvg::Tree::from_str(&svg, &usvg::Options::default()) {
        let k = px as f32 / 100.0;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(k, k),
            &mut map.as_mut(),
        );
    }
    RgbImage::from_fn(px, px, |x, y| {
        let p = map.pixel(x, y).map(|p| p.demultiply());
        p.map_or(image::Rgb([(back >> 16) as u8, (back >> 8) as u8, back as u8]), |p| {
            image::Rgb([p.red(), p.green(), p.blue()])
        })
    })
}

pub fn stub(w: u32, h: u32) -> SharedPixelBuffer<Rgb8Pixel> {
    let mut last = STUBS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, _, px)) = last.iter().find(|s| (s.0, s.1) == (w, h)) {
        return px.clone();
    }
    let img = placeholder(w.max(h));
    let img = fit_img(&img, w, h, 1.0).unwrap_or(img);
    let px = SharedPixelBuffer::clone_from_slice(img.as_raw(), img.width(), img.height());
    if last.len() == 4 {
        last.remove(0);
    }
    last.push((w, h, px.clone()));
    px
}

pub fn soft(img: &RgbImage, q: u32, sigma: f32) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    let body = fit_img(img, q, q, 1.0)?;
    let n = q as usize;
    let planes: Vec<Vec<f32>> = (0..3)
        .map(|c| {
            let ch: Vec<f32> = body
                .as_raw()
                .iter()
                .skip(c)
                .step_by(3)
                .map(|&v| f32::from(v))
                .collect();
            crate::graphics::blur::gauss(&ch, n, n, sigma)
        })
        .collect();
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(q, q);
    for (i, p) in buf.make_mut_slice().iter_mut().enumerate() {
        let v = |c: usize| planes[c][i].round().clamp(0.0, 255.0) as u8;
        *p = Rgb8Pixel::new(v(0), v(1), v(2));
    }
    Some(buf)
}

pub fn stage(img: &RgbImage) -> Option<SharedPixelBuffer<Rgb8Pixel>> {
    const SIGMA: f32 = 12.0;
    let (w, h, pad) = (240usize, 135usize, 36usize);
    let (bw, bh) = (w + 2 * pad, h + 2 * pad);
    let small = fit_img(img, 48, 48, 1.0)?;
    let twisted = (0..bw * bh).map(|i| {
        let at = |v: usize, all: usize| (v as f32 - all as f32 / 2.0) / (w as f32 / 2.0);
        let (u, v) = (at(i % bw, bw), at(i / bw, bh));
        let (sin, cos) = (0.6 + 1.9 * (1.0 - u.hypot(v) / 1.4).max(0.0)).sin_cos();
        let px = |t: f32| ((t * 0.42 + 0.5).clamp(0.0, 1.0) * 47.0).round() as u32;
        small.get_pixel(px(u * cos - v * sin), px(u * sin + v * cos)).0
    });
    let twisted: Vec<[u8; 3]> = twisted.collect();
    let ch = [0, 1, 2].map(|c| {
        let plane: Vec<f32> = twisted.iter().map(|p| f32::from(p[c])).collect();
        crate::graphics::blur::gauss(&plane, bw, bh, SIGMA)
    });
    let luma = |i: usize| 0.213 * ch[0][i] + 0.715 * ch[1][i] + 0.072 * ch[2][i];
    let inside = |i: usize| (i / w + pad) * bw + i % w + pad;
    let (sum, top) = (0..w * h).map(|i| luma(inside(i))).fold((0.0, 1.0f32), |(s, m), l| (s + l, m.max(l)));
    let mean = (sum / (w * h) as f32).max(1.0);
    let k = (62.0 / mean).clamp(0.3, 1.5).min(100.0 / top);
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(w as u32, h as u32);
    for (i, o) in buf.make_mut_slice().iter_mut().enumerate() {
        let (at, down) = (inside(i), (i / w) as f32 / h as f32);
        let (l, dim) = (luma(at), k * (1.0 - 0.22 * down * down));
        let v = |c: usize| ((l + (ch[c][at] - l) * 1.35) * dim).round().clamp(0.0, 255.0) as u8;
        *o = Rgb8Pixel::new(v(0), v(1), v(2));
    }
    Some(buf)
}

pub fn glow(
    img: &RgbImage,
    w: u32,
    h: u32,
    radius: f32,
    pad: u32,
    sigma: f32,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let body = fit_img(img, w, h, 1.0)?;
    let (bw, bh) = ((w + 2 * pad) as usize, (h + 2 * pad) as usize);
    let (rx, ry) = (radius * w as f32, radius * h as f32);
    let (sat, bright) = (1.8, 1.15);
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
    let mut ch = vec![vec![0f32; bw * bh]; 4];
    for y in 0..h {
        for x in 0..w {
            let a = corner_cover(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, rx, ry);
            if a <= 0.0 {
                continue;
            }
            let p = body.get_pixel(x, y).0.map(|v| v as f32);
            let i = (y + pad) as usize * bw + (x + pad) as usize;
            for c in 0..3 {
                let v = (m[c][0] * p[0] + m[c][1] * p[1] + m[c][2] * p[2]).clamp(0.0, 255.0);
                ch[c][i] = (v * bright).min(255.0) * a;
            }
            ch[3][i] = 255.0 * a;
        }
    }
    let ch: Vec<Vec<f32>> = ch
        .into_iter()
        .map(|c| crate::graphics::blur::gauss(&c, bw, bh, sigma))
        .collect();
    let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(bw as u32, bh as u32);
    for (i, o) in out.make_mut_slice().iter_mut().enumerate() {
        let a = ch[3][i].clamp(0.0, 255.0);
        let un = |v: f32| {
            if a > 0.0 {
                (v * 255.0 / a).round().clamp(0.0, 255.0) as u8
            } else {
                0
            }
        };
        *o = Rgba8Pixel::new(un(ch[0][i]), un(ch[1][i]), un(ch[2][i]), a.round() as u8);
    }
    Some(out)
}

fn corner_cover(x: f32, y: f32, w: f32, h: f32, rx: f32, ry: f32) -> f32 {
    let cx = if x < rx {
        rx - x
    } else if x > w - rx {
        x - (w - rx)
    } else {
        return 1.0;
    };
    let cy = if y < ry {
        ry - y
    } else if y > h - ry {
        y - (h - ry)
    } else {
        return 1.0;
    };
    let d = ((cx / rx).powi(2) + (cy / ry).powi(2)).sqrt();
    (0.5 - (d - 1.0) * rx.min(ry)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_text_stays_readable_on_any_stage() {
        for c in [[255, 255, 255], [0, 0, 0], [230, 40, 30], [250, 240, 60]] {
            let buf = stage(&RgbImage::from_pixel(300, 300, image::Rgb(c))).unwrap();
            let top = buf.as_slice().iter().map(|p| 0.213 * p.r as f32 + 0.715 * p.g as f32 + 0.072 * p.b as f32);
            assert!(top.fold(0.0, f32::max) <= 101.0, "{c:?}");
        }
        let red = stage(&RgbImage::from_pixel(300, 300, image::Rgb([230, 40, 30]))).unwrap();
        assert!(red.as_slice().iter().all(|p| p.r > 2 * p.b), "barwa okładki zostaje");
    }

    #[test]
    fn a_cover_of_another_size_stands_in_until_the_right_one_comes() {
        let key = |px: u32| ("a".to_string(), px, px, 100);
        let mut all = HashMap::from([(key(180), 180), (("b".to_string(), 180, 180, 100), 0)]);
        let wanted = HashSet::from([key(160)]);
        keep(&mut all, &wanted);
        assert_eq!((all.len(), sized(&all, &key(160))), (1, Some(180)));
        assert_eq!(sized(&all, &("a".to_string(), 160, 90, 100)), None, "kadr filmu to inny obrazek");
        all.insert(key(160), 160);
        keep(&mut all, &wanted);
        assert_eq!((all.len(), sized(&all, &key(160))), (1, Some(160)));
    }

    #[test]
    fn a_lost_cover_is_asked_for_once_when_the_network_returns() {
        thread_local!(static ASKED: Cell<u32> = const { Cell::new(0) });
        let count = || later(|| ASKED.set(ASKED.get() + 1));
        count();
        count();
        assert_eq!(ASKED.get(), 0);
        online();
        online();
        assert_eq!(ASKED.get(), 2);
        let secs = |s| Some(Duration::from_secs(s));
        assert_eq!([attempt(0, None), attempt(3, secs(12)), attempt(TRIES, secs(60))], [0, 3, 0]);
    }

    #[test]
    fn picks_cover_like_cover_attrs() {
        let t = serde_json::json!({ "id": "abcdefghijk", "cover": "c", "coverLarge": "", "coverSmall": "s" });
        assert_eq!(url(&t, Size::Big), "c");
        assert_eq!(url(&t, Size::Small), "s");
        let bare = serde_json::json!({ "id": "abcdefghijk" });
        assert_eq!(
            url(&bare, Size::Big),
            "https://i.ytimg.com/vi/abcdefghijk/hq720.jpg"
        );
        for file in ["hqdefault.jpg", "hqdefault.jpg?sqp=-oaymwEWCJADEOEB&rs=AOn4", "sddefault.jpg", "maxresdefault.jpg?v=1"] {
            let hq = serde_json::json!({ "cover": format!("https://i.ytimg.com/vi/x/{file}") });
            assert_eq!(url(&hq, Size::Big), "https://i.ytimg.com/vi/x/hq720.jpg", "{file}");
            assert!(url(&hq, Size::Medium).ends_with(file));
        }
        let own = serde_json::json!({ "cover": "https://i.ytimg.com/vi_locker/x/1.jpg?sqp=a" });
        assert_eq!(url(&own, Size::Big), "https://i.ytimg.com/vi_locker/x/1.jpg?sqp=a");
        let own = serde_json::json!({ "cover": "https://lh3.googleusercontent.com/x=w120-h120-l90-rj" });
        assert_eq!(url(&own, Size::Big), "https://lh3.googleusercontent.com/x=w544-h544-l90-rj");
        assert!(url(&own, Size::Small).contains("w120"));
        assert_eq!(cache_px(173), 240);
        assert_eq!(cache_px(346), 480);
    }

    #[test]
    fn an_artist_without_a_photo_is_looked_up_by_the_channel_or_the_song() {
        let at = |v: serde_json::Value| url(&v, Size::Medium);
        let pin = serde_json::json!({ "id": "UC9lana", "type": "artist", "title": "9Lana", "cover": "" });
        assert_eq!(at(pin.clone()), "artist:UC9lana");
        let with = |k: &str, v: &str| {
            let mut card = pin.clone();
            card[k] = v.into();
            at(card)
        };
        assert_eq!(with("cover", "https://yt3.ggpht.com/a=w226-h226"), "https://yt3.ggpht.com/a=w226-h226");
        assert_eq!(with("cover", "artist:UC9lana"), "artist:UC9lana");
        for cover in ["data:image/svg+xml;charset=utf-8,x", "https://i.ytimg.com/vi/abcdefghijk/mqdefault.jpg"] {
            assert_eq!(with("cover", cover), "artist:UC9lana", "{cover}");
        }
        let song = serde_json::json!({ "id": "", "type": "artist", "cover": "https://x/album", "video": "abcdefghijk" });
        assert_eq!(at(song), "artist:abcdefghijk");
        assert_eq!(with("artistId", "UCinna"), "artist:UCinna");
        assert_eq!(with("id", "local:x"), "");
        assert_eq!(with("type", "playlist"), "");
    }

    #[test]
    fn glow_is_round_and_fades_out() {
        let img = RgbImage::from_pixel(40, 40, image::Rgb([200, 40, 40]));
        let g = glow(&img, 40, 40, 0.3, 12, 4.0).unwrap();
        assert_eq!((g.width(), g.height()), (64, 64));
        let px = |x: usize, y: usize| g.as_slice()[y * 64 + x];
        assert!(
            px(32, 32).a > 240 && px(32, 32).r == 255,
            "środek pełny, nasycony i rozjaśniony"
        );
        assert!(px(13, 13).a < px(32, 13).a, "narożnik zaokrąglony");
        assert_eq!(px(0, 0).a, 0);
        let p = placeholder(100);
        assert_eq!(p.get_pixel(5, 5).0, [0x16, 0x18, 0x21]);
    }

    #[test]
    fn fit_crops_to_box() {
        let mut png = Vec::new();
        let img = image::RgbImage::from_pixel(160, 90, image::Rgb([200, 10, 10]));
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let out = fit(&png, 50, 50, 1.34).unwrap();
        assert_eq!((out.width(), out.height()), (50, 50));
        assert_eq!(
            out.as_slice()[0],
            Rgb8Pixel {
                r: 200,
                g: 10,
                b: 10
            }
        );
    }
}
