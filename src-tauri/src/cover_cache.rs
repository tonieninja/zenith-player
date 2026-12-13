use image::imageops::FilterType;
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use tauri::{AppHandle, Manager, Runtime};

const MAX_BYTES: u64 = 64 * 1024 * 1024;
const TRIM_TO: u64 = 48 * 1024 * 1024;
// 480 to karty przy skali 200% (176-240 px CSS); bez pliku w cache idą przekierowaniem, nie czekają jak 544
const ALLOWED_PX: [u32; 5] = [BACKDROP_PX, THUMB_PX, 240, 480, 544];
/// Ten rozmiar to rozmyte tło strony, a nie okładka.
pub const BACKDROP_PX: u32 = 40;
const THUMB_PX: u32 = 120;
/// Okładka pliku z dysku: `local:<id>` zamiast adresu.
pub const LOCAL: &str = "local:";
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
// okładka usuniętego filmu daje 404 w każdym rozmiarze; bez tej listy każda siatka pytałaby o nią od nowa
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

// trim usuwa pliki o najstarszej dacie, więc odczyt ją odświeża; raz na dobę, żeby siatka nie pisała przy każdym widoku
fn touch(f: &Path) {
    let stale = std::fs::metadata(f)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t.elapsed().is_ok_and(|e| e > TOUCH_AFTER));
    if stale {
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(f) {
            let _ = file.set_modified(SystemTime::now());
        }
    }
}

fn cache_dir<R: Runtime>(app: &AppHandle<R>) -> Option<&'static PathBuf> {
    if let Some(d) = DIR.get() {
        return Some(d);
    }
    let d = app.path().app_cache_dir().ok()?.join("covers");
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
    if parsed.scheme() != "https" || !ALLOWED_HOSTS.contains(&parsed.host_str()?) {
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
    h.update(url.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

// YouTube nie ma hq720 ani maxres dla części filmów i oddaje wtedy 404 z szarą zaślepką 120×90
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

// miniatury z YouTube mają czarne pasy nad i pod obrazem o różnej grubości, widoczne w kwadratowej okładce
fn unletterbox(img: image::DynamicImage) -> image::DynamicImage {
    let (w, h) = (img.width(), img.height());
    // okładki albumów są kwadratowe, a czarny pas bywa w nich częścią projektu
    if w <= h || h < 40 {
        return img;
    }
    let luma = img.to_luma8();
    let dark = |y: u32| (0..w).filter(|&x| luma.get_pixel(x, y)[0] > 32).count() as u32 <= w / 100;
    let top = (0..h / 4).take_while(|&y| dark(y)).count() as u32;
    let bottom = (0..h / 4).take_while(|&y| dark(h - 1 - y)).count() as u32;
    let bar = top.min(bottom);
    // poniżej 5% to ciemna krawędź samego kadru; pasy przez 1/4 wysokości to ciemne zdjęcie, nie pasy
    if bar < h / 20 || bar >= h / 4 {
        return img;
    }
    img.crop_imm(0, bar, w, h - 2 * bar)
}

/// Rozmyte i mocniej nasycone, żeby okno nie musiało nakładać filtra przy każdym przewijaniu.
fn backdrop(img: &image::DynamicImage) -> image::DynamicImage {
    let small = img.resize_exact(BACKDROP_PX, BACKDROP_PX, FilterType::Triangle);
    let mut px = image::imageops::blur(&small.to_rgb8(), 2.45);
    for p in px.pixels_mut() {
        let [r, g, b] = p.0.map(f32::from);
        let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        p.0 = [r, g, b].map(|c| (l + (c - l) * 1.35) as u8);
    }
    px.into()
}

pub fn resize_to_jpeg(bytes: &[u8], px: u32) -> Option<Vec<u8>> {
    let img = unletterbox(image::load_from_memory(bytes).ok()?);
    let img = if px == BACKDROP_PX {
        backdrop(&img)
    } else if px <= THUMB_PX {
        let short = img.width().min(img.height());
        if short > px {
            let (w, h) = (
                (img.width() as u64 * px as u64 / short as u64) as u32,
                (img.height() as u64 * px as u64 / short as u64) as u32,
            );
            img.resize_exact(w.max(1), h.max(1), FilterType::Triangle)
        } else {
            img
        }
    } else if img.width() > px || img.height() > px {
        img.resize(px, px, FilterType::Triangle)
    } else {
        img
    };
    let rgb = img.to_rgb8();
    let mut out = Vec::new();
    // tło jest rozciągane na całą szerokość okna, więc widać by było kratkę kompresji
    let quality = if px == BACKDROP_PX { 98 } else { 86 };
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    enc.encode_image(&rgb).ok()?;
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

fn http() -> Option<&'static reqwest::Client> {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    crate::stream_proxy::cached_client(&C, || {
        crate::win_proxy::wait();
        reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36")
            .build()
    })
}

pub fn init<R: Runtime>(app: &AppHandle<R>) {
    let _ = cache_dir(app);
}

pub async fn cached(px: u32, url: &str) -> Option<Vec<u8>> {
    let f = DIR.get()?.join(format!("{}.jpg", key(px, url)));
    tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&f).ok()?;
        touch(&f);
        Some(bytes)
    })
    .await
    .ok()
    .flatten()
}

// ta sama okładka bywa naraz w kilku miejscach strony, a pobrać i przeskalować wystarczy ją raz
pub fn fill_later(px: u32, url: String) {
    {
        let mut busy = FILLING.lock().unwrap_or_else(|e| e.into_inner());
        if missing(&url) || busy.iter().any(|(p, u)| *p == px && *u == url) {
            return;
        }
        busy.push((px, url.clone()));
    }
    // siatka z setkami nowych okładek dekodowałaby je wszystkie naraz, po kilka MB każda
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

/// Przeskalowana okładka pliku z dysku jako plik w pamięci okładek; None, gdy utwór jej nie ma.
fn local_file(px: u32, id: &str) -> Option<PathBuf> {
    let song = crate::local_files::path_of(id)?;
    // data zmiany w kluczu: nowa okładka w tagach ma się pokazać bez czyszczenia pamięci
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
    crate::fsx::write_atomic(&f, out).ok()?;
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

/// Adres okładki pliku z dysku dla panelu systemowego, który przyjmuje tylko adresy.
#[tauri::command(async)]
pub fn local_art(id: String) -> Option<String> {
    file_url(&local_file(PANEL_PX, &id)?)
}

const PANEL_PX: u32 = 544;

fn file_url(f: &Path) -> Option<String> {
    // souvlaki bierze wszystko po file:// jako ścieżkę Windows, więc bez trzeciego ukośnika
    if cfg!(windows) {
        return Some(format!("file://{}", f.display()));
    }
    url::Url::from_file_path(f).ok().map(String::from)
}

/// Okładka dla panelu systemu. Adres z sieci system pobrałby z pominięciem własnego proxy, więc z nim dostaje plik;
/// None, dopóki pliku nie ma.
pub fn panel_art(url: &str) -> Option<String> {
    if !url.starts_with("http") || crate::proxy::url().is_none() {
        return (!url.is_empty()).then(|| url.into());
    }
    let f = DIR.get()?.join(format!("{}.jpg", key(PANEL_PX, url)));
    f.is_file().then(|| file_url(&f)).flatten()
}

/// Pobiera brakujący plik dla `panel_art` i daje znać, gdy już jest.
pub fn fetch_panel_art(url: &str, ready: impl FnOnce() + Send + 'static) {
    if url.is_empty() || panel_art(url).is_some() {
        return;
    }
    let url = url.to_string();
    tauri::async_runtime::spawn(async move {
        if get(PANEL_PX, url.clone()).await.is_ok() && panel_art(&url).is_some() {
            ready();
        }
    });
}

pub async fn get(px: u32, url: String) -> Result<Vec<u8>, u16> {
    if let Some(id) = url.strip_prefix(LOCAL).map(String::from) {
        return tokio::task::spawn_blocking(move || std::fs::read(local_file(px, &id)?).ok())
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
    let file = DIR.get().map(|d| d.join(format!("{}.jpg", key(px, &url))));
    let client = http().ok_or(502u16)?;
    let mut src = None;
    let mut all_404 = true;
    for u in candidates(&url) {
        match client.get(&u).send().await {
            Ok(r) if r.status().is_success() => {
                src = r.bytes().await.ok();
                all_404 = false;
                break;
            }
            // tylko 404 znaczy brak tego rozmiaru; sieć czy 5xx nie poprawią się przy mniejszym pliku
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
    let src = src.ok_or(502u16)?;
    let out = tokio::task::spawn_blocking(move || resize_to_jpeg(&src, px))
        .await
        .ok()
        .flatten()
        .ok_or(415u16)?;
    if let Some(f) = file {
        let body = out.clone();
        let _ = tokio::task::spawn_blocking(move || crate::fsx::write_atomic(&f, body)).await;
        tokio::task::spawn_blocking(trim_sometimes);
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
    fn resizes_down_not_up() {
        let mut big = Vec::new();
        image::DynamicImage::new_rgb8(480, 360)
            .write_to(&mut std::io::Cursor::new(&mut big), image::ImageFormat::Png)
            .unwrap();
        let out = resize_to_jpeg(&big, 240).unwrap();
        let img = image::load_from_memory(&out).unwrap();
        assert_eq!((img.width(), img.height()), (240, 180));
        let out = resize_to_jpeg(&big, 544).unwrap();
        let img = image::load_from_memory(&out).unwrap();
        assert_eq!((img.width(), img.height()), (480, 360));
        let out = resize_to_jpeg(&big, 120).unwrap();
        let img = image::load_from_memory(&out).unwrap();
        assert_eq!((img.width(), img.height()), (160, 120));
    }

    #[test]
    fn the_backdrop_is_blurred_and_keeps_its_color() {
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
    fn missing_youtube_sizes_fall_back_in_order() {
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
    fn crops_letterbox_bars_but_not_dark_frames() {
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
        assert_eq!(size(&png(&band(60, 420))), (544, 306));
        // pas grubszy i cieńszy niż 1/8: film 1,85:1 i 3:2 w ramce 4:3
        assert_eq!(size(&png(&band(64, 416))), (544, 299));
        assert_eq!(size(&png(&band(36, 444))), (544, 347));
        // kino 2,39:1 w kadrze 16:9
        assert_eq!(size(&sized(1280, 720, &band(92, 628))), (544, 228));
        // kwadratowa okładka albumu z czarnymi pasami zostaje cała
        assert_eq!(size(&sized(544, 544, &band(80, 464))), (544, 544));
        // nocne niebo z gwiazdami u góry to treść, nie pas
        let stars = png(&|x, y| {
            if y < 60 && x % 20 == 0 {
                200
            } else if y < 420 {
                30
            } else {
                0
            }
        });
        assert_eq!(size(&stars), (544, 408));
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
    fn a_cover_read_again_outlives_newer_unread_ones() {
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
    fn a_cover_missing_everywhere_is_not_asked_for_again() {
        let url = "https://i.ytimg.com/vi/gone0000000/hq720.jpg";
        assert!(!missing(url));
        mark_missing(url);
        assert!(missing(url));
        assert!(!missing("https://i.ytimg.com/vi/other000000/hq720.jpg"));
    }
}
