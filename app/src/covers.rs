// Okładki dla okna natywnego: adres jak coverAttrs z utils/covers.ts i obraz już w rozmiarze miniatury.
use serde_json::Value;
use slint::{Rgb8Pixel, SharedPixelBuffer};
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
    let img = image::load_from_memory(bytes).ok()?.into_rgb8();
    let (iw, ih) = img.dimensions();
    if w == 0 || h == 0 || iw == 0 || ih == 0 {
        return None;
    }
    let s = (w as f32 / iw as f32).max(h as f32 / ih as f32) * zoom.max(1.0);
    let cw = ((w as f32 / s).round() as u32).clamp(1, iw);
    let ch = ((h as f32 / s).round() as u32).clamp(1, ih);
    let crop = image::imageops::crop_imm(&img, (iw - cw) / 2, (ih - ch) / 2, cw, ch).to_image();
    let out = image::imageops::resize(&crop, w, h, image::imageops::FilterType::Triangle);
    Some(SharedPixelBuffer::clone_from_slice(out.as_raw(), w, h))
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
