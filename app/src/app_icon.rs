use crate::ui::AppWindow;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

pub fn custom(side: Option<u32>) -> Option<Image> {
    let png = zenith_player_lib::custom_app_icon()?;
    let img = image::load_from_memory_with_format(&png, image::ImageFormat::Png).ok()?;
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

pub fn install(w: &AppWindow) {
    if let Some(img) = custom(None) {
        w.set_app_icon(img);
    }
}

pub fn apply(w: &AppWindow) {
    w.set_app_icon(custom(None).unwrap_or_default());
    crate::tray::set_icon(custom(Some(32)).unwrap_or_default());
}

pub fn from_file(path: &std::path::Path) -> Result<String, String> {
    zenith_player_lib::app_icon_from_file(path)
}
