// Okładki dla okna natywnego: adres jak coverAttrs z utils/covers.ts i obraz już w rozmiarze miniatury.
use image::imageops::FilterType;
use image::RgbImage;
use serde_json::Value;
use slint::{Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer};
use zenith_player_lib::cover_cache;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Small,
    Medium,
    Big,
}

/// Adres okładki utworu; pusty, gdy nie ma żadnej.
pub fn url(track: &Value, size: Size) -> String {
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
        // plik z dysku: id z „L” na końcu, okładkę czyta Rust z tagów
        (None, Some(id)) if id.len() == 11 && id.ends_with('L') => {
            format!("{}{id}", cover_cache::LOCAL)
        }
        (None, Some(id)) if id.len() == 11 => {
            let file = if size == Size::Big {
                "hq720"
            } else {
                "mqdefault"
            };
            format!("https://i.ytimg.com/vi/{id}/{file}.jpg")
        }
        _ => String::new(),
    };
    // hqdefault ma czarne pasy widoczne w kwadratowym kadrze, a hq720 to czyste 16:9
    if size == Size::Big && url.starts_with("https://i.ytimg.com/vi/") {
        if let Some(base) = url.strip_suffix("/hqdefault.jpg") {
            return format!("{base}/hq720.jpg");
        }
    }
    url
}

/// Rozmiar z pamięci podręcznej okładek, który wystarczy na `px` pikseli ekranu.
pub fn cache_px(px: u32) -> u32 {
    match px {
        0..=120 => 120,
        121..=240 => 240,
        241..=480 => 480,
        _ => 544,
    }
}

/// object-fit: cover w pudełku w×h, powiększone `zoom` razy od środka; renderer Slinta skaluje bez wygładzania.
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
    let crop = image::imageops::crop_imm(img, (iw - cw) / 2, (ih - ch) / 2, cw, ch).to_image();
    Some(image::imageops::resize(&crop, w, h, FilterType::Triangle))
}

/// Okładka zastępcza z utils/covers.ts (nuta na #161821) w boku `px`.
pub fn placeholder(px: u32) -> RgbImage {
    use resvg::{tiny_skia, usvg};
    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" fill="#161821"/><g transform="translate(32 32) scale(1.5)" fill="none" stroke="#6b7280" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></g></svg>"##;
    let px = px.max(1);
    let mut map = tiny_skia::Pixmap::new(px, px).expect("bok > 0");
    if let Ok(tree) = usvg::Tree::from_str(SVG, &usvg::Options::default()) {
        let k = px as f32 / 100.0;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(k, k),
            &mut map.as_mut(),
        );
    }
    RgbImage::from_fn(px, px, |x, y| {
        let p = map.pixel(x, y).map(|p| p.demultiply());
        p.map_or(image::Rgb([0x16, 0x18, 0x21]), |p| {
            image::Rgb([p.red(), p.green(), p.blue()])
        })
    })
}

/// FALLBACK_AVATAR w kadrze w×h: okładki nie ma albo nie dała się pobrać (imgErr kończy na niej).
pub fn stub(w: u32, h: u32) -> SharedPixelBuffer<Rgb8Pixel> {
    let img = placeholder(w.max(h));
    let img = fit_img(&img, w, h, 1.0).unwrap_or(img);
    SharedPixelBuffer::clone_from_slice(img.as_raw(), img.width(), img.height())
}

/// Okładka q×q rozmyta gaussem `sigma` (px w tej skali) jako tło plakietki głośności.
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
            crate::blur::gauss(&ch, n, n, sigma)
        })
        .collect();
    let mut buf = SharedPixelBuffer::<Rgb8Pixel>::new(q, q);
    for (i, p) in buf.make_mut_slice().iter_mut().enumerate() {
        let v = |c: usize| planes[c][i].round().clamp(0.0, 255.0) as u8;
        *p = Rgb8Pixel::new(v(0), v(1), v(2));
    }
    Some(buf)
}

/// filter: blur(sigma) saturate(1.8) brightness(1.15) z .player-view-cover-glow na zaokrąglonym kadrze w×h,
/// z marginesem `pad` na rozmycie.
/// Promień narożnika to `radius` szerokości i wysokości jak border-radius w procentach.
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
        .iter()
        .map(|c| crate::blur::gauss(c, bw, bh, sigma))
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

/// Pokrycie piksela przez prostokąt w×h z eliptycznymi narożnikami rx×ry (wygładzone o pół piksela).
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
    // odległość od łuku w pikselach, w przybliżeniu przez mniejszy promień
    (0.5 - (d - 1.0) * rx.min(ry)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let hq = serde_json::json!({ "cover": "https://i.ytimg.com/vi/x/hqdefault.jpg" });
        assert_eq!(url(&hq, Size::Big), "https://i.ytimg.com/vi/x/hq720.jpg");
        assert_eq!(cache_px(173), 240);
        assert_eq!(cache_px(346), 480);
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
