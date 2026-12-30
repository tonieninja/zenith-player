use crate::ui::AppWindow;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

pub fn custom(side: Option<u32>) -> Option<Image> {
    decode(&zenith_player_lib::custom_app_icon()?, side)
}

fn decode(png: &[u8], side: Option<u32>) -> Option<Image> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
    let img = match side {
        Some(s) => img.resize_exact(s, s, image::imageops::FilterType::Lanczos3),
        None => img,
    };
    let rgba = img.to_rgba8();
    let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        rgba.as_raw(),
        rgba.width(),
        rgba.height(),
    );
    Some(Image::from_rgba8(buf))
}

pub fn tray() -> [Image; 2] {
    let own = custom(Some(32));
    let logo = || decode(include_bytes!("../../../src-tauri/icons/32x32.png"), Some(32));
    let paused = own.clone().or_else(logo).and_then(|i| i.to_rgba8()).map(|mut buf| {
        pause_badge(buf.make_mut_slice());
        Image::from_rgba8(buf)
    });
    [own.unwrap_or_default(), paused.unwrap_or_default()]
}

fn pause_badge(px: &mut [Rgba8Pixel]) {
    for (i, p) in px.iter_mut().enumerate() {
        let (x, y) = ((i % 32) as f32 - 23.5, (i / 32) as f32 - 23.5);
        let disc = (8.5 - x.hypot(y)).clamp(0.0, 1.0);
        let ink = if (2.0..4.0).contains(&x.abs()) && y.abs() < 4.0 { 255.0 } else { 32.0 };
        let mix = |c: u8, to: f32| (c as f32 + (to - c as f32) * disc).round() as u8;
        *p = Rgba8Pixel { r: mix(p.r, ink), g: mix(p.g, ink), b: mix(p.b, ink), a: mix(p.a, 255.0) };
    }
}

pub fn install(w: &AppWindow) {
    if let Some(img) = custom(None) {
        w.set_app_icon(img);
    }
}

pub fn apply(w: &AppWindow) {
    w.set_app_icon(custom(None).unwrap_or_default());
    crate::window::tray::set_icons(tray());
}

pub fn from_file(path: &std::path::Path) -> Result<String, String> {
    zenith_player_lib::app_icon_from_file(path)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_paused_tray_icon_has_a_badge_only_in_its_corner() {
        let clear = slint::Rgba8Pixel { r: 0, g: 0, b: 0, a: 0 };
        let mut px = [clear; 32 * 32];
        super::pause_badge(&mut px);
        let at = |x: usize, y: usize| (px[y * 32 + x].r, px[y * 32 + x].a);
        assert_eq!((at(23, 23), at(21, 23), at(26, 23)), ((32, 255), (255, 255), (255, 255)));
        assert!(px[..32 * 15].iter().all(|p| p.a == 0) && at(8, 24).1 == 0);
    }
}
