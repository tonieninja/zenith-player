use image::RgbImage;
use sha1::{Digest, Sha1};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SOURCE: usize = 16 * 1024 * 1024;
const TRIM_TO: u64 = 48 * 1024 * 1024;
const ALLOWED_PX: [u32; 6] = [BACKDROP_PX, THUMB_PX, 240, 480, 544, 1080];
pub const BACKDROP_PX: u32 = 40;
const THUMB_PX: u32 = 120;
pub const LOCAL: &str = "local:";
pub const ARTIST: &str = "artist:";
const PHOTO_FOR: Duration = Duration::from_secs(30 * 86_400);
const ALLOWED_HOSTS: [&str; 5] = [
    "i.ytimg.com",
    "lh3.googleusercontent.com",
    "yt3.ggpht.com",
    "yt3.googleusercontent.com",
    "i9.ytimg.com",
];

static DIR: OnceLock<PathBuf> = OnceLock::new();
static WRITES: AtomicU32 = AtomicU32::new(0);
static FILLING: Mutex<Vec<(u32, String)>> = Mutex::new(Vec::new());
static MISSING: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
const MISSING_FOR: Duration = Duration::from_secs(3600);
const MISSING_MAX: usize = 512;

pub fn missing(url: &str) -> bool {
    let mut m = MISSING.lock().unwrap_or_else(|e| e.into_inner());
    m.get_or_insert_with(HashMap::new)
        .get(url)
        .is_some_and(|at| at.elapsed() < MISSING_FOR)
}

fn mark_missing(url: &str) {
    let mut m = MISSING.lock().unwrap_or_else(|e| e.into_inner());
    let m = m.get_or_insert_with(HashMap::new);
    if m.len() >= MISSING_MAX {
        m.retain(|_, at| at.elapsed() < MISSING_FOR);
        if m.len() >= MISSING_MAX {
            m.clear();
        }
    }
    m.insert(url.to_string(), Instant::now());
}

const TOUCH_AFTER: Duration = Duration::from_secs(86_400);

pub(crate) fn touch(f: &Path) {
    let stale = std::fs::metadata(f)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|e| e > TOUCH_AFTER));
    if stale {
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(f) {
            let _ = file.set_modified(SystemTime::now());
        }
    }
}

fn cache_dir() -> Option<&'static PathBuf> {
    if let Some(d) = DIR.get() {
        return Some(d);
    }
    let d = crate::host::cache_dir().ok()?.join("covers");
    std::fs::create_dir_all(&d).ok()?;
    Some(DIR.get_or_init(|| d))
}

pub fn parse_path(path: &str) -> Option<(u32, String)> {
    let rest = path.strip_prefix('/')?;
    let (px, enc) = rest.split_once('/')?;
    let px: u32 = px.parse().ok()?;
    if !ALLOWED_PX.contains(&px) {
        return None;
    }
    let url = percent_decode(enc)?;
    if url
        .strip_prefix(LOCAL)
        .is_some_and(crate::local_files::is_local_id)
    {
        return Some((px, url));
    }
    let parsed = url::Url::parse(&url).ok()?;
    let host = parsed.host_str()?;
    let spotify = host.ends_with(".scdn.co") || host.ends_with(".spotifycdn.com");
    if parsed.scheme() != "https" || !(spotify || ALLOWED_HOSTS.contains(&host)) {
        return None;
    }
    Some((px, url))
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn key(px: u32, url: &str) -> String {
    let mut h = Sha1::new();
    h.update(px.to_le_bytes());
    if px > THUMB_PX && url.contains("ytimg.com/vi/") {
        h.update(b"2");
    }
    h.update(url.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

const YT_SIZES: [&str; 5] = [
    "hq720.jpg",
    "maxresdefault.jpg",
    "sddefault.jpg",
    "hqdefault.jpg",
    "mqdefault.jpg",
];

fn candidates(url: &str) -> Vec<String> {
    let path = url.split('?').next().unwrap_or(url);
    let mut out = vec![url.to_string()];
    let yt =
        path.starts_with("https://i.ytimg.com/vi/") || path.starts_with("https://i9.ytimg.com/vi/");
    if let Some((base, file)) = path.rsplit_once('/').filter(|_| yt) {
        if let Some(i) = YT_SIZES.iter().position(|f| *f == file) {
            out.extend(YT_SIZES[i + 1..].iter().map(|f| format!("{base}/{f}")));
        }
    }
    out
}

fn bars(img: &RgbImage) -> u32 {
    let (w, h) = img.dimensions();
    if w <= h || h < 40 {
        return 0;
    }
    let bright = |&x: &u32, y| {
        let [r, g, b] = img.get_pixel(x, y).0.map(f32::from);
        0.2126 * r + 0.7152 * g + 0.0722 * b >= 32.5
    };
    let dark = |y: u32| (0..w).filter(|x| bright(x, y)).count() as u32 <= w / 100;
    let top = (0..h / 4).take_while(|&y| dark(y)).count() as u32;
    let bottom = (0..h / 4).take_while(|&y| dark(h - 1 - y)).count() as u32;
    let bar = top.min(bottom);
    if bar < h / 20 || bar >= h / 4 {
        return 0;
    }
    bar
}

fn shares(from: u32, to: u32) -> Vec<(usize, Vec<f32>)> {
    let ratio = from as f32 / to as f32;
    let reach = ratio.max(1.0);
    let share = |n| {
        let mid = (n as f32 + 0.5) * ratio;
        let first = ((mid - reach).floor().max(0.0) as u32).min(from - 1);
        let end = ((mid + reach).ceil() as u32).clamp(first + 1, from);
        let near = |i| (1.0 - ((i as f32 - mid + 0.5) / reach).abs()).max(0.0);
        let sum: f32 = (first..end).map(near).sum();
        (
            first as usize,
            (first..end).map(|i| near(i) / sum).collect(),
        )
    };
    (0..to).map(share).collect()
}

pub fn scaled(img: &RgbImage, (x, y, cw, ch): (u32, u32, u32, u32), w: u32, h: u32) -> RgbImage {
    let mut out = RgbImage::new(w, h);
    if w == 0 || h == 0 || cw == 0 || ch == 0 {
        return out;
    }
    let (cols, lines) = (shares(cw, w), shares(ch, h));
    let line = |n: usize| -> Vec<f32> {
        let at = ((y as usize + n) * img.width() as usize + x as usize) * 3;
        let src = &img.as_raw()[at..at + cw as usize * 3];
        let mut to = vec![0f32; w as usize * 3];
        for (sum, (first, part)) in to.as_chunks_mut::<3>().0.iter_mut().zip(&cols) {
            for (p, k) in src.as_chunks::<3>().0[*first..].iter().zip(part) {
                sum.iter_mut()
                    .zip(p)
                    .for_each(|(t, v)| *t += f32::from(*v) * k);
            }
        }
        to
    };
    let mut ready: VecDeque<Vec<f32>> = VecDeque::new();
    let mut top = 0;
    let mut sum = vec![0f32; w as usize * 3];
    for (row, (first, part)) in out.chunks_exact_mut(w as usize * 3).zip(&lines) {
        while top < *first {
            ready.pop_front();
            top += 1;
        }
        while ready.len() < part.len() {
            ready.push_back(line(top + ready.len()));
        }
        sum.fill(0.0);
        for (src, k) in ready.iter().zip(part) {
            sum.iter_mut().zip(src).for_each(|(t, v)| *t += v * k);
        }
        row.iter_mut()
            .zip(&sum)
            .for_each(|(p, v)| *p = (v + 0.5) as u8);
    }
    out
}

fn backdrop(img: &RgbImage, crop: (u32, u32, u32, u32)) -> RgbImage {
    let small = scaled(img, crop, BACKDROP_PX, BACKDROP_PX);
    let mut px = image::imageops::blur(&small, 2.45);
    for p in px.pixels_mut() {
        let [r, g, b] = p.0.map(f32::from);
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        p.0 = [r, g, b].map(|c| (l + (c - l) * 1.35) as u8);
    }
    px
}

fn decode(bytes: &[u8]) -> Option<image::DynamicImage> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(96 << 20);
    r.limits(limits);
    r.decode().ok()
}

pub fn resize_to_jpeg(bytes: &[u8], px: u32) -> Option<Vec<u8>> {
    let img = decode(bytes)?.into_rgb8();
    let bar = bars(&img);
    let (w, h) = (img.width(), img.height() - 2 * bar);
    let whole = (0, bar, w, h);
    let (short, long) = (w.min(h), w.max(h));
    let side = if px <= THUMB_PX || long <= 3 * short {
        short
    } else {
        long
    };
    let img = if px == BACKDROP_PX {
        backdrop(&img, whole)
    } else if side > px {
        let to = |v: u32| ((f64::from(v) * f64::from(px) / f64::from(side)).round() as u32).max(1);
        scaled(&img, whole, to(w), to(h))
    } else if bar > 0 {
        image::imageops::crop_imm(&img, 0, bar, w, h).to_image()
    } else {
        img
    };
    let mut out = Vec::new();
    let quality = if px == BACKDROP_PX { 98 } else { 86 };
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    enc.encode_image(&img).ok()?;
    Some(out)
}

pub fn trim(dir: &Path, max: u64, to: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| {
                (
                    m.modified().unwrap_or(std::time::UNIX_EPOCH),
                    m.len(),
                    e.path(),
                )
            })
        })
        .collect();
    let total: u64 = files.iter().map(|f| f.1).sum();
    if total <= max {
        return;
    }
    files.sort_by_key(|f| f.0);
    let mut cur = total;
    for (_, len, p) in files {
        if cur <= to {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            cur = cur.saturating_sub(len);
        }
    }
}

fn public(url: &url::Url) -> bool {
    url.scheme() == "https" && url.domain().is_some() && !crate::in_home_network(url)
}

fn http() -> Option<&'static reqwest::Client> {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    crate::stream_proxy::cached_client(&C, || {
        crate::win_proxy::wait();
        reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::custom(|to| {
                if public(to.url()) && to.previous().len() < 5 {
                    to.follow()
                } else {
                    to.stop()
                }
            }))
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
            .build()
    })
}

pub fn init() {
    let _ = cache_dir();
}

pub async fn cached(px: u32, url: &str) -> Option<Vec<u8>> {
    let f = DIR.get()?.join(format!("{}.jpg", key(px, url)));
    static READS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let _one = READS.acquire().await;
    crate::rt::spawn_blocking(move || {
        let bytes = std::fs::read(&f).ok()?;
        touch(&f);
        Some(bytes)
    })
    .await
    .ok()
    .flatten()
}

async fn larger(px: u32, url: &str) -> Option<Vec<u8>> {
    for p in ALLOWED_PX.into_iter().filter(|p| *p > px) {
        if let Some(bytes) = cached(p, url).await {
            return Some(bytes);
        }
    }
    None
}

pub fn fill_later(px: u32, url: String) {
    {
        let mut busy = FILLING.lock().unwrap_or_else(|e| e.into_inner());
        if missing(&url) || busy.iter().any(|(p, u)| *p == px && *u == url) {
            return;
        }
        busy.push((px, url.clone()));
    }
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    tokio::spawn(async move {
        let _slot = SLOTS.acquire().await;
        let _ = get(px, url.clone()).await;
        FILLING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(p, u)| !(*p == px && *u == url));
    });
}

fn local_file(px: u32, id: &str) -> Option<PathBuf> {
    let song = crate::local_files::path_of(id)?;
    let url = format!("{LOCAL}{id}:{}", crate::local_files::mtime(&song));
    let f = DIR.get()?.join(format!("{}.jpg", key(px, &url)));
    if f.is_file() {
        touch(&f);
        return Some(f);
    }
    if missing(&url) {
        return None;
    }
    let Some(out) = crate::local_files::cover(&song).and_then(|b| resize_to_jpeg(&b, px)) else {
        mark_missing(&url);
        return None;
    };
    crate::fs_util::write_atomic(&f, out).ok()?;
    trim_sometimes();
    Some(f)
}

fn trim_sometimes() {
    if WRITES.fetch_add(1, Ordering::Relaxed).is_multiple_of(64) {
        if let Some(d) = DIR.get() {
            trim(d, MAX_BYTES, TRIM_TO);
        }
    }
}

pub fn local_art(id: String) -> Option<String> {
    if crate::media_server::is_server_id(&id) {
        let url = format!(
            "{}{}",
            crate::media_server::COVER,
            crate::media_server::cover_of(&id)?
        );
        let f = DIR.get()?.join(format!("{}.jpg", key(PANEL_PX, &url)));
        return f.is_file().then(|| file_url(&f)).flatten();
    }
    file_url(&local_file(PANEL_PX, &id)?)
}

const PANEL_PX: u32 = 544;

fn file_url(f: &Path) -> Option<String> {
    if cfg!(windows) {
        return Some(format!("file://{}", f.display()));
    }
    url::Url::from_file_path(f).ok().map(String::from)
}

pub fn panel_art(url: &str) -> Option<String> {
    if !url.starts_with("http") || (cfg!(not(windows)) && crate::proxy::url().is_none()) {
        return (!url.is_empty()).then(|| url.into());
    }
    let f = DIR.get()?.join(format!("{}.jpg", key(PANEL_PX, url)));
    f.is_file().then(|| file_url(&f)).flatten()
}

pub fn fetch_panel_art(url: &str, ready: impl FnOnce() + Send + 'static) {
    if url.is_empty() || panel_art(url).is_some() {
        return;
    }
    let url = url.to_string();
    crate::rt::spawn(async move {
        if get(PANEL_PX, url.clone()).await.is_ok() && panel_art(&url).is_some() {
            ready();
        }
    });
}

async fn from_server(px: u32, url: String) -> Result<Vec<u8>, u16> {
    use crate::media_server::COVER;
    let url = match url.strip_prefix(LOCAL).map(String::from) {
        Some(id) => crate::rt::spawn_blocking(move || crate::media_server::cover_of(&id))
            .await
            .ok()
            .flatten()
            .map(|c| format!("{COVER}{c}"))
            .ok_or(404u16)?,
        None => url,
    };
    if let Some(bytes) = cached(px, &url).await {
        return Ok(bytes);
    }
    if missing(&url) {
        return Err(404);
    }
    let sid = url.strip_prefix(COVER).unwrap_or_default();
    let src = crate::media_server::cover(sid, px.max(300))
        .await
        .ok_or(502u16)?;
    let out = crate::rt::heavy(move || resize_to_jpeg(&src, px))
        .await
        .ok()
        .flatten();
    let Some(out) = out else {
        mark_missing(&url);
        return Err(415);
    };
    if let Some(f) = DIR.get().map(|d| d.join(format!("{}.jpg", key(px, &url)))) {
        let body = out.clone();
        let _ = crate::rt::spawn_blocking(move || crate::fs_util::write_atomic(&f, body)).await;
        crate::rt::spawn_blocking(trim_sometimes);
    }
    Ok(out)
}

async fn kept_photo(file: Option<PathBuf>) -> Option<(serde_json::Value, bool)> {
    let f = file?;
    let read = move || {
        let at = f.metadata().and_then(|m| m.modified()).ok()?;
        let fresh = at.elapsed().is_ok_and(|t| t < PHOTO_FOR);
        Some((serde_json::from_slice(&std::fs::read(f).ok()?).ok()?, fresh))
    };
    crate::rt::spawn_blocking(read).await.ok().flatten()
}

async fn photo(px: u32, of: &str) -> Result<String, u16> {
    let name = key(0, &format!("{ARTIST}{of}"));
    let file = DIR.get().map(|d| d.join(format!("{name}.json")));
    let mut known = kept_photo(file.clone()).await;
    if !matches!(known, Some((_, true))) {
        static ONE: tokio::sync::Mutex<Option<Instant>> = tokio::sync::Mutex::const_new(None);
        let mut failed = ONE.lock().await;
        known = kept_photo(file.clone()).await;
        if !matches!(known, Some((_, true))) {
            let down = failed.is_some_and(|t| t.elapsed() < Duration::from_secs(10));
            let got = match down {
                true => Err(String::new()),
                false => crate::innertube::artist_photo_native(of.into()).await,
            };
            if !down {
                *failed = got.is_err().then(Instant::now);
            }
            match got {
                Ok(got) => {
                    if let Some(f) = file {
                        let body = got.to_string();
                        let save = move || crate::fs_util::write_atomic(&f, body);
                        let _ = crate::rt::spawn_blocking(save).await;
                    }
                    known = Some((got, true));
                }
                Err(_) if known.is_some() => {}
                Err(_) => return Err(502),
            }
        }
    }
    let size = match px {
        0..=THUMB_PX => "coverSmall",
        121..=240 => "cover",
        _ => "coverLarge",
    };
    let url = known.and_then(|(k, _)| k[size].as_str().map(String::from));
    url.ok_or(404)
}

pub async fn get(px: u32, url: String) -> Result<Vec<u8>, u16> {
    let url = match url.strip_prefix(ARTIST) {
        Some(of) => photo(px, of).await?,
        None => url,
    };
    let ours = url.strip_prefix(LOCAL);
    if url.starts_with(crate::media_server::COVER)
        || ours.is_some_and(crate::media_server::is_server_id)
    {
        return from_server(px, url).await;
    }
    if let Some(id) = url.strip_prefix(LOCAL).map(String::from) {
        return crate::rt::spawn_blocking(move || std::fs::read(local_file(px, &id)?).ok())
            .await
            .ok()
            .flatten()
            .ok_or(404);
    }
    if let Some(bytes) = cached(px, &url).await {
        return Ok(bytes);
    }
    if missing(&url) {
        return Err(404);
    }
    if !url::Url::parse(&url).is_ok_and(|u| public(&u)) {
        return Err(403);
    }
    let file = DIR.get().map(|d| d.join(format!("{}.jpg", key(px, &url))));
    let client = http().ok_or(502u16)?;
    let mut src = None;
    let mut all_404 = true;
    for u in candidates(&url) {
        match client.get(&u).send().await {
            Ok(r) if r.status().is_success() => {
                src = crate::youtube_rules::body(r, MAX_SOURCE).await.ok();
                all_404 = false;
                break;
            }
            Ok(r) if r.status() == reqwest::StatusCode::NOT_FOUND => continue,
            _ => {
                all_404 = false;
                break;
            }
        }
    }
    if all_404 {
        mark_missing(&url);
        return Err(404);
    }
    let src = match src {
        Some(s) => s,
        None => larger(px, &url).await.ok_or(502u16)?,
    };
    let out = crate::rt::heavy(move || resize_to_jpeg(&src, px))
        .await
        .ok()
        .flatten()
        .ok_or(415u16)?;
    if let Some(f) = file {
        let body = out.clone();
        let _ = crate::rt::spawn_blocking(move || crate::fs_util::write_atomic(&f, body)).await;
        crate::rt::spawn_blocking(trim_sometimes);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_allowed() {
        let ok = parse_path("/240/https%3A%2F%2Fi.ytimg.com%2Fvi%2Fabc%2Fhqdefault.jpg").unwrap();
        assert_eq!(ok, (240, "https://i.ytimg.com/vi/abc/hqdefault.jpg".into()));
        assert!(parse_path("/241/https%3A%2F%2Fi.ytimg.com%2Fx").is_none());
        assert_eq!(
            parse_path("/480/https%3A%2F%2Fi.ytimg.com%2Fx").unwrap().0,
            480
        );
        assert!(parse_path("/240/https%3A%2F%2Fevil.com%2Fx").is_none());
        assert!(parse_path("/240/http%3A%2F%2Fi.ytimg.com%2Fx").is_none());
        let id = crate::local_files::local_id("/m/a.flac");
        assert_eq!(
            parse_path(&format!("/120/local%3A{id}")),
            Some((120, format!("local:{id}")))
        );
        assert!(parse_path("/120/local%3A..%2Fsecret").is_none());
    }

    #[test]
    fn resize_matches_image_crate() {
        let img = RgbImage::from_fn(97, 61, |x, y| {
            image::Rgb([(x * 2) as u8, (y * 4) as u8, (x * y % 251) as u8])
        });
        for (crop, w, h) in [
            ((0, 0, 97, 61), 40, 40),
            ((18, 0, 61, 61), 24, 24),
            ((5, 7, 30, 20), 90, 55),
        ] {
            let (x, y, cw, ch) = crop;
            let part = image::imageops::crop_imm(&img, x, y, cw, ch).to_image();
            let want = image::imageops::resize(&part, w, h, image::imageops::FilterType::Triangle);
            let got = scaled(&img, crop, w, h);
            assert!(
                got.iter()
                    .zip(want.iter())
                    .all(|(a, b)| a.abs_diff(*b) <= 1),
                "{crop:?}"
            );
        }
    }

    #[test]
    fn private_hosts_refused() {
        let public = |u: &str| public(&url::Url::parse(u).unwrap());
        assert!(public("https://i.scdn.co/image/1"));
        for u in [
            "http://i.ytimg.com/x.jpg",
            "https://192.168.1.1/x.jpg",
            "https://[::1]/x.jpg",
            "https://router/x.jpg",
            "https://nas.lan/x.jpg",
            "https://localhost./x.jpg",
        ] {
            assert!(!public(u), "{u}");
        }
    }

    #[test]
    #[ignore = "minutes of decoding; ZENITH_FUZZ_SECS makes it longer"]
    fn broken_picture() {
        use image::ImageFormat::{Jpeg, Png, WebP};
        let img = image::DynamicImage::new_rgb8(40, 30);
        let seeds = [Jpeg, Png, WebP].map(|f| {
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, f).unwrap();
            out.into_inner()
        });
        crate::malformed_input_tests::bytes(&seeds, |b| {
            for px in [BACKDROP_PX, THUMB_PX, 240] {
                resize_to_jpeg(b, px);
            }
        });
    }

    #[test]
    fn resizes_down_not_up() {
        let mut big = Vec::new();
        image::DynamicImage::new_rgb8(480, 360)
            .write_to(&mut std::io::Cursor::new(&mut big), image::ImageFormat::Png)
            .unwrap();
        let out = resize_to_jpeg(&big, 240).unwrap();
        let img = image::load_from_memory(&out).unwrap();
        assert_eq!((img.width(), img.height()), (320, 240));
        let out = resize_to_jpeg(&big, 544).unwrap();
        let img = image::load_from_memory(&out).unwrap();
        assert_eq!((img.width(), img.height()), (480, 360));
        let out = resize_to_jpeg(&big, 120).unwrap();
        let img = image::load_from_memory(&out).unwrap();
        assert_eq!((img.width(), img.height()), (160, 120));
    }

    #[test]
    fn black_bars_are_cut() {
        let framed = |bar: u32| {
            let img = RgbImage::from_fn(480, 360, |_, y| {
                image::Rgb(if y < bar || y >= 360 - bar {
                    [9; 3]
                } else {
                    [200; 3]
                })
            });
            let mut out = std::io::Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        for (bar, px, size) in [
            (45, 480, (480, 270)),
            (45, 120, (213, 120)),
            (45, BACKDROP_PX, (40, 40)),
            (10, 480, (480, 360)),
            (90, 480, (480, 360)),
        ] {
            let img = image::load_from_memory(&resize_to_jpeg(&framed(bar), px).unwrap())
                .unwrap()
                .to_rgb8();
            assert_eq!(img.dimensions(), size, "{bar} {px}");
            let edge = img.get_pixel(size.0 / 2, 0)[0];
            assert_eq!(edge > 150, bar == 45, "{bar} {px}: {edge}");
        }
    }

    #[test]
    fn backdrop_blur() {
        let cover = image::RgbImage::from_fn(240, 240, |x, _| {
            image::Rgb(if x < 120 {
                [200, 40, 40]
            } else {
                [40, 40, 200]
            })
        });
        let mut bytes = Vec::new();
        image::DynamicImage::from(cover)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        let out = resize_to_jpeg(&bytes, BACKDROP_PX).unwrap();
        let img = image::load_from_memory(&out).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (40, 40));
        let (left, middle) = (img.get_pixel(2, 20).0, img.get_pixel(20, 20).0);
        assert!(left[0] > 210 && left[2] < 40, "{left:?}");
        assert!(middle[0] > 80 && middle[2] > 80, "{middle:?}");
    }

    #[test]
    fn size_fallback() {
        let c = candidates("https://i.ytimg.com/vi/K4DyBUG242c/hq720.jpg");
        assert_eq!(c.len(), 5);
        assert_eq!(c[2], "https://i.ytimg.com/vi/K4DyBUG242c/sddefault.jpg");
        let c = candidates("https://i.ytimg.com/vi/abc/hqdefault.jpg?sqp=x&rs=y");
        assert_eq!(
            c,
            [
                "https://i.ytimg.com/vi/abc/hqdefault.jpg?sqp=x&rs=y",
                "https://i.ytimg.com/vi/abc/mqdefault.jpg"
            ]
        );
        assert_eq!(
            candidates("https://lh3.googleusercontent.com/x=w544-h544").len(),
            1
        );
        assert_eq!(
            candidates("https://i.ytimg.com/vi/abc/default.jpg").len(),
            1
        );
    }

    #[test]
    fn letterbox_crop() {
        let sized = |w: u32, h: u32, f: &dyn Fn(u32, u32) -> u8| {
            let img = image::RgbImage::from_fn(w, h, |x, y| image::Rgb([f(x, y); 3]));
            let mut out = Vec::new();
            image::DynamicImage::ImageRgb8(img)
                .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
                .unwrap();
            out
        };
        let png = |f: &dyn Fn(u32, u32) -> u8| sized(640, 480, f);
        let band = |a: u32, b: u32| move |_: u32, y: u32| if (a..b).contains(&y) { 140 } else { 0 };
        let size = |b: &[u8]| {
            let i = image::load_from_memory(&resize_to_jpeg(b, 544).unwrap()).unwrap();
            (i.width(), i.height())
        };
        assert_eq!(size(&png(&band(60, 420))), (640, 360));
        assert_eq!(size(&sized(1280, 720, &|_, _| 140)), (967, 544));
        assert_eq!(size(&sized(2560, 424, &|_, _| 140)), (544, 90));
        assert_eq!(size(&png(&band(64, 416))), (640, 352));
        assert_eq!(size(&png(&band(36, 444))), (640, 408));
        assert_eq!(size(&sized(1280, 720, &band(92, 628))), (1280, 536));
        assert_eq!(size(&sized(544, 544, &band(80, 464))), (544, 544));
        let stars = png(&|x, y| {
            if y < 60 && x % 20 == 0 {
                200
            } else if y < 420 {
                30
            } else {
                0
            }
        });
        assert_eq!(size(&stars), (640, 480));
    }

    #[test]
    fn trims_oldest() {
        let d = std::env::temp_dir().join(format!("zcover_test_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for i in 0..5 {
            std::fs::write(d.join(format!("{i}.jpg")), vec![0u8; 1000]).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        trim(&d, 3000, 2000);
        let left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().collect();
        assert_eq!(left.len(), 2);
        assert!(d.join("4.jpg").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn lru_order() {
        let d = std::env::temp_dir().join(format!("zcover_lru_{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let week = SystemTime::now() - Duration::from_secs(7 * 86_400);
        for i in 0..4u64 {
            let f = d.join(format!("{i}.jpg"));
            std::fs::write(&f, vec![0u8; 1000]).unwrap();
            let file = std::fs::OpenOptions::new().write(true).open(&f).unwrap();
            file.set_modified(week + Duration::from_secs(i * 60))
                .unwrap();
        }
        touch(&d.join("0.jpg"));
        trim(&d, 3000, 2000);
        assert!(d.join("0.jpg").exists());
        assert!(d.join("3.jpg").exists());
        assert!(!d.join("1.jpg").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn missing_cover_remembered() {
        let url = "https://i.ytimg.com/vi/gone0000000/hq720.jpg";
        assert!(!missing(url));
        mark_missing(url);
        assert!(missing(url));
        assert!(!missing("https://i.ytimg.com/vi/other000000/hq720.jpg"));
    }

    #[test]
    fn image_bomb() {
        let big = image::DynamicImage::new_luma8(12_000, 12_000);
        let mut png = std::io::Cursor::new(Vec::new());
        big.write_to(&mut png, image::ImageFormat::Png).unwrap();
        assert!(resize_to_jpeg(png.get_ref(), 240).is_none());
    }
}
