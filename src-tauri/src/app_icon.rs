//! Własna ikona okna i zasobnika. Obraz leży w ustawieniach, więc jest też w kopii zapasowej.

use base64::Engine;

/// PNG wybrany przez użytkownika; uszkodzony wpis z kopii zapasowej znaczy zwykłą ikonę.
pub fn custom() -> Option<Vec<u8>> {
    decode(&crate::prefs::value("zenith_app_icon")?)
}

/// Obraz wpisany w kwadrat 128 px na przezroczystym tle, jako data URL PNG.
pub fn from_file(path: &std::path::Path) -> Result<String, String> {
    const SIDE: u32 = 128;
    let img = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?;
    let fit = img.resize(SIDE, SIDE, image::imageops::FilterType::Lanczos3);
    let mut canvas = image::RgbaImage::new(SIDE, SIDE);
    let (x, y) = ((SIDE - fit.width()) / 2, (SIDE - fit.height()) / 2);
    image::imageops::overlay(&mut canvas, &fit.to_rgba8(), x.into(), y.into());
    let mut png = Vec::new();
    canvas
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    ))
}

fn decode(url: &str) -> Option<Vec<u8>> {
    let data = url.strip_prefix("data:image/png;base64,")?;
    let png = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    let format = image::ImageFormat::Png;
    let side = image::ImageReader::with_format(std::io::Cursor::new(&png), format)
        .into_dimensions()
        .ok()?;
    // okno wysyła 128 px; większy obraz to cudzy plik, a każde zbudowanie okna dekodowałoby go od nowa
    (side.0 <= 256 && side.1 <= 256 && image::load_from_memory_with_format(&png, format).is_ok())
        .then_some(png)
}

#[cfg(test)]
mod tests {
    use super::decode;
    use base64::Engine;

    fn url(side: u32) -> String {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(side, side)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let data = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
        format!("data:image/png;base64,{data}")
    }

    #[test]
    fn accepts_only_a_small_png() {
        assert!(decode(&url(128)).is_some());
        assert!(decode(&url(512)).is_none());
        let cut = url(128);
        assert!(decode(&cut[..cut.len() / 2]).is_none());
        for bad in [
            "",
            "https://example.com/a.png",
            "data:image/png;base64,AAAA",
        ] {
            assert!(decode(bad).is_none());
        }
    }
}
