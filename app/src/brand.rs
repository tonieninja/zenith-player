// Napis ZENITH na pasku bocznym: litery z gradientem 135° i poświatą w kolorze akcentu.
use crate::theme::{Rgba, Tokens};
use crate::ui::{AppWindow, Brand, Nav, TextTile};
use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer, SharedString};
use std::cell::RefCell;

/// Tryb ikon, szerokość pudełka logo, skala i krój.
type Key = (bool, f32, f32, SharedString);

thread_local! {
    /// dwa ostatnie obrazy z wysokością napisu: zwinięcie paska pyta o logo dwa razy, a złożenie trwa 1 ms z klatki
    static DONE: RefCell<Vec<(Key, Image, f32)>> = const { RefCell::new(Vec::new()) };
    static TILE: RefCell<Option<TextTile>> = const { RefCell::new(None) };
    static TOKENS: RefCell<Option<Tokens>> = const { RefCell::new(None) };
}

// 0 10px 24px, czyli sigma 12 px
const SHADOW_Y: f32 = 10.0;
const SIGMA: f32 = 12.0;

/// Krycie z gradientu 135° (primary → primary 35%) w punkcie pudełka o wymiarach w×h.
pub fn fill_alpha(x: f32, y: f32, w: f32, h: f32) -> f32 {
    let d = std::f32::consts::FRAC_1_SQRT_2;
    let len = (w + h) * d;
    let t = (((x - w / 2.0) * d + (y - h / 2.0) * d) / len + 0.5).clamp(0.0, 1.0);
    1.0 + (0.35 - 1.0) * t
}

fn over(top: [f32; 4], under: [f32; 4]) -> [f32; 4] {
    let keep = 1.0 - top[3];
    [
        top[0] + under[0] * keep,
        top[1] + under[1] * keep,
        top[2] + under[2] * keep,
        top[3] + under[3] * keep,
    ]
}

fn premul(c: Rgba, a: f32) -> [f32; 4] {
    let a = c.a * a;
    [c.r * a, c.g * a, c.b * a, a]
}

pub fn render(w: &AppWindow) {
    // zrzut kafelka i tak je wykonuje, a któraś zwinięciem paska wołałaby to rysowanie w środku drugiego
    i_slint_core::properties::ChangeTracker::run_change_handlers();
    let scale = w.window().scale_factor();
    let font = w.global::<crate::ui::Theme>().get_font();
    // pudełko logo: wnętrze paska bocznego, 16 px z boków
    let key = (w.global::<Nav>().get_icons(), w.get_sidebar_w() - 32.0, scale, font);
    let done = DONE.with_borrow(|d| d.iter().find(|d| d.0 == key).map(|d| (d.1.clone(), d.2)));
    let Some((img, text_h)) = done.or_else(|| draw(&key)) else { return };
    DONE.with_borrow_mut(|d| {
        d.retain(|x| x.0 != key);
        d.truncate(1);
        d.insert(0, (key, img.clone(), text_h));
    });
    let (pad, size) = (pad(scale) as f32 / scale, img.size());
    let b = w.global::<Brand>();
    b.set_img(img);
    b.set_dx(pad);
    b.set_dy(pad);
    b.set_w(size.width as f32 / scale);
    b.set_img_h(size.height as f32 / scale);
    b.set_h(text_h);
}

/// Margines na cień wokół liter, w px ekranu.
fn pad(scale: f32) -> usize {
    ((SIGMA * 3.0 + SHADOW_Y) * scale).ceil() as usize
}

fn draw((icons, box_w, scale, font): &Key) -> Option<(Image, f32)> {
    let (icons, box_w, scale) = (*icons, *box_w, *scale);
    let t = TOKENS.with(|c| c.borrow().clone())?;
    let made = TILE.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = i_slint_backend_winit::offscreen(TextTile::new).ok();
        }
        c.as_ref().map(|tile| {
            tile.window()
                .dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
                    scale_factor: scale,
                });
            tile.set_text("ZENITH".into());
            tile.set_family(font.clone());
            tile.set_font_size(if icons { 10.0 } else { 20.0 });
            tile.set_spacing(if icons { 1.5 } else { 6.0 });
            let (tw, th) = (tile.get_text_w(), tile.get_text_h());
            tile.window().set_size(slint::LogicalSize::new(tw, th));
            (tile.window().take_snapshot().ok(), tw, th)
        })
    });
    let Some((Some(shot), text_w, text_h)) = made else {
        return None;
    };
    let (sw, sh) = (shot.width() as usize, shot.height() as usize);
    let alpha: Vec<f32> = shot.as_slice().iter().map(|p| p.a as f32 / 255.0).collect();
    // napis od 12 px pudełka albo na środku w trybie ikon
    let text_x = if icons { (box_w - text_w) / 2.0 } else { 12.0 };
    let pad = pad(scale);
    let (ow, oh) = (sw + 2 * pad, sh + 2 * pad);
    let mut mask = vec![0.0f32; ow * oh];
    for y in 0..sh {
        mask[(y + pad) * ow + pad..(y + pad) * ow + pad + sw]
            .copy_from_slice(&alpha[y * sw..(y + 1) * sw]);
    }
    let shadow = crate::blur::gauss(&mask, ow, oh, SIGMA * scale);
    let dy = (SHADOW_Y * scale).round() as usize;
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(ow as u32, oh as u32);
    let shadow_color = t.accent_2.alpha(0.18);
    for (i, out) in buf.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = (i % ow, i / ow);
        let s = if y >= dy {
            shadow[(y - dy) * ow + x]
        } else {
            0.0
        };
        let m = mask[i];
        let fill = if m > 0.0 {
            let bx = text_x + (x as f32 - pad as f32) / scale;
            let by = (y as f32 - pad as f32) / scale;
            premul(t.primary, m * fill_alpha(bx, by, box_w, text_h))
        } else {
            [0.0; 4]
        };
        let [r, g, b, a] = over(fill, premul(shadow_color, s));
        let un = |v: f32| {
            if a > 0.0 {
                (v / a * 255.0).round().clamp(0.0, 255.0) as u8
            } else {
                0
            }
        };
        *out = Rgba8Pixel::new(
            un(r),
            un(g),
            un(b),
            (a * 255.0).round().clamp(0.0, 255.0) as u8,
        );
    }
    Some((Image::from_rgba8(buf), text_h))
}

/// Nowe kolory motywu: logo ma gradient z tokenów, więc rysuje się od nowa.
pub fn retheme(w: &AppWindow, t: &Tokens) {
    TOKENS.with(|c| *c.borrow_mut() = Some(t.clone()));
    DONE.with_borrow_mut(Vec::clear);
    render(w);
}

pub fn install(w: &AppWindow, t: &Tokens) {
    TOKENS.with(|c| *c.borrow_mut() = Some(t.clone()));
    let weak = w.as_weak();
    w.global::<Brand>().on_needed(move || {
        if let Some(w) = weak.upgrade() {
            render(&w);
        }
    });
    render(w);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gradient_runs_from_full_to_a_third_corner_to_corner() {
        assert_eq!(fill_alpha(0.0, 0.0, 200.0, 27.0), 1.0);
        assert!((fill_alpha(200.0, 27.0, 200.0, 27.0) - 0.35).abs() < 1e-6);
        assert!((fill_alpha(100.0, 13.5, 200.0, 27.0) - 0.675).abs() < 1e-6);
    }
}
